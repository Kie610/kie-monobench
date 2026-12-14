//! ゼネバ車(間欠送り)。駆動車のピンが溝に入る間だけ 1 / 溝の数 回り送り、ほかの間は駆動車の止める
//! 円板が溝の間の凹みに沿って車を止める。
//!
//! ゼネバ車の中心は原点。駆動車の中心は X 軸の上の `(C, 0)` に置き、止める円板が 0 番目の凹みに
//! 収まった止まりの位置で作る(ピンは X の正の向き、ゼネバ車から遠い側)。溝は凹みの間の
//! (k + ½) × 360° / 溝の数 の向き。
//!
//! 区間の名前: `lock<k>`(k 番目の凹み)、`rim<k>:a`・`rim<k>:b`(凹みと溝の間の外周)、`slot<k>:r`・
//! `slot<k>:bottom`・`slot<k>:l`(k 番目の溝の右の線・底・左の線)。駆動車は `lock`・`relief`(逃げ)・
//! `pin`・`arm`(腕の円板)。

use std::f64::consts::{PI, TAU};

use super::{Mate, Outline, Params};
use crate::tooth::{P2, arc, edge, rotate};
use kmb_core::{ProfileEdge, ProfileLoop, Region, Segment};

/// ゼネバ車と駆動車を決める値(mm)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geneva {
    pub slots: u32,
    /// 駆動車の軸からピンの中心まで
    pub drive_radius: f64,
    pub pin_diameter: f64,
    pub clearance: f64,
    /// 止める円板の半径(空なら駆動ピンの半径 − ピンの径)
    pub lock_radius: Option<f64>,
}

impl Default for Geneva {
    fn default() -> Self {
        Geneva {
            slots: 4,
            drive_radius: 20.0,
            pin_diameter: 5.0,
            clearance: 0.2,
            lock_radius: None,
        }
    }
}

/// 決まる寸法。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dimensions {
    /// 軸の間 C = R / sin(π / n)
    pub center_distance: f64,
    /// ゼネバ車の外の半径 R / tan(π / n)
    pub outer_radius: f64,
    /// 溝の幅 = ピンの径 + すき間
    pub slot_width: f64,
    /// 溝の底の丸みの中心までの半径 = C − R − すき間
    pub slot_inner: f64,
    pub lock_radius: f64,
}

impl Geneva {
    pub fn dimensions(&self) -> Result<Dimensions, String> {
        let g = self;
        if !(3..=12).contains(&g.slots) {
            return Err("溝の数は 3 から 12 までにしてください".into());
        }
        if [g.drive_radius, g.pin_diameter]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0)
        {
            return Err("駆動ピンの半径とピンの径は 0 より大きくしてください".into());
        }
        if !g.clearance.is_finite() || g.clearance < 0.0 {
            return Err("すき間は 0 以上にしてください".into());
        }
        let half = PI / g.slots as f64;
        let c = g.drive_radius / half.sin();
        let lock = g.lock_radius.unwrap_or(g.drive_radius - g.pin_diameter);
        if !lock.is_finite() || lock <= 0.0 {
            return Err("止める円板の半径は 0 より大きくしてください".into());
        }
        if lock >= g.drive_radius - g.pin_diameter / 2.0 {
            return Err(format!(
                "止める円板の半径は {:.3} mm(駆動ピンの半径 − ピンの径の半分)より小さくしてください",
                g.drive_radius - g.pin_diameter / 2.0
            ));
        }
        let d = Dimensions {
            center_distance: c,
            outer_radius: g.drive_radius / half.tan(),
            slot_width: g.pin_diameter + g.clearance,
            slot_inner: c - g.drive_radius - g.clearance,
            lock_radius: lock,
        };
        if d.slot_inner - d.slot_width / 2.0 <= 0.0 {
            return Err("溝が中心に届きます。ピンの径かすき間を小さくしてください".into());
        }
        Ok(d)
    }
}

fn line(name: impl Into<String>, a: P2, b: P2) -> ProfileEdge {
    edge(name, Segment::Line { a, b }, a)
}

fn rot(p: P2, a: f64) -> P2 {
    let (s, c) = a.sin_cos();
    [c * p[0] - s * p[1], s * p[0] + c * p[1]]
}

/// 2 つの円(原点の半径 `r0` と `(cx, 0)` の半径 `r1`)の交点のうち y が正の方。
fn crossing(r0: f64, cx: f64, r1: f64) -> Option<P2> {
    let x = (r0 * r0 - r1 * r1 + cx * cx) / (2.0 * cx);
    let y2 = r0 * r0 - x * x;
    (y2 > 0.0 && x.is_finite()).then(|| [x, y2.sqrt()])
}

pub fn outline(p: &Params) -> Result<Outline, String> {
    let g = p.geneva.unwrap_or_default();
    let d = g.dimensions()?;
    let n = g.slots;
    let step = TAU / n as f64;
    let (c, rg, w) = (d.center_distance, d.outer_radius, d.slot_width);
    // 凹み: 駆動車の止める円板 + すき間の円と外周の交点
    let hollow = d.lock_radius + g.clearance;
    let horn = crossing(rg, c, hollow)
        .ok_or("止める円板が外周と交わりません。止める円板の半径を見直してください")?;
    let mouth = (rg * rg - w * w / 4.0).sqrt();
    if mouth <= d.slot_inner {
        return Err("溝が外周に届きません。ピンの径を小さくしてください".into());
    }
    let slot_axis = step / 2.0;
    let slot_edge_angle = slot_axis - (w / 2.0 / rg).asin();
    if horn[1].atan2(horn[0]) >= slot_edge_angle - 1e-6 {
        return Err("凹みが溝にかかります。止める円板の半径かピンの径を小さくしてください".into());
    }
    let s = |p: P2| rot(p, slot_axis);
    let mut edges = Vec::new();
    for k in 0..n {
        let base = step * k as f64;
        let next_horn = rot([horn[0], -horn[1]], step);
        let local = [
            arc(
                format!("lock{k}"),
                [c, 0.0],
                hollow,
                [horn[0], -horn[1]],
                horn,
                false,
            ),
            arc(
                format!("rim{k}:a"),
                [0.0; 2],
                rg,
                horn,
                s([mouth, -w / 2.0]),
                true,
            ),
            line(
                format!("slot{k}:r"),
                s([mouth, -w / 2.0]),
                s([d.slot_inner, -w / 2.0]),
            ),
            arc(
                format!("slot{k}:bottom"),
                s([d.slot_inner, 0.0]),
                w / 2.0,
                s([d.slot_inner, -w / 2.0]),
                s([d.slot_inner, w / 2.0]),
                false,
            ),
            line(
                format!("slot{k}:l"),
                s([d.slot_inner, w / 2.0]),
                s([mouth, w / 2.0]),
            ),
            arc(
                format!("rim{k}:b"),
                [0.0; 2],
                rg,
                s([mouth, w / 2.0]),
                next_horn,
                true,
            ),
        ];
        edges.extend(local.iter().map(|e| rotate(e, base)));
    }
    Ok(Outline {
        axial: false,
        edges,
        reference: vec![
            ("tip", [0.0; 2], rg),
            ("root", [0.0; 2], d.slot_inner - w / 2.0),
            ("pin", [c, 0.0], g.drive_radius),
        ],
        warnings: Vec::new(),
        reference_lines: Vec::new(),
        mate: Some(driver(&g, &d)?),
    })
}

/// 止まりの位置の駆動車(中心 `(C, 0)`、ピンは X の正の向き)。止める円板にはピンの側に、ゼネバ車の
/// 外周が通る逃げを切る。
fn driver(g: &Geneva, d: &Dimensions) -> Result<Mate, String> {
    let c = d.center_distance;
    let relief = d.outer_radius + g.clearance;
    let cut = crossing(d.lock_radius, c, relief)
        .ok_or("止める円板に逃げを切れません。止める円板の半径を見直してください")?;
    let at = |p: P2| [p[0] + c, p[1]];
    let lock = ProfileLoop {
        edges: vec![
            arc(
                "lock",
                [c, 0.0],
                d.lock_radius,
                at(cut),
                at([cut[0], -cut[1]]),
                true,
            ),
            arc(
                "relief",
                [2.0 * c, 0.0],
                relief,
                at([cut[0], -cut[1]]),
                at(cut),
                false,
            ),
        ],
    };
    let circle = |name: &str, center: P2, radius: f64| ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: name.into(),
            segment: Segment::Circle { center, radius },
            reversed: false,
        }],
    };
    let region = |outer| Region {
        outer,
        holes: Vec::new(),
    };
    Ok(Mate {
        name: "driver",
        regions: vec![
            region(lock),
            region(circle(
                "pin",
                [c + g.drive_radius, 0.0],
                g.pin_diameter / 2.0,
            )),
        ],
        base: Some(region(circle(
            "arm",
            [c, 0.0],
            g.drive_radius + g.pin_diameter,
        ))),
    })
}

#[cfg(test)]
#[path = "geneva_tests.rs"]
mod tests;
