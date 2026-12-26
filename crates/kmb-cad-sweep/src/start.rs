//! スイープの経路を、輪郭のある所から始まる並びにそろえる。
//!
//! 経路の線を描いた順と向きでは、輪郭のある所が経路の途中や終わりになることがある(U の字の経路の
//! 終わりの端に輪郭がある、閉じた経路の別の頂点や線の途中に輪郭がある)。始まりを取り違えると、輪郭が
//! 経路から大きく離れた物として動き、違う形になる。そこで、経路が輪郭の平面を横切る所のうち輪郭に
//! いちばん近い所から始まるように、並べ替える・逆にたどる・線を分ける。開いた経路は端だけから選ぶ。

use kmb_core::kernel::{self as k, P2, P3, PlanarPath, Profile, ProfileEdge, Segment};
use std::f64::consts::TAU;

/// 輪郭の平面の上にあるとみなす隔たり(mm。カーネルと同じ)
const ON_PLANE: f64 = 1e-4;
/// 経路が輪郭の平面に沿うとみなす、向きと法線の内積の上限(カーネルと同じ)
const ALONG_PLANE: f64 = 1e-3;
/// 経路の始まりと終わりが同じ点とみなす隔たり(mm。カーネルと同じ)
const SAME_POINT: f64 = 1e-6;

/// 経路の始め方。
enum Start {
    /// 区間 `i` の始まりから、並びの向きに
    Vertex(usize),
    /// 区間 `i` の終わりから、逆の向きに
    Backward(usize),
    /// 区間 `i` の途中(線分は割合、円弧と円は角度)から、並びの向きに
    Inside(usize, f64),
}

/// 輪郭のある所から始まる経路。横切る所が無ければそのまま返し、理由はカーネルに任せる。
pub(crate) fn at_profile(profile: &Profile, path: &PlanarPath) -> PlanarPath {
    let (Some(first), Some(last)) = (path.edges.first(), path.edges.last()) else {
        return path.clone();
    };
    let (from, to) = (first.from_point(), last.to_point());
    let closed = (from[0] - to[0]).hypot(from[1] - to[1]) < SAME_POINT;
    let normal = k::normalize(profile.plane.normal());
    let height = |p: P2| k::dot(k::sub(path.plane.to_world(p), profile.plane.origin), normal);
    let on = |p: P2| height(p).abs() < ON_PLANE;
    // 平面の中の向き(角度)が、輪郭の平面を横切るか
    let slope = [
        k::dot(k::normalize(path.plane.x_axis), normal),
        k::dot(k::normalize(path.plane.y_axis), normal),
    ];
    let across = |a: f64| (a.cos() * slope[0] + a.sin() * slope[1]).abs() >= ALONG_PLANE;

    let mut found: Vec<(Start, P2)> = Vec::new();
    let n = path.edges.len();
    if closed {
        for (i, e) in path.edges.iter().enumerate() {
            if on(e.from_point()) && across(e.leave_angle()) {
                found.push((Start::Vertex(i), e.from_point()));
            }
        }
        for (i, e) in path.edges.iter().enumerate() {
            if on(e.to_point()) && across(e.arrive_angle()) {
                found.push((Start::Backward(i), e.to_point()));
            }
        }
        for (i, e) in path.edges.iter().enumerate() {
            let points = inside(&e.segment, &height, slope);
            found.extend(points.into_iter().map(|(t, p)| (Start::Inside(i, t), p)));
        }
    } else {
        if on(from) && across(first.leave_angle()) {
            found.push((Start::Vertex(0), from));
        }
        if on(to) && across(last.arrive_angle()) {
            found.push((Start::Backward(n - 1), to));
        }
    }
    let Some(center) = center(profile) else {
        return path.clone();
    };
    let away = |p: P2| {
        let d = k::sub(path.plane.to_world(p), center);
        k::dot(d, d).sqrt()
    };
    // 同じ近さなら先に見つけた方(描いた順と向き)を使う
    let mut best: Option<(Start, f64)> = None;
    for (s, p) in found {
        let d = away(p);
        if best.as_ref().is_none_or(|(_, b)| d < b - SAME_POINT) {
            best = Some((s, d));
        }
    }
    let edges = match best {
        None => path.edges.clone(),
        Some((Start::Vertex(i), _)) => rotated(&path.edges, i),
        Some((Start::Backward(i), _)) => backward(&rotated(&path.edges, (i + 1) % n)),
        Some((Start::Inside(i, t), _)) => {
            let mut edges = rotated(&path.edges, i);
            let (head, tail) = split(&edges[0], t);
            edges.remove(0);
            edges.insert(0, tail);
            edges.extend(head);
            edges
        }
    };
    PlanarPath {
        plane: path.plane,
        edges,
    }
}

fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn rotated(edges: &[ProfileEdge], i: usize) -> Vec<ProfileEdge> {
    let mut v = edges.to_vec();
    v.rotate_left(i);
    v
}

fn backward(edges: &[ProfileEdge]) -> Vec<ProfileEdge> {
    edges
        .iter()
        .rev()
        .map(|e| ProfileEdge {
            reversed: !e.reversed,
            ..e.clone()
        })
        .collect()
}

/// 輪郭の外側の線が囲む所の重心。
fn center(profile: &Profile) -> Option<P3> {
    let (mut area, mut sum) = (0.0, [0.0; 2]);
    for r in &profile.regions {
        let pts = r.outer.polyline();
        let o = *pts.first()?;
        let turn = k::polygon_area(&pts).signum();
        for (i, p) in pts.iter().enumerate() {
            let q = pts[(i + 1) % pts.len()];
            let (a, b) = ([p[0] - o[0], p[1] - o[1]], [q[0] - o[0], q[1] - o[1]]);
            let w = (a[0] * b[1] - a[1] * b[0]) * turn;
            area += w;
            for d in 0..2 {
                sum[d] += w * (o[d] + (a[d] + b[d]) / 3.0);
            }
        }
    }
    (area > 0.0).then(|| profile.plane.to_world([sum[0] / area, sum[1] / area]))
}

/// 区間の途中(端を除く)で、輪郭の平面を横切る所。
fn inside(s: &Segment, height: &impl Fn(P2) -> f64, slope: P2) -> Vec<(f64, P2)> {
    match *s {
        Segment::Line { a, b } => {
            let (ha, hb) = (height(a), height(b));
            if ha.abs() < ON_PLANE
                || hb.abs() < ON_PLANE
                || ha * hb > 0.0
                || (hb - ha).abs() < ALONG_PLANE * dist(a, b)
            {
                return vec![];
            }
            let t = ha / (ha - hb);
            vec![(t, [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])]
        }
        Segment::Arc { center, radius, .. } | Segment::Circle { center, radius } => {
            let reach = radius * slope[0].hypot(slope[1]);
            let c = -height(center) / reach;
            // 触れるだけの所は横切らない(向きが平面に沿う)
            if reach.is_nan() || reach <= 0.0 || c.abs() >= 1.0 {
                return vec![];
            }
            let (mid, half) = (slope[1].atan2(slope[0]), c.acos());
            if half.sin() * reach / radius < ALONG_PLANE {
                return vec![];
            }
            let ends = (s.start_point(), s.end_point());
            [mid - half, mid + half]
                .into_iter()
                .filter(|a| match *s {
                    Segment::Arc { start, end, .. } => {
                        (a - start).rem_euclid(TAU) < k::arc_sweep(start, end)
                    }
                    _ => true,
                })
                .map(|a| {
                    let p = [center[0] + radius * a.cos(), center[1] + radius * a.sin()];
                    (a, p)
                })
                .filter(|(_, p)| dist(*p, ends.0) > ON_PLANE && dist(*p, ends.1) > ON_PLANE)
                .collect()
        }
    }
}

/// 区間を途中で分ける(たどる順に、前の分と後の分)。円は分けた所から始まる 1 周の円弧になり、前の分は無い。
fn split(e: &ProfileEdge, t: f64) -> (Option<ProfileEdge>, ProfileEdge) {
    let part = |segment| ProfileEdge {
        segment,
        ..e.clone()
    };
    let (low, high) = match e.segment {
        Segment::Circle { center, radius } => {
            return (
                None,
                part(Segment::Arc {
                    center,
                    radius,
                    start: t,
                    end: t,
                }),
            );
        }
        Segment::Line { a, b } => {
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            (Segment::Line { a, b: p }, Segment::Line { a: p, b })
        }
        Segment::Arc {
            center,
            radius,
            start,
            end,
        } => (
            Segment::Arc {
                center,
                radius,
                start,
                end: t,
            },
            Segment::Arc {
                center,
                radius,
                start: t,
                end,
            },
        ),
    };
    if e.reversed {
        (Some(part(high)), part(low))
    } else {
        (Some(part(low)), part(high))
    }
}
