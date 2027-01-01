//! 平面でない面の曲がった辺を、両側の面の上の幅が選んだ距離になるように面取りする決め方。

use super::*;

/// 両面の角度が辺に沿って変わらないとみなす、面取りの面の幅の揺れの割合
const SAME_ANGLE: f64 = 0.01;

/// 面取りの、カーネルへ渡す決め方。
pub(super) struct Curved {
    pub law: k::BlendLaw,
    /// 距離 1 あたりの大きさ
    pub per: f64,
    /// 半径を辺に沿って変える決め方の時だけ、それで作れない時の代わり
    pub loose: Option<Loose>,
}

/// 面取りの面の幅を一定にする決め方。角度が変わる縁では、面の上の幅が場所で変わる。
pub(super) struct Loose {
    /// 距離 1 あたりの、面取りの面の幅
    pub per: f64,
    /// 距離 1 あたりの、面の上の幅の最小と最大(面を平らとみなした目安)
    pub range: [f64; 2],
}

/// 辺の上の 1 点での、両側の面の向きと曲がり。
struct Seam {
    /// 両面の外向きの法線の内積(φ を法線の間の角とする cos φ)
    cos: f64,
    /// 面 A・B の、辺から離れる向きの曲率。丸めの円のある側へ曲がっていれば正
    bend: [f64; 2],
}

/// 辺 `e` を距離 `d` で面取りする時の、カーネルへ渡す決め方。`line` は辺の上の点。
/// 両側とも距離 `d` の時の、面取りの面の幅(両側の面に接する所の間の距離)2·d·cos(φ/2) にそろえる。
/// - φ が辺に沿って変わらない(球を平面や同じ軸の円筒で切った縁など): その幅を一定にする。
/// - φ が変わる(斜めに切った円柱の縁など): その幅になる円の半径を、辺に沿って変えて渡す。幅を一定に
///   すると、面の上の幅が鋭い所で狭く、開いた所で広くなる。
///
/// 面の向きを求められないカーネルと、角の無い辺では `None`。
pub(super) fn chamfer(
    kernel: &dyn kmb_core::Kernel,
    body: kmb_core::ShapeHandle,
    e: &EdgeInfo,
    line: &[P3],
    d: f64,
) -> Option<Curved> {
    let seams = seams(kernel, body, e, line)?;
    // なめらかにつながる所は角が無く、数えない
    let chords: Vec<f64> = seams
        .iter()
        .flatten()
        .map(|s| (2.0 * (1.0 + s.cos)).max(0.0).sqrt())
        .collect();
    if chords.is_empty() {
        return None;
    }
    let mean = chords.iter().sum::<f64>() / chords.len() as f64;
    let even = chords.iter().all(|c| (c - mean).abs() < SAME_ANGLE * mean);
    if even || chords.len() < line.len() || line.len() < 3 {
        return Some(Curved {
            law: k::BlendLaw::Chord,
            per: mean,
            loose: None,
        });
    }
    let last = (line.len() - 1) as f64;
    let radii: Vec<(f64, f64)> = seams
        .iter()
        .flatten()
        .zip(&chords)
        .enumerate()
        .map(|(i, (s, c))| (i as f64 / last, s.radius(c * d)))
        .collect();
    let max = radii.iter().fold(0.0_f64, |m, r| m.max(r.1));
    // 閉じた辺は両端が同じ点なので、向きが分かるように始めの次の点を渡す
    let closed = same_point(line[0], line[line.len() - 1]);
    let start = line[usize::from(closed)];
    let widest = chords.iter().copied().fold(0.0, f64::max);
    let narrowest = chords.iter().copied().fold(f64::INFINITY, f64::min);
    Some(Curved {
        law: k::BlendLaw::Variable { start, radii },
        per: max / d,
        loose: Some(Loose {
            per: mean,
            range: [mean / widest, mean / narrowest],
        }),
    })
}

/// 辺 `e` の上の点 `line` での、両側の面の向きと曲がり。なめらかにつながる所は `None`。
fn seams(
    kernel: &dyn kmb_core::Kernel,
    body: kmb_core::ShapeHandle,
    e: &EdgeInfo,
    line: &[P3],
) -> Option<Vec<Option<Seam>>> {
    let jets = |face: &str| -> Option<Vec<(k::SurfaceJet, P3)>> {
        let jets = kernel.face_jets(body, face, line).ok()?;
        jets.into_iter()
            .map(|j| j.normal().map(|n| (j, n)))
            .collect()
    };
    let (a, b) = (jets(&e.faces[0])?, jets(&e.faces[1])?);
    let side = if e.convex { 1.0 } else { -1.0 };
    Some(
        a.iter()
            .zip(&b)
            .map(|((ja, na), (jb, nb))| {
                if k::Seam::from_normals(*na, *nb) != k::Seam::Corner {
                    return None;
                }
                // 辺の向きは両面の法線に直角
                let along = k::normalize(k::cross(*na, *nb));
                Some(Seam {
                    cos: k::dot(*na, *nb),
                    bend: [side * bend(ja, *na, along), side * bend(jb, *nb, along)],
                })
            })
            .collect(),
    )
}

/// 面の上の点 `j`(外向きの法線 `n`)での、向き `along` に直角な向きの曲率。中身の側へ曲がっていれば正。
fn bend(j: &k::SurfaceJet, n: P3, along: P3) -> f64 {
    let w = k::cross(n, along);
    // w = a·su + b·sv
    let (e, f, g) = (k::dot(j.su, j.su), k::dot(j.su, j.sv), k::dot(j.sv, j.sv));
    let (p, q) = (k::dot(w, j.su), k::dot(w, j.sv));
    let det = e * g - f * f;
    if det.abs() < 1e-300 {
        return 0.0;
    }
    let (a, b) = ((g * p - f * q) / det, (e * q - f * p) / det);
    -(a * a * k::dot(n, j.suu) + 2.0 * a * b * k::dot(n, j.suv) + b * b * k::dot(n, j.svv))
}

impl Seam {
    /// 両側の面に接する円のうち、接する 2 点の間の距離が `want` になる物の半径。辺に直角な断面で、
    /// 面を曲率の等しい円弧とみなして求める。
    fn radius(&self, want: f64) -> f64 {
        // 面がまっすぐな時の半径
        let flat = want / (2.0 * (1.0 - self.cos)).sqrt();
        let (mut lo, mut hi) = (0.0, 2.0 * flat);
        for _ in 0..50 {
            let mid = (lo + hi) / 2.0;
            if self.gap(mid).is_some_and(|g| g < want) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (lo + hi) / 2.0
    }

    /// 半径 `r` の円が両側の面に接する 2 点の間の距離。接する円が無ければ `None`。
    fn gap(&self, r: f64) -> Option<f64> {
        let (cos, sin2) = (self.cos, 1.0 - self.cos * self.cos);
        // 円の中心 c は、面(c·n + κ|c|²/2 の符号つきの距離)から r だけ内側。辺を原点とする。
        // c·nA・c·nB は |c|² で決まるので、|c|² を繰り返して求める
        let mut q = 0.0;
        for _ in 0..200 {
            let [a, b] = self.bend.map(|k| -r + k * (r * r - q) / 2.0);
            let next = (a * a + b * b - 2.0 * cos * a * b) / sin2;
            if !next.is_finite() || next > 1e12 {
                return None;
            }
            let done = (next - q).abs() <= 1e-12 * (1.0 + next);
            q = next;
            if done {
                // c = x·nA + y·nB。接する点は、中心から面の向き(n + κc)へ r 進んだ所
                let (x, y) = ((a - cos * b) / sin2, (b - cos * a) / sin2);
                let [ka, kb] = self.bend;
                let unit = |u: f64, v: f64| {
                    let l = (u * u + v * v + 2.0 * cos * u * v).sqrt();
                    (u / l, v / l)
                };
                let (p, s) = (unit(1.0 + ka * x, ka * y), unit(kb * x, 1.0 + kb * y));
                let (u, v) = (p.0 - s.0, p.1 - s.1);
                return Some(r * (u * u + v * v + 2.0 * cos * u * v).max(0.0).sqrt());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 直角に出会う平面と円(半径 10)に接する円。中心が (x, -r) にあるとして、接する条件
    /// (x + 10)² + r² = (10 − r)² から求めた距離と比べる。面が平らなら r·√2。
    #[test]
    fn the_radius_keeps_the_width_beside_a_curved_face() {
        let flat = Seam {
            cos: 0.0,
            bend: [0.0; 2],
        };
        assert!((flat.radius(2.0_f64.sqrt()) - 1.0).abs() < 1e-9);
        let round = Seam {
            cos: 0.0,
            bend: [0.0, 0.1],
        };
        let r: f64 = 1.3;
        let x = ((10.0 - r).powi(2) - r * r).sqrt() - 10.0;
        let far = 10.0 / (10.0 - r);
        let (p, q) = ([x, 0.0], [(x + 10.0) * far - 10.0, -r * far]);
        let want = (p[0] - q[0]).hypot(p[1] - q[1]);
        let got = round.radius(want);
        assert!((got - r).abs() < 1e-9, "{got} vs {r}");
    }
}
