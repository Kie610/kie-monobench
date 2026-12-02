//! 輪になる機構(四節リンク・スライダクランクなど)を閉じる数値の解き方。
//!
//! 組立のジョイントは土台から順に置く木で、部品の位置は根から先へ動きを掛けて決まる。輪になる
//! 機構では、輪のどこか 1 か所(閉じるジョイント)で、左右 2 本の枝の先の部品(B と C)が同じ
//! ジョイントでつながっていなければならない。ここでは、輪のジョイントのうち値を決めていない物
//! (解く値)を動かして、閉じるジョイントの B の側の原点と C の側の原点を重ねる。
//!
//! - 輪のジョイントの動きは、輪が閉じている基準の位置(作った位置。ジョイントの値が全部 0)の
//!   世界座標の軸で渡す。部品の位置は、根の側から順に各ジョイントの値の動きを掛けた物(動きの積の
//!   式。軸を基準の位置で取れば、前の動きが後ろの軸を運ぶ)。
//! - 閉じるジョイントの動き(回転なら原点の Z のまわりの角度)も解く値に入れる。閉じる所の
//!   食い違いは、原点の差と、Z・X の向きの差(長さ `size` を掛けて mm にそろえる)。
//! - 駆動する値は、始めの値から少しずつ(回転 10 度・動き `size` の 1/10 まで)動かし、そのつど
//!   前の答えから解く。1 回ごとに kmb-sketch-solver の最小ノルムのガウス・ニュートン法
//!   ([`rows::least_change`])で、前の位置から動きのいちばん小さい所を採るので、同じ寸法で閉じる形が
//!   2 つある時(四節リンクの開いた形と交差した形)も、始めの形の側に留まる。
//! - 閉じなければ、黙って近い位置に置かず、食い違いの大きさを返す(呼ぶ側が閉じるジョイントの
//!   名前を付けて誤りにする)。
//!
//! 形状カーネルにも文書にも触らない純関数で、ジョイントの機能・アニメーションのどちらからも使う。

use crate::joint::{Frame, JointKind, apply_dir, mul};
use kmb_core::kernel::{self as k, Matrix4, P3};
use kmb_sketch_solver::rows::{self, Tagged};
use serde::{Deserialize, Serialize};

/// 1 つの動き(回る軸か、動く向き)。`origin` は回る軸の通る点(動く向きでは使わない)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Axis {
    /// 真なら向きに沿って動く(値は mm)、偽なら軸のまわりに回る(値はラジアン)
    pub slide: bool,
    pub origin: P3,
    pub axis: P3,
}

impl Axis {
    pub fn turn(origin: P3, axis: P3) -> Axis {
        Axis {
            slide: false,
            origin,
            axis,
        }
    }

    pub fn slide(axis: P3) -> Axis {
        Axis {
            slide: true,
            origin: [0.0; 3],
            axis,
        }
    }

    /// 行列 `m`(回して動かすだけの物)で動かした先の軸。
    pub fn moved(&self, m: &Matrix4) -> Axis {
        Axis {
            slide: self.slide,
            origin: if self.slide {
                self.origin
            } else {
                k::transform_point(m, self.origin)
            },
            axis: apply_dir(m, self.axis),
        }
    }

    /// 値 `v` だけ動かす行列。
    pub fn motion(&self, v: f64) -> Matrix4 {
        if self.slide {
            k::translation(k::scale(k::normalize(self.axis), v))
        } else {
            k::rotation(self.origin, self.axis, v)
        }
    }
}

/// 閉じるジョイントの種類の動き(閉じるジョイントの原点の座標で、点に掛ける順の逆 = 根の側から)。
/// 固定は動き無し。
pub fn closing_axes(kind: JointKind) -> Vec<Axis> {
    let (o, x, y, z) = ([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let mut v = Vec::new();
    if kind.slides() {
        v.push(Axis::slide(z));
    }
    if kind.slides_x() {
        v.push(Axis::slide(x));
    }
    if kind.slides_y() {
        v.push(Axis::slide(y));
    }
    if kind.turns() {
        v.push(Axis::turn(o, z));
    }
    if kind.tilts() {
        v.push(Axis::turn(o, x));
        v.push(Axis::turn(o, z));
    }
    v
}

/// 閉じる輪 1 つ。値はどれも、基準の位置(輪が閉じている作った位置)からの値。
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    /// 輪のジョイントの動き(基準の位置の世界座標)。動きが 2 つ以上のジョイントは 2 つ以上並べる
    pub axes: Vec<Axis>,
    /// 値を決めた動き(駆動するジョイント・連動するジョイント)の値。`None` は輪で決める。
    /// `axes` と同じ長さ
    pub drive: Vec<Option<f64>>,
    /// 解き始めの値(輪がおおよそ閉じている所。閉じる形が 2 つある時にどちらを採るかもこれで
    /// 決まる)。`axes` と同じ長さ
    pub start: Vec<f64>,
    /// B を動かす `axes` の番号(根の側から順に)
    pub side_b: Vec<usize>,
    /// C を動かす `axes` の番号(根の側から順に)
    pub side_c: Vec<usize>,
    /// 閉じるジョイントの B の側の原点(基準の位置の世界座標)
    pub frame: Frame,
    /// 閉じるジョイントの C の側の原点(基準の位置の世界座標)。輪が基準の位置で閉じていれば
    /// `frame` と同じ
    pub frame_c: Frame,
    /// 閉じるジョイントの動き([`closing_axes`])
    pub closing: Vec<Axis>,
    /// 向きの食い違いを mm にそろえる長さ(輪の大きさの目安)
    pub size: f64,
}

/// 閉じた時の値。
#[derive(Debug, Clone, PartialEq)]
pub struct Closed {
    /// `axes` ごとの値(決めた値はそのまま)
    pub values: Vec<f64>,
    /// 閉じるジョイントの値(`closing` ごと)
    pub closing: Vec<f64>,
    /// 輪だけでは決まらない動き(`axes` の番号)。始めの値から動きが小さい所に置いた
    pub undetermined: Vec<usize>,
}

/// 閉じなかった時の食い違い。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// 原点の離れ(mm)
    pub distance: f64,
    /// 向きの食い違い(Z どうし・X どうしの大きい方、度)
    pub angle_deg: f64,
    /// 閉じなかった時の、駆動する値の進み(0 は始めの値、1 は決めた値)
    pub reached: f64,
}

/// 閉じたと見なす食い違い(mm。向きは `size` を掛けた長さで同じ値)。
pub const TOLERANCE: f64 = 1e-6;

/// 1 回に動かす駆動の値の上限(回転、ラジアン)。
const TURN_STEP: f64 = 10.0 * std::f64::consts::PI / 180.0;

impl Ring {
    /// 解く値の番号(`axes` のうち値を決めていない物)。解く値の並びはこの後に閉じるジョイントの動き。
    fn unknowns(&self) -> Vec<usize> {
        (0..self.axes.len())
            .filter(|i| self.drive[*i].is_none())
            .collect()
    }

    /// 全部の値 `values` の時の、`side` の部品の基準の位置からの動き。
    pub fn side_motion(&self, side: &[usize], values: &[f64]) -> Matrix4 {
        side.iter().fold(k::IDENTITY, |m, i| {
            mul(&m, &self.axes[*i].motion(values[*i]))
        })
    }

    /// 全部の値と閉じるジョイントの値の時の、B の側と C の側の閉じるジョイントの原点の行列。
    fn frames(&self, values: &[f64], closing: &[f64]) -> (Matrix4, Matrix4) {
        let local = self
            .closing
            .iter()
            .zip(closing)
            .fold(k::IDENTITY, |m, (a, v)| mul(&m, &a.motion(*v)));
        let b = mul(
            &self.side_motion(&self.side_b, values),
            &mul(&self.frame.matrix(), &local),
        );
        let c = mul(
            &self.side_motion(&self.side_c, values),
            &self.frame_c.matrix(),
        );
        (b, c)
    }

    /// 食い違いの 9 つの値: 原点の差・Z の差・X の差(向きは `size` 倍)。
    fn residuals(&self, values: &[f64], closing: &[f64]) -> [f64; 9] {
        let (b, c) = self.frames(values, closing);
        let mut r = [0.0; 9];
        for (n, j) in [3usize, 2, 0].into_iter().enumerate() {
            let s = if j == 3 { 1.0 } else { self.size };
            for i in 0..3 {
                r[n * 3 + i] = (b[i][j] - c[i][j]) * s;
            }
        }
        r
    }

    fn gap(&self, values: &[f64], closing: &[f64], reached: f64) -> Gap {
        let (b, c) = self.frames(values, closing);
        let col = |m: &Matrix4, j: usize| [m[0][j], m[1][j], m[2][j]];
        let angle = |j: usize| {
            let (u, v) = (col(&b, j), col(&c, j));
            k::dot(u, v).clamp(-1.0, 1.0).acos().to_degrees()
        };
        let d = k::sub(col(&b, 3), col(&c, 3));
        Gap {
            distance: k::dot(d, d).sqrt(),
            angle_deg: angle(2).max(angle(0)),
            reached,
        }
    }

    /// 駆動する値を始めから決めた値へ動かす回数(1 回の動きが上限を超えない数)。
    fn steps(&self) -> usize {
        let most = (0..self.axes.len())
            .filter_map(|i| {
                let v = self.drive[i]?;
                let step = if self.axes[i].slide {
                    self.size.max(1.0) / 10.0
                } else {
                    TURN_STEP
                };
                Some((v - self.start[i]).abs() / step)
            })
            .fold(0.0, f64::max);
        (most.ceil() as usize).clamp(1, 1000)
    }
}

/// 輪を閉じる値を探す。駆動する値を少しずつ動かし、前の位置からの動きがいちばん小さい所を採る。
/// 閉じなければ、閉じなくなった所の食い違いを返す。
pub fn close(ring: &Ring) -> Result<Closed, Gap> {
    let free = ring.unknowns();
    let shared = std::rc::Rc::new(ring.clone());
    let m = ring.closing.len();
    let steps = ring.steps();
    let mut values = ring.start.clone();
    let mut x: Vec<f64> = free
        .iter()
        .map(|i| ring.start[*i])
        .chain(std::iter::repeat_n(0.0, m))
        .collect();
    let mut last: Option<rows::Jacobian> = None;
    for s in 0..=steps {
        let t = s as f64 / steps as f64;
        for ((value, drive), start) in values.iter_mut().zip(&ring.drive).zip(&ring.start) {
            if let Some(v) = drive {
                *value = start + (v - start) * t;
            }
        }
        let rows: Vec<Tagged> = (0..9)
            .map(|r| {
                let (ring, free, base) = (shared.clone(), free.clone(), values.clone());
                let row: rows::Row = Box::new(move |x: &[f64]| {
                    let mut v = base.clone();
                    for (p, i) in free.iter().enumerate() {
                        v[*i] = x[p];
                    }
                    ring.residuals(&v, &x[free.len()..])[r]
                });
                (None, row)
            })
            .collect();
        x = rows::least_change(&rows, x, None).0;
        for (p, i) in free.iter().enumerate() {
            values[*i] = x[p];
        }
        if rows::max_residual(&rows, &x) > TOLERANCE * ring.size.max(1.0) {
            return Err(ring.gap(&values, &x[free.len()..], t));
        }
        if s == steps {
            last = Some(rows::jacobian(&rows, &x, None));
        }
    }
    let open = last.map(|j| rows::free_variables(&j)).unwrap_or_default();
    let undetermined = free
        .iter()
        .enumerate()
        .filter(|(p, _)| open.get(*p).copied().unwrap_or(false))
        .map(|(_, i)| *i)
        .collect();
    Ok(Closed {
        values,
        closing: x[free.len()..].to_vec(),
        undetermined,
    })
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;
