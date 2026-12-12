//! フェース歯車(円板の面に歯を輪に並べて立てた車)。軸が直角のピン車か平歯車とかみ合う。
//!
//! 歯は面の上で台形(左右の辺は中心を通る半径の線、内と外の辺は弦)で、ピッチ円(径 m z)を
//! はさんで半径の向きに歯の長さだけ並べ、円板の上面から歯の高さだけ立てる。歯の厚さはピッチ角の
//! [`TOOTH_SHARE`] で、歯溝をピンが入るよう広く取る。相手のピンの中心は、歯先から 0.5m 下の面
//! ([`Face::pitch_height`])まで入る。
//!
//! `profile` は円板(軸の穴つき)。ボディは層で作る: 円板と、下の端を円板の中へ半分の厚さだけ入れた
//! 歯の押し出しの結合(同じ平面で接する和を作らない)。区間の名前は `t<i>:r`・`t<i>:l`(歯の右と左の辺)、
//! `t<i>:tip`(外の辺)、`t<i>:heel`(内の辺)。

use super::{Outline, Params};
use crate::hub::Layer;
use crate::tooth::{P2, edge, polar};
use kmb_core::{Plane, Profile, ProfileEdge, ProfileLoop, Region, Segment};
use std::f64::consts::PI;

/// 歯の厚さのピッチ角に対する割合。
pub const TOOTH_SHARE: f64 = 0.35;

/// フェース歯車の寸法(mm)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    /// 歯の半径の向きの長さ
    pub tooth_length: f64,
    /// 円板の上面からの歯の高さ
    pub tooth_height: f64,
    pub disc_diameter: f64,
    pub disc_thickness: f64,
}

impl Face {
    /// 空の欄の既定: 歯の長さ 2m、高さ 2.5m(既定のピン車の円板がこの円板に当たらない高さ)、円板の径は歯の外の端 + 2m、厚さ 2m。
    pub fn defaults(module: f64, teeth: u32) -> Self {
        let outer = module * teeth as f64 / 2.0 + module;
        Face {
            tooth_length: 2.0 * module,
            tooth_height: 2.5 * module,
            disc_diameter: 2.0 * outer + 2.0 * module,
            disc_thickness: 2.0 * module,
        }
    }

    /// 相手のピンの中心(平歯車ならピッチ円)が届く面の、輪郭の平面からの高さ。
    pub fn pitch_height(&self, module: f64) -> f64 {
        self.disc_thickness + self.tooth_height - 0.5 * module
    }
}

fn values(p: &Params) -> Result<(Face, f64, f64, f64), String> {
    let f = p.face.unwrap_or_else(|| Face::defaults(p.module, p.teeth));
    if p.module.is_nan() || p.module <= 0.0 {
        return Err("モジュールは 0 より大きくしてください".into());
    }
    if p.teeth < 6 {
        return Err("フェース歯車の歯数は 6 以上にしてください".into());
    }
    let r = p.module * p.teeth as f64 / 2.0;
    let (inner, outer) = (r - f.tooth_length / 2.0, r + f.tooth_length / 2.0);
    if f.tooth_length.is_nan() || f.tooth_length <= 0.0 || inner <= 0.0 {
        return Err(format!(
            "歯の長さは 0 より大きく、ピッチ円の径 {:.3} mm より小さくしてください",
            2.0 * r
        ));
    }
    if f.disc_diameter.is_nan() || f.disc_diameter / 2.0 < outer {
        return Err(format!(
            "円板の径は歯の外の端の径 {:.3} mm 以上にしてください",
            2.0 * outer
        ));
    }
    if !(f.tooth_height > 0.0 && f.disc_thickness > 0.0) {
        return Err("歯の高さと円板の厚さは 0 より大きくしてください".into());
    }
    Ok((f, r, inner, outer))
}

pub fn outline(p: &Params) -> Result<Outline, String> {
    let (f, r, inner, outer) = values(p)?;
    Ok(Outline {
        axial: false,
        edges: vec![ProfileEdge {
            curve: None,
            name: "disc".into(),
            segment: Segment::Circle {
                center: [0.0; 2],
                radius: f.disc_diameter / 2.0,
            },
            reversed: false,
        }],
        reference: vec![
            ("pitch", [0.0, 0.0], r),
            ("tip", [0.0, 0.0], outer),
            ("root", [0.0, 0.0], inner),
        ],
        warnings: Vec::new(),
        reference_lines: Vec::new(),
        mate: None,
    })
}

/// i 枚目の歯の台形(反時計回り)。
pub fn tooth(i: u32, teeth: u32, inner: f64, outer: f64) -> ProfileLoop {
    let step = 2.0 * PI / teeth as f64;
    let (c, w) = (step * i as f64, TOOTH_SHARE * step / 2.0);
    let pts: [P2; 4] = [
        polar(inner, c - w),
        polar(outer, c - w),
        polar(outer, c + w),
        polar(inner, c + w),
    ];
    let names = ["r", "tip", "l", "heel"];
    ProfileLoop {
        edges: (0..4)
            .map(|k| {
                let (a, b) = (pts[k], pts[(k + 1) % 4]);
                edge(format!("t{i}:{}", names[k]), Segment::Line { a, b }, a)
            })
            .collect(),
    }
}

/// `profile` の領域とボディの層(円板・歯)。
pub fn stacked(p: &Params) -> Result<(Region, Vec<Layer>), String> {
    let (f, _, inner, outer) = values(p)?;
    let disc = Region {
        outer: ProfileLoop {
            edges: vec![ProfileEdge {
                curve: None,
                name: "disc".into(),
                segment: Segment::Circle {
                    center: [0.0; 2],
                    radius: f.disc_diameter / 2.0,
                },
                reversed: false,
            }],
        },
        holes: Vec::new(),
    };
    let flat = |regions| Profile {
        plane: Plane::XY,
        regions,
    };
    let t = f.disc_thickness;
    let layers = vec![
        Layer {
            profile: flat(vec![disc.clone()]),
            from: 0.0,
            to: t,
        },
        Layer {
            profile: flat(
                (0..p.teeth)
                    .map(|i| Region {
                        outer: tooth(i, p.teeth, inner, outer),
                        holes: Vec::new(),
                    })
                    .collect(),
            ),
            from: t / 2.0,
            to: t + f.tooth_height,
        },
    ];
    Ok((disc, layers))
}

#[cfg(test)]
#[path = "face_tests.rs"]
mod tests;
