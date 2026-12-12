//! 巻き掛け(`mech.belt@1`)。2 つ以上の車(鎖車・ベルト車・ロープ車)のボディを掛ける順に選び、
//! 車の諸元([`GearSpec`])のピッチ円をつなぐ閉じた経路の上に、鎖・ベルト・ロープの形を作る。
//!
//! 経路: 隣り合う車のピッチ円の外の共通接線と、車に巻き付く円弧でつなぐ。3 つ以上の車は中心が凸に並ぶ
//! 時だけ掛ける(どの車にも外から巻き付く)。2 つの車のベルトとロープは十字掛け(内の共通接線)も選べる。
//! 車の軸がどれも平行で、ピッチ円(歯の幅の真ん中)が同じ平面に無ければ理由つきの誤りにする。
//!
//! 鎖: 経路の長さをピッチで割った数に一番近い偶数の環にし、環の数と、それに合う軸の間とのずれを注意に
//! 出す。経路の上に等しい間隔で、ローラーとピン(円柱)・内のプレート・外のプレートを交互に並べる。
//! 寸法は鎖車の呼びの表から鎖のピッチで引く(手で打った鎖は比で決める)。
//!
//! ベルトとロープ: 断面(平は長方形、V は型の台形、ロープは円)を経路に沿ってスイープする。
//!
//! 諸元 [`BeltDrive`](出力 `belt_drive`)に掛けた車と巻き付く向きを入れ、組立の「巻き掛けでつなぐ」が
//! 車どうしの回転の比を結ぶのに読む。経路(ピッチ線)も諸元に入れ、組立の「経路に沿って動かす」が
//! 鎖の環やベルトの印を車の回転に合わせて進めるのに読む。

use crate::kinds::pulley::VSection;
use crate::kinds::sprocket::ChainSize;
use crate::tooth::{P2, arc, edge};
use kmb_cad::{Exprs, Operation, Recipe, expr_refs, finish, length, output, rename};
use kmb_core::kernel::{self as k, P3};
use kmb_core::{
    EvalCtx, EvalError, Feature, FeatureId, InputRef, Outputs, Payload, PlanarPath, Plane, Profile,
    ProfileEdge, ProfileLoop, Region, Registry, Segment,
};
use kmb_interchange::animation::{DrivePath, PathPiece};
use kmb_interchange::gear::{BELT_DRIVE_OUTPUT, BeltDrive, BeltKind, BeltWheel};
use kmb_interchange::{GEAR_OUTPUT, GearKind, GearSpec};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

pub const BELT: &str = "mech.belt@1";
/// 鎖の環 1 つのボディ(環ごとのボディにした鎖の、2 つ目からの環)。
pub const BELT_LINK: &str = "mech.belt_link@1";
/// 環の数の出力(環ごとのボディの時。環のボディを足す操作が読む)。
pub const LINKS_OUTPUT: &str = "links";

/// 環 `i`(1 から数える環の番号。2 から)のボディの出力の名前。
pub fn link_slot(i: usize) -> String {
    format!("link.{i}")
}

/// 小さい車の巻き付きの角がこれより小さいと滑りやすい(注意)。
pub const MIN_WRAP_DEG: f64 = 120.0;
/// 平行・同じ平面とみなす許し。
const FLAT: f64 = 1e-6;
const ON_PLANE: f64 = 1e-3;

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 巻き掛けの機能のデータ。例: `{"wheels": [3, 6]}`
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Belt {
    /// 掛ける順の車のボディ(諸元を出す歯車のボディの機能)
    pub wheels: Vec<FeatureId>,
    /// 十字掛け(ベルトとロープの 2 つの車だけ)
    #[serde(default, skip_serializing_if = "is_default")]
    pub crossed: bool,
    /// 鎖の環ごとに別のボディにする(1 つ目の環がこの機能のボディ、2 つ目からは環のボディの機能)
    #[serde(default, skip_serializing_if = "is_default")]
    pub separate: bool,
    /// 平ベルトの幅(空なら細い方の車の幅の 0.8 倍)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt_width: Option<String>,
    /// 平ベルトの厚さ(空なら 3 mm)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt_thickness: Option<String>,
    /// V ベルトの型(V ベルト車の溝の型に合わせる)
    #[serde(default, skip_serializing_if = "is_default")]
    pub v_section: VSection,
    /// ロープの径(空なら 10 mm。ロープ車の径に合わせる)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rope_diameter: Option<String>,
}

impl Exprs for Belt {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        [
            &mut self.belt_width,
            &mut self.belt_thickness,
            &mut self.rope_diameter,
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// 経路の区間(平面の座標)。円弧は `ccw` の向きに `sweep` だけ回る。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece {
    Line {
        a: P2,
        b: P2,
    },
    Arc {
        c: P2,
        r: f64,
        from: f64,
        sweep: f64,
        ccw: bool,
    },
}

impl Piece {
    pub fn length(&self) -> f64 {
        match *self {
            Piece::Line { a, b } => (b[0] - a[0]).hypot(b[1] - a[1]),
            Piece::Arc { r, sweep, .. } => r * sweep,
        }
    }

    /// 始まりから長さ `s` の所の点。
    pub fn at(&self, s: f64) -> P2 {
        match *self {
            Piece::Line { a, b } => {
                let t = if self.length() > 0.0 {
                    s / self.length()
                } else {
                    0.0
                };
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            }
            Piece::Arc {
                c, r, from, ccw, ..
            } => {
                let a = from + if ccw { s / r } else { -s / r };
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            }
        }
    }
}

/// 平面の上の経路: 区間、長さ、車ごとの巻き付きの角、経路が車に反時計回りに巻き付くか。
#[derive(Debug, Clone, PartialEq)]
pub struct BeltPath {
    pub pieces: Vec<Piece>,
    pub length: f64,
    pub wraps: Vec<f64>,
    pub ccw: Vec<bool>,
}

impl BeltPath {
    /// 始まりから長さ `s` の所の点(1 周で戻る)。
    pub fn at(&self, s: f64) -> P2 {
        let mut s = s.rem_euclid(self.length);
        for p in &self.pieces {
            let l = p.length();
            if s <= l {
                return p.at(s);
            }
            s -= l;
        }
        self.pieces[0].at(0.0)
    }

    /// 組立が経路に沿って動かすのに読む形(閉じた経路)。
    pub fn drive_path(&self, plane: Plane) -> DrivePath {
        DrivePath {
            plane,
            pieces: self
                .pieces
                .iter()
                .map(|p| match *p {
                    Piece::Line { a, b } => PathPiece::Line { a, b },
                    Piece::Arc {
                        c,
                        r,
                        from,
                        sweep,
                        ccw,
                    } => PathPiece::Arc {
                        c,
                        r,
                        from,
                        sweep,
                        ccw,
                    },
                })
                .collect(),
            closed: true,
        }
    }

    /// 名前つきの区間(スイープの経路)。
    pub fn edges(&self) -> Vec<ProfileEdge> {
        self.pieces
            .iter()
            .enumerate()
            .map(|(i, p)| match *p {
                Piece::Line { a, b } => edge(format!("span{i}"), Segment::Line { a, b }, a),
                Piece::Arc { c, r, .. } => arc(
                    format!("wrap{i}"),
                    c,
                    r,
                    p.at(0.0),
                    p.at(p.length()),
                    match p {
                        Piece::Arc { ccw, .. } => *ccw,
                        _ => true,
                    },
                ),
            })
            .collect()
    }
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross2(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// 中心 `c` と半径 `r` の円を順に巻く経路。3 つ以上は中心が凸に並ぶこと。`crossed` は 2 つの時だけで、
/// 2 つ目の車に逆に巻き付く(内の共通接線)。
pub fn belt_path(wheels: &[(P2, f64)], crossed: bool) -> Result<BeltPath, String> {
    let n = wheels.len();
    if n < 2 {
        return Err("車を 2 つ以上選んでください".into());
    }
    if crossed && n != 2 {
        return Err("十字掛けは 2 つの車の時だけ選べます".into());
    }
    if wheels.iter().any(|(_, r)| !r.is_finite() || *r <= 0.0) {
        return Err("車のピッチ円の半径が 0 です".into());
    }
    // 中心の並びの向き(3 つ以上)。時計回りに並んでいれば、経路も時計回りにたどる
    let mut turn = 1.0;
    if n >= 3 {
        let area: f64 = (0..n)
            .map(|i| cross2(wheels[i].0, wheels[(i + 1) % n].0))
            .sum();
        turn = area.signum();
        for i in 0..n {
            let (a, b, c) = (wheels[i].0, wheels[(i + 1) % n].0, wheels[(i + 2) % n].0);
            if cross2(sub(b, a), sub(c, b)) * turn <= 1e-9 {
                return Err(format!(
                    "車の中心が凸に並んでいません({} つ目の車で内へ曲がります)。外から巻き付く順に、凸に並べてください",
                    (i + 1) % n + 1
                ));
            }
        }
    }
    // 巻き付く向き(経路の平面で反時計回りなら正)。符号つきの半径にする
    let ccw: Vec<bool> = (0..n)
        .map(|i| (turn > 0.0) != (crossed && i == 1))
        .collect();
    let rho: Vec<f64> = (0..n)
        .map(|i| wheels[i].1 * if ccw[i] { 1.0 } else { -1.0 })
        .collect();
    // 車 i から次の車への接線の、i の上の点と次の車の上の点
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let (ci, cj) = (wheels[i].0, wheels[j].0);
        let v = sub(cj, ci);
        let dist = v[0].hypot(v[1]);
        let s = (rho[i] - rho[j]) / dist;
        if !dist.is_finite() || dist <= 0.0 || s.abs() >= 1.0 {
            return Err(if crossed {
                format!(
                    "十字掛けは 2 つの車のピッチ円が離れていないと掛けられません(軸の間 {dist:.3} mm、半径の和 {:.3} mm)",
                    wheels[0].1 + wheels[1].1
                )
            } else {
                format!(
                    "{} つ目と {} つ目の車のピッチ円が重なっています(軸の間 {dist:.3} mm)",
                    i + 1,
                    j + 1
                )
            });
        }
        let d = [v[0] / dist, v[1] / dist];
        // 進む向きの右。時計回りに巻く車は半径が負なので、点は左に来る
        let e = [d[1], -d[0]];
        let cg = (1.0 - s * s).sqrt();
        let m = [e[0] * cg + d[0] * s, e[1] * cg + d[1] * s];
        let pi = [ci[0] + rho[i] * m[0], ci[1] + rho[i] * m[1]];
        let pj = [cj[0] + rho[j] * m[0], cj[1] + rho[j] * m[1]];
        tangents.push((pi, pj));
    }
    let mut pieces = Vec::with_capacity(2 * n);
    let mut wraps = vec![0.0; n];
    let mut total = 0.0;
    for i in 0..n {
        let (a, b) = tangents[i];
        pieces.push(Piece::Line { a, b });
        total += pieces.last().unwrap().length();
        // 次の車に巻き付く円弧: 着いた点から、次の接線の出る点まで
        let j = (i + 1) % n;
        let (c, r) = wheels[j];
        let out = tangents[j].0;
        let from = (b[1] - c[1]).atan2(b[0] - c[0]);
        let to = (out[1] - c[1]).atan2(out[0] - c[0]);
        let sweep = if ccw[j] { to - from } else { from - to }.rem_euclid(TAU);
        wraps[j] = sweep;
        let p = Piece::Arc {
            c,
            r,
            from,
            sweep,
            ccw: ccw[j],
        };
        total += p.length();
        if sweep > 1e-9 {
            pieces.push(p);
        }
    }
    Ok(BeltPath {
        pieces,
        length: total,
        wraps,
        ccw,
    })
}

/// 2 つの車の経路の長さ(開き掛けと十字掛けの厳密な式)。軸の間 `c`、半径 `r1`・`r2`。
pub fn two_wheel_length(c: f64, r1: f64, r2: f64, crossed: bool) -> f64 {
    if crossed {
        let s = r1 + r2;
        2.0 * (c * c - s * s).sqrt() + s * (PI + 2.0 * (s / c).asin())
    } else {
        let d = r1 - r2;
        2.0 * (c * c - d * d).sqrt() + PI * (r1 + r2) + 2.0 * d * (d / c).asin()
    }
}

/// 経路の長さが `want` になる軸の間(2 つの車)。長さは軸の間とともに増えるので二分法で解く。
pub fn center_for_length(want: f64, r1: f64, r2: f64, crossed: bool) -> Option<f64> {
    let mut lo = if crossed { r1 + r2 } else { (r1 - r2).abs() } + 1e-9;
    if two_wheel_length(lo, r1, r2, crossed) > want {
        return None;
    }
    let mut hi = lo.max(1.0);
    while two_wheel_length(hi, r1, r2, crossed) < want {
        hi *= 2.0;
        if hi > 1e9 {
            return None;
        }
    }
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if two_wheel_length(mid, r1, r2, crossed) < want {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some((lo + hi) / 2.0)
}

/// 長さ `length` の経路に掛ける鎖の環の数(一番近い偶数。4 以上)。
pub fn chain_links(length: f64, pitch: f64) -> u32 {
    let n = (length / pitch / 2.0).round() as u32 * 2;
    n.max(4)
}

/// 鎖の形の寸法(mm)。ピッチ・ローラーの径・内幅は呼びの表、プレートは比で決める簡略な形。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChainShape {
    pub pitch: f64,
    pub roller: f64,
    pub inner_width: f64,
    /// 内のプレートの高さ(外のプレートは少し高い)
    pub plate_height: f64,
    pub plate_thickness: f64,
}

impl ChainShape {
    /// 鎖のピッチ `pitch` の寸法。呼びの表に無いピッチは、ローラーと内幅をピッチの 0.625 倍にする。
    pub fn from_pitch(pitch: f64) -> (ChainShape, bool) {
        let table = ChainSize::CHOICES
            .iter()
            .filter_map(|(k, _)| serde_json::from_value::<ChainSize>(serde_json::json!(k)).ok())
            .filter_map(ChainSize::dimensions)
            .find(|c| (c.pitch - pitch).abs() < 1e-6);
        let (roller, inner_width, found) = match table {
            Some(c) => (c.roller, c.inner_width, true),
            None => (0.625 * pitch, 0.625 * pitch, false),
        };
        (
            ChainShape {
                pitch,
                roller,
                inner_width,
                plate_height: 0.82 * pitch,
                plate_thickness: 0.12 * pitch,
            },
            found,
        )
    }
}

/// 2 点 `a`・`b` を両端の円で囲む長丸(プレートの外形)。
fn stadium(name: &str, a: P2, b: P2, r: f64) -> Region {
    let v = sub(b, a);
    let l = v[0].hypot(v[1]);
    let d = [v[0] / l, v[1] / l];
    let nrm = [-d[1] * r, d[0] * r];
    let p = |c: P2, s: f64| [c[0] + s * nrm[0], c[1] + s * nrm[1]];
    let (a1, a2, b1, b2) = (p(a, -1.0), p(a, 1.0), p(b, -1.0), p(b, 1.0));
    Region {
        outer: ProfileLoop {
            edges: vec![
                edge(format!("{name}:s0"), Segment::Line { a: a1, b: b1 }, a1),
                arc(format!("{name}:e1"), b, r, b1, b2, true),
                edge(format!("{name}:s1"), Segment::Line { a: b2, b: a2 }, b2),
                arc(format!("{name}:e0"), a, r, a2, a1, true),
            ],
        },
        holes: Vec::new(),
    }
}

fn circle(name: &str, c: P2, r: f64) -> Region {
    Region {
        outer: ProfileLoop {
            edges: vec![edge(
                name,
                Segment::Circle {
                    center: c,
                    radius: r,
                },
                c,
            )],
        },
        holes: Vec::new(),
    }
}

/// 環ごとのボディにした鎖の環 `i` の形。偶数は内の環(内のプレートと両端のローラー)、奇数は外の環
/// (外のプレートと、ローラーの中を通る両端のピン)。環どうしは重ねず、外のプレートは内のプレートの外に置く。
pub fn link_recipe(plane: Plane, points: &[P2], shape: &ChainShape, i: usize) -> Recipe {
    let n = points.len();
    let s = shape;
    let h = s.inner_width / 2.0;
    let t = s.plate_thickness;
    let (a, b) = (points[i], points[(i + 1) % n]);
    let extrude = |regions: Vec<Region>, from: f64, to: f64| Recipe::Extrude {
        operation: Operation::New,
        profile: Profile { plane, regions },
        from,
        to,
        through: false,
        stop: None,
        taper: 0.0,
    };
    let ends = |r: f64, tag: &str| {
        vec![
            circle(&format!("{tag}{i}a"), a, r),
            circle(&format!("{tag}{i}b"), b, r),
        ]
    };
    let parts = if i.is_multiple_of(2) {
        let plate = || vec![stadium(&format!("plate{i}"), a, b, s.plate_height / 2.0)];
        vec![
            extrude(ends(s.roller / 2.0, "roller"), -(h + t / 2.0), h + t / 2.0),
            extrude(plate(), h, h + t),
            extrude(plate(), -(h + t), -h),
        ]
    } else {
        let (lo, hi) = (h + 1.05 * t, h + 2.05 * t);
        let plate = || vec![stadium(&format!("plate{i}"), a, b, 0.45 * s.pitch)];
        vec![
            extrude(
                ends(s.roller / 4.0, "pin"),
                -(lo + hi) / 2.0,
                (lo + hi) / 2.0,
            ),
            extrude(plate(), lo, hi),
            extrude(plate(), -hi, -lo),
        ]
    };
    Recipe::Many { parts }
}

/// ベルトとロープの断面(経路の始まりの点で、`out` は経路から外への向き、平面の法線が軸の向き)。
pub fn section(kind: BeltKind, at: P3, out: P3, axis: P3, size: SectionSize) -> Profile {
    let plane = Plane {
        origin: at,
        x_axis: out,
        y_axis: axis,
    };
    let poly = |pts: &[P2]| Region {
        outer: ProfileLoop {
            edges: (0..pts.len())
                .map(|i| {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    edge(format!("side{i}"), Segment::Line { a, b }, a)
                })
                .collect(),
        },
        holes: Vec::new(),
    };
    let region = match (kind, size) {
        (BeltKind::Rope, SectionSize::Rope { diameter }) => {
            circle("rope", [0.0, 0.0], diameter / 2.0)
        }
        (
            BeltKind::VBelt,
            SectionSize::V {
                top,
                bottom,
                top_at,
                height,
            },
        ) => poly(&[
            [top_at - height, -bottom / 2.0],
            [top_at, -top / 2.0],
            [top_at, top / 2.0],
            [top_at - height, bottom / 2.0],
        ]),
        (
            _,
            SectionSize::Flat {
                width,
                thickness,
                centered,
            },
        ) => {
            let lo = if centered { -thickness / 2.0 } else { 0.0 };
            poly(&[
                [lo, -width / 2.0],
                [lo + thickness, -width / 2.0],
                [lo + thickness, width / 2.0],
                [lo, width / 2.0],
            ])
        }
        _ => circle("rope", [0.0, 0.0], 1.0),
    };
    Profile {
        plane,
        regions: vec![region],
    }
}

/// 断面の寸法(mm)。V の `top_at` は経路(ピッチ線)から上の面までの高さ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SectionSize {
    Flat {
        width: f64,
        thickness: f64,
        centered: bool,
    },
    V {
        top: f64,
        bottom: f64,
        top_at: f64,
        height: f64,
    },
    Rope {
        diameter: f64,
    },
}

/// V ベルトの断面: 型の上の幅と高さ(A 12.5 × 9、B 16.5 × 11)と、溝の角(小さい方の車の径で決まる)。
/// ピッチ線の幅が溝のピッチの位置の幅に合う高さに置く。
pub fn v_size(section: VSection, small_diameter: f64) -> SectionSize {
    let (top, height) = match section {
        VSection::A => (12.5, 9.0),
        VSection::B => (16.5, 11.0),
    };
    let g = section.dimensions(small_diameter);
    let t = (g.angle / 2.0).tan();
    SectionSize::V {
        top,
        bottom: top - 2.0 * height * t,
        top_at: (top - g.pitch_width) / (2.0 * t),
        height,
    }
}

/// 掛けた車の種類から巻き掛けの種類を決める(どれも同じ種類の車であること)。
pub fn kind_of(kinds: &[GearKind]) -> Result<BeltKind, String> {
    let first = kinds[0];
    if let Some(other) = kinds.iter().find(|k| **k != first) {
        return Err(format!(
            "「{}」と「{}」は同じ巻き掛けに掛けられません(同じ種類の車を選んでください)",
            first.label(),
            other.label()
        ));
    }
    match first {
        GearKind::Sprocket => Ok(BeltKind::Chain),
        GearKind::FlatPulley => Ok(BeltKind::FlatBelt),
        GearKind::VPulley => Ok(BeltKind::VBelt),
        GearKind::RopeSheave => Ok(BeltKind::Rope),
        other => Err(format!(
            "「{}」には巻き掛けを掛けられません(鎖車・平ベルト車・V ベルト車・ロープ車を選んでください)",
            other.label()
        )),
    }
}

/// 車の歯の幅の真ん中の点(ピッチ円の平面の上の中心)。
fn middle(s: &GearSpec) -> P3 {
    let w = s.face_width.unwrap_or(0.0) / 2.0;
    k::add(s.axis.origin, k::scale(k::normalize(s.axis.direction), w))
}

/// 車の諸元から、経路の平面(1 つ目の車の真ん中の平面)と平面の上の中心を決める。軸が平行で、ピッチ円が
/// 同じ平面にあるかを確かめる。
pub fn wheel_plane(specs: &[GearSpec]) -> Result<(Plane, Vec<P2>), String> {
    let s0 = &specs[0];
    let n = k::normalize(s0.axis.direction);
    let x = k::normalize(s0.axis.reference);
    let plane = Plane {
        origin: middle(s0),
        x_axis: x,
        y_axis: k::cross(n, x),
    };
    let mut centers = Vec::with_capacity(specs.len());
    for (i, s) in specs.iter().enumerate() {
        let d = k::normalize(s.axis.direction);
        let tilt = k::dot(k::cross(n, d), k::cross(n, d)).sqrt();
        if tilt > FLAT {
            return Err(format!(
                "{} つ目の車の軸が 1 つ目の車の軸と平行ではありません(軸の間の角 {:.3} deg)",
                i + 1,
                tilt.asin().to_degrees()
            ));
        }
        let v = k::sub(middle(s), plane.origin);
        let off = k::dot(v, n);
        if off.abs() > ON_PLANE {
            return Err(format!(
                "{} つ目の車のピッチ円が 1 つ目の車のピッチ円と同じ平面にありません(軸の向きに {off:+.3} mm ずれています。歯の幅の真ん中をそろえてください)",
                i + 1
            ));
        }
        centers.push([k::dot(v, plane.x_axis), k::dot(v, plane.y_axis)]);
    }
    Ok((plane, centers))
}

/// 鎖の環の点: 経路の上に等しい間隔で `links` 個。
pub fn link_points(path: &BeltPath, links: u32) -> Vec<P2> {
    let step = path.length / links as f64;
    (0..links).map(|i| path.at(step * i as f64)).collect()
}

impl Feature for Belt {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        if self.wheels.len() < 2 {
            return Err(EvalError::InvalidData(
                "車のボディを 2 つ以上選んでください".into(),
            ));
        }
        let mut v: Vec<InputRef> = self
            .wheels
            .iter()
            .map(|w| output(*w, GEAR_OUTPUT))
            .collect();
        for i in expr_refs(self)? {
            if !v.contains(&i) {
                v.push(i);
            }
        }
        Ok(v)
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let bad = |m: String| EvalError::InvalidData(m);
        let mut specs = Vec::with_capacity(self.wheels.len());
        for w in &self.wheels {
            let spec = GearSpec::from_value(ctx.output(*w, GEAR_OUTPUT)?).ok_or_else(|| {
                bad(format!(
                    "{w} は車のボディではありません(鎖車・ベルト車・ロープ車のボディを選んでください)"
                ))
            })?;
            specs.push(spec);
        }
        let kind = kind_of(&specs.iter().map(|s| s.kind).collect::<Vec<_>>()).map_err(bad)?;
        if self.crossed && kind == BeltKind::Chain {
            return Err(bad("鎖は十字掛けにできません(ベルトとロープだけ)".into()));
        }
        let (plane, centers) = wheel_plane(&specs).map_err(bad)?;
        let wheels: Vec<(P2, f64)> = centers
            .iter()
            .zip(&specs)
            .map(|(c, s)| (*c, s.pitch_radius))
            .collect();
        let path = belt_path(&wheels, self.crossed).map_err(bad)?;
        let mut warnings = Vec::new();
        // 小さい車の巻き付きの角
        let small = (0..specs.len())
            .min_by(|a, b| specs[*a].pitch_radius.total_cmp(&specs[*b].pitch_radius))
            .unwrap_or(0);
        if path.wraps[small].to_degrees() < MIN_WRAP_DEG {
            warnings.push(format!(
                "小さい車({} つ目)の巻き付きの角が {:.1} deg です({MIN_WRAP_DEG:.0} deg 未満は滑りやすく、鎖は歯から外れやすくなります)",
                small + 1,
                path.wraps[small].to_degrees()
            ));
        }
        let n = plane.normal();
        let mut links = 0;
        let mut extra = Vec::new();
        let mut joined = None;
        let recipe = if kind == BeltKind::Chain {
            let pitch = specs[0].chain_pitch.unwrap_or(0.0);
            if let Some((i, s)) = specs
                .iter()
                .enumerate()
                .find(|(_, s)| (s.chain_pitch.unwrap_or(0.0) - pitch).abs() > 1e-9)
            {
                return Err(bad(format!(
                    "鎖のピッチが違います(1 つ目 {pitch:.3} mm、{} つ目 {:.3} mm)。同じ鎖の鎖車にしてください",
                    i + 1,
                    s.chain_pitch.unwrap_or(0.0)
                )));
            }
            if pitch.is_nan() || pitch <= 0.0 {
                return Err(bad("鎖車の鎖のピッチがありません".into()));
            }
            let (shape, found) = ChainShape::from_pitch(pitch);
            if !found {
                warnings.push(format!(
                    "鎖のピッチ {pitch:.3} mm は呼びの表に無いので、ローラーの径と内幅をピッチの 0.625 倍にしました"
                ));
            }
            links = chain_links(path.length, pitch);
            let need = links as f64 * pitch;
            let fit = if wheels.len() == 2 {
                let c = {
                    let v = sub(wheels[1].0, wheels[0].0);
                    v[0].hypot(v[1])
                };
                center_for_length(need, wheels[0].1, wheels[1].1, false)
                    .map(|want| format!("{links} 環に合う軸の間は今から {:+.3} mm", want - c))
            } else {
                None
            };
            warnings.push(format!(
                "鎖は {links} 環です(経路の長さ {:.3} mm はピッチの {:.2} 倍)。{}",
                path.length,
                path.length / pitch,
                fit.unwrap_or_else(|| format!(
                    "{links} 環に合わせるには経路の長さを {:+.3} mm 変えてください",
                    need - path.length
                ))
            ));
            let points = link_points(&path, links);
            if self.separate {
                for i in 1..points.len() {
                    let h = kmb_cad::apply_recipe(
                        ctx,
                        &link_recipe(plane, &points, &shape, i),
                        None,
                        &format!("{}.{i}", kmb_cad::tag(ctx)),
                    )?;
                    extra.push((link_slot(i + 1), kmb_core::Value::Shape(h)));
                }
                extra.push((
                    LINKS_OUTPUT.to_string(),
                    kmb_core::Value::Scalar(kmb_core::Quantity::scalar(links as f64)),
                ));
                link_recipe(plane, &points, &shape, 0)
            } else {
                // 1 つのボディ: 環ごとの形を作り、隣どうしを組にして合わせる(大きくなった形に小さな形を
                // 1 つずつ足すより、合わせる回数あたりの形が小さく速い)
                let tag = kmb_cad::tag(ctx);
                let mut shapes = (0..points.len())
                    .map(|i| {
                        kmb_cad::apply_recipe(
                            ctx,
                            &link_recipe(plane, &points, &shape, i),
                            None,
                            &format!("{tag}.{i}"),
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                while shapes.len() > 1 {
                    let mut next = Vec::with_capacity(shapes.len().div_ceil(2));
                    for pair in shapes.chunks(2) {
                        next.push(match pair {
                            [a, b] => ctx
                                .kernel()
                                .boolean(kmb_core::BooleanOp::Union, *a, *b)
                                .map_err(kmb_cad::kernel_err)?,
                            [a] => *a,
                            _ => unreachable!(),
                        });
                    }
                    shapes = next;
                }
                joined = Some(shapes[0]);
                Recipe::Many {
                    parts: (0..points.len())
                        .flat_map(|i| match link_recipe(plane, &points, &shape, i) {
                            Recipe::Many { parts } => parts,
                            r => vec![r],
                        })
                        .collect(),
                }
            }
        } else {
            let size = match kind {
                BeltKind::Rope => SectionSize::Rope {
                    diameter: self
                        .rope_diameter
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map_or(Ok(10.0), |s| length(ctx, s, "ロープの径"))?,
                },
                BeltKind::VBelt => v_size(self.v_section, 2.0 * specs[small].pitch_radius),
                _ => {
                    let narrow = specs
                        .iter()
                        .filter_map(|s| s.face_width)
                        .fold(f64::INFINITY, f64::min);
                    SectionSize::Flat {
                        width: self
                            .belt_width
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map_or(
                                Ok(if narrow.is_finite() {
                                    0.8 * narrow
                                } else {
                                    20.0
                                }),
                                |s| length(ctx, s, "ベルトの幅"),
                            )?,
                        thickness: self
                            .belt_thickness
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map_or(Ok(3.0), |s| length(ctx, s, "ベルトの厚さ"))?,
                        centered: self.crossed,
                    }
                }
            };
            let positive = match size {
                SectionSize::Flat {
                    width, thickness, ..
                } => width > 0.0 && thickness > 0.0,
                SectionSize::Rope { diameter } => diameter > 0.0,
                SectionSize::V { .. } => true,
            };
            if !positive {
                return Err(bad(
                    "ベルトの幅と厚さ、ロープの径は 0 より大きくしてください".into(),
                ));
            }
            // 経路の始まりの点(1 つ目の車を出る接線の点)で、車の中心から外への向き
            let Piece::Line { a, .. } = path.pieces[0] else {
                return Err(bad("経路が接線から始まりません".into()));
            };
            let c = wheels[0].0;
            let r = sub(a, c);
            let l = r[0].hypot(r[1]);
            let out = k::add(
                k::scale(plane.x_axis, r[0] / l),
                k::scale(plane.y_axis, r[1] / l),
            );
            Recipe::Sweep {
                operation: Operation::New,
                profile: section(kind, plane.to_world(a), out, n, size),
                path: PlanarPath {
                    plane,
                    edges: path.edges(),
                },
                twist: 0.0,
                scale: 1.0,
            }
        };
        if self.separate && kind != BeltKind::Chain {
            warnings.push("環ごとのボディは鎖だけで使います".into());
        }
        let mut out = match joined {
            Some(body) => Outputs::from([
                ("body".to_string(), kmb_core::Value::Shape(body)),
                ("recipe".to_string(), recipe.to_value()),
            ]),
            None => finish(ctx, recipe, None)?,
        };
        out.extend(extra);
        let drive = BeltDrive {
            kind,
            wheels: self
                .wheels
                .iter()
                .zip(&specs)
                .enumerate()
                .map(|(i, (w, s))| BeltWheel {
                    feature: w.0,
                    spec: s.clone(),
                    // 経路の平面の向きで反時計回りなら、車の軸がそれと同じ向きの時に右ねじの向き
                    forward: path.ccw[i] == (k::dot(k::normalize(s.axis.direction), n) > 0.0),
                    wrap_angle: path.wraps[i],
                })
                .collect(),
            crossed: self.crossed,
            length: path.length,
            links,
            path: Some(path.drive_path(plane)),
        };
        out.insert(BELT_DRIVE_OUTPUT.to_string(), drive.to_value());
        kmb_core::add_warnings(&mut out, warnings);
        Ok(out)
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        rename(self, old, new)
    }
}

/// 環ごとのボディにした鎖の、環 `index`(1 から数える環の番号。2 から)のボディ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeltLink {
    pub of: FeatureId,
    pub index: usize,
}

impl Feature for BeltLink {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        Ok(vec![output(self.of, &link_slot(self.index))])
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        match ctx.output(self.of, &link_slot(self.index)) {
            Ok(kmb_core::Value::Shape(h)) => {
                Ok([("body".to_string(), kmb_core::Value::Shape(*h))].into())
            }
            _ => Err(EvalError::InvalidData(format!(
                "鎖の環 {} はもうありません(環の数が減ったか、環ごとのボディを外しました)。この機能を消してください",
                self.index
            ))),
        }
    }
}

/// 巻き掛けの種類を登録する。
pub fn register(reg: &mut Registry) {
    use kmb_core::{Field, RefKind};
    reg.register_described(
        kmb_cad::solid(BELT, "巻き掛け")
            .icon("mechanism")
            .hint("鎖車・ベルト車・ロープ車に、鎖・ベルト・ロープを掛けた形を作る。掛ける順に車のボディを選ぶ")
            .aliases("まきかけ 巻き掛け くさり 鎖 べると ベルト ろーぷ ロープ chain belt rope")
            .field(
                Field::pick("wheels", "車", &[RefKind::Body], 2, None)
                    .help("掛ける順に、鎖車・ベルト車・ロープ車のボディを 2 つ以上選ぶ。3 つ以上は中心が凸に並ぶ順にする"),
            )
            .field(Field::bool("crossed", "十字掛け").help(
                "2 つの車のベルトとロープだけ。2 つの車が逆の向きに回る",
            ))
            .field(Field::bool("separate", "環ごとのボディ").help(
                "鎖用。1 つ目の環をこの機能のボディにし、右クリックの「鎖の環を別のボディに分ける」で残りの環をボディにする",
            ))
            .field(
                Field::opt_expr("belt_width", "ベルトの幅")
                    .length()
                    .help("平ベルト用。空なら細い方の車の幅の 0.8 倍"),
            )
            .field(
                Field::opt_expr("belt_thickness", "ベルトの厚さ")
                    .length()
                    .help("平ベルト用。空なら 3 mm"),
            )
            .field(
                Field::choice("v_section", "V ベルトの型", &[("A", "A"), ("B", "B")])
                    .help("V ベルト用。V ベルト車の溝の型に合わせる"),
            )
            .field(
                Field::opt_expr("rope_diameter", "ロープの径")
                    .length()
                    .help("ロープ用。空なら 10 mm。ロープ車のロープの径に合わせる"),
            ),
        |d| {
            let b: Belt = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(b))
        },
    );
    reg.register_described(
        kmb_cad::solid(BELT_LINK, "鎖の環")
            .icon("mechanism")
            .hint("環ごとのボディにした鎖の、2 つ目からの環のボディ")
            .field(Field::output("of", "鎖", BELT_DRIVE_OUTPUT))
            .field(Field::integer("index", "環の番号").unitless()),
        |d| {
            let b: BeltLink = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(b))
        },
    );
}

/// 操作「巻き掛け」の ID(機能 [`BELT`] を足す)。
pub const BELT_ADD: &str = "mech.belt";

/// 巻き掛けを掛けられる車(鎖車・ベルト車・ロープ車)のボディの機能(タイムラインの順)。
fn wheel_bodies(cx: &kmb_core::Context<'_>) -> Vec<FeatureId> {
    cx.data
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .filter(|f| matches!(cx.output(f.id, "body"), Some(kmb_core::Value::Shape(_))))
        .filter(|f| {
            cx.output(f.id, GEAR_OUTPUT)
                .and_then(GearSpec::from_value)
                .is_some_and(|s| kind_of(&[s.kind]).is_ok())
        })
        .map(|f| f.id)
        .collect()
}

/// 巻き掛けを足す。引数 `wheels`(掛ける順の車のボディの機能。省くと最後の 2 つの車)と `crossed`。
fn add_belt(cx: &kmb_core::Context<'_>) -> Result<kmb_core::Outcome, kmb_core::Problem> {
    let wheels: Vec<u64> = match cx.arg("wheels").and_then(|v| v.as_array()) {
        Some(list) => list
            .iter()
            .map(|v| v.as_u64().ok_or("車(wheels)は機能の番号で並べてください"))
            .collect::<Result<_, _>>()?,
        None => {
            let all = wheel_bodies(cx);
            all.iter().rev().take(2).rev().map(|f| f.0).collect()
        }
    };
    if wheels.len() < 2 {
        return Err("鎖車・ベルト車・ロープ車のボディが 2 つ以上いります".into());
    }
    let crossed = cx.arg("crossed").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut data = serde_json::json!({"wheels": wheels});
    if crossed {
        data["crossed"] = serde_json::json!(true);
    }
    Ok(kmb_core::Outcome::Change {
        label: "巻き掛けを追加".into(),
        edits: vec![kmb_core::Edit::Insert {
            type_id: BELT.into(),
            name: format!("巻き掛け{}", cx.count_of(BELT) + 1),
            data,
        }],
    })
}

/// 操作「鎖の環を別のボディに分ける」の ID。
pub const SPLIT_LINKS: &str = "mech.belt_split_links";

/// 選んでいる鎖(環ごとのボディの印つき)の、まだボディになっていない環に、環のボディの機能を 1 つずつ
/// 足す。環の数が増えた後にもう一度使うと、増えた環も分ける。
pub struct BeltCommands;

/// 選んでいる機能が巻き掛けなら、その番号と、環ごとのボディの印。
fn selected_belt(cx: &kmb_core::Context<'_>) -> Option<(FeatureId, bool)> {
    let id = cx.selected?;
    let e = cx.data.feature(id).filter(|e| e.type_id == BELT)?;
    Some((
        id,
        e.data.get("separate").and_then(|v| v.as_bool()) == Some(true),
    ))
}

fn split_links(cx: &kmb_core::Context<'_>) -> Result<kmb_core::Outcome, kmb_core::Problem> {
    let (id, separate) = selected_belt(cx).ok_or("巻き掛けを選んでいません")?;
    if !separate {
        return Err("先に欄「環ごとのボディ」を入れてください".into());
    }
    let links = match cx.report.feature(id) {
        Some(kmb_core::FeatureStatus::Ok { outputs, .. }) => match outputs.get(LINKS_OUTPUT) {
            Some(kmb_core::Value::Scalar(q)) => q.value as usize,
            _ => return Err("鎖の環の数がありません(鎖の巻き掛けで使います)".into()),
        },
        _ => return Err("巻き掛けが計算できていません。先に誤りを直してください".into()),
    };
    let taken: Vec<usize> = cx
        .data
        .features
        .iter()
        .filter(|f| f.type_id == BELT_LINK)
        .filter_map(|f| serde_json::from_value::<BeltLink>(f.data.clone()).ok())
        .filter(|l| l.of == id)
        .map(|l| l.index)
        .collect();
    let missing: Vec<usize> = (2..=links).filter(|i| !taken.contains(i)).collect();
    if missing.is_empty() {
        return Err("環はもう全部別のボディです".into());
    }
    let n = cx.count_of(BELT_LINK);
    let edits = missing
        .into_iter()
        .enumerate()
        .map(|(k, index)| kmb_core::Edit::Insert {
            type_id: BELT_LINK.into(),
            name: format!("鎖の環{}", n + k + 1),
            data: serde_json::json!({"of": id.0, "index": index}),
        })
        .collect();
    Ok(kmb_core::Outcome::Change {
        label: "鎖の環を別のボディに分ける".into(),
        edits,
    })
}

impl kmb_core::Extension for BeltCommands {
    fn actions(&self, cx: &kmb_core::Context<'_>) -> Vec<kmb_core::Action> {
        use kmb_core::{Action, Place};
        let belt = selected_belt(cx);
        vec![
            Action::new(BELT_ADD, "巻き掛け", "cad")
                .replaces(BELT)
                .args([
                    kmb_core::Arg::list(
                        "wheels",
                        "掛ける順の車のボディの機能の番号の並び(省くと最後の 2 つの鎖車・ベルト車・ロープ車)",
                    ),
                    kmb_core::Arg::flag("crossed", "十字掛け(2 つの車のベルトとロープだけ)")
                        .default(false),
                ])
                .menu("作成")
                .icon("mechanism")
                .aliases("まきかけ 巻き掛け くさり 鎖 べると ベルト ろーぷ ロープ chain belt rope")
                .hint("鎖車・ベルト車・ロープ車に、鎖・ベルト・ロープを掛けた形を作る。最後の 2 つの車に掛けて始め、欄「車」で掛ける車と順を直す")
                .at(&[Place::Menu])
                .disabled_if(
                    (wheel_bodies(cx).len() < 2)
                        .then_some("鎖車・ベルト車・ロープ車のボディが 2 つ以上いります"),
                ),
            Action::new(SPLIT_LINKS, "鎖の環を別のボディに分ける", "cad")
                .icon("mechanism")
                .aliases("くさり 鎖 わ 環 わける 分ける ぼでぃ ボディ chain links separate bodies")
                .hint("選んでいる鎖の巻き掛け(「環ごとのボディ」を入れた物)の 2 つ目からの環を、1 つずつ別のボディにする。環が増えた後にもう一度使うと、増えた環も分ける")
                // 右クリックの一覧だけに出す(場所が空だと帯の「その他」に並ぶ)
                .at(&[Place::FeatureMenu])
                .disabled_if(match belt {
                    None => Some("巻き掛けを選んでから使う"),
                    Some((_, false)) => Some("先に欄「環ごとのボディ」を入れる"),
                    Some(_) => None,
                }),
        ]
    }

    fn run(
        &self,
        id: &str,
        cx: &kmb_core::Context<'_>,
    ) -> Option<Result<kmb_core::Outcome, kmb_core::Problem>> {
        match id {
            BELT_ADD => Some(add_belt(cx)),
            SPLIT_LINKS => Some(split_links(cx)),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "wrap_tests.rs"]
mod tests;
