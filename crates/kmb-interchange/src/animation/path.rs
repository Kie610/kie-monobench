//! 経路に沿う動き([`super::Drive::along`])。鎖の環・ベルトの印のように、車の回転に合わせて経路の上を
//! 進むボディの動きを、経路の上の距離(mm)1 つで決める。
//!
//! 経路([`DrivePath`])は平面の上の線分と円弧の並び(巻き掛けのピッチ線)。閉じた経路では距離が周を
//! 回る(周の長さで戻る)。開いた経路は端で止まる。
//!
//! ボディ 1 つの位置は、経路の上の距離 `s` の所の枠([`DrivePath::frame`])で決める。弦 `chord` が 0 なら
//! 枠の原点は経路の点で、X は経路の向き。弦が正なら、`s` の前後に弦の半分ずつ離れた 2 点(鎖の環の両端の
//! ローラー)の真ん中が原点で、X は 2 点を結ぶ向き。鎖の環は両端のローラーが経路に載ったまま進む。
//!
//! 環が何個も並ぶ時は、ボディごとに環を置いた距離(ずらし)を持ち、1 つの値で全部を動かす
//! ([`Along::offsets`])。環ごとにジョイントを作らない。

use kmb_core::Plane;
use kmb_core::kernel::{self as k, Matrix4, P3};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// 平面の上の点。
pub type P2 = [f64; 2];

/// 経路の 1 つの区間。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PathPiece {
    /// 線分
    Line { a: P2, b: P2 },
    /// 円弧: 中心 `c`・半径 `r`、始まりの角 `from`(ラジアン)から `sweep` だけ回る(`ccw` が真なら反時計回り)
    Arc {
        c: P2,
        r: f64,
        from: f64,
        sweep: f64,
        ccw: bool,
    },
}

impl PathPiece {
    pub fn length(&self) -> f64 {
        match *self {
            PathPiece::Line { a, b } => (b[0] - a[0]).hypot(b[1] - a[1]),
            PathPiece::Arc { r, sweep, .. } => r * sweep,
        }
    }

    /// 始まりから長さ `s` の所の点と、進む向き(長さ 1)。
    pub fn at(&self, s: f64) -> (P2, P2) {
        match *self {
            PathPiece::Line { a, b } => {
                let l = self.length();
                let d = if l > 0.0 {
                    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
                } else {
                    [1.0, 0.0]
                };
                ([a[0] + d[0] * s, a[1] + d[1] * s], d)
            }
            PathPiece::Arc {
                c, r, from, ccw, ..
            } => {
                let sign = if ccw { 1.0 } else { -1.0 };
                let t = from + sign * s / r;
                let (sin, cos) = t.sin_cos();
                ([c[0] + r * cos, c[1] + r * sin], [-sign * sin, sign * cos])
            }
        }
    }
}

/// 平面の上の経路(巻き掛けのピッチ線など)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrivePath {
    /// 経路の平面(区間の座標はこの平面の X・Y)
    pub plane: Plane,
    pub pieces: Vec<PathPiece>,
    /// 閉じた経路(距離が周を回る)
    #[serde(default)]
    pub closed: bool,
}

impl DrivePath {
    /// 経路の長さ(mm)。
    pub fn length(&self) -> f64 {
        self.pieces.iter().map(PathPiece::length).sum()
    }

    /// 使える経路か(区間があり、長さが正で有限)。
    pub fn check(&self) -> Result<(), String> {
        let l = self.length();
        if self.pieces.is_empty() || !(l.is_finite() && l > 0.0) {
            return Err("経路の長さが 0 です".into());
        }
        Ok(())
    }

    /// 距離 `s` を経路の上に収めた物(閉じた経路は周で戻し、開いた経路は端で止める)。
    pub fn wrap(&self, s: f64) -> f64 {
        let l = self.length();
        if self.closed {
            s.rem_euclid(l)
        } else {
            s.clamp(0.0, l)
        }
    }

    /// 始まりから距離 `s` の所の平面の上の点と進む向き。
    pub fn at2(&self, s: f64) -> (P2, P2) {
        let mut s = self.wrap(s);
        for p in &self.pieces {
            let l = p.length();
            if s <= l {
                return p.at(s);
            }
            s -= l;
        }
        let last = self.pieces.last().expect("区間がある");
        last.at(last.length())
    }

    /// 始まりから距離 `s` の所の点(世界座標)と進む向き。
    pub fn at(&self, s: f64) -> (P3, P3) {
        let (p, d) = self.at2(s);
        (self.to_world(p), self.dir_world(d))
    }

    fn to_world(&self, p: P2) -> P3 {
        k::add(
            self.plane.origin,
            k::add(
                k::scale(self.plane.x_axis, p[0]),
                k::scale(self.plane.y_axis, p[1]),
            ),
        )
    }

    fn dir_world(&self, d: P2) -> P3 {
        k::add(
            k::scale(self.plane.x_axis, d[0]),
            k::scale(self.plane.y_axis, d[1]),
        )
    }

    /// 平面の法線(長さ 1)。
    pub fn normal(&self) -> P3 {
        k::normalize(k::cross(self.plane.x_axis, self.plane.y_axis))
    }

    /// 距離 `s` の所の枠(列が X・Y・Z・原点の行列)。`chord` は弦の長さ(0 なら経路の点と向き)。
    pub fn frame(&self, s: f64, chord: f64) -> Matrix4 {
        let (o, x) = if chord > 0.0 {
            let (a, _) = self.at(s - chord / 2.0);
            let (b, _) = self.at(s + chord / 2.0);
            let d = k::sub(b, a);
            let x = if k::dot(d, d) > 1e-18 {
                k::normalize(d)
            } else {
                self.at(s).1
            };
            (k::scale(k::add(a, b), 0.5), x)
        } else {
            self.at(s)
        };
        let z = self.normal();
        let y = k::cross(z, x);
        let mut m = k::IDENTITY;
        for i in 0..3 {
            m[i][0] = x[i];
            m[i][1] = y[i];
            m[i][2] = z[i];
            m[i][3] = o[i];
        }
        m
    }

    /// 距離 `from` の所にある物を距離 `to` へ運ぶ動き(世界座標)。
    pub fn carry(&self, from: f64, to: f64, chord: f64) -> Matrix4 {
        super::mul(
            &self.frame(to, chord),
            &rigid_inverse(&self.frame(from, chord)),
        )
    }

    /// 点 `p`(世界座標)にいちばん近い経路の上の距離。
    pub fn nearest(&self, p: P3) -> f64 {
        let v = k::sub(p, self.plane.origin);
        let q = [k::dot(v, self.plane.x_axis), k::dot(v, self.plane.y_axis)];
        let mut best = (f64::INFINITY, 0.0);
        let mut start = 0.0;
        for piece in &self.pieces {
            let l = piece.length();
            let local = match *piece {
                PathPiece::Line { a, b } => {
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let t = ((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / (l * l).max(1e-18);
                    t.clamp(0.0, 1.0) * l
                }
                PathPiece::Arc {
                    c,
                    r,
                    from,
                    sweep,
                    ccw,
                } => {
                    let ang = (q[1] - c[1]).atan2(q[0] - c[0]);
                    let rel = if ccw { ang - from } else { from - ang }.rem_euclid(TAU);
                    // 円弧の外なら近い方の端
                    if rel <= sweep {
                        rel * r
                    } else if rel - sweep < TAU - rel {
                        l
                    } else {
                        0.0
                    }
                }
            };
            let (pt, _) = piece.at(local);
            let d = (pt[0] - q[0]).hypot(pt[1] - q[1]);
            if d < best.0 {
                best = (d, start + local);
            }
            start += l;
        }
        best.1
    }
}

/// 回して動かすだけの行列の逆。
fn rigid_inverse(m: &Matrix4) -> Matrix4 {
    let mut inv = k::IDENTITY;
    for i in 0..3 {
        for j in 0..3 {
            inv[i][j] = m[j][i];
        }
    }
    for i in 0..3 {
        inv[i][3] = -(0..3).map(|j| m[j][i] * m[j][3]).sum::<f64>();
    }
    inv
}

/// 経路に沿って動くジョイントの様子([`super::Drive::along`])。値は経路の上の距離(mm)で、値 0 の時が
/// 作った位置。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Along {
    pub path: DrivePath,
    /// 弦の長さ(鎖のピッチ。ベルトの印は 0)
    #[serde(default)]
    pub chord: f64,
    /// ボディ([`super::Drive::bodies`] と同じ順)ごとの、値 0 の時の経路の上の距離
    pub offsets: Vec<f64>,
}

impl Along {
    /// ボディ `i` を、値 `from` の所から値 `to` の所へ運ぶ動き。
    pub fn carry(&self, i: usize, from: f64, to: f64) -> Matrix4 {
        let o = self.offsets.get(i).copied().unwrap_or(0.0);
        self.path.carry(o + from, o + to, self.chord)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// 半径 20 と 10 の車(軸の間 60)の開き掛けの経路(反時計回り)。
    fn two_wheels() -> DrivePath {
        // 外の共通接線: sin φ = (r1 − r2) / C
        let (r1, r2, c) = (20.0_f64, 10.0_f64, 60.0_f64);
        let s = (r1 - r2) / c;
        let cg = (1.0 - s * s).sqrt();
        // 進む向き +X、右 = −Y。反時計回りの車は右(下)側の接線から出る
        let m = [s, -cg];
        let p1 = [r1 * m[0], r1 * m[1]];
        let p2 = [c + r2 * m[0], r2 * m[1]];
        let m2 = [s, cg];
        let q2 = [c + r2 * m2[0], r2 * m2[1]];
        let q1 = [r1 * m2[0], r1 * m2[1]];
        let a = |p: P2, c: P2| (p[1] - c[1]).atan2(p[0] - c[0]);
        let sw = |f: f64, t: f64| (t - f).rem_euclid(TAU);
        DrivePath {
            plane: Plane::XY,
            pieces: vec![
                PathPiece::Line { a: p1, b: p2 },
                PathPiece::Arc {
                    c: [c, 0.0],
                    r: r2,
                    from: a(p2, [c, 0.0]),
                    sweep: sw(a(p2, [c, 0.0]), a(q2, [c, 0.0])),
                    ccw: true,
                },
                PathPiece::Line { a: q2, b: q1 },
                PathPiece::Arc {
                    c: [0.0, 0.0],
                    r: r1,
                    from: a(q1, [0.0, 0.0]),
                    sweep: sw(a(q1, [0.0, 0.0]), a(p1, [0.0, 0.0])),
                    ccw: true,
                },
            ],
            closed: true,
        }
    }

    #[test]
    fn closed_path_length_matches_belt_formula_and_wraps() {
        let p = two_wheels();
        let (r1, r2, c) = (20.0_f64, 10.0_f64, 60.0_f64);
        let d = r1 - r2;
        let want = 2.0 * (c * c - d * d).sqrt() + PI * (r1 + r2) + 2.0 * d * (d / c).asin();
        assert!((p.length() - want).abs() < 1e-9, "{} {}", p.length(), want);
        // 1 周で同じ所へ戻る
        let (a, _) = p.at(5.0);
        let (b, _) = p.at(5.0 + p.length());
        assert!(k::dot(k::sub(a, b), k::sub(a, b)).sqrt() < 1e-9);
        assert!((p.wrap(-1.0) - (p.length() - 1.0)).abs() < 1e-9);
    }

    #[test]
    fn distance_follows_wheel_turn_times_pitch_radius() {
        // 大きい車(半径 20)の円弧の上で、車が θ 回ると点も円弧の上を r θ 進む
        let p = two_wheels();
        let start: f64 = p.pieces[..3].iter().map(PathPiece::length).sum();
        let theta = 0.3;
        let (a, _) = p.at(start + 0.1);
        let (b, _) = p.at(start + 0.1 + 20.0 * theta);
        // 中心から見た角の差が θ
        let da = b[1].atan2(b[0]) - a[1].atan2(a[0]);
        assert!((da - theta).abs() < 1e-9, "{da}");
    }

    #[test]
    fn chord_frame_keeps_both_rollers_on_the_path() {
        let p = two_wheels();
        let chord = 7.0;
        // 環を距離 10(線分)から距離 72(小さい車の円弧)へ運ぶと、環の真ん中は弦の真ん中に重なり、両端の
        // ローラーは経路の点から弦の長さの差(線分の上の弦と円弧の上の弦)の半分までに収まる
        let m = p.carry(10.0, 72.0, chord);
        let sagged = 2.0 * 10.0 * (chord / 20.0).sin();
        let mid = |s: f64| {
            let (a, _) = p.at(s - chord / 2.0);
            let (b, _) = p.at(s + chord / 2.0);
            k::scale(k::add(a, b), 0.5)
        };
        let moved = k::transform_point(&m, mid(10.0));
        let d = k::sub(moved, mid(72.0));
        assert!(k::dot(d, d).sqrt() < 1e-9, "{moved:?}");
        for e in [-0.5, 0.5] {
            let (from, _) = p.at(10.0 + e * chord);
            let (to, _) = p.at(72.0 + e * chord);
            let moved = k::transform_point(&m, from);
            let d = k::sub(moved, to);
            assert!(
                k::dot(d, d).sqrt() <= (chord - sagged) / 2.0 + 1e-9,
                "{moved:?} {to:?}"
            );
        }
        // 同じ線分の上どうしなら両端がちょうど重なる
        let m = p.carry(10.0, 30.0, chord);
        for e in [-0.5, 0.5] {
            let (from, _) = p.at(10.0 + e * chord);
            let (to, _) = p.at(30.0 + e * chord);
            let d = k::sub(k::transform_point(&m, from), to);
            assert!(k::dot(d, d).sqrt() < 1e-9);
        }
    }

    #[test]
    fn nearest_finds_the_distance_of_a_point_on_the_path() {
        let p = two_wheels();
        for s in [1.0, 30.0, 70.0, 100.0, 150.0] {
            let (pt, _) = p.at(s);
            assert!((p.nearest(pt) - s).abs() < 1e-6, "{s} {}", p.nearest(pt));
        }
    }

    #[test]
    fn open_path_stops_at_the_ends() {
        let p = DrivePath {
            plane: Plane::XY,
            pieces: vec![PathPiece::Line {
                a: [0.0, 0.0],
                b: [10.0, 0.0],
            }],
            closed: false,
        };
        assert_eq!(p.at(15.0).0, [10.0, 0.0, 0.0]);
        assert_eq!(p.at(-3.0).0, [0.0, 0.0, 0.0]);
    }
}
