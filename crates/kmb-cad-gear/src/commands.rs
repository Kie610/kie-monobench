//! 操作「歯車」と「歯車の輪郭」。押してから平面(原点の平面の四角・作業平面・ボディの平らな面)→
//! 中心の順にクリックすると、歯車の輪郭(`cad.gear@1`)を置き、「歯車」はそれを押し出すボディ
//! (`cad.gear_body@1`)も同じ取り消し単位で足す。足した後は編集パネルで輪郭の欄(種類・モジュール・
//! 歯数…)を直し、OK か Enter で決める(Esc でやめる)。「歯車の輪郭」はボディを作らない(レーザーや
//! 2D の加工にそのまま使う)。画面・CLI・MCP・コマンド欄は同じ引数の宣言を通る。

use crate::{GEAR, GEAR_BODY, REFERENCE_OUTPUT, kinds};
use kmb_cad::plane::PlaneRef;
use kmb_core::kernel::P3;
use kmb_core::{
    Action, Arg, Context, Curves, Edit, Extension, FeatureId, Gesture, Handle, LineKind, Outcome,
    Overlay, Payload, Place, Plane, Problem, Value,
};
use kmb_interchange::GearKind;
use serde_json::json;

/// 歯車の輪郭とボディを足す操作。
pub const GEAR_ADD: &str = "cad.gear";
/// 歯車の輪郭だけを足す操作。
pub const GEAR_OUTLINE_ADD: &str = "cad.gear_outline";

/// まだ文書に無い機能(これから足す歯車)。平面の候補と面は、文書のどの機能より後として探す。
const NEW: FeatureId = FeatureId(u64::MAX);

const PLANE_STEP: &str =
    "歯車を置く平面(XY・YZ・ZX の四角か作業平面)か、ボディの平らな面をクリック";
const POINT_STEP: &str = "歯車の中心をクリック(数字で x, y も打てる)。歯数などは後の欄で直す";

/// 操作が受け取る引数。平面は [`kmb_cad::plane::args`] と同じ(省くと選んでいる平らな面、
/// それも無ければ原点の XY 平面)。
fn args(body: bool) -> Vec<Arg> {
    let kinds: Vec<(&str, &str)> = GearKind::ALL
        .iter()
        .filter(|k| kinds::available(**k))
        .map(|k| (k.key(), k.label()))
        .collect();
    let mut v = kmb_cad::plane::args();
    v.extend([
        Arg::vector("point", "中心(世界座標の mm。省くと平面の原点か面の代表点)"),
        Arg::choice("kind", "歯車の種類", &kinds).default(GearKind::External.key()),
        Arg::length("module", "モジュール。外歯・内歯は歯直角の値で、ピッチ円の径 = モジュール × 歯数 / cos(ねじれ角)").default(1.0),
        Arg::integer("teeth", "歯数(省くと 20、がんぎ車は 30。平歯車は 3 以上、ラックは 1 以上)"),
        Arg::choice(
            "rack_size",
            "ラックの長さの指定",
            &[("teeth", "歯数"), ("length", "長さ")],
        )
        .default("teeth"),
        Arg::length("rack_length", "ラックの全長(長さ指定の時に必須)"),
        Arg::length("rack_back", "ラックの背の厚さ(省くとモジュールの 2 倍)"),
        Arg::angle("phase", "回す角(ラックは進む向き、歯車は 1 枚目の歯の向き)"),
        Arg::angle("pressure_angle", "圧力角(外歯・内歯は歯直角の値)").default(20.0),
        Arg::angle("helix_angle", "ねじれ角(省くと平歯車)"),
        Arg::choice("hand", "ねじれの向き", &[("right", "右"), ("left", "左")]).default("right"),
        Arg::length("bore", "軸の穴の径(省くと穴なし)"),
        Arg::length("pulley_diameter", "ピッチ円の径(ベルト車とロープ車)"),
        Arg::length("pulley_width", "ベルト車とロープ車の幅"),
        Arg::length("crown_height", "平ベルト車の中高の高さ"),
        Arg::integer("groove_count", "V 溝の数"),
        Arg::choice("v_section", "V 溝の型", &[("A", "A"), ("B", "B")]).default("A"),
        Arg::angle("groove_angle", "V 溝の角"),
        Arg::length("groove_top_width", "V 溝の上の幅"),
        Arg::length("groove_depth", "V 溝の深さ(上端から底まで)"),
        Arg::length("rope_diameter", "ロープの径"),
        Arg::length("flange_height", "ロープ車の縁の高さ"),
        Arg::choice("chain", "鎖の呼び", &crate::ChainSize::CHOICES).default("40"),
        Arg::length("chain_pitch", "鎖のピッチ(手で打つ時に必須)"),
        Arg::length("roller_diameter", "ローラーの径(手で打つ時に必須)"),
        Arg::length("chain_inner_width", "鎖の内幅(手で打つ時に必須)"),
        Arg::choice(
            "web_form",
            "円板か腕",
            &[("disk", "円板"), ("spokes", "腕")],
        )
        .default("disk"),
        Arg::integer("spoke_count", "腕の数(3〜12、省くと5)"),
        Arg::length("spoke_root_width", "付け根の幅"),
        Arg::length("spoke_tip_width", "先の幅"),
        Arg::choice(
            "spoke_curve",
            "腕の曲がり",
            &[("straight", "まっすぐ"), ("curved", "曲がり")],
        )
        .default("straight"),
        Arg::angle("spoke_curve_angle", "中心線の円弧の角(省くと30度)"),
        Arg::length("spoke_root_round", "付け根の丸み(0なら無し)"),
        Arg::length("rim_width", "リムの縁の幅(0なら従来のモジュール1つ分)"),
        Arg::integer("lightening_count", "軽くする穴の数(0 なら穴なし)"),
        Arg::length("lightening_diameter", "軽くする穴の径"),
        Arg::length("lightening_circle", "穴を並べる円の径"),
        Arg::length("boss_diameter", "ボスの外径(0 ならボスなし)"),
        Arg::flag("keyway", "軸の穴にキー溝を付ける"),
        Arg::length("key_width", "キー溝の幅(省くと軸の穴の径で表から選ぶ)"),
        Arg::length("key_depth", "キー溝の深さ(省くと軸の穴の径で表から選ぶ)"),
        Arg::length("outer_diameter", "輪の外径(内歯車で必須)"),
        Arg::integer("starts", "ウォームの条数(ウォームホイールは相手のウォームの。省くと 1)"),
        Arg::length("worm_diameter", "ウォームのピッチ円の径(ウォームホイールは相手のウォームの。省くとモジュールの 10 倍)"),
        Arg::length("worm_length", "ウォームの長さ(省くと円ピッチの 6 倍)"),
        Arg::length("escape_diameter", "がんぎ車の外径(省くと 60 mm)"),
        Arg::angle("escape_rake", "がんぎ車の歯の前の面の傾き(省くと 15 deg)"),
        Arg::length("escape_impulse", "がんぎ車の衝撃面の長さ(省くとピッチの 0.25 倍)"),
        Arg::length("escape_root_width", "がんぎ車の歯の根の幅(省くと歯底のピッチの 0.3 倍)"),
        Arg::number("embraced", "アンカーが抱える歯の数(省くと 7.5)", kmb_core::FieldUnit::Unitless),
        Arg::length("pallet_width", "アンカーの爪の幅(省くとピッチの半分から逃げを引いた値)"),
        Arg::angle("lift", "アンカーの持ち上げの角(省くと 2 deg)"),
        Arg::length("pivot_hole", "アンカーの支点の穴の径(省くと外径の 0.05 倍、0 なら穴なし)"),
        Arg::length("crutch_hole", "アンカーの振り竿の穴の径(省くと外径の 0.04 倍、0 なら穴なし)"),
    ]);
    if body {
        v.extend([
            Arg::length("width", "歯の幅(省くと鎖車は鎖の内幅から、ほかは 10 mm)"),
            Arg::length("web", "腕の厚さ(省くと歯の幅)"),
            Arg::length("boss", "ボスの長さ(省くと歯の幅)"),
            Arg::choice(
                "spoke_section",
                "腕の断面",
                &[
                    ("rectangle", "長方形"),
                    ("ellipse", "楕円"),
                    ("cross", "十字"),
                ],
            )
            .default("rectangle"),
            Arg::choice(
                "alignment",
                "腕とボスの位置",
                &[("centered", "中央にそろえる"), ("start", "片側にそろえる")],
            ),
            Arg::flag("herringbone", "やまばの歯すじにする"),
            Arg::length("groove", "やまばの中央の溝の幅(省くと 0 mm)"),
            Arg::length("anchor_width", "がんぎ車のアンカーの厚さ(省くと 10 mm)"),
            Arg::integer("split", "割る数(2 なら軸を通る平面で 2 つのボディに分け、耳とボルトの通し穴を付ける。外歯の平歯車だけ)"),
            Arg::angle("split_angle", "割る線の角(輪郭の平面の X から。省くと 0 deg)"),
            Arg::length("lug_width", "耳の幅(省くとボルトの穴の径の 2 倍)"),
            Arg::length("lug_thickness", "耳の厚さ(割る面から片側へ。省くとボルトの穴の径の 1.5 倍)"),
            Arg::length("bolt_hole", "ボルトの通し穴の径(省くとねじの呼び M8 の通し穴の径)"),
            Arg::flag("inserted_teeth", "植え歯にする(リムにほぞ穴を開け、歯を 1 枚ずつ別のボディにする。外歯の平歯車だけ)"),
            Arg::length("mortise_width", "ほぞ穴の幅(省くとモジュールの 0.8 倍)"),
            Arg::length("mortise_depth", "ほぞ穴の深さ(省くとリムの帯の 0.6 倍)"),
            Arg::length("mortise_clearance", "ほぞのすき間(省くと 0.1 mm)"),
        ]);
    }
    v
}

/// 置く平面と、その平面の座標の向き(輪郭の機能が使うのと同じ決め方)。
fn place(cx: &Context<'_>) -> Result<(PlaneRef, Plane), String> {
    let plane = if cx.arg("plane").is_some() {
        PlaneRef::from_choice(cx, NEW, "歯車を置く平面")?
    } else if let (Some(p), Some(_)) = (cx.picked, cx.picked_plane()) {
        PlaneRef::Face {
            feature: Some(p.feature),
            face: Some(p.face.clone()),
        }
    } else {
        PlaneRef::OriginXy
    };
    let frame = match &plane {
        PlaneRef::OriginXy => Plane::XY,
        PlaneRef::OriginYz => Plane::YZ,
        PlaneRef::OriginZx => Plane::ZX,
        PlaneRef::Datum { feature } => cx
            .output(*feature, kmb_interchange::DATUM_OUTPUT)
            .and_then(kmb_interchange::DatumPlane::from_value)
            .map(|d| d.plane)
            .ok_or(format!("機能 {} は作業平面ではありません", feature.0))?,
        PlaneRef::Face {
            feature: Some(f),
            face: Some(name),
        } => {
            let Some(Value::Shape(h)) = cx.output(*f, "body") else {
                return Err("面を持つボディがまだ計算できていません".into());
            };
            let p = cx
                .kernel
                .faces(*h)
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|x| &x.name == name)
                .and_then(|x| x.planar)
                .ok_or(format!("面 {name} は平らな面ではありません"))?;
            Plane::from_point_normal(p.point, p.normal)
        }
        _ => return Err("歯車を置く平面を選んでください".into()),
    };
    Ok((plane, frame))
}

/// 数を式の文字にする(小さな端数を落とす)。
fn mm(v: f64) -> String {
    format!("{} mm", (v * 1e4).round() / 1e4)
}

/// がんぎ車とアンカーの引数。がんぎ車なら欄に書いて形を作れるか確かめ、ほかの種類なら誤りにする。
fn escape_args(
    cx: &Context<'_>,
    kind: GearKind,
    teeth: u64,
    gear: &mut serde_json::Value,
) -> Result<(), Problem> {
    const LENGTHS: [&str; 6] = [
        "escape_diameter",
        "escape_impulse",
        "escape_root_width",
        "pallet_width",
        "pivot_hole",
        "crutch_hole",
    ];
    const ANGLES: [&str; 2] = ["escape_rake", "lift"];
    let given = LENGTHS
        .iter()
        .chain(&ANGLES)
        .chain(&["embraced"])
        .any(|key| cx.arg(key).is_some());
    if kind != GearKind::EscapeWheel {
        if given {
            return Err("がんぎ車とアンカーの寸法は種類ががんぎ車の時だけ指定できます".into());
        }
        return Ok(());
    }
    let mut e = kinds::escapement::Escapement::default();
    for key in LENGTHS {
        if let Some(v) = cx.arg_f64(key)? {
            gear[key] = json!(format!("{v} mm"));
            match key {
                "escape_diameter" => e.diameter = v,
                "escape_impulse" => e.impulse = Some(v),
                "escape_root_width" => e.root_width = Some(v),
                "pallet_width" => e.pallet_width = Some(v),
                "pivot_hole" => e.pivot_hole = Some(v),
                _ => e.crutch_hole = Some(v),
            }
        }
    }
    for key in ANGLES {
        if let Some(v) = cx.arg_f64(key)? {
            gear[key] = json!(format!("{v} deg"));
            if key == "lift" {
                e.lift = v.to_radians();
            } else {
                e.rake = v.to_radians();
            }
        }
    }
    if let Some(v) = cx.arg_f64("embraced")? {
        gear["embraced"] = json!(v.to_string());
        e.embraced = v;
    }
    let p = kinds::Params {
        teeth: u32::try_from(teeth).map_err(|_| "歯数が大きすぎます")?,
        escapement: Some(e),
        ..Default::default()
    };
    kinds::escapement::outline(&p)?;
    kinds::escapement::anchor(&p)?;
    Ok(())
}

fn add(cx: &Context<'_>, body: bool) -> Result<Outcome, Problem> {
    let (plane, frame) = place(cx)?;
    let center = match cx.arg("point") {
        Some(v) => {
            let p: P3 = serde_json::from_value(v.clone())
                .map_err(|_| "point は [x, y, z] の数で指定します".to_string())?;
            frame.to_local(p)
        }
        None => [0.0, 0.0],
    };
    let kind_key = cx.arg_str("kind").unwrap_or(GearKind::External.key());
    let kind = GearKind::ALL
        .iter()
        .copied()
        .find(|k| k.key() == kind_key)
        .ok_or(format!("歯車の種類 {kind_key} はありません"))?;
    if !kinds::available(kind) {
        return Err(format!("「{}」の形はまだ作れません", kind.label()).into());
    }
    let module = cx.arg_f64("module")?.unwrap_or(1.0);
    if module <= 0.0 {
        return Err("モジュールは 0 より大きくしてください".into());
    }
    let teeth =
        cx.arg("teeth")
            .and_then(|v| v.as_u64())
            .unwrap_or(if kind == GearKind::EscapeWheel {
                30
            } else {
                20
            });
    if teeth < if kind == GearKind::Rack { 1 } else { 3 } {
        return Err("歯数は平歯車と内歯車で 3 以上、ラックで 1 以上にしてください".into());
    }
    let pressure = cx.arg_f64("pressure_angle")?.unwrap_or(20.0);
    let module_text = if kind == GearKind::Rack || cx.arg_f64("helix_angle")?.unwrap_or(0.0) != 0.0
    {
        format!("{module} mm")
    } else {
        mm(module)
    };
    let beta = cx.arg_f64("helix_angle")?.unwrap_or(0.0);
    let hand = cx.arg_str("hand").unwrap_or("right");
    let normal = kinds::Params {
        module,
        pressure_angle: pressure.to_radians(),
        ..Default::default()
    };
    let transverse = if !matches!(kind, GearKind::External | GearKind::Internal) {
        normal
    } else {
        crate::helical::transverse(
            &kinds::Params {
                module,
                pressure_angle: pressure.to_radians(),
                ..Default::default()
            },
            beta.to_radians(),
        )?
    };
    let worm = matches!(kind, GearKind::Worm | GearKind::WormWheel);
    if !matches!(kind, GearKind::External | GearKind::Internal)
        && (beta != 0.0 || (hand != "right" && !worm))
    {
        return Err(kmb_core::Problem::new(
            kmb_core::ProblemKind::Unavailable,
            crate::body::HELICAL_KIND_UNSUPPORTED,
        ));
    }
    let mut gear = json!({
        "plane": serde_json::to_value(&plane).expect("JSON にできる"),
        "module": module_text,
        "teeth": teeth.to_string(),
        "pressure_angle": format!("{pressure} deg"),
        "x": mm(center[0]),
        "y": mm(center[1]),
    });
    if kind != GearKind::default() {
        gear["kind"] = json!(kind.key());
    }
    let bore = cx.arg_f64("bore")?;
    if kind == GearKind::Internal && bore.is_some_and(|b| b != 0.0) {
        return Err("内歯車には軸の穴の径を指定できません。輪の外径を指定してください".into());
    }
    if let Some(b) = bore.filter(|b| *b > 0.0) {
        gear["bore"] = json!(mm(b));
    }
    escape_args(cx, kind, teeth, &mut gear)?;
    if kind == GearKind::Sprocket {
        let key = cx.arg_str("chain").unwrap_or("40");
        let size: crate::ChainSize =
            serde_json::from_value(json!(key)).map_err(|_| "鎖の呼びを選んでください")?;
        gear["chain"] = json!(key);
        if size != crate::ChainSize::Manual
            && ["chain_pitch", "roller_diameter", "chain_inner_width"]
                .iter()
                .any(|key| cx.arg(key).is_some())
        {
            return Err("鎖の寸法を直接指定する時は呼びを「手で打つ」にしてください".into());
        }
        let chain = match size.dimensions() {
            Some(c) => c,
            None => {
                let read = |key: &str| -> Result<f64, Problem> {
                    cx.arg_f64(key)?
                        .ok_or_else(|| format!("{key} を入力してください").into())
                };
                let c = kinds::sprocket::Chain {
                    pitch: read("chain_pitch")?,
                    roller: read("roller_diameter")?,
                    inner_width: read("chain_inner_width")?,
                }
                .validate()?;
                gear["chain_pitch"] = json!(format!("{} mm", c.pitch));
                gear["roller_diameter"] = json!(format!("{} mm", c.roller));
                gear["chain_inner_width"] = json!(format!("{} mm", c.inner_width));
                c
            }
        };
        let z = u32::try_from(teeth).map_err(|_| "鎖車の歯数が大きすぎます")?;
        kinds::sprocket::dimensions(chain, z)?;
        if let Some(bore) = cx.arg_f64("bore")? {
            if bore < 0.0 {
                return Err("軸の穴の径は 0 以上にしてください".into());
            }
            gear["bore"] = json!(format!("{bore} mm"));
        }
    } else if cx.arg_str("chain").unwrap_or("40") != "40"
        || ["chain_pitch", "roller_diameter", "chain_inner_width"]
            .iter()
            .any(|key| cx.arg(key).is_some())
    {
        return Err("鎖の寸法は種類が鎖車の時だけ指定できます".into());
    }
    let pulley_keys = [
        "pulley_diameter",
        "pulley_width",
        "crown_height",
        "groove_count",
        "groove_angle",
        "groove_top_width",
        "groove_depth",
        "rope_diameter",
        "flange_height",
    ];
    if kind.is_pulley() {
        let keys = match kind {
            GearKind::FlatPulley => &["pulley_diameter", "pulley_width", "crown_height"][..],
            GearKind::VPulley => &[
                "pulley_diameter",
                "pulley_width",
                "groove_count",
                "groove_angle",
                "groove_top_width",
                "groove_depth",
            ][..],
            _ => &[
                "pulley_diameter",
                "pulley_width",
                "rope_diameter",
                "flange_height",
            ][..],
        };
        for key in pulley_keys {
            if cx.arg(key).is_some() && !keys.contains(&key) {
                return Err(format!("{key} はこの種類では使いません").into());
            }
        }
        if kind != GearKind::VPulley && cx.arg_str("v_section").unwrap_or("A") != "A" {
            return Err("溝の型は V ベルト車で指定してください".into());
        }
        for key in keys {
            if *key == "groove_count" {
                if let Some(raw) = cx.arg(key) {
                    let value = raw.as_u64().ok_or("溝の数は 1 以上の整数にしてください")?;
                    if value == 0 || value > u32::MAX as u64 {
                        return Err("溝の数は 1 以上の整数にしてください".into());
                    }
                    gear[*key] = json!(value.to_string());
                }
            } else if let Some(value) = cx.arg_f64(key)? {
                let nonnegative = matches!(*key, "crown_height" | "flange_height");
                if !value.is_finite()
                    || if nonnegative {
                        value < 0.0
                    } else {
                        value <= 0.0
                    }
                {
                    return Err(format!(
                        "{key} は{}にしてください",
                        if nonnegative {
                            "0 以上"
                        } else {
                            "0 より大きい数"
                        }
                    )
                    .into());
                }
                gear[*key] = json!(format!(
                    "{value} {}",
                    if *key == "groove_angle" { "deg" } else { "mm" }
                ));
            }
        }
        if kind == GearKind::VPulley {
            gear["v_section"] = json!(cx.arg_str("v_section").unwrap_or("A"));
        }
        if let Some(bore) = cx.arg_f64("bore")? {
            if bore < 0.0 {
                return Err("軸の穴の径は 0 以上にしてください".into());
            }
            gear["bore"] = json!(format!("{bore} mm"));
        }
    } else if pulley_keys.iter().any(|key| cx.arg(key).is_some())
        || cx.arg_str("v_section").unwrap_or("A") != "A"
    {
        return Err("ベルト車とロープ車の寸法は対応する種類で指定してください".into());
    }
    let web_form = cx.arg_str("web_form").unwrap_or("disk");
    let curve = cx.arg_str("spoke_curve").unwrap_or("straight");
    let spoke_keys = [
        "spoke_count",
        "spoke_root_width",
        "spoke_tip_width",
        "spoke_curve_angle",
        "spoke_root_round",
        "rim_width",
    ];
    if kind != GearKind::External
        && (web_form != "disk"
            || curve != "straight"
            || spoke_keys.iter().any(|key| cx.arg(key).is_some()))
    {
        return Err("腕とリムの縁の幅は平歯車で指定してください".into());
    }
    if web_form != "disk" {
        gear["web_form"] = json!(web_form);
    }
    if curve != "straight" {
        gear["spoke_curve"] = json!(curve);
    }
    if let Some(value) = cx.arg("spoke_count") {
        let count = value
            .as_u64()
            .filter(|n| (3..=12).contains(n))
            .ok_or("腕の数は 3 から 12 までの整数にしてください")?;
        gear["spoke_count"] = json!(count.to_string());
    }
    for key in [
        "spoke_root_width",
        "spoke_tip_width",
        "spoke_root_round",
        "rim_width",
    ] {
        if let Some(value) = cx.arg_f64(key)? {
            gear[key] = json!(format!("{value} mm"));
        }
    }
    if let Some(value) = cx.arg_f64("spoke_curve_angle")? {
        gear["spoke_curve_angle"] = json!(format!("{value} deg"));
    }
    if let Some(value) = cx.arg("lightening_count") {
        let count = value
            .as_u64()
            .filter(|n| *n <= 1000)
            .ok_or("軽くする穴の数は 0 から 1000 までの整数にしてください")?;
        gear["lightening_count"] = json!(count.to_string());
    }
    for key in [
        "lightening_diameter",
        "lightening_circle",
        "boss_diameter",
        "key_width",
        "key_depth",
    ] {
        if let Some(value) = cx.arg_f64(key)? {
            gear[key] = json!(mm(value));
        }
    }
    if let Some(value) = cx.arg("keyway") {
        gear["keyway"] = value.clone();
    }
    if let Some(phase) = cx.arg_f64("phase")? {
        gear["phase"] = json!(format!("{phase} deg"));
    }
    let rack_size = cx.arg_str("rack_size").unwrap_or("teeth");
    if kind == GearKind::Rack {
        gear["rack_size"] = json!(rack_size);
        if rack_size == "length" {
            let value = cx
                .arg_f64("rack_length")?
                .ok_or("ラックの長さを入力してください")?;
            kinds::rack::teeth_for_length(module, value)?;
            gear["rack_length"] = json!(format!("{value} mm"));
        }
        if let Some(back) = cx.arg_f64("rack_back")? {
            if back <= 0.0 {
                return Err("背の厚さは 0 より大きくしてください".into());
            }
            gear["rack_back"] = json!(format!("{back} mm"));
        }
        if cx.arg_f64("bore")?.unwrap_or(0.0) != 0.0 {
            return Err("ラックに軸の穴は付けられません".into());
        }
    } else if rack_size != "teeth"
        || cx.arg("rack_length").is_some()
        || cx.arg("rack_back").is_some()
    {
        return Err("ラックの長さと背の厚さは種類がラックの時だけ指定できます".into());
    }
    if kind == GearKind::Internal {
        let d = cx
            .arg_f64("outer_diameter")?
            .ok_or("内歯車では輪の外径を指定してください")?;
        let minimum = 2.0 * (transverse.module * teeth as f64 / 2.0 + 1.25 * transverse.module)
            + 2.0 * transverse.module;
        if d < minimum {
            return Err(format!("輪の外径は {minimum:.3} mm 以上にしてください").into());
        }
        // 内歯の必須外径とモジュールは、最小外径の境界でも同じ精度で読む。
        gear["module"] = json!(format!("{module} mm"));
        gear["outer_diameter"] = json!(format!("{d} mm"));
    } else if cx.arg("outer_diameter").is_some() {
        return Err("輪の外径は内歯車で指定してください".into());
    }
    if worm {
        if let Some(value) = cx.arg("starts") {
            let starts = value
                .as_u64()
                .filter(|n| (1..=10).contains(n))
                .ok_or("条数は 1 から 10 までの整数にしてください")?;
            gear["starts"] = json!(starts.to_string());
        }
        for key in ["worm_diameter", "worm_length"] {
            if let Some(value) = cx.arg_f64(key)? {
                if !value.is_finite() || value <= 0.0 {
                    return Err(format!("{key} は 0 より大きい数にしてください").into());
                }
                gear[key] = json!(format!("{value} mm"));
            }
        }
        if kind == GearKind::WormWheel && cx.arg("worm_length").is_some() {
            return Err("ウォームの長さは種類がウォームの時だけ指定できます".into());
        }
    } else if ["starts", "worm_diameter", "worm_length"]
        .iter()
        .any(|key| cx.arg(key).is_some())
    {
        return Err("条数とウォームの寸法はウォームかウォームホイールで指定してください".into());
    }
    if beta != 0.0 {
        gear["helix_angle"] = json!(format!("{beta} deg"));
    }
    if hand != "right" {
        gear["hand"] = json!(hand);
    }
    let n = cx.count_of(GEAR) + 1;
    let mut edits = vec![Edit::Insert {
        type_id: GEAR.into(),
        name: format!("歯車{n}"),
        data: gear,
    }];
    if body {
        let mut data = json!({"gear": {"$new": 0}});
        if let Some(width) = cx.arg_f64("width")? {
            if width <= 0.0 {
                return Err("歯の幅は 0 より大きくしてください".into());
            }
            data["width"] = json!(format!("{width} mm"));
        }
        for key in ["web", "boss"] {
            if let Some(value) = cx.arg_f64(key)? {
                data[key] = json!(mm(value));
            }
        }
        if let Some(value) = cx.arg_str("spoke_section").filter(|s| *s != "rectangle") {
            data["spoke_section"] = json!(value);
        }
        if let Some(value) = cx.arg("alignment") {
            data["alignment"] = value.clone();
        }
        let herringbone = cx
            .arg("herringbone")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let width = cx.arg_f64("width")?.unwrap_or(10.0);
        let groove = cx.arg_f64("groove")?.unwrap_or(0.0);
        if !groove.is_finite() || groove < 0.0 || groove >= width {
            return Err("中央の溝の幅は 0 以上、歯の幅より小さくしてください".into());
        }
        if groove > 0.0 && !herringbone {
            return Err("中央の溝は、やまばの時に指定してください".into());
        }
        if !matches!(kind, GearKind::External | GearKind::Internal)
            && (herringbone || groove != 0.0)
        {
            return Err(kmb_core::Problem::new(
                kmb_core::ProblemKind::Unavailable,
                crate::body::HELICAL_KIND_UNSUPPORTED,
            ));
        }
        if beta != 0.0
            && cx
                .arg_str("spoke_section")
                .is_some_and(|s| s != "rectangle")
        {
            return Err(kmb_core::Problem::new(
                kmb_core::ProblemKind::Unavailable,
                crate::body::HELICAL_SPOKE_SECTION_UNSUPPORTED,
            ));
        }
        if beta != 0.0 {
            for key in ["web", "boss"] {
                if let Some(thickness) = cx.arg_f64(key)?
                    && (thickness - width).abs() > 1e-9
                {
                    return Err(kmb_core::Problem::new(
                        kmb_core::ProblemKind::Unavailable,
                        crate::body::HELICAL_THICKNESS_UNSUPPORTED,
                    ));
                }
            }
        }
        if herringbone
            && groove > 0.0
            && (cx.arg("keyway").and_then(|v| v.as_bool()).unwrap_or(false)
                || cx
                    .arg("lightening_count")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0)
                    > 0)
        {
            return Err(kmb_core::Problem::new(
                kmb_core::ProblemKind::Unavailable,
                crate::body::HELICAL_GROOVE_HOLES_UNSUPPORTED,
            ));
        }
        if herringbone && beta == 0.0 {
            return Err("やまばには 0 deg より大きいねじれ角を指定してください".into());
        }
        if herringbone {
            data["herringbone"] = json!(true);
        }
        if groove != 0.0 {
            data["groove"] = json!(format!("{groove} mm"));
        }
        let pieces = pieces(cx, kind, &mut data)?;
        edits.push(Edit::Insert {
            type_id: GEAR_BODY.into(),
            name: format!("歯車のボディ{}", cx.count_of(GEAR_BODY) + 1),
            data,
        });
        edits.extend(pieces);
        if kind == GearKind::EscapeWheel {
            let mut anchor = json!({"gear": {"$new": 0}, "part": "anchor"});
            if let Some(width) = cx.arg_f64("anchor_width")? {
                if width <= 0.0 {
                    return Err("アンカーの厚さは 0 より大きくしてください".into());
                }
                anchor["width"] = json!(format!("{width} mm"));
            }
            edits.push(Edit::Insert {
                type_id: GEAR_BODY.into(),
                name: format!("アンカーのボディ{}", cx.count_of(GEAR_BODY) + 2),
                data: anchor,
            });
        } else if cx.arg("anchor_width").is_some() {
            return Err("アンカーの厚さは種類ががんぎ車の時だけ指定できます".into());
        }
        // ゼネバ車の駆動車とつめ車のつめも、車と別のボディとして一緒に足す(厚さは車と同じ)。
        if matches!(kind, GearKind::Geneva | GearKind::Ratchet) {
            let what = if kind == GearKind::Geneva {
                "駆動車"
            } else {
                "つめ"
            };
            let mut mate = json!({"gear": {"$new": 0}, "part": "mate"});
            if let Some(width) = edits.iter().rev().find_map(|e| match e {
                Edit::Insert { type_id, data, .. } if type_id == GEAR_BODY => {
                    data.get("width").cloned()
                }
                _ => None,
            }) {
                mate["width"] = width;
            }
            edits.push(Edit::Insert {
                type_id: GEAR_BODY.into(),
                name: format!("{what}のボディ{}", cx.count_of(GEAR_BODY) + 2),
                data: mate,
            });
        }
    }
    Ok(Outcome::Change {
        label: if body {
            "歯車を追加".into()
        } else {
            "歯車の輪郭を追加".into()
        },
        edits,
    })
}

/// 割り歯車の半分と植え歯の歯を、歯車の部品のボディとして足し、部品の木にまとめる編集。輪郭は
/// この変更の 0 番目、歯車のボディは 1 番目に足す機能。歯の数は操作の歯数で決め、後で輪郭の歯数を
/// 増やした分の歯は部品にならない(減らした分の部品は参照切れで止まる)。
fn pieces(
    cx: &Context<'_>,
    kind: GearKind,
    data: &mut serde_json::Value,
) -> Result<Vec<Edit>, Problem> {
    let split = cx.arg("split").and_then(|v| v.as_u64()).unwrap_or(0);
    let inserted = cx
        .arg("inserted_teeth")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if split == 0 && !inserted {
        for key in [
            "split_angle",
            "lug_width",
            "lug_thickness",
            "bolt_hole",
            "mortise_width",
            "mortise_depth",
            "mortise_clearance",
        ] {
            if cx.arg(key).is_some() {
                return Err(format!("{key} は割るか植え歯の時だけ指定できます").into());
            }
        }
        return Ok(Vec::new());
    }
    if kind != GearKind::External || cx.arg_f64("helix_angle")?.unwrap_or(0.0) != 0.0 {
        return Err(kmb_core::Problem::new(
            kmb_core::ProblemKind::Unavailable,
            "割る・植え歯は、ねじれ角の無い外歯の歯車だけで使えます",
        ));
    }
    if split != 0 && split != crate::split::PIECES as u64 {
        return Err(format!("割る数は {} だけです", crate::split::PIECES).into());
    }
    if split != 0 {
        data["split"] = json!(split.to_string());
        if let Some(a) = cx.arg_f64("split_angle")? {
            data["split_angle"] = json!(format!("{a} deg"));
        }
    }
    for key in ["lug_width", "lug_thickness", "bolt_hole"] {
        if let Some(v) = cx.arg_f64(key)? {
            data[key] = json!(mm(v));
        }
    }
    if inserted {
        data["inserted_teeth"] = json!(true);
    }
    for key in ["mortise_width", "mortise_depth", "mortise_clearance"] {
        if let Some(v) = cx.arg_f64(key)? {
            data[key] = json!(mm(v));
        }
    }
    let n = cx.count_of(GEAR) + 1;
    let mut edits = Vec::new();
    let mut names = vec![(1, "半分1".to_string())];
    if split != 0 {
        edits.push(Edit::Insert {
            type_id: crate::piece::GEAR_PIECE.into(),
            name: format!("歯車{n}の半分2"),
            data: json!({"of": {"$new": 1}, "piece": "half"}),
        });
        names.push((2, "半分2".into()));
    }
    let mut teeth = Vec::new();
    if inserted {
        let z = cx.arg("teeth").and_then(|v| v.as_u64()).unwrap_or(20) as usize;
        for i in 0..z {
            teeth.push((names.len() + 1 + i, format!("歯{}", i + 1)));
            edits.push(Edit::Insert {
                type_id: crate::piece::GEAR_PIECE.into(),
                name: format!("歯車{n}の歯{}", i + 1),
                data: json!({"of": {"$new": 1}, "piece": "tooth", "index": i}),
            });
        }
    }
    if split != 0 {
        edits.push(Edit::AddBodies {
            component: None,
            name: format!("割り歯車{n}"),
            parent: None,
            bodies: names,
        });
    }
    if inserted {
        edits.push(Edit::AddBodies {
            component: None,
            name: format!("植え歯{n}"),
            parent: None,
            bodies: teeth,
        });
    }
    Ok(edits)
}

/// 歯車の参照の線の種類(凡例の名前つき)。
pub const REFERENCE_LINE: LineKind =
    LineKind::new(kmb_interchange::ink::line::FAINT, "ピッチ円など");

/// 選んでいる機能が歯車の輪郭ならそれ、歯車のボディならその元の輪郭。
fn selected_outline(cx: &Context<'_>) -> Option<FeatureId> {
    let sel = cx.selected?;
    match cx.selected_type()? {
        GEAR => Some(sel),
        GEAR_BODY => cx
            .data
            .feature(sel)?
            .data
            .get("gear")
            .and_then(serde_json::Value::as_u64)
            .map(FeatureId),
        _ => None,
    }
}

/// 操作「歯車」「歯車の輪郭」。
pub struct GearCommands;

impl Extension for GearCommands {
    fn actions(&self, _cx: &Context<'_>) -> Vec<Action> {
        vec![
            Action::new(GEAR_ADD, "歯車", "cad")
                .args(args(true))
                .menu("作成")
                .icon("gears")
                .aliases("はぐるま 歯車 gear ぎあ へいはぐるま spur いんぼりゅーと involute")
                .hint("押してから、平面 → 中心の順にクリックすると歯車の輪郭とボディができる。種類・モジュール・歯数などは欄で直し、OK か Enter で決める。Esc でやめる")
                .at(&[Place::Menu]),
            Action::new(GEAR_OUTLINE_ADD, "歯車の輪郭", "cad")
                .args(args(false))
                .menu("作成")
                .icon("gears")
                .aliases("はぐるま 歯車 gear ぎあ りんかく 輪郭 outline れーざー laser")
                .hint("歯車の輪郭だけを置く(ボディは作らない)。レーザーや 2D 輪郭の加工、押し出しにそのまま使える")
                .at(&[Place::Menu]),
        ]
    }

    fn run(&self, id: &str, cx: &Context<'_>) -> Option<Result<Outcome, Problem>> {
        match id {
            GEAR_ADD => Some(add(cx, true)),
            GEAR_OUTLINE_ADD => Some(add(cx, false)),
            _ => None,
        }
    }

    /// 選んでいる・直している歯車の輪郭かボディの参照の線(ピッチ円・基礎円・歯先円・歯底円、ラックは
    /// ピッチ線)。加工はなぞらない線なので、形の線や経路と取り違えない薄い参照の線の役割で渡す。
    /// 選んでいない間は出さない(並べた歯車の線が重なって形が見えにくくならないように)。
    fn overlay(&self, cx: &Context<'_>) -> Overlay {
        let mut o = Overlay::default();
        if let Some(outline) = selected_outline(cx)
            && let Some(c) = cx
                .output(outline, REFERENCE_OUTPUT)
                .and_then(Curves::from_value)
        {
            for seg in &c.segments {
                let mut pts: Vec<[f64; 3]> = seg
                    .polyline(seg.steps_per_turn(0.01))
                    .into_iter()
                    .map(|q| c.plane.to_world(q))
                    .collect();
                pts.push(c.plane.to_world(seg.end_point()));
                o.lines.push((pts, REFERENCE_LINE));
            }
        }
        o
    }

    /// 平面を選んでいなければ平面の候補から、平らな面を選んでいれば中心から始める。
    fn handles(&self, id: &str, cx: &Context<'_>) -> Option<Vec<Handle>> {
        if id != GEAR_ADD && id != GEAR_OUTLINE_ADD {
            return None;
        }
        let plane_step = || Handle {
            choices: kmb_cad::plane::plane_choices(cx, NEW),
            faces: true,
            ..Handle::new("plane", PLANE_STEP, Gesture::Choice)
        };
        let given = cx.arg("plane").is_some();
        if !given && cx.picked_plane().is_none() {
            // 中心の手順は平面を選んでから出し直す
            return Some(vec![
                plane_step(),
                Handle::new("point", POINT_STEP, Gesture::Face),
            ]);
        }
        let (_, frame) = place(cx).ok()?;
        let point = Handle::new(
            "point",
            POINT_STEP,
            Gesture::Point {
                origin: frame.origin,
                normal: frame.normal(),
                snap: 0.5,
            },
        );
        Some(if given {
            vec![plane_step(), point]
        } else {
            vec![point]
        })
    }
}
