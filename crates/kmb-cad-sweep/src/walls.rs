//! スイープの壁が自分と交わらないかの確かめ。
//!
//! 経路は平らなので、ねじらないスイープの輪郭の各点は経路の平面からの高さを保ったまま動く。そこで
//! 動かした形を経路の平面へ写した帯(経路の各所で、輪郭が経路の横へはみ出す幅の線分を並べた物)で
//! 見る。帯の離れた所どうしが重なれば、行きと帰りの壁が交わる。隣の継ぎ目の線分どうしが交われば、
//! 短い区間の両端の角で継ぎ目の断面が区間の中で交わる。どちらも形を作る前に理由つきで断る
//! (カーネルは交わった面をそのまま返し、黙って崩れた形ができるため)。
//!
//! 帯は輪郭の高さを見ないので、高さの違う所どうしは重ならなくても重なると見ることがある(L 字の
//! 輪郭など)。経路に斜めに置いた輪郭は、経路の向きの幅を見ない(帯は経路に直角な幅だけ)。
//! ねじる時は経路の始まりの点からの一番遠い輪郭の点までを両側の幅とする。

use kmb_core::kernel::{self as k, P2, PlanarPath, Profile, ProfileEdge, Segment};

/// 輪郭の平面の上にあるとみなす隔たり(mm。カーネルと同じ)
const ON_PLANE: f64 = 1e-4;
/// 円弧を折れ線にする細かさ(1 回りの点の数)
const ARC_STEPS: usize = 128;
/// 交わりとみなす食い込みの下限(mm)。接するだけの所は交わりとしない
const EPS: f64 = 1e-6;

/// 壁が交わるなら、その理由(使う人向けの文)。確かめられない経路(端が輪郭の平面に無い・
/// 折り返すなど、カーネルが別の理由で断る物)は `None` にしてカーネルに任せる。
pub(crate) fn crossing(
    profile: &Profile,
    path: &PlanarPath,
    twist: f64,
    scale: f64,
) -> Option<String> {
    let plane = &path.plane;
    let normal = k::normalize(profile.plane.normal());
    let on_plane =
        |p: P2| k::dot(k::sub(plane.to_world(p), profile.plane.origin), normal).abs() < ON_PLANE;
    let mut edges: Vec<ProfileEdge> = path.edges.clone();
    let (first, last) = (edges.first()?, edges.last()?);
    let closed = dist(first.from_point(), last.to_point()) < 1e-6;
    // カーネルと同じく、輪郭の平面の上にある端から始める
    if closed {
        let i = edges.iter().position(|e| on_plane(e.from_point()))?;
        edges.rotate_left(i);
    } else if !on_plane(first.from_point()) {
        if !on_plane(last.to_point()) {
            return None;
        }
        edges.reverse();
        for e in &mut edges {
            e.reversed = !e.reversed;
        }
    }
    // 折れ線と、各区間がどの線から来たか
    let mut pts: Vec<P2> = Vec::new();
    let mut from: Vec<usize> = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        for p in e.polyline(ARC_STEPS) {
            if pts.last().is_none_or(|q| dist(*q, p) > EPS) {
                pts.push(p);
                from.push(i);
            }
        }
    }
    let end = edges.last()?.to_point();
    if closed {
        if pts.len() < 3 {
            return None;
        }
        pts.push(pts[0]);
    } else {
        pts.push(end);
    }
    let m = pts.len() - 1;
    if m < 2 {
        return None;
    }
    let dirs: Vec<P2> = pts.windows(2).map(|w| unit(sub2(w[1], w[0]))).collect();
    // 輪郭が経路の横へはみ出す幅(経路の始まりでの、平面の中で経路に直角な向き)
    let start = plane.to_world(pts[0]);
    let tangent = k::add(
        k::scale(plane.x_axis, dirs[0][0]),
        k::scale(plane.y_axis, dirs[0][1]),
    );
    let side = k::cross(k::normalize(plane.normal()), tangent);
    let shaped = twist.abs() > 1e-12;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for r in &profile.regions {
        for l in std::iter::once(&r.outer).chain(&r.holes) {
            for q in l.polyline() {
                let d = k::sub(profile.plane.to_world(q), start);
                let b = if shaped {
                    k::dot(d, d).sqrt()
                } else {
                    k::dot(d, side)
                };
                lo = lo.min(if shaped { -b } else { b });
                hi = hi.max(b);
            }
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    // 継ぎ目ごとの断面の線分(角では二等分の向きへ伸ばした継ぎ目)。大きさは経路の長さの割合で変わる
    let lens: Vec<f64> = pts.windows(2).map(|w| dist(w[0], w[1])).collect();
    let total: f64 = lens.iter().sum();
    let mut walked = 0.0;
    let mut rungs: Vec<(P2, P2)> = Vec::with_capacity(m + 1);
    for j in 0..=m {
        let (a, b) = match j {
            0 if closed => (dirs[m - 1], dirs[0]),
            0 => (dirs[0], dirs[0]),
            _ if j == m && closed => (dirs[m - 1], dirs[0]),
            _ if j == m => (dirs[m - 1], dirs[m - 1]),
            _ => (dirs[j - 1], dirs[j]),
        };
        let bis = add2(a, b);
        if bis[0].hypot(bis[1]) < 1e-9 {
            // 折り返し: カーネルが理由つきで断る
            return None;
        }
        let n = perp(unit(bis));
        let stretch = 1.0 / dot2(n, perp(b));
        if j > 0 {
            walked += lens[j - 1];
        }
        let f = 1.0 + (scale - 1.0) * walked / total;
        let at = |beta: f64| add2(pts[j], mul2(n, beta * stretch * f));
        rungs.push((at(lo), at(hi)));
    }
    let name = |i: usize| edges[from[i]].name.as_str();
    let arc = |i: usize| match edges[from[i]].segment {
        Segment::Arc { radius, .. } | Segment::Circle { radius, .. } => Some(radius),
        Segment::Line { .. } => None,
    };
    let too_tight = |i: usize, r: f64| {
        format!(
            "経路の円弧 {}(半径 {r:.3})より輪郭が大きく、動かした壁が交わります。円弧を大きくするか輪郭を小さくしてください",
            name(i)
        )
    };
    // 隣の継ぎ目どうし: 区間が短く、両端の角の継ぎ目が区間の中で交わる
    for i in 0..m {
        let (p, q) = (rungs[i], rungs[i + 1]);
        if crosses(p.0, p.1, q.0, q.1) {
            return Some(match arc(i) {
                Some(r) => too_tight(i, r),
                None => format!(
                    "経路の {} が短く、両端の角で輪郭の継ぎ目どうしが交わります(動かした壁が交わります)。角をゆるくするか、{} を長くするか、輪郭を小さくしてください",
                    name(i),
                    name(i)
                ),
            });
        }
    }
    // 離れた所どうし: 行きと帰りの帯が重なる
    let quads: Vec<[P2; 4]> = (0..m)
        .map(|i| [rungs[i].0, rungs[i].1, rungs[i + 1].1, rungs[i + 1].0])
        .collect();
    let boxes: Vec<[f64; 4]> = quads.iter().map(bounds).collect();
    for i in 0..m {
        for j in i + 2..m {
            if closed && i == 0 && j == m - 1 {
                continue;
            }
            let (a, b) = (&boxes[i], &boxes[j]);
            if a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1] {
                continue;
            }
            if overlap(&quads[i], &quads[j]) {
                if from[i] == from[j]
                    && let Some(r) = arc(i)
                {
                    return Some(too_tight(i, r));
                }
                let (e1, e2) = (name(i), name(j));
                return Some(if e1 == e2 {
                    format!(
                        "経路の {e1} が自分に近づき、動かした壁どうしが交わります。経路の間を輪郭の太さより広げるか、輪郭を小さくしてください"
                    )
                } else {
                    format!(
                        "経路の {e1} と {e2} の間が輪郭の太さより狭く、行きと帰りで動かした壁どうしが交わります。経路の間を広げるか、輪郭を小さくしてください"
                    )
                });
            }
        }
    }
    None
}

fn sub2(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn add2(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn mul2(a: P2, s: f64) -> P2 {
    [a[0] * s, a[1] * s]
}

fn dot2(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn unit(a: P2) -> P2 {
    let l = a[0].hypot(a[1]);
    if l > 0.0 { [a[0] / l, a[1] / l] } else { a }
}

/// 左へ 90° 回した向き(経路の平面の法線のまわり。空間では 法線 × 向き と同じ)。
fn perp(a: P2) -> P2 {
    [-a[1], a[0]]
}

fn orient(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// 2 本の線分が、端や接するだけでなく食い込んで交わるか。
fn crosses(p1: P2, p2: P2, q1: P2, q2: P2) -> bool {
    let (eq, ep) = (EPS * dist(q1, q2), EPS * dist(p1, p2));
    let (d1, d2) = (orient(q1, q2, p1), orient(q1, q2, p2));
    let (d3, d4) = (orient(p1, p2, q1), orient(p1, p2, q2));
    ((d1 > eq && d2 < -eq) || (d1 < -eq && d2 > eq))
        && ((d3 > ep && d4 < -ep) || (d3 < -ep && d4 > ep))
}

fn bounds(q: &[P2; 4]) -> [f64; 4] {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in q {
        b[0] = b[0].min(p[0]);
        b[1] = b[1].min(p[1]);
        b[2] = b[2].max(p[0]);
        b[3] = b[3].max(p[1]);
    }
    b
}

/// 2 つの四角の中どうしが重なるか(辺が食い込んで交わるか、片方の真ん中がもう片方の中にある)。
fn overlap(a: &[P2; 4], b: &[P2; 4]) -> bool {
    for i in 0..4 {
        for j in 0..4 {
            if crosses(a[i], a[(i + 1) % 4], b[j], b[(j + 1) % 4]) {
                return true;
            }
        }
    }
    let mid = |q: &[P2; 4]| mul2(add2(add2(q[0], q[1]), add2(q[2], q[3])), 0.25);
    k::point_in_polygon(mid(b), a) || k::point_in_polygon(mid(a), b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kmb_core::kernel::{Plane, ProfileLoop, Region};

    fn line(name: &str, a: P2, b: P2) -> ProfileEdge {
        ProfileEdge::new(name, Segment::Line { a, b }, false)
    }

    /// 原点の XY 平面の、半径 3 の円の輪郭。
    fn circle() -> Profile {
        let loop_ = ProfileLoop {
            edges: vec![ProfileEdge::new(
                "c",
                Segment::Circle {
                    center: [0.0, 0.0],
                    radius: 3.0,
                },
                false,
            )],
        };
        Profile {
            plane: Plane::XY,
            regions: vec![Region {
                outer: loop_,
                holes: vec![],
            }],
        }
    }

    /// 原点の ZX 平面(座標は (z, x))の折れ線の経路。
    fn path(points: &[P2]) -> PlanarPath {
        PlanarPath {
            plane: Plane::ZX,
            edges: points
                .windows(2)
                .enumerate()
                .map(|(i, w)| line(&format!("e{i}"), w[0], w[1]))
                .collect(),
        }
    }

    #[test]
    fn a_wide_hairpin_passes_and_a_narrow_one_crosses() {
        let wide = path(&[[0.0, 0.0], [40.0, 0.0], [40.0, 10.0], [0.0, 10.0]]);
        assert_eq!(crossing(&circle(), &wide, 0.0, 1.0), None);
        let narrow = path(&[[0.0, 0.0], [40.0, 0.0], [40.0, 4.0], [0.0, 4.0]]);
        let text = crossing(&circle(), &narrow, 0.0, 1.0).unwrap();
        // 間 4 は 2 つの 90° の角の継ぎ目(太さ 6)より短いので、継ぎ目どうしでも交わる
        assert!(text.contains("e1 が短く"), "{text}");
        // 長い帰りの道が行きの道に寄る: 間 4 で斜めに戻る(角は鈍く、継ぎ目は交わらない)
        let back = path(&[[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 4.0]]);
        let text = crossing(&circle(), &back, 0.0, 1.0).unwrap();
        assert!(text.contains("e0 と e2"), "{text}");
        // 終わりを半分に細くすると、帰りの管は細くなり間 5 でも重ならない
        let five = path(&[[0.0, 0.0], [40.0, 0.0], [40.0, 5.0], [0.0, 5.0]]);
        assert!(crossing(&circle(), &five, 0.0, 1.0).is_some());
        assert_eq!(crossing(&circle(), &five, 0.0, 0.5), None);
    }

    #[test]
    fn a_short_piece_between_sharp_corners_crosses_and_a_straight_path_does_not() {
        let sharp = path(&[[0.0, 0.0], [40.0, 0.0], [38.0, 2.0], [38.0, 20.0]]);
        let text = crossing(&circle(), &sharp, 0.0, 1.0).unwrap();
        assert!(text.contains("e1 が短く"), "{text}");
        let straight = path(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]]);
        assert_eq!(crossing(&circle(), &straight, 0.0, 1.0), None);
        // 経路の端が輪郭の平面に無い物はカーネルに任せる
        let away = path(&[[5.0, 0.0], [10.0, 0.0], [20.0, 0.0]]);
        assert_eq!(crossing(&circle(), &away, 0.0, 1.0), None);
    }
}
