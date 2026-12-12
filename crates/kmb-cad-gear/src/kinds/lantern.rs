//! ピン車(2 枚の円板の間に丸棒のピンを並べた車)。ピンが歯の代わりで、ピンの中心はピッチ円
//! (径 m z)の上に円ピッチ π m ごとに並ぶ。1 本目のピンは X 軸の向き。
//!
//! `profile` は円板(ピンの穴と軸の穴つき。円板を 2D で削る輪郭)。ボディは層で作る: 円板を 2 枚と、
//! 両端を円板の中へ半分の厚さだけ入れたピンの円柱の結合(同じ平面で接する和を作らない)。

use super::{Outline, Params};
use crate::hub::Layer;
use crate::tooth::polar;
use kmb_core::{Plane, Profile, ProfileEdge, ProfileLoop, Region, Segment};
use std::f64::consts::PI;

/// ピン車の寸法(mm)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lantern {
    pub pin_diameter: f64,
    pub disc_diameter: f64,
    pub disc_thickness: f64,
    /// 円板の間に出ているピンの長さ
    pub pin_length: f64,
}

/// ピンの径の既定(0.45 π m)。サイクロイドの歯車の「相手がピン車」も同じ値を使う。
pub fn default_pin(module: f64) -> f64 {
    0.45 * PI * module
}

impl Lantern {
    /// 空の欄の既定: 円板の径はピッチ円の径 + ピンの径 + 2m、厚さは 2m、ピンの長さは 12 mm。
    pub fn defaults(module: f64, teeth: u32) -> Self {
        let pin = default_pin(module);
        Lantern {
            pin_diameter: pin,
            disc_diameter: module * teeth as f64 + pin + 2.0 * module,
            disc_thickness: 2.0 * module,
            pin_length: 12.0,
        }
    }
}

fn circle(name: impl Into<String>, center: [f64; 2], radius: f64, reversed: bool) -> ProfileEdge {
    ProfileEdge {
        curve: None,
        name: name.into(),
        segment: Segment::Circle { center, radius },
        reversed,
    }
}

fn values(p: &Params) -> Result<(Lantern, f64), String> {
    let l = p
        .lantern
        .unwrap_or_else(|| Lantern::defaults(p.module, p.teeth));
    if p.module.is_nan() || p.module <= 0.0 {
        return Err("モジュールは 0 より大きくしてください".into());
    }
    if p.teeth < 3 {
        return Err("ピンの数は 3 以上にしてください".into());
    }
    let r = p.module * p.teeth as f64 / 2.0;
    let rp = l.pin_diameter / 2.0;
    if rp.is_nan() || rp <= 0.0 || l.pin_diameter >= 2.0 * r * (PI / p.teeth as f64).sin() {
        return Err(format!(
            "ピンの径は 0 より大きく、隣のピンとの間 {:.3} mm より小さくしてください",
            2.0 * r * (PI / p.teeth as f64).sin()
        ));
    }
    if l.disc_diameter.is_nan() || l.disc_diameter / 2.0 <= r + rp {
        return Err(format!(
            "円板の径はピッチ円の径 + ピンの径 {:.3} mm より大きくしてください",
            2.0 * (r + rp)
        ));
    }
    if !(l.disc_thickness > 0.0 && l.pin_length > 0.0) {
        return Err("円板の厚さとピンの長さは 0 より大きくしてください".into());
    }
    Ok((l, r))
}

pub fn outline(p: &Params) -> Result<Outline, String> {
    let (l, r) = values(p)?;
    Ok(Outline {
        axial: false,
        edges: vec![circle("disc", [0.0; 2], l.disc_diameter / 2.0, false)],
        reference: vec![
            ("pitch", [0.0, 0.0], r),
            ("tip", [0.0, 0.0], l.disc_diameter / 2.0),
            // 軸の穴はピンより内に収める
            ("root", [0.0, 0.0], r - l.pin_diameter / 2.0),
        ],
        warnings: Vec::new(),
        reference_lines: Vec::new(),
        mate: None,
    })
}

/// `profile` の領域とボディの層(円板・ピン・円板)。
pub fn stacked(p: &Params) -> Result<(Region, Vec<Layer>), String> {
    let (l, r) = values(p)?;
    let step = 2.0 * PI / p.teeth as f64;
    let pins: Vec<ProfileEdge> = (0..p.teeth)
        .map(|i| {
            circle(
                format!("pin{i}"),
                polar(r, step * i as f64),
                l.pin_diameter / 2.0,
                false,
            )
        })
        .collect();
    let disc = |name: &str| ProfileLoop {
        edges: vec![circle(name, [0.0; 2], l.disc_diameter / 2.0, false)],
    };
    let profile = Region {
        outer: disc("disc"),
        holes: pins
            .iter()
            .map(|e| ProfileLoop {
                edges: vec![ProfileEdge {
                    reversed: true,
                    ..e.clone()
                }],
            })
            .collect(),
    };
    let flat = |regions| Profile {
        plane: Plane::XY,
        regions,
    };
    let t = l.disc_thickness;
    let top = 2.0 * t + l.pin_length;
    let solid = |name: &str| Region {
        outer: disc(name),
        holes: Vec::new(),
    };
    let layers = vec![
        Layer {
            profile: flat(vec![solid("disc_a")]),
            from: 0.0,
            to: t,
        },
        Layer {
            profile: flat(
                pins.into_iter()
                    .map(|e| Region {
                        outer: ProfileLoop { edges: vec![e] },
                        holes: Vec::new(),
                    })
                    .collect(),
            ),
            from: t / 2.0,
            to: top - t / 2.0,
        },
        Layer {
            profile: flat(vec![solid("disc_b")]),
            from: top - t,
            to: top,
        },
    ];
    Ok((profile, layers))
}

#[cfg(test)]
#[path = "lantern_tests.rs"]
mod tests;
