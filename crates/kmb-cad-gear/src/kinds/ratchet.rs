//! つめ車とつめ(一方向にだけ回す)。のこぎりの歯の押す面につめの先が掛かり、止める向きには回らない。
//! 逆の向きには、つめが歯の背に乗り上げて次の歯へ落ちる。
//!
//! 時計回りを止める形で作り、反時計回りを止める時は X 軸で写す。i 枚目の歯は `i × 360° / 歯数` の
//! 向きに押す面の付け根を置き、押す面から反時計回りの側へ背が下りる。押す面の傾きは半径の向きから
//! 歯溝の側へ測る(正なら歯先が歯溝へ張り出し、つめが自分から歯に食い込む)。
//!
//! つめは止まりの位置で、0 枚目の歯の押す面の歯先(歯先円の上)に先の中心を当てる。向きは押す面に
//! 直角から、歯溝の向かいの歯と当たらないだけ外へ起こした向き(支点を上書きした時は支点から当たる
//! 点への向き)。先の端は押す面に沿う。
//!
//! 区間の名前: `t<i>:face`(押す面)、`t<i>:back`(背)、`t<i>:root`(i 枚目と次の歯の間の歯底の丸み)。
//! つめは `pawl:tip`・`pawl:lower`・`pawl:heel`・`pawl:upper`・`pawl:pivot`(支点の穴)。

use std::f64::consts::TAU;

use super::{Mate, Outline, Params};
use crate::tooth::{P2, arc, edge, mirror, rotate};
use kmb_core::{ProfileEdge, ProfileLoop, Region, Segment};
use kmb_interchange::Turn;

/// つめの寸法(空なら車の寸法から決める)。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pawl {
    pub length: Option<f64>,
    pub width: Option<f64>,
    pub hole: Option<f64>,
    /// 支点の向き(車の中心から、X から反時計回り)
    pub pivot_angle: Option<f64>,
    /// 支点の中心から車の中心まで
    pub pivot_distance: Option<f64>,
}

/// つめ車を決める値(長さは mm、角度はラジアン)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ratchet {
    pub teeth: u32,
    pub diameter: f64,
    pub height: f64,
    pub face_angle: f64,
    pub locks: Turn,
    pub pawl: Pawl,
}

impl Default for Ratchet {
    fn default() -> Self {
        Ratchet {
            teeth: 20,
            diameter: 50.0,
            height: 3.0,
            face_angle: 10f64.to_radians(),
            locks: Turn::Clockwise,
            pawl: Pawl::default(),
        }
    }
}

fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn norm(a: P2) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P2) -> P2 {
    mul(a, 1.0 / norm(a))
}
fn rot(p: P2, a: f64) -> P2 {
    let (s, c) = a.sin_cos();
    [c * p[0] - s * p[1], s * p[0] + c * p[1]]
}
fn line(name: impl Into<String>, a: P2, b: P2) -> ProfileEdge {
    edge(name, Segment::Line { a, b }, a)
}

/// 時計回りを止める形の 0 枚目の歯(付け根は X 軸の上)。
#[derive(Debug, Clone, Copy)]
pub struct Tooth {
    pub tip_radius: f64,
    pub root_radius: f64,
    /// 押す面の付け根と歯先
    pub face_root: P2,
    pub face_tip: P2,
    /// 押す面の外への向き
    pub face_dir: P2,
    /// 歯底の丸みの接点(背の側・次の押す面の側)と中心と半径
    pub round_from: P2,
    pub round_to: P2,
    pub round_center: P2,
    pub round_radius: f64,
}

pub fn tooth(r: &Ratchet) -> Result<Tooth, String> {
    if r.teeth < 3 {
        return Err("つめ車の歯数は 3 以上にしてください".into());
    }
    let ra = r.diameter / 2.0;
    if !ra.is_finite() || ra <= 0.0 {
        return Err("外径は 0 より大きくしてください".into());
    }
    if !r.height.is_finite() || r.height <= 0.0 || r.height >= ra {
        return Err("歯の高さは 0 より大きく、外径の半分より小さくしてください".into());
    }
    if !r.face_angle.is_finite() || !(0.0..45f64.to_radians()).contains(&r.face_angle) {
        return Err("押す面の傾きは 0 deg 以上、45 deg 未満にしてください".into());
    }
    let rr = ra - r.height;
    let pitch = TAU / r.teeth as f64;
    let (s, c) = r.face_angle.sin_cos();
    let face_root = [rr, 0.0];
    // 半径の向きから歯溝の側(角の小さい側)へ傾ける
    let face_dir = [c, -s];
    let t = -rr * c + (rr * rr * c * c - rr * rr + ra * ra).sqrt();
    let face_tip = add(face_root, mul(face_dir, t));
    let tip_angle = face_tip[1].atan2(face_tip[0]);
    if tip_angle <= -pitch / 2.0 {
        return Err("押す面の傾きが大きすぎて歯先が隣の歯にかかります".into());
    }
    // 背: 歯先から次の歯の付け根へ。付け根の角を丸める。
    let corner = rot(face_root, pitch);
    let next_dir = rot(face_dir, pitch);
    let a = unit(sub(face_tip, corner));
    let b = next_dir;
    let theta = dot(a, b).clamp(-1.0, 1.0).acos();
    let rho = (0.2 * r.height).min(0.3 * norm(sub(face_tip, corner)) * (theta / 2.0).tan());
    let reach = rho / (theta / 2.0).tan();
    if theta <= 1e-6 || reach >= t || reach >= norm(sub(face_tip, corner)) {
        return Err("歯底を丸められません。歯数・歯の高さ・押す面の傾きを見直してください".into());
    }
    let center = add(corner, mul(unit(add(a, b)), rho / (theta / 2.0).sin()));
    Ok(Tooth {
        tip_radius: ra,
        root_radius: rr,
        face_root,
        face_tip,
        face_dir,
        round_from: add(corner, mul(a, reach)),
        round_to: add(corner, mul(b, reach)),
        round_center: center,
        round_radius: rho,
    })
}

/// 時計回りを止める形の輪郭(反時計回りの輪)。
fn wheel(r: &Ratchet, t: &Tooth) -> Vec<ProfileEdge> {
    let pitch = TAU / r.teeth as f64;
    let start = rot(t.round_to, -pitch);
    // 丸みは背から押す面へ右に曲がる(輪の内へ凹む)
    let ccw = cross(
        sub(t.round_from, t.round_center),
        sub(t.round_to, t.round_center),
    ) > 0.0;
    let mut edges = Vec::new();
    for i in 0..r.teeth {
        let local = [
            line(format!("t{i}:face"), start, t.face_tip),
            line(format!("t{i}:back"), t.face_tip, t.round_from),
            arc(
                format!("t{i}:root"),
                t.round_center,
                t.round_radius,
                t.round_from,
                t.round_to,
                ccw,
            ),
        ];
        edges.extend(local.iter().map(|e| rotate(e, pitch * i as f64)));
    }
    edges
}

/// 点 `q` が 0 枚目の歯の前の歯溝の上(車の外)にあるか。歯溝の手前の歯の背より外なら外。
fn clear_of_gap(r: &Ratchet, t: &Tooth, q: P2) -> bool {
    if norm(q) >= t.tip_radius {
        return true;
    }
    let pitch = TAU / r.teeth as f64;
    let tip = rot(t.face_tip, -pitch);
    let root = rot(t.round_from, -pitch);
    let a = q[1].atan2(q[0]);
    if a < tip[1].atan2(tip[0]) || a > 0.0 {
        return false;
    }
    // 背は歯先から付け根へ角が増える向きなので、外は進む向きの右
    cross(sub(root, tip), sub(q, tip)) < 0.0
}

/// 止まりの位置のつめ(時計回りを止める形)。
fn pawl(r: &Ratchet, t: &Tooth) -> Result<(Region, P2), String> {
    let h = r.height;
    let width = r.pawl.width.unwrap_or(h);
    let hole = r.pawl.hole.unwrap_or(width / 2.0);
    if !width.is_finite() || width <= 0.0 {
        return Err("つめの幅は 0 より大きくしてください".into());
    }
    if !hole.is_finite() || hole <= 0.0 || hole >= width {
        return Err("支点の穴の径は 0 より大きく、つめの幅より小さくしてください".into());
    }
    let tip = t.face_tip;
    let d = t.face_dir;
    // 押す面に直角で歯溝へ向く向き
    let into_gap = [d[1], -d[0]];
    let override_pivot = match (r.pawl.pivot_angle, r.pawl.pivot_distance) {
        (None, None) => None,
        (a, dist) => {
            let a = a.unwrap_or_else(|| {
                let p = add(tip, mul(into_gap, t.tip_radius));
                p[1].atan2(p[0])
            });
            let dist = dist.unwrap_or(t.tip_radius * 1.2);
            Some(rot([dist, 0.0], a))
        }
    };
    let length = r.pawl.length.unwrap_or(0.6 * t.tip_radius);
    let build = |axis: P2, len: f64| -> Option<(Vec<P2>, P2, P2)> {
        let n = [-axis[1], axis[0]];
        let along = dot(d, n);
        if along.abs() < 0.2 {
            return None;
        }
        let half = width / 2.0 / along.abs();
        let lower = add(tip, mul(d, -half));
        let upper = add(tip, mul(d, half));
        let pivot = add(tip, mul(axis, len));
        // 先の下の角の側の縁
        let side = if dot(sub(lower, tip), n) > 0.0 {
            1.0
        } else {
            -1.0
        };
        let pl = add(pivot, mul(n, side * width / 2.0));
        let pu = add(pivot, mul(n, -side * width / 2.0));
        Some((vec![lower, pl, pu, upper], pivot, n))
    };
    let fits = |pts: &[P2]| {
        let (lower, pl) = (pts[0], pts[1]);
        norm(lower) >= t.root_radius + t.round_radius
            && (0..=40)
                .all(|k| clear_of_gap(r, t, add(lower, mul(sub(pl, lower), k as f64 / 40.0))))
    };
    let (pts, pivot) = if let Some(p) = override_pivot {
        let len = norm(sub(p, tip));
        let (pts, pivot, _) = build(unit(sub(p, tip)), len)
            .ok_or("支点の位置ではつめが押す面にかかりません。支点の向きを見直してください")?;
        if !fits(&pts) {
            return Err(
                "支点の位置ではつめが歯に当たります。支点の向きと距離を見直してください".into(),
            );
        }
        (pts, pivot)
    } else {
        (0..=80)
            .map(|k| (k as f64).to_radians())
            .filter_map(|g| {
                let axis = add(mul(into_gap, g.cos()), mul(d, g.sin()));
                build(axis, length).map(|(pts, pivot, _)| (pts, pivot))
            })
            .find(|(pts, _)| fits(pts))
            .ok_or("つめが歯に当たらない向きが見つかりません。つめの幅と長さを見直してください")?
    };
    if norm(sub(pivot, tip)) <= width {
        return Err("つめの長さはつめの幅より大きくしてください".into());
    }
    if norm(pivot) - width / 2.0 <= t.tip_radius {
        return Err(
            "つめの支点が歯先円の内にあります。つめの長さか支点の距離を大きくしてください".into(),
        );
    }
    let [lower, pl, pu, upper] = [pts[0], pts[1], pts[2], pts[3]];
    let axis = unit(sub(pivot, tip));
    let heel_ccw = cross(sub(pl, pivot), axis) > 0.0;
    let mut edges = vec![
        line("pawl:lower", lower, pl),
        arc("pawl:heel", pivot, width / 2.0, pl, pu, heel_ccw),
        line("pawl:upper", pu, upper),
        line("pawl:tip", upper, lower),
    ];
    let area: f64 = [lower, pl, add(pivot, mul(axis, width / 2.0)), pu, upper]
        .iter()
        .zip([pl, add(pivot, mul(axis, width / 2.0)), pu, upper, lower].iter())
        .map(|(a, b)| cross(*a, *b))
        .sum();
    if area < 0.0 {
        edges.reverse();
        for e in &mut edges {
            e.reversed = !e.reversed;
        }
    }
    let hole = ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: "pawl:pivot".into(),
            segment: Segment::Circle {
                center: pivot,
                radius: hole / 2.0,
            },
            reversed: true,
        }],
    };
    Ok((
        Region {
            outer: ProfileLoop { edges },
            holes: vec![hole],
        },
        tip,
    ))
}

/// X 軸で写した輪(並びを逆にして反時計回りを保つ)。
fn mirrored(edges: &[ProfileEdge]) -> Vec<ProfileEdge> {
    edges
        .iter()
        .rev()
        .map(|e| mirror(e, e.name.clone()))
        .collect()
}

/// つめの先の中心(止まりの位置、歯先円の上)。
pub fn pawl_tip(r: &Ratchet) -> Result<P2, String> {
    let t = tooth(r)?;
    let p = t.face_tip;
    Ok(if r.locks == Turn::CounterClockwise {
        [p[0], -p[1]]
    } else {
        p
    })
}

pub fn outline(p: &Params) -> Result<Outline, String> {
    let mut r = p.ratchet.unwrap_or_default();
    r.teeth = p.teeth;
    let ccw = r.locks == Turn::CounterClockwise;
    if ccw {
        // 支点の向きは写した後の座標で与えられる
        r.pawl.pivot_angle = r.pawl.pivot_angle.map(|a| -a);
    }
    let t = tooth(&r)?;
    let mut edges = wheel(&r, &t);
    let (mut region, _) = pawl(&r, &t)?;
    if ccw {
        edges = mirrored(&edges);
        region.outer.edges = mirrored(&region.outer.edges);
        region.holes = region
            .holes
            .iter()
            .map(|h| ProfileLoop {
                edges: mirrored(&h.edges),
            })
            .collect();
    }
    Ok(Outline {
        axial: false,
        edges,
        reference: vec![
            ("tip", [0.0; 2], t.tip_radius),
            ("root", [0.0; 2], t.root_radius),
        ],
        warnings: Vec::new(),
        reference_lines: Vec::new(),
        mate: Some(Mate {
            name: "pawl",
            regions: vec![region],
            base: None,
        }),
    })
}

#[cfg(test)]
#[path = "ratchet_tests.rs"]
mod tests;
