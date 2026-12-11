//! 形の試験の道具: 輪を細かい点の並びにし、点が輪の内か、2 つの輪が重なるかを見る。

use crate::tooth::P2;
use kmb_core::{ProfileEdge, Segment};

/// 輪をたどる向きの点の並び(区間ごとに `n` 点)。
pub fn points(edges: &[ProfileEdge], n: usize) -> Vec<P2> {
    let mut out = Vec::new();
    for e in edges {
        for k in 0..n {
            let t = k as f64 / n as f64;
            let t = if e.reversed { 1.0 - t } else { t };
            out.push(match e.segment {
                Segment::Line { a, b } => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
                Segment::Arc {
                    center,
                    radius,
                    start,
                    end,
                } => {
                    let a = start + (end - start) * t;
                    [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
                }
                Segment::Circle { center, radius } => {
                    let a = std::f64::consts::TAU * t;
                    [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
                }
            });
        }
    }
    out
}

/// 点の並びの輪の内か(偶奇の数え方)。
pub fn inside(poly: &[P2], p: P2) -> bool {
    let mut c = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1])
        {
            c = !c;
        }
    }
    c
}

/// 符号付きの面積(反時計回りで正)。
pub fn area(poly: &[P2]) -> f64 {
    (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f64>()
        / 2.0
}

/// 区間がつながって閉じているか(前の終わりと次の始まりの隔たりが `tol` 未満)。
pub fn closed(edges: &[ProfileEdge], tol: f64) -> bool {
    (0..edges.len()).all(|i| {
        let a = edges[i].to_point();
        let b = edges[(i + 1) % edges.len()].from_point();
        (a[0] - b[0]).hypot(a[1] - b[1]) < tol
    })
}

/// 2 つの輪の境界の点が、互いの内に入らないか。相手の境界から 0.01 mm 以内の点は当たっている
/// (止まりの位置で、つめの先は押す面に接する)ものとして数えない。
pub fn apart(a: &[ProfileEdge], b: &[ProfileEdge]) -> bool {
    let (pa, pb) = (points(a, 64), points(b, 64));
    let near = |p: P2, poly: &[P2]| {
        (0..poly.len()).any(|i| {
            let (s, t) = (poly[i], poly[(i + 1) % poly.len()]);
            let d = [t[0] - s[0], t[1] - s[1]];
            let len2 = d[0] * d[0] + d[1] * d[1];
            let k = if len2 == 0.0 {
                0.0
            } else {
                (((p[0] - s[0]) * d[0] + (p[1] - s[1]) * d[1]) / len2).clamp(0.0, 1.0)
            };
            (p[0] - s[0] - k * d[0]).hypot(p[1] - s[1] - k * d[1]) < 0.01
        })
    };
    let cut = |p: &P2, poly: &[P2]| inside(poly, *p) && !near(*p, poly);
    !pa.iter().any(|p| cut(p, &pb)) && !pb.iter().any(|p| cut(p, &pa))
}
