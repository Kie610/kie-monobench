//! すぐばかさ歯車の外端の輪郭。
//!
//! ピッチ円錐の角 δ₁ = atan2(sin Σ, z₂/z₁ + cos Σ)、外端のピッチ円の径 d = m z₁、円錐の距離
//! R = d / (2 sin δ₁)。歯の形は背円錐(ピッチ円錐に外端で直角に交わる円錐)を平面に広げた仮の平歯車
//! (歯数 z_v = z₁ / cos δ₁、ピッチ円の半径 r_v = r / cos δ₁)のインボリュートで作り、軸に直角な
//! 外端の平面へ写す。背円錐の上の点は、広げた平面の半径 ρ・角 φ から、外端の平面の半径 ρ cos δ₁・
//! 角 φ / cos δ₁ に写る(背円錐の母線は軸に直角な平面と δ₁ の角をなす)。このため歯先円の径は
//! d + 2m cos δ₁ になる。写すと円弧は円弧でなくなるので、写した曲線を二円弧で近似し直す。
//!
//! 輪郭は外端の断面で、加工の 2D 輪郭には使わない(ボディは外端の断面と、頂点へ縮めた内端の断面を
//! ロフトでつなぐ。[`crate::body`])。

use super::{Outline, Params, spur};
use crate::tooth::{HalfTooth, P2, edge, fit_biarcs, ring_of_teeth, tolerance};
use kmb_core::{ProfileEdge, Segment};

/// かさ歯車だけが使う値。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bevel {
    /// 相手の歯数 z₂
    pub mate_teeth: u32,
    /// 軸の交わる角 Σ(ラジアン)
    pub shaft_angle: f64,
}

/// 欄の空の時の値: 相手の歯数 20、軸の交わる角 90 deg。
impl Default for Bevel {
    fn default() -> Self {
        Bevel {
            mate_teeth: 20,
            shaft_angle: std::f64::consts::FRAC_PI_2,
        }
    }
}

/// ピッチ円錐の角 δ₁(ラジアン)。
pub fn cone_angle(z1: f64, z2: f64, shaft: f64) -> f64 {
    shaft.sin().atan2(z2 / z1 + shaft.cos())
}

/// 円錐の距離 R(外端のピッチ円から円錐の頂点まで)。
pub fn cone_distance(module: f64, z1: f64, delta: f64) -> f64 {
    module * z1 / (2.0 * delta.sin())
}

/// ピッチ円錐の角と円錐の距離を確かめて返す。
pub fn cone(p: &Params) -> Result<(f64, f64), String> {
    let b = p.bevel.unwrap_or_default();
    if p.teeth < 3 || b.mate_teeth < 3 {
        return Err("歯数と相手の歯数は 3 以上にしてください".into());
    }
    let sigma = b.shaft_angle;
    if !(sigma > 0.0 && sigma < std::f64::consts::PI) {
        return Err("軸の交わる角は 0 deg より大きく 180 deg より小さくしてください".into());
    }
    let delta = cone_angle(p.teeth as f64, b.mate_teeth as f64, sigma);
    // 88 deg を超えると背円錐が平らに近づき、仮の歯数が大きくなりすぎる(冠歯車に近い)
    if !(delta > 0.0 && delta < 88f64.to_radians()) {
        return Err(format!(
            "ピッチ円錐の角が {:.3} deg になります(88 deg 未満にしてください)。軸の交わる角を小さくするか、相手の歯数を増やしてください",
            delta.to_degrees()
        ));
    }
    Ok((delta, cone_distance(p.module, p.teeth as f64, delta)))
}

/// 外端の輪郭。
pub fn outline(p: &Params) -> Result<Outline, String> {
    if p.module.is_nan() || p.module <= 0.0 {
        return Err("モジュールは 0 より大きくしてください".into());
    }
    let (delta, _) = cone(p)?;
    let c = delta.cos();
    let virtual_teeth = p.teeth as f64 / c;
    let h = spur::half(p, virtual_teeth)?;
    let tol = tolerance(p.module);
    let mut flank: Vec<(String, ProfileEdge)> = Vec::new();
    let mut involute = 0;
    for (name, e) in &h.tooth.flank {
        let pieces = project(e, c, tol);
        let numbered = name.parse::<u32>().is_ok();
        let many = pieces.len() > 1;
        for (i, seg) in pieces.into_iter().enumerate() {
            let from = flank
                .last()
                .map_or_else(|| map(e.from_point(), c), |(_, l)| l.to_point());
            let label = if numbered {
                involute += 1;
                (involute - 1).to_string()
            } else if many {
                format!("{name}{i}")
            } else {
                name.clone()
            };
            flank.push((label, edge("", seg, from)));
        }
    }
    let tip = h.tooth.tip_radius * c;
    let root = h.tooth.root_radius * c;
    let edges = ring_of_teeth(
        &HalfTooth {
            flank,
            tip_radius: tip,
            root_radius: root,
        },
        p.teeth,
    );
    Ok(Outline {
        axial: false,
        edges,
        reference: vec![
            ("pitch", [0.0, 0.0], h.pitch * c),
            ("tip", [0.0, 0.0], tip),
            ("root", [0.0, 0.0], root),
        ],
        warnings: h.warnings,
        reference_lines: Vec::new(),
        mate: None,
    })
}

/// 背円錐を広げた平面の点を、外端の平面へ写す(半径 × c、角 ÷ c)。
fn map(q: P2, c: f64) -> P2 {
    let rho = q[0].hypot(q[1]);
    let phi = q[1].atan2(q[0]);
    crate::tooth::polar(rho * c, phi / c)
}

/// 区間の、0〜1 の位置での点と進む向き。
fn along(e: &ProfileEdge, t: f64) -> (P2, P2) {
    match e.segment {
        Segment::Line { a, b } => {
            let (a, b) = if e.reversed { (b, a) } else { (a, b) };
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = d[0].hypot(d[1]).max(1e-300);
            ([a[0] + t * d[0], a[1] + t * d[1]], [d[0] / l, d[1] / l])
        }
        Segment::Arc {
            center,
            radius,
            start,
            end,
        } => {
            let (from, to, s) = if e.reversed {
                (end, start, -1.0)
            } else {
                (start, end, 1.0)
            };
            let a = from + t * (to - from);
            let q = crate::tooth::polar(radius, a);
            (
                [q[0] + center[0], q[1] + center[1]],
                [-s * a.sin(), s * a.cos()],
            )
        }
        Segment::Circle { .. } => unreachable!("歯面に円は無い"),
    }
}

/// 区間 `e` を写した曲線の二円弧の近似。
fn project(e: &ProfileEdge, c: f64, tol: f64) -> Vec<Segment> {
    let f = |t: f64| {
        let (q, d) = along(e, t);
        let scale = q[0].hypot(q[1]).max(1.0) * 1e-7;
        let (a, b) = (
            map([q[0] - scale * d[0], q[1] - scale * d[1]], c),
            map([q[0] + scale * d[0], q[1] + scale * d[1]], c),
        );
        let v = [b[0] - a[0], b[1] - a[1]];
        let l = v[0].hypot(v[1]).max(1e-300);
        (map(q, c), [v[0] / l, v[1] / l])
    };
    fit_biarcs(&f, 0.0, 1.0, tol)
}

/// 歯の幅の注意(R/3 を超えたら)。
pub fn width_warning(width: f64, distance: f64) -> Option<String> {
    (width > distance / 3.0 + 1e-9).then(|| {
        format!(
            "歯の幅 {width:.3} mm が円錐の距離の 1/3({:.3} mm)を超えています。内端の歯が細くなりすぎます",
            distance / 3.0
        )
    })
}

/// 外端の断面から内端の断面への縮める比 (R − b)/R と、外端の平面から内端の平面への軸の向きの距離 b cos δ。
pub fn inner(distance: f64, width: f64, delta: f64) -> (f64, f64) {
    ((distance - width) / distance, width * delta.cos())
}

#[cfg(test)]
#[path = "bevel_tests.rs"]
mod tests;
