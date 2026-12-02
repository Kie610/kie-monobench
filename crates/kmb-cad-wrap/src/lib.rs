//! 輪郭(スケッチ・文字)を円柱の外側か筒の内側の壁に巻き付けて、浮き彫り・彫り込みにする。
//!
//! 写し方: 輪郭の平面は円筒の軸と平行でなければならない。平面の上で軸の真上・真下の線が角度 0 の
//! 線になり、軸に直角な向きの長さは面の半径で測った弧の長さになる(軸の向きの位置はそのまま)。
//! 輪郭を表から見た人(平面の法線の側)から見える側に巻くので、外の面なら手前の側、筒の内側の
//! 面なら奥の壁に巻き、どちらも字は裏返らない。外か内かは選んだ円筒の面から決める。
//!
//! 道具の立体はカーネルの口 [`kmb_core::Kernel::wrap_solid`] で作り、対象のボディに足すか引く。
//! 出力の `wrap`([`WrapSpec`])は、回転軸のある加工が同じ式で平らな経路を巻くのに使う。
use kmb_cad::cylinder::{Cylinder, cylinder_of};
use kmb_cad::{Exprs, body_of, checked_boolean, expr_refs, kernel_err, length, output, parse};
use kmb_cad::{regions, rename, solid, tag};
use kmb_core::kernel::{self as k, CylinderWrap, P2, Profile, ProfileEdge, Region, Segment};
use kmb_core::{
    Action, Arg, BooleanOp, Context, EvalCtx, EvalError, Extension, Feature, FeatureId, Field,
    Gesture, Handle, InputRef, Outcome, Outputs, Place, Registry, Value,
};
use kmb_interchange::{WRAP_OUTPUT, WrapKind, WrapSpec};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f64::consts::TAU;

/// 機能の種類。
pub const WRAP: &str = "cad.wrap@1";
/// 操作「巻き付け」。
pub const ADD_WRAP: &str = "cad.wrap";
const HINT: &str =
    "スケッチや文字の輪郭を円柱の外側か筒の内側の壁に巻き付けて、浮き彫り・彫り込みにする";
const KINDS: &[(&str, &str)] = &[("emboss", "浮き彫り"), ("engrave", "彫り込み")];
/// 道具を面の反対側へはみ出させる長さの上限(mm)。浮き彫りは面の中へ沈め、彫り込みは面の外へ
/// 出して、足し引きで道具の面と円筒の面が重ならないようにする。薄い筒の反対の壁へ届かないよう
/// 小さく取る(高さ・深さの半分も超えない)。縫う許容差 0.0001 mm の 100 倍で、これより小さい
/// 0.002 mm でも足せることを SMLib の試験で確かめてある。
pub const SINK: f64 = 0.01;
/// 輪郭の平面と円筒の軸が平行とみなす向きのずれ(向きの内積)。
const PARALLEL: f64 = 1e-6;

/// 巻き付けの機能のデータ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wrap {
    /// 輪郭を出す機能(スケッチ・文字)
    pub profile: FeatureId,
    /// 選んだ領域の名前(空なら輪郭の全部)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<String>,
    /// 円筒の面を持ち、巻き付けを足す・引くボディ
    pub target: FeatureId,
    /// 円筒の面の名前
    pub face: String,
    #[serde(default)]
    pub kind: WrapKind,
    /// 浮き彫りの高さ・彫り込みの深さ
    pub height: String,
}

impl Exprs for Wrap {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        vec![&mut self.height]
    }
}

impl Feature for Wrap {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut v = vec![output(self.target, "body"), output(self.profile, "profile")];
        if !self.regions.is_empty() {
            v.push(output(self.profile, "faces"));
        }
        v.extend(expr_refs(self)?);
        Ok(v)
    }

    fn pass_through(&self) -> Vec<(String, InputRef)> {
        vec![("body".into(), output(self.target, "body"))]
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let height = length(ctx, &self.height, "高さ")?;
        if !(height.is_finite() && height > 0.0) {
            return Err(EvalError::InvalidData(
                "高さ・深さは 0 より大きくしてください".into(),
            ));
        }
        let profile = if self.regions.is_empty() {
            kmb_cad::profile_from(ctx, self.profile)?
        } else {
            kmb_core::ProfileFaces::from_value(ctx.output(self.profile, "faces")?)
                .ok_or_else(|| {
                    EvalError::InvalidData(format!(
                        "{} は領域を選べるスケッチではありません",
                        self.profile
                    ))
                })?
                .profile(&self.regions)
                .map_err(EvalError::InvalidData)?
        };
        let body = body_of(ctx, self.target)?;
        let kernel = ctx.kernel();
        let cyl = cylinder_of(kernel, body, &self.face).map_err(EvalError::InvalidData)?;
        let (wrap, flat) = wrap_profile(&profile, &cyl).map_err(EvalError::InvalidData)?;
        if let Some((lo, hi)) = axial_range(kernel, body, &self.face, &wrap) {
            check_axial(&flat, lo, hi).map_err(EvalError::InvalidData)?;
        }
        let (from, to) =
            span(wrap.radius, height, self.kind, cyl.internal).map_err(EvalError::InvalidData)?;
        let tool = kernel
            .wrap_solid(&flat, &wrap, from, to, &tag(ctx))
            .map_err(kernel_err)?;
        let op = match self.kind {
            WrapKind::Emboss => BooleanOp::Union,
            WrapKind::Engrave => BooleanOp::Subtract,
        };
        let out = checked_boolean(kernel, op, body, tool).map_err(kernel_err)?;
        let spec = WrapSpec {
            wrap,
            regions: flat,
            kind: self.kind,
            height,
            internal: cyl.internal,
        };
        Ok([
            ("body".to_string(), Value::Shape(out)),
            (WRAP_OUTPUT.to_string(), kmb_core::Payload::to_value(&spec)),
        ]
        .into())
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        rename(self, old, new)
    }
}

/// 道具の立体の軸からの範囲(内, 外)。面の半径 `radius` から、浮き彫りは面の外(筒の内側なら
/// 軸の側)へ `height`、彫り込みは面の中へ `height` 伸ばし、反対側へ [`SINK`] と高さの半径の
/// 小さい方だけはみ出させる。
pub fn span(
    radius: f64,
    height: f64,
    kind: WrapKind,
    internal: bool,
) -> Result<(f64, f64), String> {
    let sink = SINK.min(height / 2.0);
    // 外へ伸ばすのは、外の面の浮き彫りと筒の内側の彫り込み
    let outward = (kind == WrapKind::Emboss) != internal;
    let (from, to) = if outward {
        (radius - sink, radius + height)
    } else {
        (radius - height, radius + sink)
    };
    if from <= 0.0 {
        return Err(format!(
            "高さ・深さ {height} mm が面の半径 {radius} mm を超えて軸に届きます"
        ));
    }
    Ok((from, to))
}

/// 平面の輪郭 `profile` を円筒 `cyl` へ巻く座標と、(s, a) の平らな座標へ移した領域。
pub fn wrap_profile(
    profile: &Profile,
    cyl: &Cylinder,
) -> Result<(CylinderWrap, Vec<Region>), String> {
    let plane = &profile.plane;
    let axis = k::normalize(cyl.axis);
    let n = k::normalize(plane.normal());
    if k::dot(n, axis).abs() > PARALLEL {
        return Err("輪郭の平面を円筒の軸と平行にしてください".into());
    }
    // 表から見た側: 外の面は手前(法線の側)、筒の内側は奥の壁。角度の増える向きは、平面の上で
    // 軸に直角な向き(平面の座標と同じ回り方になる向き)
    let t = k::cross(axis, n);
    let wrap = CylinderWrap {
        origin: cyl.center,
        axis,
        e1: if cyl.internal { k::scale(n, -1.0) } else { n },
        e2: t,
        radius: cyl.diameter / 2.0,
    };
    // 平面の座標 → (s, a) は回転と平行移動だけ(向きを保つ)
    let map = |p: P2| -> P2 {
        let d = k::sub(plane.to_world(p), cyl.center);
        [k::dot(d, t), k::dot(d, axis)]
    };
    let turn = k::dot(plane.x_axis, axis).atan2(k::dot(plane.x_axis, t));
    let edge = |e: &ProfileEdge| ProfileEdge {
        name: e.name.clone(),
        reversed: e.reversed,
        curve: None,
        segment: match e.segment {
            Segment::Line { a, b } => Segment::Line {
                a: map(a),
                b: map(b),
            },
            Segment::Arc {
                center,
                radius,
                start,
                end,
            } => Segment::Arc {
                center: map(center),
                radius,
                start: start + turn,
                end: end + turn,
            },
            Segment::Circle { center, radius } => Segment::Circle {
                center: map(center),
                radius,
            },
        },
    };
    let lp = |l: &k::ProfileLoop| k::ProfileLoop {
        edges: l.edges.iter().map(edge).collect(),
    };
    let flat: Vec<Region> = profile
        .regions
        .iter()
        .map(|r| Region {
            outer: lp(&r.outer),
            holes: r.holes.iter().map(lp).collect(),
        })
        .collect();
    let (lo, hi) = bounds(&flat, 0);
    if hi - lo >= TAU * wrap.radius {
        return Err(format!(
            "輪郭の幅 {:.3} mm が円筒の面の一周 {:.3} mm を超えています",
            hi - lo,
            TAU * wrap.radius
        ));
    }
    Ok((wrap, flat))
}

/// 領域の (s, a) の `i` 番目の座標の範囲。
fn bounds(regions: &[Region], i: usize) -> (f64, f64) {
    regions
        .iter()
        .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
        .flat_map(|l| l.polyline())
        .fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            (lo.min(p[i]), hi.max(p[i]))
        })
}

/// 円筒の面 `face` の、軸の向きの範囲(a の座標)。両端の円の辺が分からなければ `None`。
fn axial_range(
    kernel: &dyn kmb_core::Kernel,
    body: kmb_core::ShapeHandle,
    face: &str,
    wrap: &CylinderWrap,
) -> Option<(f64, f64)> {
    let at: Vec<f64> = kernel
        .arc_edges(body)
        .ok()?
        .into_iter()
        .filter(|e| e.faces[1] == face)
        .filter_map(|e| Some(k::dot(k::sub(e.arc?.center, wrap.origin), wrap.axis)))
        .collect();
    let lo = at.iter().copied().fold(f64::MAX, f64::min);
    let hi = at.iter().copied().fold(f64::MIN, f64::max);
    (hi - lo > 1e-6).then_some((lo, hi))
}

/// 輪郭が円筒の面の軸の向きの範囲 `lo`〜`hi` に収まるか。はみ出す時は、どちらの端から何 mm か。
fn check_axial(flat: &[Region], lo: f64, hi: f64) -> Result<(), String> {
    let (a0, a1) = bounds(flat, 1);
    let gap = 1e-6;
    if a0 < lo - gap || a1 > hi + gap {
        let over: Vec<String> = [
            (a0 < lo - gap).then(|| format!("片方の端から {:.3} mm", lo - a0)),
            (a1 > hi + gap).then(|| format!("もう片方の端から {:.3} mm", a1 - hi)),
        ]
        .into_iter()
        .flatten()
        .collect();
        return Err(format!(
            "輪郭が円筒の面の長さ {:.3} mm からはみ出しています({})",
            hi - lo,
            over.join("、")
        ));
    }
    Ok(())
}

/// 機能の種類を登録する。
pub fn register(reg: &mut Registry) {
    reg.register_described(
        solid(WRAP, "巻き付け")
            .icon("wrapface")
            .hint(HINT)
            .aliases("まきつけ 巻きつけ wrap 浮き彫り 彫り込み エンボス 円筒 文字")
            .field(Field::output("profile", "輪郭", "profile"))
            .field(Field::output("target", "対象", "body"))
            .field(Field::info("face", "円筒の面"))
            .field(Field::choice("kind", "種類", KINDS))
            .field(
                Field::expr("height", "高さ")
                    .length()
                    .help("浮き彫りは面から盛り上げる高さ、彫り込みは面から掘る深さ"),
            )
            .template(json!({"kind": "emboss", "height": "0.5 mm"}))
            .retarget(kmb_core::Retarget::Face { key: "face".into() }),
        |d| Ok(Box::new(parse::<Wrap>(d)?)),
    );
}

/// 巻き付けの操作。
pub struct WrapCommands;

/// 操作の引数から機能のデータを組む(輪郭は引数か選んでいるスケッチ、面は引数かクリックした面)。
fn wrap_from(cx: &Context<'_>) -> Result<Outcome, kmb_core::Problem> {
    let (profile, keys) = regions::chosen_in_args(cx)
        .or_else(|| regions::selected_profile(cx).map(|id| (id, Vec::new())))
        .ok_or("巻き付ける輪郭(スケッチか文字)を選んでください")?;
    let face = cx
        .arg_str("face")
        .map(String::from)
        .or_else(|| cx.picked.map(|p| p.face.clone()))
        .ok_or("巻き付ける円筒の面をクリックしてください")?;
    let target = cx
        .arg("feature")
        .and_then(|v| v.as_u64())
        .map(FeatureId)
        .or_else(|| cx.picked.map(|p| p.feature))
        .ok_or("円筒の面を持つボディを選んでください")?;
    let Some(Value::Shape(body)) = cx.output(target, "body") else {
        return Err(format!("{target} はボディではありません").into());
    };
    cylinder_of(cx.kernel.as_ref(), *body, &face)?;
    let kind = match cx.arg_str("kind").unwrap_or("emboss") {
        "engrave" => WrapKind::Engrave,
        _ => WrapKind::Emboss,
    };
    let height = match cx.arg("height") {
        Some(v) if v.is_string() => v.as_str().unwrap_or_default().to_owned(),
        Some(v) => format!(
            "{} mm",
            v.as_f64().ok_or("高さは長さの式で指定してください")?
        ),
        None => "0.5 mm".into(),
    };
    let data = Wrap {
        profile,
        regions: keys,
        target,
        face,
        kind,
        height,
    };
    Ok(Outcome::insert(
        "巻き付け",
        WRAP,
        format!("巻き付け{}", cx.count_of(WRAP) + 1),
        serde_json::to_value(data).map_err(|e| e.to_string())?,
    ))
}

impl Extension for WrapCommands {
    fn actions(&self, cx: &Context<'_>) -> Vec<Action> {
        let none = cx.visible_bodies().is_empty();
        vec![
            Action::new(ADD_WRAP, "巻き付け", "cad")
                .args(regions::args().into_iter().chain([
                    Arg::text("face", "巻き付ける円筒の面の名前(省くと選んでいる面)"),
                    Arg::feature("feature", "円筒の面を持つボディの機能の番号"),
                    Arg::choice("kind", "浮き彫りか彫り込みか", KINDS).default("emboss"),
                    Arg::length("height", "浮き彫りの高さ・彫り込みの深さ(mm)").default("0.5 mm"),
                ]))
                .menu("作成")
                .icon("wrapface")
                .aliases("まきつけ 巻きつけ wrap 浮き彫り 彫り込み エンボス 円筒 文字")
                .hint(HINT)
                .at(&[Place::Menu])
                .disabled_if(none.then_some("ボディがありません")),
        ]
    }

    fn run(&self, id: &str, cx: &Context<'_>) -> Option<Result<Outcome, kmb_core::Problem>> {
        (id == ADD_WRAP).then(|| wrap_from(cx))
    }

    fn handles(&self, id: &str, cx: &Context<'_>) -> Option<Vec<Handle>> {
        if id != ADD_WRAP {
            return None;
        }
        let mut v = Vec::new();
        if regions::chosen_in_args(cx).is_none() && regions::selected_profile(cx).is_none() {
            v.push(Handle {
                choices: regions::region_choices(cx, &regions::candidates(cx)),
                ..Handle::new(
                    "regions",
                    "巻き付ける輪郭の領域をクリック(いくつも選ぶ時は Ctrl を押しながら)",
                    Gesture::Regions,
                )
            });
        }
        let picked_cylinder = cx.arg("face").is_none()
            && cx.picked.is_some_and(|p| {
                matches!(cx.output(p.feature, "body"), Some(Value::Shape(b))
                    if cylinder_of(cx.kernel.as_ref(), *b, &p.face).is_ok())
            });
        if !picked_cylinder && cx.arg("face").is_none() {
            v.push(Handle::new(
                "face",
                "巻き付ける円筒の面(丸棒の外側か筒の内側)をクリック",
                Gesture::AnyFace,
            ));
        }
        (!v.is_empty()).then_some(v)
    }
}

/// この crate の名乗り(機能「巻き付け」と操作)。組み立て(kmb-bundle)が 1 回だけ並べる。
pub fn module() -> kmb_core::Module {
    kmb_core::Module::new("kmb-cad-wrap", register).with_extension(WrapCommands)
}

#[cfg(test)]
mod tests;
