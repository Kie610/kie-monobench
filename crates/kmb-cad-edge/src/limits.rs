//! 半径(面取りの距離)が辺の両側の面の幅に収まるかを網から測る。

use super::*;

/// 足元の線が面の外側の縁に重なっているとみなす距離(mm)。網のずれより大きい
const FOOT_TOL: f64 = 0.01;

/// 収まる最大の値 `max` から、実際に使う値(0.01 mm 単位に切り下げ、面が消えない余裕を残す)。
pub(super) fn fit_value(max: f64) -> f64 {
    ((max - FIT_MARGIN) * 100.0).floor() / 100.0
}

/// 辺ごとの、収まる最大の半径(面取りなら距離)。測れない辺は `None`。
///
/// 辺の両側の面それぞれで、辺に沿った何か所かから面の上を辺と直角に進み、面の縁までの
/// 距離(面の幅)を網から測る。丸めが面に乗る幅は r·tan(φ/2)(φ は両面の法線の間の角)、
/// 面取りは距離そのものなので、幅をそれで割った値が上限になる。面の向こうの縁も選んだ辺なら、
/// 両方の丸めで幅を分け合うので半分にする。
///
/// `taper` なら、辺の端が面のとがった角(角すいの先・三角の面の角)の時に、そこへ向かって幅が 0 まで
/// 狭まる所を数えない([`tapered_width`])。カーネルの丸めは、とがった角の所を相手の面まで切り詰めて
/// 作れるため。柱で削る作り方では数える。
///
/// `feet` は、面の上に載った出っ張りの足元を探す辺([`foot_gap`])。空なら、足元では狭めない。
pub(super) fn limits(
    mesh: &k::Mesh,
    faces: &[FaceInfo],
    edges: &[EdgeInfo],
    shapes: &[Shape],
    taper: bool,
    feet: &[EdgeInfo],
) -> Vec<Option<f64>> {
    let normal = |name: &str| {
        faces
            .iter()
            .find(|f| f.name == name)
            .and_then(|f| f.planar)
            .map(|p| p.normal)
    };
    edges
        .iter()
        .zip(shapes)
        .map(|(e, shape)| {
            let (na, nb) = (normal(&e.faces[0])?, normal(&e.faces[1])?);
            // 大きさ 1 あたりの、面 A・B の上の幅
            let (wa, wb) = shape.with_size(1.0).widths(k::dot(na, nb));
            let mut max = f64::INFINITY;
            for (face, n, other, per) in [(&e.faces[0], na, nb, wa), (&e.faces[1], nb, na, wb)] {
                if let Some(w) = face_width(mesh, face, e, n, other, edges, taper) {
                    max = max.min(w / per);
                }
                if let Some(w) = foot_gap(mesh, face, e, n, other, feet) {
                    max = max.min(w / (per * (1.0 + OVERRUN)));
                }
            }
            max.is_finite().then_some(max)
        })
        .collect()
}

/// 円の辺 `e` から、円筒の面 `e.faces[1]` の上を軸の向きに進んで、向こうの縁に当たるまでの距離の最小
/// (穴の深さ・ボスの高さ)。面が網になければ `None`。
pub(super) fn wall_height(mesh: &k::Mesh, e: &EdgeInfo) -> Option<f64> {
    use std::collections::HashMap;
    let arc = e.arc?;
    let fi = mesh.face_names.iter().position(|f| *f == e.faces[1])? as u32;
    let key = |p: P3| p.map(|v| (v * 1e4).round() as i64);
    // 面の縁: 1 つの三角形にしか使われない辺
    let mut count: HashMap<[[i64; 3]; 2], (P3, P3, u32)> = HashMap::new();
    for (t, _) in mesh
        .triangles
        .iter()
        .zip(&mesh.triangle_faces)
        .filter(|(_, f)| **f == fi)
    {
        let c = t.map(|i| mesh.positions[i as usize].map(f64::from));
        for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            let mut id = [key(a), key(b)];
            id.sort_unstable();
            count.entry(id).or_insert((a, b, 0)).2 += 1;
        }
    }
    let height = |p: P3| k::dot(k::sub(p, arc.center), arc.axis).abs();
    // 辺の範囲の中か(縦の縁は、辺の端にあるので数えない)
    let whole = same_point(e.a, e.b);
    let within = |p: P3| {
        let v = k::sub(p, arc.center);
        let r0 = k::sub(e.a, arc.center);
        let across = k::cross(arc.axis, r0);
        let at = (k::dot(v, across).atan2(k::dot(v, r0)) * arc.sweep.signum())
            .rem_euclid(std::f64::consts::TAU);
        let s = at / arc.sweep.abs();
        whole || (0.001..0.999).contains(&s)
    };
    count
        .into_values()
        .filter(|&(a, b, n)| {
            n == 1 && height(a).max(height(b)) > 1e-3 && within(k::scale(k::add(a, b), 0.5))
        })
        .map(|(a, b, _)| height(a).min(height(b)))
        .filter(|h| *h > 1e-3)
        .min_by(f64::total_cmp)
}

/// 面の上の座標(辺 `e` に沿った位置と、辺から離れる向きの距離)への写し方。面の外向きの法線は `n`、
/// 辺の向こうの面の法線は `other`。
fn on_face(e: &EdgeInfo, n: P3, other: P3) -> (P3, P3) {
    let d = k::normalize(k::sub(e.b, e.a));
    // 面の上を辺から離れる向き(出っ張った辺では相手の面の法線と逆、へこんだ辺では同じ側)
    let w = k::cross(d, n);
    if (k::dot(w, other) > 0.0) == e.convex {
        (d, k::scale(w, -1.0))
    } else {
        (d, w)
    }
}

/// 出っ張ったまっすぐな辺 `e` から、面 `face` の上に島のように載った出っ張りの足元(へこんだ辺)までの
/// 距離の最小。足元が無ければ `None`。面の外側の縁に届く壁の足元は [`face_width`] が数える。
fn foot_gap(
    mesh: &k::Mesh,
    face: &str,
    e: &EdgeInfo,
    n: P3,
    other: P3,
    feet: &[EdgeInfo],
) -> Option<f64> {
    let mut feet = feet
        .iter()
        .filter(|f| !f.convex && f.faces.iter().any(|x| x == face))
        .peekable();
    if !e.convex || e.arc.is_some() || feet.peek().is_none() {
        return None;
    }
    let (d, w) = on_face(e, n, other);
    let to2 = |p: P3| {
        let q = k::sub(p, e.a);
        [k::dot(q, d), k::dot(q, w)]
    };
    let border = outer_loop(&face_border(mesh, face, to2)?, key);
    let length = k::dot(k::sub(e.b, e.a), d);
    feet.filter_map(|f| {
        let line: Vec<[f64; 2]> = f.polyline(64).into_iter().map(to2).collect();
        let flat = |p: &[f64; 2]| [p[0], p[1], 0.0];
        let outer = line.iter().all(|p| {
            border
                .iter()
                .any(|(a, b)| kept::distance(&[flat(a), flat(b)], flat(p)) < FOOT_TOL)
        });
        (!outer)
            .then(|| {
                line.windows(2)
                    .filter_map(|s| nearest_over(s[0], s[1], length))
                    .min_by(f64::total_cmp)
            })
            .flatten()
    })
    .min_by(f64::total_cmp)
}

/// 線分 `a`–`b` の、辺の長さ 0〜`length` の範囲に入る所の、辺からの距離の最小。
fn nearest_over(a: [f64; 2], b: [f64; 2], length: f64) -> Option<f64> {
    let (a, b) = if a[0] <= b[0] { (a, b) } else { (b, a) };
    let (lo, hi) = (a[0].max(0.0), b[0].min(length));
    if lo > hi {
        return None;
    }
    let at = |x: f64| a[1] + (x - a[0]) / (b[0] - a[0]).max(1e-300) * (b[1] - a[1]);
    Some(if b[0] - a[0] < 1e-9 {
        a[1].min(b[1])
    } else {
        at(lo).min(at(hi))
    })
}

/// 面 `face` の三角形の辺のうち、1 つの三角形にしか使われない物(面の縁)。面が網になければ `None`。
fn face_border(
    mesh: &k::Mesh,
    face: &str,
    to2: impl Fn(P3) -> [f64; 2],
) -> Option<Vec<([f64; 2], [f64; 2])>> {
    use std::collections::HashMap;
    let fi = mesh.face_names.iter().position(|f| f == face)? as u32;
    // 端点の組 → (向き付きの端点, 使う三角形の数)
    type Uses = HashMap<((i64, i64), (i64, i64)), ([f64; 2], [f64; 2], i32)>;
    let mut count: Uses = HashMap::new();
    for (t, _) in mesh
        .triangles
        .iter()
        .zip(&mesh.triangle_faces)
        .filter(|(_, f)| **f == fi)
    {
        let c = t.map(|i| to2(mesh.positions[i as usize].map(f64::from)));
        for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            let (ka, kb) = (key(a), key(b));
            let k = if ka <= kb { (ka, kb) } else { (kb, ka) };
            count.entry(k).or_insert((a, b, 0)).2 += 1;
        }
    }
    (!count.is_empty()).then(|| {
        count
            .into_values()
            .filter(|(_, _, c)| *c == 1)
            .map(|(a, b, _)| (a, b))
            .collect()
    })
}

/// 同じ点とみなす丸め(0.0001 mm)。
fn key(p: [f64; 2]) -> (i64, i64) {
    ((p[0] * 1e4).round() as i64, (p[1] * 1e4).round() as i64)
}

/// 面 `face`(外向きの法線 `n`)の上を、辺 `e` から直角に進んで縁に当たるまでの距離の最小。
/// `other` は辺の向こうの面の法線。`taper` は [`limits`]。面の三角形が網になければ `None`。
fn face_width(
    mesh: &k::Mesh,
    face: &str,
    e: &EdgeInfo,
    n: P3,
    other: P3,
    edges: &[EdgeInfo],
    taper: bool,
) -> Option<f64> {
    let (d, w) = on_face(e, n, other);
    let length = k::dot(k::sub(e.b, e.a), d);
    let to2 = |p: P3| {
        let q = k::sub(p, e.a);
        [k::dot(q, d), k::dot(q, w)]
    };
    let border = outer_loop(&face_border(mesh, face, to2)?, key);
    // 面の向こうの縁の線(両端)が、同じ面に掛ける別の選んだ辺の上にあれば、その辺
    let shared = |a: [f64; 2], b: [f64; 2]| {
        edges.iter().find(|o| {
            *o != e
                && o.arc.is_none()
                && o.faces.iter().any(|f| f == face)
                && [a, b].iter().all(|p| {
                    let p3 = k::add(e.a, k::add(k::scale(d, p[0]), k::scale(w, p[1])));
                    let ov = k::sub(o.b, o.a);
                    let ol = k::dot(ov, ov).sqrt();
                    let q = k::sub(p3, o.a);
                    let along = k::dot(q, ov) / ol;
                    let off = k::sub(q, k::scale(ov, along / ol));
                    k::dot(off, off).sqrt() < 1e-3
                })
        })
    };
    // 辺の始めから x の位置で面の上を進み、最初に当たる縁までの幅
    let width = |x: f64| -> Option<f64> {
        let mut hit: Option<(f64, [f64; 2], [f64; 2])> = None;
        for &(a, b) in &border {
            if (a[0] - x) * (b[0] - x) > 0.0 || (a[0] - b[0]).abs() < 1e-9 {
                continue;
            }
            let y = a[1] + (x - a[0]) / (b[0] - a[0]) * (b[1] - a[1]);
            if y > 1e-4 && hit.is_none_or(|(h, ..)| y < h) {
                hit = Some((y, a, b));
            }
        }
        let (y, a, b) = hit?;
        let Some(o) = shared(a, b) else {
            return Some(y);
        };
        // とがった角で出会う選んだ辺どうしは、角の二等分線まで幅を分け合う
        let corner = [(e.a, x), (e.b, length - x)]
            .into_iter()
            .find(|(p, _)| [o.a, o.b].iter().any(|q| same_point(*p, *q)));
        Some(match corner {
            Some((_, from)) if taper => from * (y.atan2(from) / 2.0).tan(),
            _ => y / 2.0,
        })
    };
    if taper {
        let end = |x: f64| {
            border.iter().any(|(a, b)| {
                let at = |p: &[f64; 2]| (p[0] - x).abs() < 1e-3 && p[1].abs() < 1e-3;
                let (near, far) = if at(a) { (a, b) } else { (b, a) };
                // 辺の内側へ傾いて離れていく縁なら、とがった角
                at(near) && far[1] > 1e-3 && (far[0] - x) * (length / 2.0 - x) > 1e-6
            })
        };
        let ends = [end(0.0), end(length)];
        if ends != [false; 2] {
            return tapered_width(width, length, ends);
        }
    }
    SAMPLES
        .iter()
        .filter_map(|s| width(s * length))
        .min_by(f64::total_cmp)
}

/// 端(`ends` の始め・終わり)が面のとがった角になる辺の、面の幅。とがった角から幅が広がり続ける所を
/// 飛ばし、残りの最小を返す。両端がとがった面(三角など)では、いちばん広い所の幅になる。
fn tapered_width(width: impl Fn(f64) -> Option<f64>, length: f64, ends: [bool; 2]) -> Option<f64> {
    let n = 200;
    let step = length / f64::from(n);
    let at = |i: i32| (f64::from(i) + 0.5) * step;
    let ys: Vec<f64> = (0..n)
        .map(|i| width(at(i)).unwrap_or(f64::INFINITY))
        .collect();
    let (mut lo, mut hi) = (0, ys.len() - 1);
    while ends[0] && lo < hi && ys[lo + 1] > ys[lo] {
        lo += 1;
    }
    while ends[1] && lo < hi && ys[hi - 1] > ys[hi] {
        hi -= 1;
    }
    let least = ys[lo..=hi].iter().copied().fold(f64::INFINITY, f64::min);
    if lo < hi {
        return least.is_finite().then_some(least);
    }
    // 広がりきった所(山の頂)は測る位置の間にある。三分探索で詰める
    let (mut a, mut b) = (at(lo as i32) - step, at(lo as i32) + step);
    let y = |x: f64| width(x).unwrap_or(0.0);
    for _ in 0..40 {
        let (p, q) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if y(p) < y(q) { a = p } else { b = q }
    }
    let top = y((a + b) / 2.0).max(least);
    top.is_finite().then_some(top)
}

/// 面の縁のうち、外側の輪(囲む面積が最も大きい輪)だけ。穴やポケットの縁(内側の輪)は
/// 面の幅を狭めない(出っ張った辺の柱は穴の上を削っても形が変わらず、へこんだ辺の柱は
/// 穴の上を埋めない。`shadow`)。縁の向きは三角形の向きのままなので、輪ごとの符号付き面積が求まる。
///
/// 穴の縁が外側の縁に 1 点で触れる所では、線が 4 本集まる。いちばん外へ曲がる線をたどって輪を分け、
/// 触れた穴を外側の輪に混ぜない(混ぜると、面の幅が穴までの短い距離になる)。
fn outer_loop(
    border: &[([f64; 2], [f64; 2])],
    key: impl Fn([f64; 2]) -> (i64, i64),
) -> Vec<([f64; 2], [f64; 2])> {
    use std::collections::HashMap;
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let total: f64 = border.iter().map(|&(a, b)| cross(a, b)).sum();
    // 面の中身が線の左になる向きにそろえる
    let border: Vec<_> = border
        .iter()
        .map(|&(a, b)| if total < 0.0 { (b, a) } else { (a, b) })
        .collect();
    let mut from: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, (a, _)) in border.iter().enumerate() {
        from.entry(key(*a)).or_default().push(i);
    }
    let dir = |i: usize| {
        let (a, b) = border[i];
        [b[0] - a[0], b[1] - a[1]]
    };
    let mut used = vec![false; border.len()];
    let mut best: (f64, Vec<usize>) = (0.0, vec![]);
    for start in 0..border.len() {
        let (mut path, mut area, mut next) = (vec![], 0.0, Some(start));
        while let Some(i) = next.filter(|&i| !used[i]) {
            used[i] = true;
            path.push(i);
            area += cross(border[i].0, border[i].1);
            // 左へ曲がる角(−π〜π)がいちばん小さい線。来た道へ戻る線は最後に選ぶ
            let d = dir(i);
            let turn = |j: usize| {
                let e = dir(j);
                cross(d, e).atan2(d[0] * e[0] + d[1] * e[1])
            };
            // たどった線も候補に入れる(輪を閉じた所が触れた点でも、そこで止まって穴へ移らない)
            next = from.get(&key(border[i].1)).and_then(|js| {
                js.iter()
                    .copied()
                    .min_by(|&x, &y| turn(x).total_cmp(&turn(y)))
            });
        }
        if area > best.0 {
            best = (area, path);
        }
    }
    best.1.into_iter().map(|i| border[i]).collect()
}
