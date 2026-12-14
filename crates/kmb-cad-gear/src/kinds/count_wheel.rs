//! カウントホイール(時の数だけ槌を打たせる刻みの輪)。外周に刻みを並べ、i 番目の刻みを
//! 1 打の角 × (1 から i 番目までの打つ数の和) の向きに置く。刻みの間の外周の長さが、その時に打つ数に
//! 当たる。
//!
//! 区間の名前: `n<i>:r`・`n<i>:bottom`・`n<i>:l`(並びの i 番目の刻みの右の線・底・左の線。i は 0 から)、
//! `n<i>:rim`(i 番目の刻みから次の刻みまでの外周)。

use std::f64::consts::TAU;

use super::{Outline, Params};
use crate::tooth::{P2, arc, edge, rotate};
use kmb_core::Segment;

/// カウントホイールを決める値(長さは mm、角度はラジアン)。
#[derive(Debug, Clone, PartialEq)]
pub struct CountWheel {
    /// 打つ数の並び
    pub counts: Vec<u32>,
    /// 1 打の角
    pub strike_angle: f64,
    pub diameter: f64,
    pub depth: f64,
    pub width: f64,
}

impl Default for CountWheel {
    fn default() -> Self {
        CountWheel {
            counts: (1..=12).collect(),
            strike_angle: TAU / 78.0,
            diameter: 100.0,
            depth: 3.0,
            width: 3.0,
        }
    }
}

/// 「1,2,3」の形の打つ数の並び。読点と空白でも区切れる。
pub fn parse_counts(src: &str) -> Result<Vec<u32>, String> {
    let counts: Vec<u32> = src
        .split([',', '、', ' ', '\t'])
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            s.trim()
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("打つ数 `{}` は 1 以上の整数にしてください", s.trim()))
        })
        .collect::<Result<_, _>>()?;
    if counts.is_empty() {
        return Err("打つ数の並びを入力してください(例: 1,2,3)".into());
    }
    Ok(counts)
}

/// 刻みの向き(並びの順。360° ちょうどは 0°)。和が 360° を超えたら入力の誤り。
pub fn notch_angles(w: &CountWheel) -> Result<Vec<f64>, String> {
    if !w.strike_angle.is_finite() || w.strike_angle <= 0.0 {
        return Err("1 打の角は 0 より大きくしてください".into());
    }
    let mut sum = 0u64;
    let mut out = Vec::with_capacity(w.counts.len());
    for &n in &w.counts {
        sum += u64::from(n);
        let a = w.strike_angle * sum as f64;
        if a > TAU + 1e-9 {
            return Err(format!(
                "打つ数の和 {sum} × 1 打の角 {:.4} deg が 360 deg を超えます",
                w.strike_angle.to_degrees()
            ));
        }
        out.push(if a >= TAU - 1e-9 { 0.0 } else { a });
    }
    Ok(out)
}

pub fn outline(p: &Params) -> Result<Outline, String> {
    let w = p.count_wheel.clone().unwrap_or_default();
    let r = w.diameter / 2.0;
    if !r.is_finite() || r <= 0.0 {
        return Err("外径は 0 より大きくしてください".into());
    }
    if !(w.depth.is_finite() && w.width.is_finite() && w.depth > 0.0 && w.width > 0.0) {
        return Err("刻みの深さと幅は 0 より大きくしてください".into());
    }
    if w.depth >= r || w.width >= r {
        return Err("刻みの深さと幅は外径の半分より小さくしてください".into());
    }
    let angles = notch_angles(&w)?;
    // 外周を反時計回りにたどる順(角の小さい順)
    let mut order: Vec<usize> = (0..angles.len()).collect();
    order.sort_by(|a, b| angles[*a].total_cmp(&angles[*b]));
    let half = w.width / 2.0;
    let mouth = (r * r - half * half).sqrt();
    let bottom = r - w.depth;
    if bottom >= mouth {
        return Err("刻みが浅すぎます。刻みの深さを大きくしてください".into());
    }
    let span = 2.0 * (half / r).asin();
    for k in 0..order.len() {
        let a = angles[order[k]];
        let b = angles[order[(k + 1) % order.len()]] + if k + 1 == order.len() { TAU } else { 0.0 };
        if order.len() > 1 && b - a <= span + 1e-6 {
            return Err(format!(
                "刻みが重なります(並びの {} 番目と {} 番目)。刻みの幅か 1 打の角を見直してください",
                order[k] + 1,
                order[(k + 1) % order.len()] + 1
            ));
        }
    }
    let line = |name: String, a: P2, b: P2| edge(name, Segment::Line { a, b }, a);
    let mut edges = Vec::new();
    for k in 0..order.len() {
        let i = order[k];
        let a = angles[i];
        let next = angles[order[(k + 1) % order.len()]];
        let local = [
            line(format!("n{i}:r"), [mouth, -half], [bottom, -half]),
            line(format!("n{i}:bottom"), [bottom, -half], [bottom, half]),
            line(format!("n{i}:l"), [bottom, half], [mouth, half]),
        ];
        edges.extend(local.iter().map(|e| rotate(e, a)));
        let from = rotate(&line(String::new(), [mouth, half], [mouth, half]), a)
            .segment
            .start_point();
        let to = rotate(&line(String::new(), [mouth, -half], [mouth, -half]), next)
            .segment
            .start_point();
        edges.push(arc(format!("n{i}:rim"), [0.0; 2], r, from, to, true));
    }
    Ok(Outline {
        axial: false,
        edges,
        reference: vec![("tip", [0.0; 2], r), ("root", [0.0; 2], bottom)],
        warnings: Vec::new(),
        reference_lines: Vec::new(),
        mate: None,
    })
}

#[cfg(test)]
#[path = "count_wheel_tests.rs"]
mod tests;
