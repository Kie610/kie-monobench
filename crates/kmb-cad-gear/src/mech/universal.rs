//! 自在継手(十字軸の継手)。入力のヨーク・十字・出力のヨークの 3 つのボディを作り、交わる 2 本の軸を
//! 諸元 [`CouplingSpec`] で出す。
//!
//! 置き方: 平面の上の点を入力の軸の端にし、軸は平面の法線の向き。十字の中心は端からヨークの長さだけ
//! 上にあり、2 本の軸はそこで交わる。出力の軸は、平面の X の向きを回す角だけ回した向きへ交わる角 β
//! だけ傾ける。入力のヨークのピンはその傾ける向き、出力のヨークのピンはそれに直角の向き。
//!
//! 寸法の決め方(どれも欄から決まる。β の 0〜45 deg のどこでもボディが重ならないように取る):
//! - 二股の板の幅はピンの径の 2 倍、ピンの中心から先へ出る長さはピンの径。板の厚さはヨークの半径の 1/4。
//! - 板の外の面はヨークの円筒(半径の 0.95 倍)の内に収め、ピンの先は板の内の面より外・外の面以内に置く。
//! - 板の穴はピンより半径で 0.05 mm 大きい(はめあいの隙間。面が重なってボディが干渉しない)。
//! - ヨークの胴(外径の円筒)は十字の中心から `h0` 離れて始まり、長さはヨークの半径。残りが軸。
//!   `h0` は、もう一方のヨークの板が β = 45 deg まで傾いても届かない距離。
//!
//! 区間の名前(押し出した面の名前の元): `hub`(胴)・`shaft`(軸)・`prong:<k>`(板の外周)・`pin_hole`
//! (板の穴)、十字は `block:<k>`(中央の角)・`pin_in`・`pin_out`(入力・出力の側のピン)。

use crate::Gear;
use kmb_cad::{Exprs, Operation, Recipe, angle, expr_refs, finish, length};
use kmb_core::{
    EvalCtx, EvalError, Feature, FeatureId, InputRef, Outputs, Payload, Plane, Profile,
    ProfileEdge, ProfileLoop, Region, Registry, Segment,
};
use kmb_interchange::{
    GearAxis,
    gear::{COUPLING_OUTPUT, CouplingKind, CouplingSpec},
};
use serde::{Deserialize, Serialize};

pub const JOINT: &str = "mech.universal_joint@1";
pub const JOINT_PART: &str = "mech.universal_joint_part@1";
/// 十字のボディの作り方の出力。
pub const CROSS_RECIPE: &str = "cross_recipe";
/// 出力のヨークのボディの作り方の出力。
pub const OUTPUT_YOKE_RECIPE: &str = "output_yoke_recipe";
/// 交わる角の上限(deg)。
pub const MAX_SHAFT_ANGLE: f64 = 45.0;
/// 板の穴とピンの半径の隙間(mm)。
const PIN_CLEARANCE: f64 = 0.05;

fn plane_default() -> kmb_cad::plane::PlaneRef {
    kmb_cad::plane::PlaneRef::OriginXy
}
fn zero() -> String {
    "0 mm".into()
}
fn shaft_default() -> String {
    "10 mm".into()
}
fn yoke_diameter_default() -> String {
    "30 mm".into()
}
fn yoke_length_default() -> String {
    "50 mm".into()
}
fn pin_diameter_default() -> String {
    "6 mm".into()
}
fn pin_length_default() -> String {
    "24 mm".into()
}
fn shaft_angle_default() -> String {
    "20 deg".into()
}

/// 自在継手の機能のデータ。例: `{"plane": {"kind": "xy"}, "shaft_angle": "30 deg"}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UniversalJoint {
    #[serde(default = "plane_default")]
    pub plane: kmb_cad::plane::PlaneRef,
    #[serde(default = "zero")]
    pub x: String,
    #[serde(default = "zero")]
    pub y: String,
    /// 出力の軸を傾ける向き(平面の X の向きからの角)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<FeatureId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_point: Option<kmb_core::PointId>,
    #[serde(default = "shaft_default")]
    pub shaft_diameter: String,
    #[serde(default = "yoke_diameter_default")]
    pub yoke_diameter: String,
    /// 十字の中心から軸の端まで
    #[serde(default = "yoke_length_default")]
    pub yoke_length: String,
    #[serde(default = "pin_diameter_default")]
    pub pin_diameter: String,
    /// 向かい合うピンの先から先まで
    #[serde(default = "pin_length_default")]
    pub pin_length: String,
    #[serde(default = "shaft_angle_default")]
    pub shaft_angle: String,
}
impl Default for UniversalJoint {
    fn default() -> Self {
        Self {
            plane: plane_default(),
            x: zero(),
            y: zero(),
            phase: None,
            anchor: None,
            anchor_point: None,
            shaft_diameter: shaft_default(),
            yoke_diameter: yoke_diameter_default(),
            yoke_length: yoke_length_default(),
            pin_diameter: pin_diameter_default(),
            pin_length: pin_length_default(),
            shaft_angle: shaft_angle_default(),
        }
    }
}
impl Exprs for UniversalJoint {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        let mut fields = vec![
            &mut self.x,
            &mut self.y,
            &mut self.shaft_diameter,
            &mut self.yoke_diameter,
            &mut self.yoke_length,
            &mut self.pin_diameter,
            &mut self.pin_length,
            &mut self.shaft_angle,
        ];
        fields.extend(self.phase.iter_mut());
        fields
    }
}

/// 欄から読んだ寸法(mm と rad)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dims {
    pub shaft_diameter: f64,
    pub yoke_diameter: f64,
    pub yoke_length: f64,
    pub pin_diameter: f64,
    pub pin_length: f64,
    pub shaft_angle: f64,
}
impl Default for Dims {
    fn default() -> Self {
        Self {
            shaft_diameter: 10.0,
            yoke_diameter: 30.0,
            yoke_length: 50.0,
            pin_diameter: 6.0,
            pin_length: 24.0,
            shaft_angle: 20f64.to_radians(),
        }
    }
}

/// 寸法から決まる形の値(十字の中心からの距離、mm)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub dims: Dims,
    /// ヨークの半径
    pub radius: f64,
    /// ピンの半径
    pub pin_radius: f64,
    /// ピンの先
    pub pin_tip: f64,
    /// 板の内の面と外の面
    pub prong_inner: f64,
    pub prong_outer: f64,
    /// 板の幅の半分
    pub prong_half_width: f64,
    /// 板がピンの中心から先へ出る長さ
    pub prong_reach: f64,
    /// 十字の中央の角の半分
    pub block: f64,
    /// 胴の始まり
    pub hub_start: f64,
    /// 胴の終わり(ここから軸)
    pub hub_end: f64,
}

/// 寸法を確かめて形の値を出す。誤りは入力の誤りの文。
pub fn layout(d: Dims) -> Result<Layout, String> {
    let values = [
        d.shaft_diameter,
        d.yoke_diameter,
        d.yoke_length,
        d.pin_diameter,
        d.pin_length,
    ];
    if values.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(
            "軸の径・ヨークの外径と長さ・ピンの径と長さは有限の0より大きい値にしてください".into(),
        );
    }
    let beta = d.shaft_angle.to_degrees();
    if !beta.is_finite() || !(-1e-9..=MAX_SHAFT_ANGLE + 1e-9).contains(&beta) {
        return Err(format!(
            "軸の交わる角は0〜{MAX_SHAFT_ANGLE} degにしてください(現在 {beta:.3} deg)"
        ));
    }
    if d.shaft_diameter >= d.yoke_diameter {
        return Err("軸の径はヨークの外径より小さくしてください".into());
    }
    let radius = d.yoke_diameter / 2.0;
    let pin_radius = d.pin_diameter / 2.0;
    let prong_half_width = d.pin_diameter;
    let prong_reach = d.pin_diameter;
    let block = 0.75 * d.pin_diameter;
    let inside = 0.95 * radius;
    if prong_half_width >= inside {
        return Err(format!(
            "ピンが太すぎてヨークの二股に入りません。ピンの径をヨークの外径の {:.3} 倍より小さくしてください",
            0.95 / 2.0
        ));
    }
    let prong_outer = (inside * inside - prong_half_width * prong_half_width).sqrt();
    let prong_inner = prong_outer - radius / 4.0;
    if prong_inner <= prong_half_width || prong_inner <= block {
        return Err(
            "ピンが太すぎてヨークの二股に入りません。ピンの径を小さくするか、ヨークの外径を大きくしてください"
                .into(),
        );
    }
    let pin_tip = d.pin_length / 2.0;
    if pin_tip <= prong_inner || pin_tip > prong_outer {
        return Err(format!(
            "ピンがヨークの二股に入りません。ピンの長さは {:.3} mm より長く {:.3} mm 以下にしてください",
            2.0 * prong_inner,
            2.0 * prong_outer
        ));
    }
    let hub_start = (prong_reach + prong_half_width).max(radius.hypot(prong_reach)) + 0.1 * radius;
    let hub_end = hub_start + radius;
    if d.yoke_length <= hub_end {
        return Err(format!(
            "ヨークの長さは {hub_end:.3} mm より長くしてください(二股と胴が入る長さ)"
        ));
    }
    Ok(Layout {
        dims: d,
        radius,
        pin_radius,
        pin_tip,
        prong_inner,
        prong_outer,
        prong_half_width,
        prong_reach,
        block,
        hub_start,
        hub_end,
    })
}

type P3 = [f64; 3];
fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// 継手の置き方。`center` は十字の中心、`axis` は入力の軸の向き(入力の側から出力の側へ)、
/// `bend` は出力の軸を傾ける向き(`axis` に直角)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub center: P3,
    pub axis: P3,
    pub bend: P3,
}
impl Frame {
    /// 出力の軸の向き。
    pub fn output_axis(&self, beta: f64) -> P3 {
        add(mul(self.axis, beta.cos()), mul(self.bend, beta.sin()))
    }
    /// 出力の側のピンの向き(2 本の軸のどちらにも直角)。
    pub fn output_pins(&self) -> P3 {
        cross(self.axis, self.bend)
    }
}

fn circle(name: &str, center: [f64; 2], radius: f64, hole: bool) -> ProfileLoop {
    ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: name.into(),
            segment: Segment::Circle { center, radius },
            reversed: hole,
        }],
    }
}
/// 反時計回りの四角。
fn rect(prefix: &str, x: [f64; 2], y: [f64; 2]) -> ProfileLoop {
    let p = [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]];
    ProfileLoop {
        edges: (0..4)
            .map(|i| ProfileEdge {
                curve: None,
                name: format!("{prefix}:{i}"),
                segment: Segment::Line {
                    a: p[i],
                    b: p[(i + 1) % 4],
                },
                reversed: false,
            })
            .collect(),
    }
}
fn extrude(
    plane: Plane,
    outer: ProfileLoop,
    holes: Vec<ProfileLoop>,
    from: f64,
    to: f64,
) -> Recipe {
    Recipe::Extrude {
        operation: Operation::New,
        profile: Profile {
            plane,
            regions: vec![Region { outer, holes }],
        },
        from,
        to,
        through: false,
        stop: None,
        taper: 0.0,
    }
}

/// ヨーク 1 つ。`back` は十字の中心から胴へ向かう向き、`pins` はこのヨークの持つピンの向き。
fn yoke(l: &Layout, center: P3, back: P3, pins: P3) -> Recipe {
    let side = cross(back, pins);
    // 法線 = pins × side = back
    let hub_plane = Plane {
        origin: center,
        x_axis: pins,
        y_axis: side,
    };
    // 法線 = side × back = pins
    let prong_plane = Plane {
        origin: center,
        x_axis: side,
        y_axis: back,
    };
    let w = l.prong_half_width;
    // 板は胴の中まで入れて、つなぎ目を面の接しでなく重なりにする
    let prong = || {
        (
            rect(
                "prong",
                [-w, w],
                [-l.prong_reach, l.hub_start + l.radius / 2.0],
            ),
            vec![circle(
                "pin_hole",
                [0.0, 0.0],
                l.pin_radius + PIN_CLEARANCE,
                true,
            )],
        )
    };
    let (a, ah) = prong();
    let (b, bh) = prong();
    Recipe::Many {
        parts: vec![
            extrude(
                hub_plane,
                circle("hub", [0.0, 0.0], l.radius, false),
                vec![],
                l.hub_start,
                l.hub_end,
            ),
            extrude(
                hub_plane,
                circle("shaft", [0.0, 0.0], l.dims.shaft_diameter / 2.0, false),
                vec![],
                l.hub_end - l.radius / 2.0,
                l.dims.yoke_length,
            ),
            extrude(prong_plane, a, ah, l.prong_inner, l.prong_outer),
            extrude(prong_plane, b, bh, -l.prong_outer, -l.prong_inner),
        ],
    }
}

/// 3 つのボディの作り方(入力のヨーク・十字・出力のヨーク)と諸元。
pub fn parts(l: &Layout, f: &Frame) -> ([Recipe; 3], CouplingSpec) {
    let beta = l.dims.shaft_angle;
    let out_axis = f.output_axis(beta);
    let out_pins = f.output_pins();
    let input = yoke(l, f.center, mul(f.axis, -1.0), f.bend);
    let output = yoke(l, f.center, out_axis, out_pins);
    let k = l.block;
    let c = l.pin_tip;
    let cross_body = Recipe::Many {
        parts: vec![
            extrude(
                Plane {
                    origin: f.center,
                    x_axis: f.bend,
                    y_axis: out_pins,
                },
                rect("block", [-k, k], [-k, k]),
                vec![],
                -k,
                k,
            ),
            // 法線 = out_pins × axis = bend
            extrude(
                Plane {
                    origin: f.center,
                    x_axis: out_pins,
                    y_axis: f.axis,
                },
                circle("pin_in", [0.0, 0.0], l.pin_radius, false),
                vec![],
                -c,
                c,
            ),
            // 法線 = axis × bend = out_pins
            extrude(
                Plane {
                    origin: f.center,
                    x_axis: f.axis,
                    y_axis: f.bend,
                },
                circle("pin_out", [0.0, 0.0], l.pin_radius, false),
                vec![],
                -c,
                c,
            ),
        ],
    };
    let spec = CouplingSpec {
        kind: CouplingKind::UniversalJoint,
        input: GearAxis {
            origin: f.center,
            direction: f.axis,
            reference: f.bend,
        },
        output: GearAxis {
            origin: f.center,
            direction: out_axis,
            // 2 本の軸の作る平面の上で、出力の軸に直角な向き
            reference: add(mul(f.bend, beta.cos()), mul(f.axis, -beta.sin())),
        },
        shaft_angle: beta,
        engage_travel: 0.0,
    };
    ([input, cross_body, output], spec)
}

impl UniversalJoint {
    fn placement(&self) -> Gear {
        Gear {
            plane: self.plane.clone(),
            x: self.x.clone(),
            y: self.y.clone(),
            phase: self.phase.clone(),
            anchor: self.anchor,
            anchor_point: self.anchor_point,
            ..Default::default()
        }
    }
    fn dims(&self, ctx: &EvalCtx<'_>) -> Result<Dims, EvalError> {
        Ok(Dims {
            shaft_diameter: length(ctx, &self.shaft_diameter, "軸の径")?,
            yoke_diameter: length(ctx, &self.yoke_diameter, "ヨークの外径")?,
            yoke_length: length(ctx, &self.yoke_length, "ヨークの長さ")?,
            pin_diameter: length(ctx, &self.pin_diameter, "ピンの径")?,
            pin_length: length(ctx, &self.pin_length, "ピンの長さ")?,
            shaft_angle: angle(ctx, &self.shaft_angle, "軸の交わる角")?,
        })
    }
}

impl Feature for UniversalJoint {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut refs = self.placement().inputs()?;
        for r in expr_refs(self)? {
            if !refs.contains(&r) {
                refs.push(r);
            }
        }
        Ok(refs)
    }
    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let l = layout(self.dims(ctx)?).map_err(EvalError::InvalidData)?;
        let (plane, at) = self.placement().origin(ctx)?;
        let phase = self
            .phase
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map_or(Ok(0.0), |s| angle(ctx, s, "傾ける向き"))?;
        let axis = plane.normal();
        let (s, c) = phase.sin_cos();
        let frame = Frame {
            center: add(plane.to_world(at), mul(axis, l.dims.yoke_length)),
            axis,
            bend: add(mul(plane.x_axis, c), mul(plane.y_axis, s)),
        };
        let ([input, cross_body, output], spec) = parts(&l, &frame);
        let mut out = finish(ctx, input, None)?;
        out.insert(CROSS_RECIPE.into(), cross_body.to_value());
        out.insert(OUTPUT_YOKE_RECIPE.into(), output.to_value());
        // 出力の軸と十字のジョイントの連動に使う曲線(入力の軸の角から)
        if let Some(curve) = kmb_interchange::animation::LeadCurve::from_coupling(&spec) {
            out.insert(
                kmb_interchange::animation::LEAD_CURVE_OUTPUT.into(),
                curve.to_value(),
            );
        }
        out.insert(COUPLING_OUTPUT.into(), spec.to_value());
        Ok(out)
    }
    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        kmb_cad::rename(self, old, new)
    }
}

/// 自在継手の十字か出力のヨーク。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JointPart {
    #[default]
    Cross,
    OutputYoke,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UniversalJointPart {
    pub joint: FeatureId,
    #[serde(default)]
    pub part: JointPart,
}
impl UniversalJointPart {
    fn key(&self) -> &'static str {
        match self.part {
            JointPart::Cross => CROSS_RECIPE,
            JointPart::OutputYoke => OUTPUT_YOKE_RECIPE,
        }
    }
}
impl Feature for UniversalJointPart {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        Ok(vec![kmb_cad::output(self.joint, self.key())])
    }
    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let recipe = Recipe::from_value(ctx.output(self.joint, self.key())?)
            .ok_or_else(|| EvalError::InvalidData("自在継手を選んでください".into()))?;
        finish(ctx, recipe, None)
    }
}

pub fn register(reg: &mut Registry) {
    use kmb_core::{Descriptor, Field};
    reg.register_described(
        Descriptor::new(JOINT, kmb_core::category::SOLID, "自在継手")
            .icon("mechanism")
            .hint("角度のついた 2 本の軸を十字のピンでつなぐ。入力のヨーク・十字・出力のヨークを別のボディで作る")
            .aliases("じざいつぎて ユニバーサルジョイント universal joint")
            .field(Field::choice(
                "plane.kind",
                "平面",
                &[
                    ("origin_xy", "原点の XY 平面"),
                    ("origin_yz", "原点の YZ 平面"),
                    ("origin_zx", "原点の ZX 平面"),
                ],
            ))
            .field(Field::expr("shaft_diameter", "軸の径").length())
            .field(Field::expr("yoke_diameter", "ヨークの外径").length())
            .field(Field::expr("yoke_length", "ヨークの長さ").length())
            .field(Field::expr("pin_diameter", "ピンの径").length())
            .field(Field::expr("pin_length", "ピンの長さ").length())
            .field(Field::expr("shaft_angle", "軸の交わる角").angle().help("0〜45 deg"))
            .field(Field::opt_output("anchor", "軸の点のスケッチ", "points"))
            .field(Field::expr("x", "軸の点 x").length())
            .field(Field::expr("y", "軸の点 y").length())
            .field(Field::opt_expr("phase", "傾ける向き").angle())
            .create_defaults(
                serde_json::to_value(UniversalJoint::default()).expect("自在継手はJSONにできる"),
            ),
        |d| {
            let j: UniversalJoint = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(j))
        },
    );
    reg.register_described(
        kmb_cad::solid(JOINT_PART, "自在継手の部品")
            .icon("mechanism")
            .hint("自在継手の十字か出力のヨークを別のボディで作る")
            .field(Field::output("joint", "自在継手", CROSS_RECIPE))
            .field(Field::choice(
                "part",
                "部品",
                &[("cross", "十字"), ("output_yoke", "出力のヨーク")],
            )),
        |d| {
            let p: UniversalJointPart = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(p))
        },
    );
}

/// 自在継手の配置と作成を画面・CLI・MCPの同じ引数宣言で受ける。
pub struct JointCommands;
pub const JOINT_ADD: &str = "mech.universal_joint";
const NEW_JOINT: FeatureId = FeatureId(u64::MAX);

fn command_args() -> Vec<kmb_core::Arg> {
    use kmb_core::Arg;
    let d = Dims::default();
    let mut args = kmb_cad::plane::args();
    args.extend([
        Arg::vector("point", "入力の軸の端の世界座標(mm)。省くと平面の原点"),
        Arg::angle("phase", "出力の軸を傾ける向き").default(0.0),
        Arg::length("shaft_diameter", "軸の径").default(d.shaft_diameter),
        Arg::length("yoke_diameter", "ヨークの外径").default(d.yoke_diameter),
        Arg::length("yoke_length", "ヨークの長さ").default(d.yoke_length),
        Arg::length("pin_diameter", "十字のピンの径").default(d.pin_diameter),
        Arg::length("pin_length", "十字のピンの長さ").default(d.pin_length),
        Arg::angle("shaft_angle", "軸の交わる角(0〜45 deg)").default(20.0),
    ]);
    args
}

impl kmb_core::Extension for JointCommands {
    fn actions(&self, _cx: &kmb_core::Context<'_>) -> Vec<kmb_core::Action> {
        vec![
            kmb_core::Action::new(JOINT_ADD, "自在継手", "cad")
                .replaces(JOINT)
                .args(command_args())
                .menu("作成")
                .icon("mechanism")
                .aliases("じざいつぎて ユニバーサルジョイント universal joint")
                .hint("平面と入力の軸の点を選び、角度のついた 2 本の軸をつなぐ自在継手を 3 つのボディで作る")
                .at(&[kmb_core::Place::Menu]),
        ]
    }
    fn run(
        &self,
        id: &str,
        cx: &kmb_core::Context<'_>,
    ) -> Option<Result<kmb_core::Outcome, kmb_core::Problem>> {
        if id != JOINT_ADD {
            return None;
        }
        Some((|| {
            let (plane, frame) = super::cam::command_plane(cx)?;
            let at = if let Some(point) = cx.arg("point") {
                let point: [f64; 3] = serde_json::from_value(point.clone())
                    .map_err(|_| "入力の軸の点は世界座標の3つの数で指定してください")?;
                frame.to_local(point)
            } else {
                [0.0; 2]
            };
            let d0 = Dims::default();
            let numeric = |key: &str, default: f64| cx.arg_f64(key).map(|v| v.unwrap_or(default));
            let beta = numeric("shaft_angle", 20.0)?;
            let d = Dims {
                shaft_diameter: numeric("shaft_diameter", d0.shaft_diameter)?,
                yoke_diameter: numeric("yoke_diameter", d0.yoke_diameter)?,
                yoke_length: numeric("yoke_length", d0.yoke_length)?,
                pin_diameter: numeric("pin_diameter", d0.pin_diameter)?,
                pin_length: numeric("pin_length", d0.pin_length)?,
                shaft_angle: beta.to_radians(),
            };
            layout(d)?;
            let data = UniversalJoint {
                plane,
                x: format!("{} mm", at[0]),
                y: format!("{} mm", at[1]),
                phase: Some(format!("{} deg", numeric("phase", 0.0)?)),
                anchor: None,
                anchor_point: None,
                shaft_diameter: format!("{} mm", d.shaft_diameter),
                yoke_diameter: format!("{} mm", d.yoke_diameter),
                yoke_length: format!("{} mm", d.yoke_length),
                pin_diameter: format!("{} mm", d.pin_diameter),
                pin_length: format!("{} mm", d.pin_length),
                shaft_angle: format!("{beta} deg"),
            };
            let n = cx.count_of(JOINT) + 1;
            let part = |name: &str, part: &str| kmb_core::Edit::Insert {
                type_id: JOINT_PART.into(),
                name: format!("{name}{n}"),
                data: serde_json::json!({"joint":{"$new":0},"part":part}),
            };
            Ok(kmb_core::Outcome::Change {
                label: "自在継手を追加".into(),
                edits: vec![
                    kmb_core::Edit::Insert {
                        type_id: JOINT.into(),
                        name: format!("自在継手{n}"),
                        data: serde_json::to_value(data).expect("自在継手はJSONにできる"),
                    },
                    part("自在継手の十字", "cross"),
                    part("自在継手の出力のヨーク", "output_yoke"),
                ],
            })
        })())
    }
    fn handles(&self, id: &str, cx: &kmb_core::Context<'_>) -> Option<Vec<kmb_core::Handle>> {
        use kmb_core::{Gesture, Handle};
        if id != JOINT_ADD {
            return None;
        }
        let given = cx.arg("plane").is_some();
        let plane = || Handle {
            choices: kmb_cad::plane::plane_choices(cx, NEW_JOINT),
            faces: true,
            ..Handle::new("plane", "自在継手を置く平面をクリック", Gesture::Choice)
        };
        if !given && cx.picked_plane().is_none() {
            return Some(vec![
                plane(),
                Handle::new("point", "入力の軸の点をクリック", Gesture::Face),
            ]);
        }
        let (_, frame) = super::cam::command_plane(cx).ok()?;
        let point = Handle::new(
            "point",
            "入力の軸の点をクリック",
            Gesture::Point {
                origin: frame.origin,
                normal: frame.normal(),
                snap: 0.5,
            },
        );
        Some(if given {
            vec![plane(), point]
        } else {
            vec![point]
        })
    }
}

#[cfg(test)]
#[path = "universal_tests.rs"]
mod tests;
