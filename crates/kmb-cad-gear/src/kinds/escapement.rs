//! がんぎ車とアンカー(時計の脱進機)。見た目と動きの近似で作り、落ちの量の最適化のような精密な
//! 時計の設計はしない。
//!
//! がんぎ車は反時計回りに回る向きで歯を並べる。歯は前の面(線)・衝撃面(線)・背(円弧)の 3 区間と、
//! 次の歯との間の歯底(円弧)。歯先は前の面と衝撃面の角で、外径の円の上にある。
//!
//! アンカーはがんぎ車の中心から +Y の向きに支点を置く。抱える角 θ = 抱える歯の数 × 360°/歯数 に対し、
//! 支点までの距離は R / cos(θ/2)(R は歯先の円の半径)で、支点から歯先の円への接線の上に爪が来る。
//! 爪の止まる面は支点を中心とする円弧で、入りの爪(+X の側。歯が支点へ近づく側)は外の円、出の爪
//! (−X の側)は内の円。爪の先の衝撃面は止まる面の角から反対の面の角まで、反対の角を支点のまわりに
//! 持ち上げの角だけ車から離して結ぶ。腕は支点から爪へまっすぐの帯で、支点のまわりのボスと、上へ
//! 伸ばした振り竿の穴の柄でつなぐ。
//!
//! 置いた形(回す角 0)は、1 枚目の歯の先が入りの爪の止まる面に当たって止まった所。ここで車と
//! アンカーは重ならない。

use super::{Outline, Params};
use crate::tooth::{P2, arc, polar, rotate};
use kmb_core::{ProfileEdge, ProfileLoop, Region, Segment};
use std::f64::consts::{PI, TAU};

/// 歯の深さ(歯先の円の上のピッチに対する割合)。
pub const DEPTH: f64 = 0.55;
/// 衝撃面の傾き(歯先での接線から車の中心へ倒す角)。
pub const IMPULSE_SLOPE: f64 = 25.0 * PI / 180.0;
/// 衝撃面の長さの既定(ピッチに対する割合)。
pub const IMPULSE: f64 = 0.25;
/// 歯の根の幅の既定(歯底の円の上のピッチに対する割合)。
pub const ROOT_WIDTH: f64 = 0.3;
/// 爪の幅の既定で、ピッチの半分から引く逃げ(ピッチに対する割合)。
pub const DROP: f64 = 0.06;
/// 止める深さ(支点のまわりに爪を回す角で表す)。
pub const LOCK: f64 = PI / 180.0;
/// 歯先を止まる面から離しておく隙間(ピッチに対する割合。形が接して重ならないように)。
const TOUCH: f64 = 1e-3;

/// がんぎ車とアンカーの欄の値(長さは mm、角度はラジアン)。空の欄は `None` で、既定は形から決める。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Escapement {
    /// 外径(歯先の円の径)
    pub diameter: f64,
    /// 歯の前の面の傾き(歯先での半径の線から、歯の後ろへ倒す角)
    pub rake: f64,
    /// 歯先の衝撃面の長さ
    pub impulse: Option<f64>,
    /// 歯の根の幅(歯底の円の上で測る)
    pub root_width: Option<f64>,
    /// 抱える歯の数
    pub embraced: f64,
    /// 爪の幅
    pub pallet_width: Option<f64>,
    /// 持ち上げの角
    pub lift: f64,
    /// 支点の穴の径(0 なら穴なし)
    pub pivot_hole: Option<f64>,
    /// 振り竿の穴の径(0 なら穴なし)
    pub crutch_hole: Option<f64>,
}

impl Default for Escapement {
    fn default() -> Self {
        Escapement {
            diameter: 60.0,
            rake: 15f64.to_radians(),
            impulse: None,
            root_width: None,
            embraced: 7.5,
            pallet_width: None,
            lift: 2f64.to_radians(),
            pivot_hole: None,
            crutch_hole: None,
        }
    }
}

/// 形から決まる寸法。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dimensions {
    pub teeth: u32,
    /// 歯先の円の半径
    pub tip_radius: f64,
    pub root_radius: f64,
    /// 歯先の円の上のピッチ
    pub pitch: f64,
    /// 抱える角
    pub embrace: f64,
    /// 車の中心から支点までの距離
    pub pivot_distance: f64,
    /// 支点から歯先の円への接線の長さ
    pub tangent: f64,
    pub pallet_width: f64,
    pub lift: f64,
    /// 1 枚目の歯の先の向き(置いた形で入りの爪に当たる所)
    pub first_tip: f64,
}

fn finite_positive(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

pub fn dimensions(e: &Escapement, teeth: u32) -> Result<Dimensions, String> {
    if !(6..=400).contains(&teeth) {
        return Err("がんぎ車の歯数は 6 から 400 までにしてください".into());
    }
    if !finite_positive(e.diameter) {
        return Err("がんぎ車の外径は 0 より大きくしてください".into());
    }
    let z = teeth as f64;
    let r = e.diameter / 2.0;
    let pitch = TAU * r / z;
    let embrace = e.embraced * TAU / z;
    if !e.embraced.is_finite() || e.embraced < 1.0 || embrace >= 150f64.to_radians() {
        return Err(format!(
            "抱える歯の数は 1 以上で、抱える角が 150 deg 未満になる数(歯数 {teeth} なら {:.2} 未満)にしてください",
            150.0 / 360.0 * z
        ));
    }
    let pallet_width = e.pallet_width.unwrap_or(pitch * (0.5 - DROP));
    if !finite_positive(pallet_width) || pallet_width >= pitch / 2.0 {
        return Err(format!(
            "爪の幅は 0 より大きく、ピッチの半分 {:.3} mm より小さくしてください",
            pitch / 2.0
        ));
    }
    if !e.lift.is_finite() || e.lift <= 0.0 || e.lift >= 10f64.to_radians() {
        return Err("持ち上げの角は 0 deg より大きく、10 deg より小さくしてください".into());
    }
    let pivot_distance = r / (embrace / 2.0).cos();
    let tangent = r * (embrace / 2.0).tan();
    // 1 枚目の歯の先は、支点を中心とする入りの爪の止まる面(外の円)の上で、歯先の円との交点。
    let contact = tangent + pallet_width / 2.0 + TOUCH * pitch;
    let y = (r * r - contact * contact + pivot_distance * pivot_distance) / (2.0 * pivot_distance);
    let first_tip = y.atan2((r * r - y * y).max(0.0).sqrt());
    Ok(Dimensions {
        teeth,
        tip_radius: r,
        root_radius: r - DEPTH * pitch,
        pitch,
        embrace,
        pivot_distance,
        tangent,
        pallet_width,
        lift: e.lift,
        first_tip,
    })
}

fn line(name: impl Into<String>, a: P2, b: P2) -> ProfileEdge {
    ProfileEdge {
        curve: None,
        name: name.into(),
        segment: Segment::Line { a, b },
        reversed: false,
    }
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn scale(a: P2, s: f64) -> P2 {
    [a[0] * s, a[1] * s]
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn norm(a: P2) -> f64 {
    a[0].hypot(a[1])
}

fn angle(a: P2) -> f64 {
    a[1].atan2(a[0])
}

/// 歯先を角 0 に置いた歯 1 枚の区間: 背・衝撃面・前の面・次の歯までの歯底。
fn tooth(e: &Escapement, d: &Dimensions) -> Result<[ProfileEdge; 4], String> {
    let r = d.tip_radius;
    let root = d.root_radius;
    let step = TAU / d.teeth as f64;
    if !finite_positive(root) {
        return Err("がんぎ車の歯数が外径に対して少なすぎます".into());
    }
    if !e.rake.is_finite() || e.rake < 0.0 || e.rake >= 45f64.to_radians() {
        return Err("歯の前の面の傾きは 0 deg 以上、45 deg 未満にしてください".into());
    }
    let tip = [r, 0.0];
    // 前の面: 歯先から車の中心の向きを、歯の後ろ(角の小さい側)へ傾きだけ倒した線。
    let dir = [-e.rake.cos(), -e.rake.sin()];
    let b = dot(tip, dir);
    let t = -b - (b * b - (r * r - root * root)).sqrt();
    let front_root = add(tip, scale(dir, t));
    let impulse = e.impulse.unwrap_or(IMPULSE * d.pitch);
    if !finite_positive(impulse) {
        return Err("衝撃面の長さは 0 より大きくしてください".into());
    }
    let heel = add(
        tip,
        scale([-IMPULSE_SLOPE.sin(), -IMPULSE_SLOPE.cos()], impulse),
    );
    if norm(heel) <= root {
        return Err("衝撃面が歯底まで届きます。衝撃面を短くしてください".into());
    }
    let root_width = e
        .root_width
        .unwrap_or(ROOT_WIDTH * TAU * root / d.teeth as f64);
    if !finite_positive(root_width) {
        return Err("歯の根の幅は 0 より大きくしてください".into());
    }
    let back_angle = angle(front_root) - root_width / root;
    if back_angle + step <= angle(front_root) {
        return Err("歯の根の幅が歯の間隔より広くなります。歯の根の幅を狭くしてください".into());
    }
    let back_root = polar(root, back_angle);
    // 背: 歯底から半径の向きに立ち上がり、衝撃面の後ろの端まで前へ曲がる円弧。
    let forward = [-back_angle.sin(), back_angle.cos()];
    let chord = sub(heel, back_root);
    if dot(chord, forward) <= 0.0 || angle(heel) <= back_angle {
        return Err(
            "歯の根の幅が狭すぎて、背が衝撃面に届きません。歯の根の幅を広くするか衝撃面を短くしてください"
                .into(),
        );
    }
    let s = dot(chord, chord) / (2.0 * dot(chord, forward));
    let back = arc(
        "",
        add(back_root, scale(forward, s)),
        s,
        back_root,
        heel,
        true,
    );
    let next_back = polar(root, back_angle + step);
    let root_arc = arc("", [0.0, 0.0], root, front_root, next_back, true);
    Ok([
        back,
        line("", heel, tip),
        line("", tip, front_root),
        root_arc,
    ])
}

/// がんぎ車の輪郭(反時計回り)。
pub fn outline(p: &Params) -> Result<Outline, String> {
    let e = p.escapement.unwrap_or_default();
    let d = dimensions(&e, p.teeth)?;
    let base = tooth(&e, &d)?;
    let step = TAU / p.teeth as f64;
    let mut edges = Vec::with_capacity(4 * p.teeth as usize);
    for i in 0..p.teeth {
        let a = d.first_tip + step * i as f64;
        for (name, edge) in ["back", "impulse", "front", "root"].iter().zip(&base) {
            let mut placed = rotate(edge, a);
            placed.name = format!("t{i}:{name}");
            edges.push(placed);
        }
    }
    Ok(Outline {
        axial: false,
        edges,
        reference: vec![
            ("pitch", [0.0, 0.0], d.tip_radius),
            ("root", [0.0, 0.0], d.root_radius),
        ],
        warnings: Vec::new(),
        reference_lines: Vec::new(),
        mate: None,
    })
}

/// 支点 `pivot` を中心とする半径 `rho` の円と、車の中心を中心とする半径 `r` の円の交点のうち X の
/// 符号が `side` の物。
fn meet(pivot: P2, rho: f64, r: f64, side: f64) -> Result<P2, String> {
    let dist = pivot[1];
    let y = (r * r - rho * rho + dist * dist) / (2.0 * dist);
    let x2 = r * r - y * y;
    if !x2.is_finite() || x2 < 0.0 {
        return Err("爪が歯先の円に届きません。爪の幅か抱える歯の数を見直してください".into());
    }
    Ok([side * x2.sqrt(), y])
}

/// 点 `p` を `c` のまわりに `a` 回す。
fn turn(p: P2, c: P2, a: f64) -> P2 {
    let (s, k) = a.sin_cos();
    let v = sub(p, c);
    add(c, [k * v[0] - s * v[1], s * v[0] + k * v[1]])
}

/// アンカーの領域(車の中心が原点、支点が +Y)。外形は反時計回り、穴は支点と振り竿。
pub fn anchor(p: &Params) -> Result<Region, String> {
    let e = p.escapement.unwrap_or_default();
    let d = dimensions(&e, p.teeth)?;
    let r = d.tip_radius;
    let w = d.pallet_width;
    let pivot = [0.0, d.pivot_distance];
    let inner = d.tangent - w / 2.0;
    let outer = d.tangent + w / 2.0;
    let lock = d.tangent * LOCK.sin();
    // 腕の帯の幅。爪の幅にそろえ、歯の少ない車で太くなりすぎないよう半径の 0.12 倍までにする。
    let band = w.min(0.12 * r);
    let pivot_radius = e.pivot_hole.unwrap_or(0.05 * e.diameter) / 2.0;
    let crutch_radius = e.crutch_hole.unwrap_or(0.04 * e.diameter) / 2.0;
    for (v, what) in [
        (pivot_radius, "支点の穴の径"),
        (crutch_radius, "振り竿の穴の径"),
    ] {
        if !v.is_finite() || v < 0.0 {
            return Err(format!("{what}は 0 以上にしてください"));
        }
    }
    let stem = crutch_radius + 0.5 * band;
    let hub = (1.5 * band)
        .max(pivot_radius + 0.75 * band)
        .max(stem + 0.5 * band);
    // 腕の車の側の縁が歯先の円から爪の幅の半分だけ離れる向き(真下から測る角)。
    let gap = w / 2.0;
    let sin = (r + gap) / d.pivot_distance;
    if sin >= 1.0 || d.pivot_distance - hub <= r + gap {
        return Err(
            "支点が車に近すぎてアンカーの腕とボスが歯に重なります。抱える歯の数を増やすか、支点と振り竿の穴を小さくしてください"
                .into(),
        );
    }
    let psi = sin.asin();
    let reach = (hub * hub - band * band).sqrt();
    if reach >= outer {
        return Err("アンカーのボスが爪まで届きます。支点の穴を小さくしてください".into());
    }
    let mut right = Vec::new();
    let mut left = Vec::new();
    // 腕の付け根: ボスの円の上の、車の側の縁の点と背の側の縁の点。
    let mut roots = Vec::new();
    for (side, name) in [(1.0, "entry"), (-1.0, "exit")] {
        let u = [side * psi.sin(), -psi.cos()];
        let n = [side * psi.cos(), psi.sin()];
        let at = |t: f64| add(pivot, scale(u, t));
        let (lock_rho, other_rho) = if side > 0.0 {
            (outer, inner)
        } else {
            (inner, outer)
        };
        let lock_corner = meet(pivot, lock_rho, r - lock, side)?;
        let level = meet(pivot, other_rho, r - lock, side)?;
        let other_corner = [d.lift, -d.lift]
            .map(|a| turn(level, pivot, a))
            .into_iter()
            .max_by(|a, b| norm(*a).total_cmp(&norm(*b)))
            .expect("2 つの候補");
        let (inner_corner, outer_corner, inner_face, outer_face) = if side > 0.0 {
            (other_corner, lock_corner, "side", "lock")
        } else {
            (lock_corner, other_corner, "lock", "side")
        };
        // 腕を支点から外へたどる向きで作る(右は爪の内の面を下り、外の面を上る)。
        let down = side < 0.0;
        let back = add(at(reach), scale(n, band));
        let arm = vec![
            line(format!("{name}:arm"), at(hub), at(inner)),
            arc(
                format!("{name}:{inner_face}"),
                pivot,
                inner,
                at(inner),
                inner_corner,
                down,
            ),
            line(format!("{name}:impulse"), inner_corner, outer_corner),
            arc(
                format!("{name}:{outer_face}"),
                pivot,
                outer,
                outer_corner,
                at(outer),
                !down,
            ),
            line(
                format!("{name}:arm_end"),
                at(outer),
                add(at(outer), scale(n, band)),
            ),
            line(
                format!("{name}:arm_back"),
                add(at(outer), scale(n, band)),
                back,
            ),
        ];
        roots.push((at(hub), back));
        if side > 0.0 {
            right = arm;
        } else {
            // 左の腕は外から支点へたどる(並びと区間の向きを逆にする)。
            left = arm
                .into_iter()
                .rev()
                .map(|mut e| {
                    e.reversed = !e.reversed;
                    e
                })
                .collect();
        }
    }
    let [(right_root, right_back), (left_root, left_back)] = [roots[0], roots[1]];
    let lift_y = (hub * hub - stem * stem).sqrt();
    let stem_right = add(pivot, [stem, lift_y]);
    let stem_left = add(pivot, [-stem, lift_y]);
    if angle(sub(right_back, pivot)) >= angle(sub(stem_right, pivot)) {
        return Err("アンカーの腕が振り竿の柄に重なります。抱える歯の数を見直してください".into());
    }
    let crutch = add(pivot, [0.0, hub + 2.0 * stem]);
    let mut edges = right;
    edges.extend([
        arc("hub_right", pivot, hub, right_back, stem_right, true),
        line("stem_right", stem_right, add(crutch, [stem, 0.0])),
        arc(
            "stem_top",
            crutch,
            stem,
            add(crutch, [stem, 0.0]),
            add(crutch, [-stem, 0.0]),
            true,
        ),
        line("stem_left", add(crutch, [-stem, 0.0]), stem_left),
        arc("hub_left", pivot, hub, stem_left, left_back, true),
    ]);
    edges.extend(left);
    edges.push(arc("hub_bottom", pivot, hub, left_root, right_root, true));
    let mut holes = Vec::new();
    for (name, center, radius) in [
        ("pivot", pivot, pivot_radius),
        ("crutch", crutch, crutch_radius),
    ] {
        if radius > 0.0 {
            holes.push(ProfileLoop {
                edges: vec![ProfileEdge {
                    curve: None,
                    name: name.into(),
                    segment: Segment::Circle { center, radius },
                    reversed: true,
                }],
            });
        }
    }
    Ok(Region {
        outer: ProfileLoop { edges },
        holes,
    })
}

#[cfg(test)]
#[path = "escapement_tests.rs"]
mod tests;
