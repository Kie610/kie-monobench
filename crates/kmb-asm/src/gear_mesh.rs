//! 歯車をかみ合わせる。2 つの歯車のボディの諸元([`GearSpec`]、出力 `gear`)を読み、かみ合う組かを
//! 確かめ、2 つを動かすジョイントの動きを歯数の比で結び、2 つ目の歯車の回す角と中心をかみ合う位置に直す。
//!
//! 確かめること: モジュール(はすばは歯直角)と圧力角が同じ、はすばは同じねじれ角で、外歯どうしは右と左が
//! 逆(内歯と外歯は同じ向き)、軸が平行。組は外歯と外歯・外歯と内歯・外歯とラック・鎖車と鎖車(同じ鎖の
//! ピッチ)だけ。軸の間は理論の値(外歯 r₁ + r₂、内歯 r₂ − r₁。ピッチ円の半径なので、はすばは軸直角の
//! モジュールで決まる)と比べ、ずれれば注意に出す。鎖車は鎖で結ぶので軸の間を問わず、位置も直さない。
//!
//! 比: 後ろのジョイント(タイムラインの順)が前のジョイントに連動する([`crate::motion_link`] と同じ欄)。
//! 前の歯車が 1 回り(360 deg)で、後ろの歯車は z前 / z後 回り。ラックはピニオン 1 回りで π m z 進む。
//! 外歯どうしは逆の向き、内歯と鎖は同じ向きに回る(ジョイントの軸の向きも掛けて反転を決める)。
//!
//! 位置: 2 つ目の歯車の回す角(輪郭の `phase`)を式で決める(形を回して試さない)。かみ合う点の向きを
//! 両方の歯車の角で ψ₁・ψ₂、1 つ目の歯の中心を t₁ とすると、1 つ目を t₁ − ψ₁ だけ戻して歯をかみ合う点に
//! 置いた時に、2 つ目の歯溝がかみ合う点に来る角にする。外歯どうしは
//! θ₂ = φ + π + π/z₂ − (z₁/z₂)(θ₁ − φ)(φ は 1 つ目から 2 つ目の中心への向き)。内歯車とのかみ合う点は
//! 内歯車の中心から外歯車の中心への向きにあり、2 つは同じ向きに回る。ラックは歯の並びの向きに動かして
//! 歯溝を合わせる。
//! 2 つ目の中心が数で決まっていれば、今の向きのまま理論の軸の間へ動かし(回転のジョイントの軸も一緒に
//! 動かす)、式やスケッチの点で決まっていれば動かさず、ずれを注意に出す。
//!
//! 巻き掛けでつなぐ([`BELT_LINK`]): 鎖・ベルト・ロープの巻き掛けの諸元([`BeltDrive`]、出力 `belt_drive`)
//! から掛けた車を探し、車を回すジョイントのうちタイムラインで一番前のものに、ほかを連動させる。比は
//! ピッチ円の径の比(鎖車は歯数の比)、向きは同じ(十字掛けの車は逆)。

use crate::anim::drives;
use crate::joint::{DriveBy, JOINT, Joint, JointKind};
use kmb_core::kernel::{self as k, P3};
use kmb_core::{
    Context, Edit, FeatureId, Gesture, Handle, HandleChoice, InputRef, Outcome, ParamStatus,
    Payload, Problem, ProblemKind, Value, body_root,
};
use kmb_interchange::gear::{BELT_DRIVE_OUTPUT, BeltDrive, BeltWheel};
use kmb_interchange::gear::{Hand, ToothForm};
use kmb_interchange::{GEAR_OUTPUT, GearKind, GearSpec};
use serde_json::json;
use std::f64::consts::{PI, TAU};

mod worm;

/// 操作の ID。
pub const GEAR_MESH: &str = "asm.gear_mesh";

/// 同じ値とみなす差(モジュール mm・角度 rad の相対)。
const SAME: f64 = 1e-9;
/// 平行とみなす向きの差(外積の大きさ)。
const PARALLEL: f64 = 1e-6;
/// 注意に出す軸の間のずれ(mm)。
const GAP: f64 = 1e-4;
/// 内歯車と外歯車の歯数の差がこれより小さいと、歯先が当たりやすい。
const INTERNAL_MIN_DIFF: u32 = 10;

/// 文書の中の歯車 1 つ(ボディの機能と、その諸元)。
#[derive(Debug, Clone)]
pub struct MeshGear {
    /// 諸元を出した機能(歯車のボディ)
    pub feature: FeatureId,
    /// ボディの最初の機能
    pub root: FeatureId,
    pub name: String,
    pub spec: GearSpec,
}

/// かみ合わせの組の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pair {
    /// 外歯と外歯(逆の向きに回る)
    External,
    /// 外歯と内歯(同じ向き)。`ring` は内歯車が 1 つ目(0)か 2 つ目(1)か
    Internal { ring: usize },
    /// 外歯とラック。`rack` はラックが 1 つ目(0)か 2 つ目(1)か
    Rack { rack: usize },
    /// 鎖車と鎖車(鎖で同じ向き)
    Chain,
    /// ウォームとウォームホイール。`worm` はウォームが 1 つ目(0)か 2 つ目(1)か
    Worm { worm: usize },
    /// かさ歯車とかさ歯車(軸が円錐の頂点で交わる)
    Bevel,
    /// フェース歯車と、軸が直角のピン車か平歯車。`face` はフェース歯車が 1 つ目(0)か 2 つ目(1)か
    Face { face: usize },
}

fn found(message: String) -> Problem {
    Problem::new(ProblemKind::Found, message)
}

/// 諸元を出しているボディの機能(タイムラインの順)。
pub fn gears(cx: &Context<'_>) -> Vec<MeshGear> {
    cx.data
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .filter(|f| matches!(cx.output(f.id, "body"), Some(Value::Shape(_))))
        .filter_map(|f| {
            let spec = GearSpec::from_value(cx.output(f.id, GEAR_OUTPUT)?)?;
            Some(MeshGear {
                feature: f.id,
                root: body_root(cx.data, cx.registry, f.id),
                name: f.name.clone(),
                spec,
            })
        })
        .collect()
}

/// 候補の名前。コマンド欄の `pick 候補:名前` で選べるよう、空白を入れない。
fn choice_label(g: &MeshGear) -> String {
    format!("{}({}・{}枚)", g.name, g.spec.kind.label(), g.spec.teeth)
}

/// 手順: 歯車のボディを 2 つ選ぶ(ピッチ円・ピッチ線の候補)。
pub fn handles(cx: &Context<'_>) -> Vec<Handle> {
    let list = gears(cx);
    let step = |key: &str, text: &str| {
        let mut h = Handle::new(key, text, Gesture::Choice);
        for g in &list {
            h.choices.push(HandleChoice {
                value: json!(g.feature.0),
                label: choice_label(g),
                outline: vec![pitch_outline(&g.spec)],
                group: 0,
                sized: false,
                color: Some([230, 140, 30]),
            });
        }
        h
    };
    vec![
        step("gear", "1 つ目の歯車のピッチ円をクリック"),
        step(
            "other",
            "2 つ目の歯車のピッチ円をクリック(回す角と位置を直す方)",
        ),
    ]
}

/// ピッチ円(ラックはピッチ線)の線。
fn pitch_outline(s: &GearSpec) -> Vec<P3> {
    let (d, x, y) = frame(s);
    if s.kind == GearKind::Rack {
        let u = turned(s, s.phase);
        let len = s.circular_pitch() * s.teeth as f64;
        return vec![s.axis.origin, k::add(s.axis.origin, k::scale(u, len))];
    }
    let _ = d;
    (0..=72)
        .map(|i| {
            let a = TAU * i as f64 / 72.0;
            k::add(
                s.axis.origin,
                k::add(
                    k::scale(x, s.pitch_radius * a.cos()),
                    k::scale(y, s.pitch_radius * a.sin()),
                ),
            )
        })
        .collect()
}

/// 歯車の座標系: 軸の向き・角の基準の向き・その 90° 先。
fn frame(s: &GearSpec) -> (P3, P3, P3) {
    let d = k::normalize(s.axis.direction);
    let x = k::normalize(s.axis.reference);
    (d, x, k::cross(d, x))
}

/// 基準の向きから軸まわりに `a` 回した向き。
fn turned(s: &GearSpec, a: f64) -> P3 {
    let (_, x, y) = frame(s);
    k::add(k::scale(x, a.cos()), k::scale(y, a.sin()))
}

/// 向き `v` の、歯車の座標系での角。
fn angle_of(s: &GearSpec, v: P3) -> f64 {
    let (_, x, y) = frame(s);
    k::dot(v, y).atan2(k::dot(v, x))
}

/// `a` を `step` の倍数だけずらして [0, step) に入れる。
fn wrap(a: f64, step: f64) -> f64 {
    let r = a.rem_euclid(step);
    if (step - r).abs() < 1e-12 { 0.0 } else { r }
}

/// `a` を `step` の倍数だけずらして (−step/2, step/2] に入れる。
fn wrap_mid(a: f64, step: f64) -> f64 {
    a - step * (a / step).round()
}

/// 軸に直角な成分。
fn across(v: P3, d: P3) -> P3 {
    k::sub(v, k::scale(d, k::dot(v, d)))
}

fn len(v: P3) -> f64 {
    k::dot(v, v).sqrt()
}

fn hand_label(h: Hand) -> &'static str {
    match h {
        Hand::Right => "右",
        Hand::Left => "左",
        Hand::Both => "やまば",
    }
}

fn cycloid(s: &GearSpec) -> bool {
    s.form == ToothForm::Cycloid
}

/// サイクロイドの歯形の組: 互いの相手の歯数が合い、ピン車が相手ならピンの径が合うか。
fn check_cycloid(a: &GearSpec, b: &GearSpec) -> Result<(), Problem> {
    let pins = |s: &GearSpec| s.kind == GearKind::PinWheel;
    for (g, other) in [(a, b), (b, a)] {
        if g.kind != GearKind::External {
            continue;
        }
        if !cycloid(g) {
            return Err(found(format!(
                "歯形が合いません。{}にはサイクロイドの歯形の平歯車を組んでください",
                if pins(other) {
                    "ピン車"
                } else {
                    "サイクロイドの歯車"
                }
            )));
        }
        if g.mate_teeth != other.teeth {
            return Err(found(format!(
                "相手の歯数が合いません(歯数 {} の歯車の相手の歯数は {}、相手の{}は {})",
                g.teeth,
                g.mate_teeth,
                if pins(other) {
                    "ピンの数"
                } else {
                    "歯数"
                },
                other.teeth
            )));
        }
        match (pins(other), g.pin_diameter, other.pin_diameter) {
            (true, Some(x), Some(y)) if (x - y).abs() <= SAME * x.max(1.0) => {}
            (true, Some(x), Some(y)) => {
                return Err(found(format!(
                    "ピンの径が違います(歯車は {x:.3} mm のピン、ピン車は {y:.3} mm)"
                )));
            }
            (true, _, _) => {
                return Err(found(
                    "ピン車には「相手がピン車」にしたサイクロイドの歯車を組んでください".into(),
                ));
            }
            (false, Some(_), _) => {
                return Err(found(
                    "「相手がピン車」の歯車はピン車と組んでください".into(),
                ));
            }
            (false, None, _) => {}
        }
    }
    Ok(())
}

/// 2 つの諸元がかみ合う組かを確かめる。組の種類と注意を返す。
pub fn check(a: &GearSpec, b: &GearSpec) -> Result<(Pair, Vec<String>), Problem> {
    let mut notes = Vec::new();
    let pair = match (a.kind, b.kind) {
        (GearKind::External, GearKind::External) if cycloid(a) || cycloid(b) => {
            check_cycloid(a, b)?;
            Pair::External
        }
        (GearKind::External, GearKind::PinWheel) | (GearKind::PinWheel, GearKind::External) => {
            check_cycloid(a, b)?;
            Pair::External
        }
        (GearKind::Face, GearKind::PinWheel | GearKind::External) => Pair::Face { face: 0 },
        (GearKind::PinWheel | GearKind::External, GearKind::Face) => Pair::Face { face: 1 },
        (GearKind::External, GearKind::External) => Pair::External,
        (GearKind::External, GearKind::Internal) => Pair::Internal { ring: 1 },
        (GearKind::Internal, GearKind::External) => Pair::Internal { ring: 0 },
        (GearKind::External, GearKind::Rack) => Pair::Rack { rack: 1 },
        (GearKind::Rack, GearKind::External) => Pair::Rack { rack: 0 },
        (GearKind::Sprocket, GearKind::Sprocket) => Pair::Chain,
        (GearKind::Bevel, GearKind::Bevel) => Pair::Bevel,
        (GearKind::Worm, GearKind::WormWheel) => Pair::Worm { worm: 0 },
        (GearKind::WormWheel, GearKind::Worm) => Pair::Worm { worm: 1 },
        (x, y) => {
            return Err(found(format!(
                "「{}」と「{}」はかみ合わせられない組み合わせです(外歯と外歯・外歯と内歯・外歯とラック・鎖車と鎖車・かさ歯車とかさ歯車・ウォームとウォームホイール・サイクロイドの歯車とピン車・フェース歯車とピン車か平歯車)",
                x.label(),
                y.label()
            )));
        }
    };
    if let Pair::Worm { worm: w } = pair {
        let (worm, wheel) = if w == 0 { (a, b) } else { (b, a) };
        return Ok((pair, worm::check(worm, wheel)?));
    }
    let (da, db) = (
        k::normalize(a.axis.direction),
        k::normalize(b.axis.direction),
    );
    if pair == Pair::Bevel {
        check_bevel(a, b, da, db)?;
    }
    if let Pair::Face { .. } = pair {
        let between = k::dot(da, db).clamp(-1.0, 1.0).acos();
        if (between - PI / 2.0).abs() > PARALLEL {
            return Err(found(format!(
                "軸が直角ではありません(軸の間の角 {:.3} deg)。フェース歯車の相手は、軸をフェース歯車の面に平行に置いてください",
                between.to_degrees()
            )));
        }
        if (a.module - b.module).abs() > SAME * a.module.abs().max(1.0) {
            return Err(found(format!(
                "モジュールが違います({:.4} mm と {:.4} mm)",
                a.module, b.module
            )));
        }
        notes.push(
            "フェース歯車の組は回す角と位置を直しません(相手の軸を歯の上に置き、ピンか歯を歯溝に合わせてください)"
                .into(),
        );
        return Ok((pair, notes));
    }
    let tilt = len(k::cross(da, db));
    if pair != Pair::Bevel && tilt > PARALLEL {
        return Err(found(format!(
            "軸が平行ではありません(軸の間の角 {:.3} deg)。{}",
            tilt.asin().to_degrees(),
            if matches!(pair, Pair::Rack { .. }) {
                "ラックはピッチ線を歯車の軸に直角に置いてください"
            } else {
                "2 つの歯車を平行な平面に置いてください"
            }
        )));
    }
    if pair == Pair::Chain {
        let (pa, pb) = (a.chain_pitch.unwrap_or(0.0), b.chain_pitch.unwrap_or(0.0));
        if (pa - pb).abs() > SAME * pa.abs().max(1.0) {
            return Err(found(format!(
                "鎖のピッチが違います({pa:.3} mm と {pb:.3} mm)。同じ鎖の鎖車にしてください"
            )));
        }
        return Ok((pair, notes));
    }
    if (a.module - b.module).abs() > SAME * a.module.abs().max(1.0) {
        return Err(found(format!(
            "モジュールが違います({:.4} mm と {:.4} mm){}",
            a.module,
            b.module,
            if a.normal_module || b.normal_module {
                "。はすばは歯直角のモジュールで比べます"
            } else {
                ""
            }
        )));
    }
    if (a.pressure_angle - b.pressure_angle).abs() > SAME {
        return Err(found(format!(
            "圧力角が違います({:.3} deg と {:.3} deg)",
            a.pressure_angle.to_degrees(),
            b.pressure_angle.to_degrees()
        )));
    }
    if (a.helix_angle - b.helix_angle).abs() > SAME {
        return Err(found(format!(
            "ねじれ角が違います({:.3} deg と {:.3} deg)",
            a.helix_angle.to_degrees(),
            b.helix_angle.to_degrees()
        )));
    }
    if a.helix_angle != 0.0 {
        // 外歯どうしは右と左が逆、内歯と外歯は同じ向き(軸を逆にして置いた時も、歯すじの向きは同じ)
        let same = a.hand == b.hand;
        let want_same = matches!(pair, Pair::Internal { .. });
        if same != want_same {
            return Err(found(format!(
                "ねじれの向きが合いません({} と {})。{}",
                hand_label(a.hand),
                hand_label(b.hand),
                if want_same {
                    "内歯車と外歯車は同じ向きにしてください"
                } else {
                    "外歯どうしは右と左を逆にしてください"
                }
            )));
        }
    }
    if let Pair::Internal { ring } = pair {
        let (zr, zp) = if ring == 0 {
            (a.teeth, b.teeth)
        } else {
            (b.teeth, a.teeth)
        };
        if zr <= zp {
            return Err(found(format!(
                "内歯車の歯数 {zr} が外歯車の歯数 {zp} 以下です"
            )));
        }
        if zr - zp < INTERNAL_MIN_DIFF {
            notes.push(format!(
                "歯数の差が {} です({INTERNAL_MIN_DIFF} 未満は歯先どうしが当たることがあります)",
                zr - zp
            ));
        }
    }
    Ok((pair, notes))
}

/// かさ歯車どうし: 互いの歯数(1 つ目の相手の歯数が 2 つ目の歯数、その逆も)と軸の交わる角が
/// 諸元で合い、軸の間の角がその角になっているか。モジュールと圧力角は外歯と同じく後で比べる。
fn check_bevel(a: &GearSpec, b: &GearSpec, da: P3, db: P3) -> Result<(), Problem> {
    if a.mate_teeth != b.teeth || b.mate_teeth != a.teeth {
        return Err(found(format!(
            "相手の歯数が合いません(1 つ目は歯数 {}・相手の歯数 {}、2 つ目は歯数 {}・相手の歯数 {})。互いの相手の歯数を、もう一方の歯数にしてください",
            a.teeth, a.mate_teeth, b.teeth, b.mate_teeth
        )));
    }
    if (a.shaft_angle - b.shaft_angle).abs() > SAME {
        return Err(found(format!(
            "軸の交わる角が違います({:.3} deg と {:.3} deg)",
            a.shaft_angle.to_degrees(),
            b.shaft_angle.to_degrees()
        )));
    }
    // 諸元の軸の向きはどちらも円錐の頂点へ向く。その間の角が軸の交わる角
    let between = k::dot(da, db).clamp(-1.0, 1.0).acos();
    if (between - a.shaft_angle).abs() > PARALLEL {
        return Err(found(format!(
            "軸の間の角が {:.3} deg です(軸の交わる角 {:.3} deg にしてください。2 つの円錐の頂点が向き合うように置きます)",
            between.to_degrees(),
            a.shaft_angle.to_degrees()
        )));
    }
    Ok(())
}

/// かさ歯車のピッチ円錐の頂点(外端の中心から軸の向きへ R cos δ)。
fn apex(s: &GearSpec) -> P3 {
    k::add(
        s.axis.origin,
        k::scale(
            k::normalize(s.axis.direction),
            s.cone_distance() * s.cone_angle.cos(),
        ),
    )
}

/// 理論の軸の間(歯車どうし。ラックはピニオンのピッチ円の半径)。
fn theory(pair: Pair, a: &GearSpec, b: &GearSpec) -> f64 {
    match pair {
        Pair::External => a.pitch_radius + b.pitch_radius,
        Pair::Internal { .. } => (a.pitch_radius - b.pitch_radius).abs(),
        Pair::Rack { rack } => [a, b][1 - rack].pitch_radius,
        Pair::Chain | Pair::Bevel | Pair::Face { .. } => 0.0,
        Pair::Worm { worm: 0 } => worm::theory(a, b),
        Pair::Worm { .. } => worm::theory(b, a),
    }
}

/// ラックの歯の並びの向き `u` と歯先の向き `n`。
fn rack_dirs(r: &GearSpec) -> (P3, P3) {
    let (d, _, _) = frame(r);
    let u = turned(r, r.phase);
    (u, k::cross(d, u))
}

/// 2 つ目を合わせる位置: 2 つ目の中心(ラックは始点)の移し先と、回す角。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub origin: P3,
    pub phase: f64,
}

/// 2 つ目の歯車 `b` を、1 つ目 `a` とかみ合う所に置く中心と回す角(式で決める)。`b` の中心を
/// 動かさない時(`keep`)は、今の中心のまま回す角だけを決める。
pub fn placement(pair: Pair, a: &GearSpec, b: &GearSpec, keep: bool) -> Placement {
    let (d1, x1, _) = frame(a);
    let (d2, _, _) = frame(b);
    let s = k::dot(d1, d2).signum();
    match pair {
        Pair::External | Pair::Internal { .. } => {
            let v = k::sub(b.axis.origin, a.axis.origin);
            let flat = across(v, d1);
            let dist = len(flat);
            let u = if dist > 1e-9 {
                k::scale(flat, 1.0 / dist)
            } else {
                x1
            };
            let origin = if keep {
                b.axis.origin
            } else {
                let along = k::scale(d1, k::dot(v, d1));
                k::add(
                    a.axis.origin,
                    k::add(along, k::scale(u, theory(pair, a, b))),
                )
            };
            let flat = across(k::sub(origin, a.axis.origin), d1);
            let u = if len(flat) > 1e-9 {
                k::normalize(flat)
            } else {
                x1
            };
            // かみ合う点の向き: 外歯は 1 つ目から 2 つ目へ。内歯は内歯車の中心から外歯車の中心へ
            let (w1, w2) = match pair {
                Pair::External => (u, k::scale(u, -1.0)),
                Pair::Internal { ring: 0 } => (u, u),
                _ => (k::scale(u, -1.0), k::scale(u, -1.0)),
            };
            let (psi1, psi2) = (angle_of(a, w1), angle_of(b, w2));
            let delta = a.phase - psi1;
            let ratio = a.teeth as f64 / b.teeth as f64;
            // 1 つ目を −δ 回すと、2 つ目は(1 つ目の軸のまわりに)外歯なら +比×δ、内歯なら −比×δ 回る
            let turn = if pair == Pair::External {
                ratio * delta
            } else {
                -ratio * delta
            };
            let space = psi2 - s * turn;
            // 歯溝の中心から半ピッチ先が歯の中心(`phase` は内歯車でも歯の中心の向き)
            let phase = space + PI / b.teeth as f64;
            Placement {
                origin,
                phase: wrap(phase, b.pitch_angle()),
            }
        }
        Pair::Rack { rack } => {
            let p = PI * a.module.max(b.module);
            if rack == 1 {
                // 2 つ目がラック: ピッチ線を 1 つ目のピッチ円に接するまで寄せ、歯溝を合わせる
                let (u, n) = rack_dirs(b);
                let r = a.pitch_radius;
                let h = k::dot(k::sub(a.axis.origin, b.axis.origin), n);
                let at = k::dot(k::sub(a.axis.origin, b.axis.origin), u);
                let psi1 = angle_of(a, k::scale(n, -1.0));
                let delta = a.phase - psi1;
                let shift = if keep {
                    0.0
                } else {
                    wrap_mid(at + s * r * delta, p)
                };
                let origin = if keep {
                    b.axis.origin
                } else {
                    k::add(
                        b.axis.origin,
                        k::add(k::scale(n, h - r), k::scale(u, shift)),
                    )
                };
                Placement {
                    origin,
                    phase: b.phase,
                }
            } else {
                // 2 つ目がピニオン: ピッチ円をピッチ線に接するまで寄せ、歯をラックの歯溝に合わせる
                let (u, n) = rack_dirs(a);
                let r = b.pitch_radius;
                let h = k::dot(k::sub(b.axis.origin, a.axis.origin), n);
                let origin = if keep {
                    b.axis.origin
                } else {
                    k::sub(b.axis.origin, k::scale(n, h - r))
                };
                let at = k::dot(k::sub(origin, a.axis.origin), u);
                let e = wrap_mid(at, p);
                let psi = angle_of(b, k::scale(n, -1.0));
                Placement {
                    origin,
                    phase: wrap(psi - s * e / r, b.pitch_angle()),
                }
            }
        }
        Pair::Chain | Pair::Face { .. } => Placement {
            origin: b.axis.origin,
            phase: b.phase,
        },
        Pair::Bevel => {
            // 2 つ目の頂点を 1 つ目の頂点へ、2 つ目の輪郭の平面の中で寄せる(軸の向きのずれは残す)
            let origin = if keep {
                b.axis.origin
            } else {
                k::add(b.axis.origin, across(k::sub(apex(a), apex(b)), d2))
            };
            // かみ合う点(外端のピッチ円の接する所)は、それぞれの軸から相手の歯車の側。相手の歯車は
            // 頂点から相手の軸の逆の向きにある
            let w1 = k::normalize(across(k::scale(d2, -1.0), d1));
            let w2 = k::normalize(across(k::scale(d1, -1.0), d2));
            let (psi1, psi2) = (angle_of(a, w1), angle_of(b, w2));
            // 1 つ目を自分の軸のまわりに −δ 回すと、2 つ目は自分の軸のまわりに +比×δ 回る
            let ratio = a.teeth as f64 / b.teeth as f64;
            let phase = psi2 - ratio * (a.phase - psi1) + PI / b.teeth as f64;
            Placement {
                origin,
                phase: wrap(phase, b.pitch_angle()),
            }
        }
        Pair::Worm { worm: w } => worm::placement(w, a, b, keep),
    }
}

/// かさ歯車の 2 つ目の頂点の、2 つ目の軸の向きの残りのずれ(輪郭の平面の中で動かしても消えない)。
pub fn apex_offset(a: &GearSpec, b: &GearSpec) -> f64 {
    k::dot(k::sub(apex(a), apex(b)), k::normalize(b.axis.direction))
}

/// 今の軸の間と理論の値の差(mm。正なら離れすぎ)。ラックはピッチ線からピニオンの中心まで。
pub fn center_gap(pair: Pair, a: &GearSpec, b: &GearSpec) -> f64 {
    let (d1, _, _) = frame(a);
    match pair {
        Pair::Rack { rack } => {
            let (r, g) = if rack == 0 { (a, b) } else { (b, a) };
            let (_, n) = rack_dirs(r);
            k::dot(k::sub(g.axis.origin, r.axis.origin), n) - g.pitch_radius
        }
        Pair::Chain | Pair::Face { .. } => 0.0,
        Pair::Bevel => len(k::sub(apex(b), apex(a))),
        Pair::Worm { worm: 0 } => worm::gap(a, b),
        Pair::Worm { .. } => worm::gap(b, a),
        _ => len(across(k::sub(b.axis.origin, a.axis.origin), d1)) - theory(pair, a, b),
    }
}

/// 機能 `id` の歯車(諸元を出すボディの機能。部品のボディの後ろの機能を選んでいても、その最初の
/// 機能から探す)。
fn gear_of(cx: &Context<'_>, list: &[MeshGear], id: FeatureId) -> Option<MeshGear> {
    list.iter()
        .find(|g| g.feature == id)
        .or_else(|| {
            let root = body_root(cx.data, cx.registry, id);
            list.iter().find(|g| g.root == root)
        })
        .cloned()
}

/// 歯車のボディが読む歯車の輪郭の機能(役割の印で探す)。
fn outline_of(cx: &Context<'_>, gear: FeatureId) -> Option<FeatureId> {
    let is_outline = |id: FeatureId| {
        cx.data
            .feature(id)
            .and_then(|e| cx.registry.descriptor(&e.type_id))
            .is_some_and(|d| d.role == Some(kmb_interchange::role::kind::GEAR_OUTLINE))
    };
    if is_outline(gear) {
        return Some(gear);
    }
    let e = cx.data.feature(gear)?;
    let f = cx.registry.instantiate(&e.type_id, &e.data)?.ok()?;
    f.inputs().ok()?.into_iter().find_map(|i| match i {
        InputRef::Output { feature, .. } if is_outline(feature) => Some(feature),
        _ => None,
    })
}

/// 式が数だけ(パラメータを読まない)なら、その値(mm か rad)。
fn number(src: &str) -> Option<f64> {
    if !kmb_core::expr_inputs(src).ok()?.is_empty() {
        return None;
    }
    match kmb_core::eval_exprs(&[("v", src)]).into_iter().next()? {
        ParamStatus::Ok { value } => Some(value.value),
        _ => None,
    }
}

/// 2 つの歯車の動きを結ぶ、回転(ラックはスライダ)のジョイント。
fn joint_of(
    cx: &Context<'_>,
    g: &MeshGear,
) -> Result<(FeatureId, String, kmb_interchange::animation::Drive), Problem> {
    let slide = g.spec.kind == GearKind::Rack;
    drives(cx)
        .into_iter()
        .find(|(_, _, d)| {
            d.slide == slide
                && d
                    .bodies
                    .iter()
                    .any(|b| body_root(cx.data, cx.registry, *b) == g.root)
        })
        .ok_or_else(|| {
            Problem::new(
                ProblemKind::Input,
                if slide {
                    format!(
                        "「{}」を動かすスライダのジョイントが要ります(ラックをスライダのジョイントで動かしてください)",
                        g.name
                    )
                } else {
                    format!(
                        "「{}」を回す回転のジョイントが要ります(歯車のボディを、歯車の軸の回転のジョイントで動かしてください)",
                        g.name
                    )
                },
            )
        })
}

fn deg(a: f64) -> String {
    format!("{:.6} deg", a.to_degrees())
}

fn mm(v: f64) -> String {
    format!("{v:.6} mm")
}

/// 比と向き: (向きの符号、前のジョイントの量、後ろのジョイントの量)。前のジョイントがその量だけ動くと、
/// 後ろは量だけ動く(符号が負なら逆の向き)。`a_axis`・`b_axis` はジョイントの軸の向き(反転を掛けた物)、
/// `a_leads` は 1 つ目のジョイントがタイムラインで前か。
pub fn link_amounts(
    pair: Pair,
    a: &GearSpec,
    b: &GearSpec,
    a_axis: P3,
    b_axis: P3,
    a_leads: bool,
) -> (f64, String, String) {
    if let Pair::Worm { worm: w } = pair {
        return worm::link_amounts(w, a, b, a_axis, b_axis, a_leads);
    }
    let d1 = k::normalize(a.axis.direction);
    let rack = match pair {
        Pair::Rack { rack: 0 } => Some((a, b, a_axis, b_axis)),
        Pair::Rack { .. } => Some((b, a, b_axis, a_axis)),
        _ => None,
    };
    if let Some((r, g, r_axis, g_axis)) = rack {
        // ピニオンを軸のまわりに ω 回すと、ラックは s r ω だけ歯の並びの向きに進む(s は 2 つの軸の向きの内積)
        let (u, _) = rack_dirs(r);
        let dg = k::normalize(g.axis.direction);
        let s = k::dot(dg, k::normalize(r.axis.direction));
        let sign = s * k::dot(g_axis, dg) * k::dot(r_axis, u);
        let travel = format!("pi * {} mm * {}", g.module, g.teeth);
        let turn = "360 deg".to_string();
        let rack_leads = (a.kind == GearKind::Rack) == a_leads;
        return if rack_leads {
            (sign, travel, turn)
        } else {
            (sign, turn, travel)
        };
    }
    if let Pair::Face { face } = pair {
        let (f, g, f_axis, g_axis) = if face == 0 {
            (a, b, a_axis, b_axis)
        } else {
            (b, a, b_axis, a_axis)
        };
        let s = face_sense(f, g);
        let sign = s
            * k::dot(f_axis, k::normalize(f.axis.direction))
            * k::dot(g_axis, k::normalize(g.axis.direction));
        let (zl, zf) = if a_leads {
            (a.teeth, b.teeth)
        } else {
            (b.teeth, a.teeth)
        };
        return (sign, "360 deg".into(), format!("360 deg * {zl} / {zf}"));
    }
    // 外歯どうしは逆の向き、内歯と鎖は同じ向き。ジョイントの値は、軸の向きを掛けた回る角。
    // かさ歯車は頂点へ向く自分の軸のまわりに測ると、外歯どうしと同じく逆の向きに回る
    let e = if matches!(pair, Pair::External | Pair::Bevel) {
        -1.0
    } else {
        1.0
    };
    let d2 = if pair == Pair::Bevel {
        k::normalize(b.axis.direction)
    } else {
        d1
    };
    let sign = e * k::dot(a_axis, d1) * k::dot(b_axis, d2);
    let (zl, zf) = if a_leads {
        (a.teeth, b.teeth)
    } else {
        (b.teeth, a.teeth)
    };
    // 前の歯車が 1 回りで、後ろの歯車は z前 / z後 回り
    (sign, "360 deg".into(), format!("360 deg * {zl} / {zf}"))
}

/// フェース歯車 `f` を自分の軸のまわりに正に回した時、相手 `g` が自分の軸のまわりに正に回るなら +1。
/// かみ合う点(相手のピッチ円の、フェース歯車の面に近い側)で、2 つの速さの向きを比べる。
fn face_sense(f: &GearSpec, g: &GearSpec) -> f64 {
    let nf = k::normalize(f.axis.direction);
    let ng = k::normalize(g.axis.direction);
    let toward = if k::dot(k::sub(g.axis.origin, f.axis.origin), nf) >= 0.0 {
        k::scale(nf, -1.0)
    } else {
        nf
    };
    let p = k::add(g.axis.origin, k::scale(toward, g.pitch_radius));
    let vf = k::cross(nf, k::sub(p, f.axis.origin));
    let vg = k::cross(ng, k::scale(toward, g.pitch_radius));
    if k::dot(vf, vg) < 0.0 { -1.0 } else { 1.0 }
}

/// 2 つの歯車をかみ合わせる。引数: `gear`・`other`(歯車のボディの機能)、`align`(2 つ目の回す角と
/// 中心を直す。省くと直す)。
pub fn run(cx: &Context<'_>) -> Result<Outcome, Problem> {
    let id = |key: &str, what: &str| {
        cx.arg(key)
            .and_then(|v| v.as_u64())
            .map(FeatureId)
            .ok_or_else(|| Problem::from(format!("{what}の歯車のボディ({key})を選んでいません")))
    };
    let (ia, ib) = (id("gear", "1 つ目")?, id("other", "2 つ目")?);
    let align = cx.arg("align").and_then(|v| v.as_bool()).unwrap_or(true);
    let list = gears(cx);
    let find = |i: FeatureId| {
        gear_of(cx, &list, i).ok_or_else(|| {
            Problem::from(format!(
                "機能 {} は歯車のボディではありません(歯車の諸元を出すボディを選んでください)",
                i.0
            ))
        })
    };
    let (a, b) = (find(ia)?, find(ib)?);
    if a.root == b.root {
        return Err("同じ歯車です(別の歯車を選んでください)".into());
    }
    let (pair, mut notes) = check(&a.spec, &b.spec)?;
    // 動きを結ぶジョイント
    let (ja, a_joint, a_drive) = joint_of(cx, &a)?;
    let (jb, b_joint, b_drive) = joint_of(cx, &b)?;
    if ja == jb {
        return Err(format!(
            "2 つの歯車が同じジョイント「{a_joint}」で動きます。歯車ごとのジョイントで動かしてください"
        )
        .into());
    }
    let joint_data = |j: FeatureId| -> Result<Joint, Problem> {
        let e = cx
            .data
            .feature(j)
            .filter(|e| e.type_id == JOINT)
            .ok_or("ジョイントではありません")?;
        serde_json::from_value(e.data.clone()).map_err(|e| Problem::from(e.to_string()))
    };
    // 歯車の軸とジョイントの軸が平行か(ラックはスライダが歯の並びに沿うか)
    let line_of = |g: &MeshGear| {
        if g.spec.kind == GearKind::Rack {
            rack_dirs(&g.spec).0
        } else {
            k::normalize(g.spec.axis.direction)
        }
    };
    for (g, name, d) in [(&a, &a_joint, &a_drive), (&b, &b_joint, &b_drive)] {
        if k::dot(d.axis, line_of(g)).abs() < 1.0 - 1e-6 {
            return Err(found(if d.slide {
                format!("「{name}」の向きが「{}」の歯の並びに沿っていません", g.name)
            } else {
                format!("「{name}」の軸が「{}」の軸と平行ではありません", g.name)
            }));
        }
    }
    let at = |j: FeatureId| cx.data.index_of(j).unwrap_or(usize::MAX);
    let a_leads = at(ja) < at(jb);
    let (lead, follow, lead_name, follow_name) = if a_leads {
        (ja, jb, &a_joint, &b_joint)
    } else {
        (jb, ja, &b_joint, &a_joint)
    };
    let mut fj = joint_data(follow)?;
    if !matches!(fj.kind, JointKind::Revolute | JointKind::Slider) {
        return Err(format!(
            "「{follow_name}」は動きが 2 つ以上の種類なので連動できません(回転かスライダにしてください)"
        )
        .into());
    }
    if fj.drive_by == DriveBy::Link {
        let now = fj
            .link_joint
            .and_then(|l| cx.data.feature(l))
            .map_or_else(|| "?".to_string(), |e| e.name.clone());
        return Err(format!(
            "「{follow_name}」はもう「{now}」に連動しています(今のリンク: {} で {}{})。先に「値の決め方」を「値で動かす」に戻してください",
            fj.link_lead,
            fj.link_follow,
            if fj.link_flip { "、逆の向き" } else { "" }
        )
        .into());
    }
    if joint_data(lead)?.linked() == Some(follow) {
        return Err(format!("「{lead_name}」はもう「{follow_name}」に連動しています").into());
    }
    let (sign, lead_amount, follow_amount) =
        link_amounts(pair, &a.spec, &b.spec, a_drive.axis, b_drive.axis, a_leads);
    fj.drive_by = DriveBy::Link;
    fj.link_joint = Some(lead);
    fj.link_lead = lead_amount.clone();
    fj.link_follow = follow_amount.clone();
    fj.link_flip = sign < 0.0;
    fj.link_joint2 = None;
    fj.link_lead2.clear();
    fj.link_follow2.clear();
    let mut joints: Vec<(FeatureId, Joint)> = vec![(follow, fj)];
    let mut edits = Vec::new();
    // 位置を合わせる
    let gap = center_gap(pair, &a.spec, &b.spec);
    if align && !matches!(pair, Pair::Chain | Pair::Face { .. }) {
        let outline = outline_of(cx, b.feature);
        match outline.and_then(|o| cx.data.feature(o).map(|e| (o, e.data.clone()))) {
            None => notes.push(format!(
                "「{}」の輪郭が見つからないので、回す角と位置は直していません",
                b.name
            )),
            Some((oid, mut data)) => {
                let field = |key: &str| data.get(key).and_then(|v| v.as_str()).unwrap_or("0 mm");
                let anchored = data.get("anchor").is_some_and(|v| !v.is_null());
                let (x, y) = (number(field("x")), number(field("y")));
                let movable = !anchored && x.is_some() && y.is_some();
                let place = placement(pair, &a.spec, &b.spec, !movable);
                if !movable && b.spec.kind == GearKind::Rack {
                    notes.push(format!(
                        "「{}」の始点が式かスケッチの点で決まっているので、歯溝の位置は合わせていません",
                        b.name
                    ));
                }
                let moved = k::sub(place.origin, b.spec.axis.origin);
                if movable && len(moved) > 1e-9 {
                    let (_, bx, by) = frame(&b.spec);
                    data["x"] = json!(mm(x.unwrap_or(0.0) + k::dot(moved, bx)));
                    data["y"] = json!(mm(y.unwrap_or(0.0) + k::dot(moved, by)));
                    if gap.abs() > GAP {
                        notes.push(format!(
                            "「{}」の中心を {:.4} mm 動かして、軸の間を理論の値にしました",
                            b.name,
                            len(moved)
                        ));
                    }
                    // 回転のジョイントの軸も一緒に動かす(辺から引き直す軸は、形に付いて動く)
                    if b.spec.kind != GearKind::Rack {
                        let mut bj = if jb == follow {
                            joints.remove(0).1
                        } else {
                            joint_data(jb)?
                        };
                        if bj.origin_at.is_none() {
                            bj.origin = k::add(bj.origin, moved);
                        }
                        joints.push((jb, bj));
                    }
                } else if gap.abs() > GAP {
                    notes.push(gap_note(pair, gap, &a.spec, &b.spec, true));
                }
                if pair == Pair::Bevel {
                    let rest = apex_offset(&a.spec, &b.spec);
                    if rest.abs() > GAP {
                        notes.push(format!(
                            "「{}」の円錐の頂点が軸の向きに {rest:+.4} mm ずれています(輪郭の平面をずらしてください)",
                            b.name
                        ));
                    }
                }
                if b.spec.kind != GearKind::Rack {
                    data["phase"] = json!(deg(place.phase));
                }
                edits.push(Edit::SetData { id: oid, data });
            }
        }
    } else if gap.abs() > GAP && !matches!(pair, Pair::Chain | Pair::Face { .. }) {
        notes.push(gap_note(pair, gap, &a.spec, &b.spec, false));
    }
    for (id, j) in joints {
        edits.push(Edit::SetData {
            id,
            data: serde_json::to_value(&j).map_err(|e| Problem::from(e.to_string()))?,
        });
    }
    let mut label = format!(
        "歯車をかみ合わせる({} と {}。{follow_name} を {lead_name} に連動、{lead_amount} で {follow_amount}{})",
        a.name,
        b.name,
        if sign < 0.0 { "、逆の向き" } else { "" }
    );
    if !notes.is_empty() {
        label.push_str("。注意: ");
        label.push_str(&notes.join("。"));
        log::warn!("{label}");
    } else {
        log::info!("{label}");
    }
    Ok(Outcome::Change { label, edits })
}

/// 軸の間のずれの注意。
fn gap_note(pair: Pair, gap: f64, a: &GearSpec, b: &GearSpec, fixed: bool) -> String {
    let want = theory(pair, a, b);
    let what = if matches!(pair, Pair::Rack { .. }) {
        "ピッチ線から歯車の中心まで"
    } else if pair == Pair::Bevel {
        "2 つの円錐の頂点の間"
    } else {
        "軸の間"
    };
    format!(
        "{what}が理論の {want:.4} mm から {gap:+.4} mm ずれています{}",
        if fixed {
            "(中心が式かスケッチの点で決まっているので動かしていません)"
        } else {
            ""
        }
    )
}

/// 操作「巻き掛けでつなぐ」の ID。
pub const BELT_LINK: &str = "asm.belt_link";

/// 文書の中の巻き掛け(鎖・ベルト・ロープ)の機能と、その諸元(タイムラインの順)。
pub fn belts(cx: &Context<'_>) -> Vec<(FeatureId, String, BeltDrive)> {
    cx.data
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .filter_map(|f| {
            let d = BeltDrive::from_value(cx.output(f.id, BELT_DRIVE_OUTPUT)?)?;
            Some((f.id, f.name.clone(), d))
        })
        .collect()
}

/// 手順: 巻き掛けを 1 つ選ぶ(掛けた車のピッチ円の候補)。
pub fn belt_handles(cx: &Context<'_>) -> Vec<Handle> {
    let mut h = Handle::new("belt", "巻き掛けた車のピッチ円をクリック", Gesture::Choice);
    for (id, name, d) in belts(cx) {
        h.choices.push(HandleChoice {
            value: json!(id.0),
            label: format!("{name}({} 個の車)", d.wheels.len()),
            outline: d.wheels.iter().map(|w| pitch_outline(&w.spec)).collect(),
            group: 0,
            sized: false,
            color: Some([230, 140, 30]),
        });
    }
    vec![h]
}

/// 数を式に書く(余分な 0 を付けない)。
fn plain(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// 巻き掛けで結んだ 2 つの車の比と向き: (向きの符号、前の量、後ろの量)。前の車が 1 回りで、後ろの車は
/// 前のピッチ円の径 / 後ろのピッチ円の径(鎖車は歯数の比)回り。向きは巻き付く向き(十字掛けの車は逆)と
/// ジョイントの軸の向き(`lead_axis`・`follow_axis`)で決める。
pub fn belt_amounts(
    lead: &BeltWheel,
    follow: &BeltWheel,
    lead_axis: P3,
    follow_axis: P3,
) -> (f64, String, String) {
    let s = |w: &BeltWheel, axis: P3| {
        let turn = if w.forward { 1.0 } else { -1.0 };
        turn * k::dot(axis, k::normalize(w.spec.axis.direction))
    };
    let sign = s(lead, lead_axis) * s(follow, follow_axis);
    let follow_amount = if lead.spec.kind == GearKind::Sprocket {
        format!("360 deg * {} / {}", lead.spec.teeth, follow.spec.teeth)
    } else {
        format!(
            "360 deg * {} / {}",
            plain(2.0 * lead.spec.pitch_radius),
            plain(2.0 * follow.spec.pitch_radius)
        )
    };
    (sign, "360 deg".into(), follow_amount)
}

/// 巻き掛けでつなぐ。引数: `belt`(巻き掛けの機能)。掛けた車を回す回転のジョイントのうち、タイムラインで
/// 一番前のものに、ほかの車のジョイントを比で連動させる。
pub fn run_belt(cx: &Context<'_>) -> Result<Outcome, Problem> {
    let id = cx
        .arg("belt")
        .and_then(|v| v.as_u64())
        .map(FeatureId)
        .ok_or("巻き掛け(belt)を選んでいません")?;
    let (_, belt_name, drive) = belts(cx)
        .into_iter()
        .find(|(f, _, _)| *f == id)
        .ok_or_else(|| {
            found(format!(
                "機能 {} は巻き掛けではありません(鎖・ベルト・ロープの巻き掛けを選んでください)",
                id.0
            ))
        })?;
    let list = gears(cx);
    let mut wheels = Vec::new();
    for w in &drive.wheels {
        let g = gear_of(cx, &list, FeatureId(w.feature))
            .ok_or_else(|| found(format!("巻き掛けの車(機能 {})が見つかりません", w.feature)))?;
        let (j, name, d) = joint_of(cx, &g)?;
        if d.slide {
            return Err(found(format!("「{name}」は回転のジョイントではありません")));
        }
        if k::dot(d.axis, k::normalize(g.spec.axis.direction)).abs() < 1.0 - 1e-6 {
            return Err(found(format!(
                "「{name}」の軸が「{}」の軸と平行ではありません",
                g.name
            )));
        }
        if let Some((_, other, _, _)) = wheels.iter().find(|(jj, _, _, _)| *jj == j) {
            let other: &String = other;
            return Err(format!(
                "2 つの車が同じジョイント「{name}」で動きます(「{other}」と「{}」)。車ごとのジョイントで動かしてください",
                g.name
            )
            .into());
        }
        wheels.push((j, name, d, w.clone()));
    }
    let at = |j: FeatureId| cx.data.index_of(j).unwrap_or(usize::MAX);
    let lead = (0..wheels.len())
        .min_by_key(|i| at(wheels[*i].0))
        .ok_or("車がありません")?;
    let (lj, lead_name, ld, lw) = wheels[lead].clone();
    let mut edits = Vec::new();
    let mut said = Vec::new();
    for (i, (j, name, d, w)) in wheels.iter().enumerate() {
        if i == lead {
            continue;
        }
        let e = cx
            .data
            .feature(*j)
            .filter(|e| e.type_id == JOINT)
            .ok_or("ジョイントではありません")?;
        let mut fj: Joint =
            serde_json::from_value(e.data.clone()).map_err(|e| Problem::from(e.to_string()))?;
        if fj.kind != JointKind::Revolute {
            return Err(format!("「{name}」は回転のジョイントにしてください").into());
        }
        if fj.drive_by == DriveBy::Link {
            let now = fj
                .link_joint
                .and_then(|l| cx.data.feature(l))
                .map_or_else(|| "?".to_string(), |e| e.name.clone());
            return Err(format!(
                "「{name}」はもう「{now}」に連動しています(今のリンク: {} で {}{})。先に「値の決め方」を「値で動かす」に戻してください",
                fj.link_lead,
                fj.link_follow,
                if fj.link_flip { "、逆の向き" } else { "" }
            )
            .into());
        }
        let (sign, lead_amount, follow_amount) = belt_amounts(&lw, w, ld.axis, d.axis);
        fj.drive_by = DriveBy::Link;
        fj.link_joint = Some(lj);
        fj.link_lead = lead_amount.clone();
        fj.link_follow = follow_amount.clone();
        fj.link_flip = sign < 0.0;
        fj.link_joint2 = None;
        fj.link_lead2.clear();
        fj.link_follow2.clear();
        said.push(format!(
            "{name} を {lead_name} に連動、{lead_amount} で {follow_amount}{}",
            if sign < 0.0 { "、逆の向き" } else { "" }
        ));
        edits.push(Edit::SetData {
            id: *j,
            data: serde_json::to_value(&fj).map_err(|e| Problem::from(e.to_string()))?,
        });
    }
    let label = format!("巻き掛けでつなぐ({belt_name}。{})", said.join("。"));
    log::info!("{label}");
    Ok(Outcome::Change { label, edits })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kmb_interchange::GearAxis;

    fn spur(z: u32, at: [f64; 2], phase: f64) -> GearSpec {
        GearSpec {
            kind: GearKind::External,
            form: Default::default(),
            module: 1.0,
            normal_module: false,
            pressure_angle: 20f64.to_radians(),
            teeth: z,
            profile_shift: 0.0,
            pitch_radius: z as f64 / 2.0,
            axis: GearAxis {
                origin: [at[0], at[1], 0.0],
                ..Default::default()
            },
            phase,
            face_width: Some(5.0),
            helix_angle: 0.0,
            hand: Hand::Right,
            cone_angle: 0.0,
            mate_teeth: 0,
            shaft_angle: 0.0,
            chain_pitch: None,
            starts: 1,
            mechanism: None,
            escapement: None,
            pin_diameter: None,
        }
    }

    /// 外歯どうしの回す角は、依頼の式 θ₂ = φ + π + π/z₂ − (z₁/z₂)(θ₁ − φ) と同じ(2π/z₂ を法として)。
    /// 中心は今の向きのまま理論の軸の間へ動く。
    #[test]
    fn external_phase_follows_the_formula_and_moves_to_the_theoretical_distance() {
        let a = spur(20, [0.0, 0.0], 0.3);
        let b = spur(30, [20.0, 20.0], 0.0);
        let (pair, notes) = check(&a, &b).unwrap();
        assert_eq!(pair, Pair::External);
        assert!(notes.is_empty());
        assert!((center_gap(pair, &a, &b) - (800f64.sqrt() - 25.0)).abs() < 1e-12);
        let p = placement(pair, &a, &b, false);
        let phi = PI / 4.0;
        assert!((len(p.origin) - 25.0).abs() < 1e-9);
        assert!((p.origin[1].atan2(p.origin[0]) - phi).abs() < 1e-12);
        let want = phi + PI + PI / 30.0 - (20.0 / 30.0) * (0.3 - phi);
        let d = wrap_mid(p.phase - want, TAU / 30.0);
        assert!(d.abs() < 1e-12, "{d}");
    }

    /// サイクロイドの組・ピン車・フェース歯車の確かめと比の向き。
    #[test]
    fn cycloid_pin_and_face_pairs_are_checked_and_linked() {
        let cyc = |z: u32, mate: u32, at: [f64; 2]| GearSpec {
            form: ToothForm::Cycloid,
            pressure_angle: 0.0,
            mate_teeth: mate,
            ..spur(z, at, 0.0)
        };
        // サイクロイドどうしは互いの相手の歯数が合えば外歯と同じ組
        let (pair, _) = check(&cyc(20, 30, [0.0, 0.0]), &cyc(30, 20, [25.0, 0.0])).unwrap();
        assert_eq!(pair, Pair::External);
        assert!(check(&cyc(20, 24, [0.0, 0.0]), &cyc(30, 20, [25.0, 0.0])).is_err());
        assert!(check(&cyc(20, 30, [0.0, 0.0]), &spur(30, [25.0, 0.0], 0.0)).is_err());
        // ピン車: 「相手がピン車」のピンの径とピンの数が合うこと
        let pin = GearSpec {
            kind: GearKind::PinWheel,
            pin_diameter: Some(1.4),
            pressure_angle: 0.0,
            ..spur(8, [19.0, 0.0], 0.0)
        };
        let wheel = GearSpec {
            pin_diameter: Some(1.4),
            ..cyc(30, 8, [0.0, 0.0])
        };
        let (pair, _) = check(&wheel, &pin).unwrap();
        assert_eq!(pair, Pair::External);
        assert!(check(&cyc(30, 8, [0.0, 0.0]), &pin).is_err());
        let thin = GearSpec {
            pin_diameter: Some(1.0),
            ..pin.clone()
        };
        assert!(
            check(&wheel, &thin)
                .unwrap_err()
                .message
                .contains("ピンの径")
        );
        // フェース歯車: 軸が直角のピン車と組み、比の向きは速さの向きで決める
        let face = GearSpec {
            kind: GearKind::Face,
            pressure_angle: 0.0,
            ..spur(30, [0.0, 0.0], 0.0)
        };
        let mut side = GearSpec {
            axis: kmb_interchange::GearAxis {
                origin: [0.0, 15.0, 6.0],
                direction: [0.0, 1.0, 0.0],
                reference: [1.0, 0.0, 0.0],
            },
            ..pin.clone()
        };
        let (pair, notes) = check(&face, &side).unwrap();
        assert_eq!(pair, Pair::Face { face: 0 });
        assert_eq!(notes.len(), 1);
        let z = [0.0, 0.0, 1.0];
        let y = [0.0, 1.0, 0.0];
        let (s1, lead, follow) = link_amounts(pair, &face, &side, z, y, true);
        assert_eq!(
            (lead.as_str(), follow.as_str()),
            ("360 deg", "360 deg * 30 / 8")
        );
        // 相手を反対の側(軸の向きを逆)に置くと向きが変わる
        side.axis.direction = [0.0, -1.0, 0.0];
        let (s2, _, _) = link_amounts(pair, &face, &side, z, [0.0, -1.0, 0.0], true);
        assert!(s1 * s2 < 0.0);
        let mut flat = side.clone();
        flat.axis.direction = [0.0, 0.0, 1.0];
        assert!(check(&face, &flat).is_err());
    }

    /// 合わない組・まだ結べない種類・鎖車の組の確かめ。
    #[test]
    fn checks_reject_mismatches_and_accept_chains_with_the_same_pitch() {
        let a = spur(20, [0.0, 0.0], 0.0);
        let mut b = spur(30, [25.0, 0.0], 0.0);
        b.module = 1.5;
        assert_eq!(check(&a, &b).unwrap_err().kind, ProblemKind::Found);
        let mut c = spur(30, [25.0, 0.0], 0.0);
        c.axis.direction = [0.0, 1.0, 0.0];
        assert!(check(&a, &c).unwrap_err().message.contains("平行"));
        let mut face = spur(30, [25.0, 0.0], 0.0);
        face.kind = GearKind::Face;
        assert!(check(&a, &face).unwrap_err().message.contains("直角"));
        // はすば: 外歯どうしは右と左が逆
        let (mut h1, mut h2) = (a.clone(), spur(30, [25.0, 0.0], 0.0));
        h1.helix_angle = 0.3;
        h2.helix_angle = 0.3;
        assert!(check(&h1, &h2).is_err());
        h2.hand = Hand::Left;
        assert!(check(&h1, &h2).is_ok());
        // 内歯: 歯数の差が 10 未満は注意
        let mut ring = spur(26, [0.0, 0.0], 0.0);
        ring.kind = GearKind::Internal;
        let (pair, notes) = check(&ring, &spur(20, [3.0, 0.0], 0.0)).unwrap();
        assert_eq!(pair, Pair::Internal { ring: 0 });
        assert_eq!(notes.len(), 1);
        // 鎖車: 同じピッチなら結べる(軸の間は問わない)
        let chain = |z, p| GearSpec {
            kind: GearKind::Sprocket,
            module: 0.0,
            pressure_angle: 0.0,
            chain_pitch: Some(p),
            ..spur(z, [100.0, 0.0], 0.0)
        };
        let (pair, _) = check(&chain(12, 12.7), &chain(24, 12.7)).unwrap();
        assert_eq!(pair, Pair::Chain);
        // 鎖車は同じ向き(軸の向きが同じジョイントなら反転しない)。1 つ目が 1 回りで 2 つ目は 12/24 回り
        let z = [0.0, 0.0, 1.0];
        let (sign, lead, follow) =
            link_amounts(pair, &chain(12, 12.7), &chain(24, 12.7), z, z, true);
        assert!(sign > 0.0);
        assert_eq!(
            (lead.as_str(), follow.as_str()),
            ("360 deg", "360 deg * 12 / 24")
        );
        // 後ろのジョイントが 1 つ目なら、前の 2 つ目の 1 回りで 24/12 回り。軸を逆にすると反転
        let (sign, _, follow) = link_amounts(
            pair,
            &chain(12, 12.7),
            &chain(24, 12.7),
            z,
            [0.0, 0.0, -1.0],
            false,
        );
        assert!(sign < 0.0);
        assert_eq!(follow, "360 deg * 24 / 12");
        // 外歯どうしは逆の向き
        let (sign, _, _) =
            link_amounts(Pair::External, &a, &spur(30, [25.0, 0.0], 0.0), z, z, true);
        assert!(sign < 0.0);
        assert_eq!(center_gap(pair, &chain(12, 12.7), &chain(24, 12.7)), 0.0);
        assert!(check(&chain(12, 12.7), &chain(24, 9.525)).is_err());
    }
}
