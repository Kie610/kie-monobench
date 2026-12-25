//! 壁を傾けた押し出しが、輪郭の細い所の壁が出会って作れない時に、どこがどの高さで閉じるかを求める。
//!
//! SMLib が作れる高さを二分して探し、閉じる直前の先の面の縁で、縁に沿えば遠いのに向かい合って
//! 近い 2 か所を閉じる所とみなす。作れなかった時の説明にだけ使う(形は作らない)。

use super::{ffi, jc_plane, segments};
use kmb_core::kernel::{self as k, P2, Plane, ProfileLoop};

/// 高さを二分する回数(高さの 1/16384 まで絞る)。
const HALVINGS: usize = 14;

/// 閉じる所を探す高さ(作れるいちばん大きい高さに対する割合)。
const BEFORE: f64 = 0.98;

/// 閉じる直前とみなす縁の間の広さの上限(壁が寄った量に対する割合)。
const WIDE: f64 = 0.2;

/// 輪郭の細い所が閉じる高さと、その所。
pub(super) struct Closing {
    /// 作れるいちばん大きい高さ(輪郭の平面からの距離、mm)
    pub reach: f64,
    /// 閉じる所(輪郭の平面の座標)
    pub at: P2,
}

/// 輪 `loops[i]` を角度 `drafts[i]`(度)で高さ `height`(負なら裏へ)まで傾けて押し出すと閉じる所。
/// 1 つずつ作って、最初に作れない輪で答える。どの輪も作れるか、所が分からなければ `None`。
pub(super) fn closing(
    plane: &Plane,
    loops: &[&ProfileLoop],
    drafts: &[f64],
    height: f64,
) -> Option<Closing> {
    loops.iter().zip(drafts).find_map(|(l, draft)| {
        let (segs, lens) = segments(&[l]);
        let make = |h: f64| {
            let b = ffi::extrude_taper(&jc_plane(plane), &segs, &lens, h, &[*draft], &[0]).ok()?;
            matches!(b.check(), Ok((true, 1.., _))).then_some(b)
        };
        if make(height).is_some() {
            return None;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..HALVINGS {
            let mid = 0.5 * (lo + hi);
            if make(height * mid).is_some() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        // 閉じるちょうどの高さでは、出会った縁が許容差の中で消えて見えない。少し手前の縁で探す
        let near = height * lo * BEFORE;
        let ring = end_ring(&make(near)?, plane, near)?;
        // 縁の間がまだ広ければ、作れない訳は別にある(違う所を閉じると言わない)
        let (at, gap) = pinch(&ring)?;
        let inset = near.abs() * draft.to_radians().tan().abs();
        (gap < inset * WIDE).then_some(Closing {
            reach: (height * lo).abs(),
            at,
        })
    })
}

/// 輪郭の平面から `h` の所の平らな面の縁を、つないだ順の点にする(輪郭の平面の座標。始めの点は
/// 繰り返さない)。
fn end_ring(b: &ffi::Brep, plane: &Plane, h: f64) -> Option<Vec<P2>> {
    let n = k::normalize(plane.normal());
    let end = b.faces(0).ok()?.iter().position(|f| {
        f.planar != 0
            && k::dot(f.normal, n).abs() > 1.0 - 1e-9
            && (k::dot(k::sub(f.plane_point, plane.origin), n) - h).abs() < 1e-6
    })?;
    let mut rest: Vec<Vec<P2>> = b
        .all_edges()
        .ok()?
        .into_iter()
        .filter(|e| e.faces.contains(&end))
        .map(|e| e.points.iter().map(|p| plane.to_local(*p)).collect())
        .collect();
    let mut ring: Vec<P2> = rest.pop()?;
    while !rest.is_empty() {
        let tail = *ring.last()?;
        // 端が今の終わりにいちばん近い辺を、向きを合わせてつなぐ
        let (i, flip, _) = rest
            .iter()
            .enumerate()
            .flat_map(|(i, e)| {
                [
                    (i, false, dist(e[0], tail)),
                    (i, true, dist(e[e.len() - 1], tail)),
                ]
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        let mut e = rest.swap_remove(i);
        if flip {
            e.reverse();
        }
        ring.extend(e.into_iter().skip(1));
    }
    ring.pop();
    (ring.len() >= 3).then_some(ring)
}

/// 閉じた折れ線で、縁に沿った長さのわりにいちばん近く向かい合う 2 か所の、真ん中と間の広さ。
fn pinch(ring: &[P2]) -> Option<(P2, f64)> {
    let n = ring.len();
    let seg = |i: usize| (ring[i], ring[(i + 1) % n]);
    let mut along = vec![0.0; n + 1];
    for i in 0..n {
        let (a, b) = seg(i);
        along[i + 1] = along[i] + dist(a, b);
    }
    let mut best: Option<(f64, P2, f64)> = None;
    for i in 0..n {
        // 隣り合う線分は角を共有して必ず接するので比べない
        for j in i + 2..n - usize::from(i == 0) {
            // 離れた線分どうしのいちばん近い所は、どちらかの端にある
            let ((a, b), (c, d)) = (seg(i), seg(j));
            for (p, p_at, (s, e), s_at) in [
                (a, along[i], (c, d), along[j]),
                (b, along[i + 1], (c, d), along[j]),
                (c, along[j], (a, b), along[i]),
                (d, along[j + 1], (a, b), along[i]),
            ] {
                let q = nearest(p, s, e);
                let way = (p_at - s_at - dist(s, q)).abs();
                let way = way.min(along[n] - way);
                if way < 1e-9 {
                    continue;
                }
                let ratio = dist(p, q) / way;
                if best.is_none_or(|(r, ..)| ratio < r) {
                    let mid = [0.5 * (p[0] + q[0]), 0.5 * (p[1] + q[1])];
                    best = Some((ratio, mid, dist(p, q)));
                }
            }
        }
    }
    best.map(|(_, at, gap)| (at, gap))
}

fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 線分 `a`〜`b` の上で点 `p` にいちばん近い点。
fn nearest(p: P2, a: P2, b: P2) -> P2 {
    let (d, len2) = ([b[0] - a[0], b[1] - a[1]], dist(a, b).powi(2));
    if len2 == 0.0 {
        return a;
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0);
    [a[0] + d[0] * t, a[1] + d[1] * t]
}
