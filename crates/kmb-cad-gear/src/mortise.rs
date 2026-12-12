//! 植え歯: 水車や風車の大歯車のように、輪(リム)に歯の数だけ長方形のほぞ穴を開け、歯を 1 枚ずつ
//! 別のボディにする。歯の形は今の歯形のままで、根はほぞ穴に入る長方形(ほぞ)。
//!
//! 歯と輪の境は歯底円より 1/4 モジュール内の円(`seat`)。歯はその円より外の、歯の中心から両側へ
//! 半ピッチの扇の中を取るので、隣の歯とは扇の境で接し、輪とは境の円で接する(重ならない)。ほぞは
//! ほぞ穴より、幅は両側に、深さは底にすき間だけ小さい。

use crate::split::polygon;
use crate::tooth::{P2, arc};
use kmb_core::{
    BooleanOp, EvalError, Kernel, Plane, Profile, ProfileEdge, ProfileLoop, Region, Segment,
    ShapeHandle,
};
use std::f64::consts::{PI, TAU};

/// 植え歯を決める値(長さは mm、角度はラジアン)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    pub teeth: u32,
    pub module: f64,
    /// 1 枚目の歯の中心の向き
    pub phase: f64,
    pub root: f64,
    pub tip: f64,
    /// リムの内縁の半径(腕・ボスの領域が無ければ `None`)
    pub rim_inner: Option<f64>,
    pub width: f64,
    pub depth: f64,
    pub clearance: f64,
}

/// 1 枚の歯の、輪郭の平面の上の形。
#[derive(Debug, Clone, PartialEq)]
pub struct Tooth {
    /// 歯車のボディから歯を切り出す扇(境の円より外)
    pub sector: Vec<P2>,
    /// 扇の内側の円弧の両端(sector の最初と最後の点)
    pub seat_ends: (P2, P2),
    /// ほぞ(歯に足す)
    pub tenon: [P2; 4],
    /// ほぞ穴(輪から切る)
    pub mortise: [P2; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub seat: f64,
    /// 扇とほぞ穴の外の端の半径(歯先円より外)
    pub outer: f64,
    pub teeth: Vec<Tooth>,
}

/// 既定のほぞ穴の幅と深さ(リムの帯に収まる大きさ)。
pub fn defaults(module: f64, root: f64, rim_inner: Option<f64>) -> (f64, f64) {
    let seat = root - 0.25 * module;
    let depth = rim_inner.map_or(module, |r| 0.6 * (seat - r));
    (0.8 * module, depth)
}

/// 中心の向き `phi` に、半径 `r0`〜`r1`・幅 `w` の長方形(反時計回り)。
fn radial_rect(phi: f64, r0: f64, r1: f64, w: f64) -> [P2; 4] {
    let (c, s) = (phi.cos(), phi.sin());
    let p = |r: f64, x: f64| [c * r - s * x, s * r + c * x];
    let h = w / 2.0;
    [p(r0, -h), p(r1, -h), p(r1, h), p(r0, h)]
}

/// 歯の扇・ほぞ・ほぞ穴を決める純関数。
pub fn layout(i: &Input) -> Result<Layout, String> {
    for (v, what) in [
        (i.width, "ほぞ穴の幅"),
        (i.depth, "ほぞ穴の深さ"),
        (i.module, "モジュール"),
    ] {
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("{what}は 0 より大きくしてください"));
        }
    }
    if !i.clearance.is_finite() || i.clearance < 0.0 {
        return Err("ほぞのすき間は 0 以上にしてください".into());
    }
    if i.teeth < 3 {
        return Err("植え歯は歯数 3 以上で作ってください".into());
    }
    if 2.0 * i.clearance >= i.width || i.clearance >= i.depth {
        return Err(format!(
            "ほぞのすき間 {:.3} mm が大きすぎます(幅の半分・深さより小さく)",
            i.clearance
        ));
    }
    let seat = i.root - 0.25 * i.module;
    let floor = seat - i.depth;
    let inner = i.rim_inner.unwrap_or(0.0);
    if floor <= inner + 1e-9 {
        return Err(format!(
            "ほぞ穴の深さ {:.3} mm がリムの帯 {:.3} mm 以上です。深さを小さくしてください",
            i.depth,
            seat - inner
        ));
    }
    let pitch = TAU * floor / i.teeth as f64;
    if i.width >= 0.9 * pitch {
        return Err(format!(
            "ほぞ穴の幅 {:.3} mm が、隣のほぞ穴との間を残せる {:.3} mm 以上です",
            i.width,
            0.9 * pitch
        ));
    }
    let half = PI / i.teeth as f64;
    // 扇の外の辺は歯先円より外を通る(弦が歯先円にかからない半径)
    let outer = 1.5 * i.tip / half.cos();
    let teeth = (0..i.teeth)
        .map(|n| {
            let phi = i.phase + n as f64 * 2.0 * half;
            let e = |a: f64, r: f64| [r * a.cos(), r * a.sin()];
            let a = e(phi - half, seat);
            let b = e(phi + half, seat);
            // ほぞは歯の根の帯の中ほどまで歯に食い込ませ、同じ面で接する和を作らない
            let up = seat + 0.125 * i.module;
            Tooth {
                sector: vec![a, e(phi - half, outer), e(phi + half, outer), b],
                seat_ends: (a, b),
                tenon: radial_rect(phi, floor + i.clearance, up, i.width - 2.0 * i.clearance),
                mortise: radial_rect(phi, floor, seat + 0.5 * i.module, i.width),
            }
        })
        .collect();
    Ok(Layout { seat, outer, teeth })
}

fn sector_profile(plane: Plane, t: &Tooth, seat: f64, name: &str) -> Profile {
    let p = &t.sector;
    let line = |j: usize, a: P2, b: P2| ProfileEdge {
        curve: None,
        name: format!("{name}:s{j}"),
        segment: Segment::Line { a, b },
        reversed: false,
    };
    let mut edges = vec![
        line(0, p[0], p[1]),
        line(1, p[1], p[2]),
        line(2, p[2], p[3]),
    ];
    edges.push(arc(
        format!("{name}:seat"),
        [0.0; 2],
        seat,
        t.seat_ends.1,
        t.seat_ends.0,
        false,
    ));
    Profile {
        plane,
        regions: vec![Region {
            outer: ProfileLoop { edges },
            holes: Vec::new(),
        }],
    }
}

fn ring_profile(plane: Plane, seat: f64, outer: f64) -> Profile {
    let circle = |name: &str, r: f64, reversed: bool| ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: name.into(),
            segment: Segment::Circle {
                center: [0.0; 2],
                radius: r,
            },
            reversed,
        }],
    };
    Profile {
        plane,
        regions: vec![Region {
            outer: circle("teeth:outer", outer, false),
            holes: vec![circle("teeth:seat", seat, true)],
        }],
    }
}

/// 歯車のボディを、ほぞ穴を開けた輪と歯のボディに分ける。軸の向きの範囲 `span` は歯の幅
/// (輪郭の平面からの距離)。
pub fn apply(
    kernel: &dyn Kernel,
    body: ShapeHandle,
    plane: Plane,
    layout: &Layout,
    span: (f64, f64),
    tag: &str,
) -> Result<(ShapeHandle, Vec<ShapeHandle>), EvalError> {
    let err = kmb_cad::kernel_err;
    // 道具は歯の幅より少し長くして、端の面で同じ平面に接する切り取りを作らない
    let pad = 0.1 * (span.1 - span.0);
    let (lo, hi) = (span.0 - pad, span.1 + pad);
    let mut teeth = Vec::new();
    for (n, t) in layout.teeth.iter().enumerate() {
        let name = format!("tooth{n}");
        let cutter = kernel
            .extrude(
                &sector_profile(plane, t, layout.seat, &name),
                lo,
                hi,
                &format!("{tag}:{name}"),
            )
            .map_err(err)?;
        let tooth = kernel
            .boolean(BooleanOp::Intersect, body, cutter)
            .map_err(err)?;
        let tenon = kernel
            .extrude(
                &polygon(plane, &format!("{name}:tenon"), &t.tenon),
                span.0,
                span.1,
                &format!("{tag}:{name}:tenon"),
            )
            .map_err(err)?;
        teeth.push(
            kernel
                .boolean(BooleanOp::Union, tooth, tenon)
                .map_err(err)?,
        );
    }
    let ring = kernel
        .extrude(
            &ring_profile(plane, layout.seat, layout.outer),
            lo,
            hi,
            &format!("{tag}:teeth"),
        )
        .map_err(err)?;
    let mut rim = kernel
        .boolean(BooleanOp::Subtract, body, ring)
        .map_err(err)?;
    for (n, t) in layout.teeth.iter().enumerate() {
        let name = format!("mortise{n}");
        let m = kernel
            .extrude(
                &polygon(plane, &name, &t.mortise),
                lo,
                hi,
                &format!("{tag}:{name}"),
            )
            .map_err(err)?;
        rim = kernel.boolean(BooleanOp::Subtract, rim, m).map_err(err)?;
    }
    Ok((rim, teeth))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(teeth: u32) -> Input {
        let module = 3.0;
        let pitch = module * teeth as f64 / 2.0;
        Input {
            teeth,
            module,
            phase: 0.2,
            root: pitch - 1.25 * module,
            tip: pitch + module,
            rim_inner: Some(pitch - 2.25 * module),
            width: 2.4,
            depth: 1.2,
            clearance: 0.1,
        }
    }

    fn inside(p: P2, rect: &[P2; 4]) -> bool {
        (0..4).all(|j| {
            let (a, b) = (rect[j], rect[(j + 1) % 4]);
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) >= -1e-12
        })
    }

    /// 確かめること: 歯の数だけ扇・ほぞ・ほぞ穴ができ、ほぞはほぞ穴の内にすき間を残して入る。
    #[test]
    fn every_tooth_gets_a_tenon_inside_its_mortise() {
        for z in [12, 20, 30] {
            let l = layout(&input(z)).unwrap();
            assert_eq!(l.teeth.len(), z as usize);
            for t in &l.teeth {
                // ほぞの角のうち輪の中(境の円より内)にある物は、ほぞ穴の中にある
                for p in t.tenon {
                    if p[0].hypot(p[1]) < l.seat {
                        assert!(inside(p, &t.mortise), "{z}: {p:?}");
                    }
                }
                let wm =
                    (t.mortise[0][0] - t.mortise[3][0]).hypot(t.mortise[0][1] - t.mortise[3][1]);
                let wt = (t.tenon[0][0] - t.tenon[3][0]).hypot(t.tenon[0][1] - t.tenon[3][1]);
                assert!((wm - wt - 0.2).abs() < 1e-9);
            }
        }
    }

    /// 確かめること: 1 枚目の歯の向きが位相に合い、扇の外の辺が歯先円より外を通る。
    #[test]
    fn sectors_follow_the_phase_and_clear_the_tip() {
        let i = input(20);
        let l = layout(&i).unwrap();
        let s = &l.teeth[0].sector;
        let mid = [(s[1][0] + s[2][0]) / 2.0, (s[1][1] + s[2][1]) / 2.0];
        assert!((mid[1].atan2(mid[0]) - i.phase).abs() < 1e-9);
        assert!(mid[0].hypot(mid[1]) > i.tip);
    }

    /// 確かめること: 深すぎるほぞ穴、広すぎるほぞ穴、大きすぎるすき間を断る。
    #[test]
    fn oversized_mortises_are_errors() {
        assert!(
            layout(&Input {
                depth: 5.0,
                ..input(20)
            })
            .unwrap_err()
            .contains("リムの帯")
        );
        assert!(
            layout(&Input {
                width: 9.0,
                ..input(12)
            })
            .unwrap_err()
            .contains("隣のほぞ穴")
        );
        assert!(
            layout(&Input {
                clearance: 1.2,
                ..input(20)
            })
            .is_err()
        );
    }
}
