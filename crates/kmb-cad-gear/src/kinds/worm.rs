//! ウォームとウォームホイール。
//!
//! ウォーム: 軸方向のモジュール m・条数 z₁・ピッチ円の径 d₁。リード L = π m z₁、進み角
//! γ = atan(m z₁ / d₁)。軸を含む断面の歯は台形(歯末 m・歯元 1.25m・ピッチ線の上の厚さ π m / 2・
//! 歯面は圧力角だけ傾く)で、軸方向に円ピッチ π m ごとに並ぶ。輪郭(`profile`)はこの断面の片側
//! (軸から歯まで)で、加工にも押し出しにも使わない参照。ボディは歯底の円柱に、台形をリード L で
//! らせんに掃引した物を条の数だけ L / z₁ ずらして足して作る([`crate::body`])。
//!
//! ウォームホイール: ねじれ角 β = γ(ウォームと同じ向き)のはすば歯車。モジュールと圧力角は軸に直角な
//! 断面の値で、ウォームの軸方向の値と同じ。歯先は、のど(ホイールの軸のまわりに、半径 d₁/2 − m の円を
//! 軸の間 a = (d₁ + m z₂)/2 の所で回した輪)で切るので、のどの径 + m まで高く作る。本当の包絡の歯面では
//! なく、はすば歯車とのどで近づけた形。

use super::{Outline, Params, spur};
use crate::tooth::{P2, edge};
use kmb_core::{ProfileEdge, Segment};
use std::f64::consts::PI;

/// ウォームの値(長さは mm)。モジュールと圧力角は [`Params`] が持つ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Worm {
    /// 条数 z₁
    pub starts: u32,
    /// ピッチ円の径 d₁
    pub diameter: f64,
    /// ウォームの長さ(ホイールでは使わない)
    pub length: f64,
}

impl Worm {
    /// 欄が空の時の値: 1 条、ピッチ円の径はモジュールの 10 倍、長さは円ピッチの 6 倍。
    pub fn default_for(module: f64) -> Worm {
        Worm {
            starts: 1,
            diameter: 10.0 * module,
            length: 6.0 * PI * module,
        }
    }
}

/// ウォームホイールの歯先を、のどの径(ピッチ円の径 + 2m)より高くする量(モジュールに対する割合)。
/// のどで切った後に、歯の幅の両端の歯先が残る。
pub const WHEEL_EXTRA_ADDENDUM: f64 = 0.5;

/// 台形の歯を歯底の円柱へ食い込ませる量(モジュールに対する割合)。足した面が重ならないようにする。
const ROOT_OVERLAP: f64 = 0.25;

/// リード L = π m z₁(1 回りで軸の向きに進む長さ)。
pub fn lead(module: f64, starts: u32) -> f64 {
    PI * module * starts as f64
}

/// 進み角 γ = atan(m z₁ / d₁)。
pub fn lead_angle(module: f64, starts: u32, diameter: f64) -> f64 {
    (module * starts as f64 / diameter).atan()
}

/// ウォームと歯数 `wheel_teeth` のホイールの軸の間 a = (d₁ + m z₂) / 2。
pub fn center_distance(module: f64, diameter: f64, wheel_teeth: u32) -> f64 {
    (diameter + module * wheel_teeth as f64) / 2.0
}

/// のどの輪の円の半径 d₁/2 − m(ホイールの歯先を切る)。
pub fn throat_radius(module: f64, diameter: f64) -> f64 {
    diameter / 2.0 - module
}

/// 値を確かめる。歯底の円柱が細すぎる・台形が隣の歯とぶつかる値は誤り。
pub fn validate(module: f64, pressure_angle: f64, w: &Worm) -> Result<(), String> {
    if !module.is_finite() || module <= 0.0 {
        return Err("モジュールは 0 より大きくしてください".into());
    }
    if w.starts == 0 || w.starts > 10 {
        return Err("条数は 1 から 10 までにしてください".into());
    }
    if !pressure_angle.is_finite() || pressure_angle <= 0.0 || pressure_angle > 25f64.to_radians() {
        return Err(
            "ウォームの圧力角は 0 deg より大きく 25 deg 以下にしてください(大きいと台形の歯どうしがぶつかります)"
                .into(),
        );
    }
    if !w.diameter.is_finite() || w.diameter / 2.0 - (1.25 + ROOT_OVERLAP) * module <= 0.0 {
        return Err(format!(
            "ウォームのピッチ円の径はモジュールの 3 倍より大きくしてください(今 {:.3} mm)",
            w.diameter
        ));
    }
    Ok(())
}

/// 軸を含む断面の 1 つの歯の台形(半径の向き, 軸の向き)。歯の中心を軸の向きの 0 に置き、反時計回り。
/// 歯底側は歯底の円柱へ [`ROOT_OVERLAP`] だけ食い込む。
pub fn tooth(module: f64, pressure_angle: f64, diameter: f64) -> [P2; 4] {
    let r = diameter / 2.0;
    let tan = pressure_angle.tan();
    let half = PI * module / 4.0;
    let (r_tip, r_low) = (r + module, r - (1.25 + ROOT_OVERLAP) * module);
    let top = half - module * tan;
    let bottom = half + (1.25 + ROOT_OVERLAP) * module * tan;
    [
        [r_low, -bottom],
        [r_tip, -top],
        [r_tip, top],
        [r_low, bottom],
    ]
}

/// 軸を含む断面の歯の高さ(軸からの距離)。歯の中心から軸の向きに `u` 離れた所。
fn height(module: f64, pressure_angle: f64, diameter: f64, u: f64) -> f64 {
    let p = PI * module;
    let u = (u - p * (u / p).round()).abs();
    let r = diameter / 2.0;
    let tan = pressure_angle.tan();
    let top = PI * module / 4.0 - module * tan;
    let (r_tip, r_root) = (r + module, r - 1.25 * module);
    (r_tip - (u - top).max(0.0) / tan).clamp(r_root, r_tip)
}

/// ウォームの軸を含む断面(片側)。半径の向きを X、軸の向きを Y とし、軸の 0 から長さまで。
pub fn outline(p: &Params) -> Result<Outline, String> {
    let w = p.worm.unwrap_or(Worm::default_for(p.module));
    let (m, alpha) = (p.module, p.pressure_angle);
    validate(m, alpha, &w)?;
    if !w.length.is_finite() || w.length <= 0.0 {
        return Err("ウォームの長さは 0 より大きくしてください".into());
    }
    let pitch = PI * m;
    if w.length / pitch > 1000.0 {
        return Err("ウォームの長さは円ピッチの 1000 倍までにしてください".into());
    }
    let r = w.diameter / 2.0;
    let tan = alpha.tan();
    let top = pitch / 4.0 - m * tan;
    let bottom = pitch / 4.0 + 1.25 * m * tan;
    // 折れ目: 各歯の中心から ±top(歯先の端)と ±bottom(歯底の端)
    let mut ys = vec![0.0, w.length];
    let last = (w.length / pitch).ceil() as i64 + 1;
    for k in -1..=last {
        let c = k as f64 * pitch;
        for d in [-bottom, -top, top, bottom] {
            let y = c + d;
            if y > 1e-9 && y < w.length - 1e-9 {
                ys.push(y);
            }
        }
    }
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let mut points: Vec<P2> = vec![[0.0, 0.0]];
    points.extend(ys.iter().map(|&y| [height(m, alpha, w.diameter, y), y]));
    points.push([0.0, w.length]);
    // 反時計回り: 軸の 0 から外へ、歯を下から上へ、軸へ戻る
    let mut edges: Vec<ProfileEdge> = Vec::new();
    let n = points.len();
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let name = if i == 0 {
            "start".to_string()
        } else if i == n - 2 {
            "end".to_string()
        } else if i == n - 1 {
            "axis".to_string()
        } else {
            format!("thread:{}", i - 1)
        };
        edges.push(edge(name, Segment::Line { a, b }, a));
    }
    Ok(Outline {
        axial: true,
        mate: None,
        edges,
        reference: vec![
            ("pitch", [0.0, 0.0], r),
            ("tip", [0.0, 0.0], r + m),
            ("root", [0.0, 0.0], r - 1.25 * m),
        ],
        warnings: Vec::new(),
        reference_lines: Vec::new(),
    })
}

/// ウォームホイールの軸に直角な断面。歯先は [`WHEEL_EXTRA_ADDENDUM`] だけ高い(のどで切る分)。
pub fn wheel_outline(p: &Params) -> Result<Outline, String> {
    let w = p.worm.unwrap_or(Worm::default_for(p.module));
    validate(p.module, p.pressure_angle, &w)?;
    let mut shape = spur::outline(&Params {
        addendum: 1.0 + WHEEL_EXTRA_ADDENDUM,
        ..p.clone()
    })?;
    // 参照の歯先円は、のどの径(歯の幅の真ん中での歯先)
    let throat = p.module * p.teeth as f64 / 2.0 + p.module;
    for (name, _, r) in &mut shape.reference {
        if *name == "tip" {
            *r = throat;
        }
    }
    Ok(shape)
}

#[cfg(test)]
#[path = "worm_tests.rs"]
mod tests;
