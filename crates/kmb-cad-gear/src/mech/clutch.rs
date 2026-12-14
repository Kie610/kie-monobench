//! クラッチ(`mech.clutch@1`)。軸の上に、固定の側と軸の向きに動く側の 2 つのボディを作る。
//!
//! かみ合いクラッチは、向き合う 2 枚の円板の面に歯を付ける。固定の側は円板を置き方の平面から軸の
//! 向きへ厚さだけ立て、その上に歯を立てる。動く側は下向きの歯を半ピッチずらして並べ、切りの位置
//! (歯の高さ + すき間だけ離した所)に置く。角形の歯は扇形を押し出し、ちょうど半ピッチの幅にするので
//! 入りの位置で隙間なく埋まる。三角の歯は根元と先に同じ幅の平らな所を残した扇形の断面をロフトで
//! つなぎ、相手の歯の斜面と同じ面にする。
//!
//! 摩擦板クラッチは、すき間を空けて重ねた板を交互に動く側(内の側。内径に沿う筒でつなぐ)と固定の
//! 側(外の側。外径に沿う筒でつなぐ)に分ける。
//!
//! どちらも動く側は、軸の向きと逆へ `engage_travel`(諸元 [`CouplingSpec`])動かすと入る。入り切りで
//! 回転の連動を止めるのは読む側の仕事。動く側のボディは連れの機能(`mech.clutch_moving@1`)が、
//! この機能の出す作り方(`moving_recipe`)から作る。
//!
//! 区間の名前: 円板と板の外周 `outer`・内周 `bore`、歯は `t<i>:side0`・`t<i>:side1`(歯の始まりと終わりの
//! 側面)・`t<i>:outer`・`t<i>:inner`、板は `p<k>:outer`・`p<k>:bore`、筒は `hub:*`・`drum:*`。

use crate::{Gear, tooth};
use kmb_cad::{Exprs, Operation, Recipe, angle, count, expr_refs, finish, length};
use kmb_core::{
    EvalCtx, EvalError, Feature, FeatureId, InputRef, Outputs, Payload, Plane, Profile,
    ProfileEdge, ProfileLoop, Region, Registry, Segment,
};
use kmb_interchange::{
    GearAxis,
    gear::{COUPLING_OUTPUT, CouplingKind, CouplingSpec},
};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub const CLUTCH: &str = "mech.clutch@1";
pub const CLUTCH_MOVING: &str = "mech.clutch_moving@1";
/// 動く側のボディの作り方を入れる出力の名前。
pub const MOVING_RECIPE: &str = "moving_recipe";

/// 三角の歯の先と根元に残す平らな所の幅(半ピッチに対する割合)。
const LAND: f64 = 0.15;
/// 三角の歯のロフトの断面の間の数。
const LOFT_STEPS: usize = 4;

fn plane_default() -> kmb_cad::plane::PlaneRef {
    kmb_cad::plane::PlaneRef::OriginXy
}
fn zero() -> String {
    "0 mm".into()
}
fn outer_default() -> String {
    "40 mm".into()
}
fn inner_default() -> String {
    "16 mm".into()
}
fn teeth_default() -> String {
    "6".into()
}
fn height_default() -> String {
    "3 mm".into()
}
fn gap_default() -> String {
    "1 mm".into()
}
fn thickness_default() -> String {
    "5 mm".into()
}
fn plates_default() -> String {
    "5".into()
}
fn plate_thickness_default() -> String {
    "2 mm".into()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClutchKind {
    /// かみ合いクラッチ
    #[default]
    Dog,
    /// 摩擦板クラッチ
    Friction,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToothForm {
    #[default]
    Square,
    Triangle,
}

/// クラッチの機能のデータ。例: `{"kind": "dog", "teeth": "8", "tooth_height": "3 mm"}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clutch {
    #[serde(default = "plane_default")]
    pub plane: kmb_cad::plane::PlaneRef,
    #[serde(default = "zero")]
    pub x: String,
    #[serde(default = "zero")]
    pub y: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<FeatureId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_point: Option<kmb_core::PointId>,
    #[serde(default)]
    pub kind: ClutchKind,
    #[serde(default = "outer_default")]
    pub outer_diameter: String,
    #[serde(default = "inner_default")]
    pub inner_diameter: String,
    /// 入りと切りの間のすき間(かみ合いは歯の先どうし、摩擦板は板どうし)
    #[serde(default = "gap_default")]
    pub gap: String,
    #[serde(default = "teeth_default")]
    pub teeth: String,
    #[serde(default = "height_default")]
    pub tooth_height: String,
    #[serde(default)]
    pub form: ToothForm,
    /// かみ合いクラッチの円板の厚さ
    #[serde(default = "thickness_default")]
    pub thickness: String,
    #[serde(default = "plates_default")]
    pub plates: String,
    #[serde(default = "plate_thickness_default")]
    pub plate_thickness: String,
}

impl Default for Clutch {
    fn default() -> Self {
        serde_json::from_value(serde_json::json!({})).expect("既定のクラッチ")
    }
}

impl Exprs for Clutch {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        let mut fields = vec![
            &mut self.x,
            &mut self.y,
            &mut self.outer_diameter,
            &mut self.inner_diameter,
            &mut self.gap,
            &mut self.teeth,
            &mut self.tooth_height,
            &mut self.thickness,
            &mut self.plates,
            &mut self.plate_thickness,
        ];
        fields.extend(self.phase.iter_mut());
        fields
    }
}

/// 形を決める数(mm・ラジアン)。文書にもカーネルにも触らない。
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub kind: ClutchKind,
    pub outer: f64,
    pub inner: f64,
    pub gap: f64,
    pub teeth: usize,
    pub height: f64,
    pub form: ToothForm,
    pub thickness: f64,
    pub plates: usize,
    pub plate_thickness: f64,
}

impl Shape {
    fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !positive(self.inner) || !positive(self.outer) || self.outer <= self.inner {
            return Err("内径は0より大きく、外径より小さくしてください".into());
        }
        if !positive(self.gap) {
            return Err("入りと切りの間のすき間は0より大きくしてください".into());
        }
        match self.kind {
            ClutchKind::Dog => {
                if self.teeth < 2 {
                    return Err("歯の数は2以上にしてください".into());
                }
                if !positive(self.height) || !positive(self.thickness) {
                    return Err("歯の高さと円板の厚さは0より大きくしてください".into());
                }
            }
            ClutchKind::Friction => {
                if self.plates < 2 {
                    return Err("板の数は内と外に分けるので2以上にしてください".into());
                }
                if !positive(self.plate_thickness) {
                    return Err("板の厚さは0より大きくしてください".into());
                }
            }
        }
        Ok(())
    }

    /// 動く側を軸の向きと逆へ動かすと入る長さ。
    pub fn travel(&self) -> f64 {
        match self.kind {
            ClutchKind::Dog => self.height + self.gap,
            ClutchKind::Friction => self.gap,
        }
    }

    /// 摩擦板の内と外の側をつなぐ筒の半径の向きの幅(板の幅の 6 分の 1。重なる幅を残す)。
    fn ring_width(&self) -> f64 {
        (self.outer - self.inner) / 2.0 / 6.0
    }

    /// 摩擦板 `k` 枚目の軸の向きの下端。
    fn plate_at(&self, k: usize) -> f64 {
        k as f64 * (self.plate_thickness + self.gap)
    }
}

fn circle(name: &str, r: f64, hole: bool) -> ProfileLoop {
    ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: name.into(),
            segment: Segment::Circle {
                center: [0.0; 2],
                radius: r,
            },
            reversed: hole,
        }],
    }
}

/// 半径 `ri`〜`ro` の輪(外周 `{prefix}outer`、内周 `{prefix}bore`)。
fn ring(prefix: &str, ri: f64, ro: f64) -> Region {
    Region {
        outer: circle(&format!("{prefix}outer"), ro, false),
        holes: vec![circle(&format!("{prefix}bore"), ri, true)],
    }
}

/// 角 `a0`〜`a1`(反時計回り)、半径 `ri`〜`ro` の扇形の輪郭。
fn sector(prefix: &str, ri: f64, ro: f64, a0: f64, a1: f64) -> Region {
    use tooth::{arc, edge, polar};
    let c = [0.0; 2];
    let line = |name: String, a: f64, outward: bool| {
        let (p, q) = (polar(ri, a), polar(ro, a));
        let (from, to) = if outward { (p, q) } else { (q, p) };
        edge(name, Segment::Line { a: from, b: to }, from)
    };
    Region {
        outer: ProfileLoop {
            edges: vec![
                line(format!("{prefix}side0"), a0, true),
                arc(
                    format!("{prefix}outer"),
                    c,
                    ro,
                    polar(ro, a0),
                    polar(ro, a1),
                    true,
                ),
                line(format!("{prefix}side1"), a1, false),
                arc(
                    format!("{prefix}inner"),
                    c,
                    ri,
                    polar(ri, a1),
                    polar(ri, a0),
                    false,
                ),
            ],
        },
        holes: vec![],
    }
}

/// 軸の上の座標系。`plane` の原点が軸の点、法線が軸の向き。
#[derive(Debug, Clone, Copy)]
struct Frame {
    plane: Plane,
    phase: f64,
}

impl Frame {
    /// 軸の向きへ `z` 進めた平面の上の輪郭(輪郭を `phase` 回す)。
    fn at(&self, z: f64, regions: Vec<Region>) -> Profile {
        let n = self.plane.normal();
        let o = self.plane.origin;
        let turn = |l: ProfileLoop| ProfileLoop {
            edges: l
                .edges
                .iter()
                .map(|e| tooth::rotate(e, self.phase))
                .collect(),
        };
        Profile {
            plane: Plane {
                origin: [o[0] + n[0] * z, o[1] + n[1] * z, o[2] + n[2] * z],
                ..self.plane
            },
            regions: regions
                .into_iter()
                .map(|r| Region {
                    outer: turn(r.outer),
                    holes: r.holes.into_iter().map(turn).collect(),
                })
                .collect(),
        }
    }

    fn extrude(&self, z0: f64, z1: f64, regions: Vec<Region>) -> Recipe {
        Recipe::Extrude {
            operation: Operation::New,
            profile: self.at(z0, regions),
            from: 0.0,
            to: z1 - z0,
            through: false,
            stop: None,
            taper: 0.0,
        }
    }
}

/// かみ合いクラッチの歯 1 枚(中心の角 `c`、根元 `z0`・先 `z1`。先が下でもよい)。
fn dog_tooth(shape: &Shape, frame: &Frame, i: usize, c: f64, z0: f64, z1: f64) -> Recipe {
    let half = PI / shape.teeth as f64 / 2.0;
    let (ri, ro) = (shape.inner / 2.0, shape.outer / 2.0);
    let prefix = format!("t{i}:");
    match shape.form {
        ToothForm::Square => {
            let (lo, hi) = (z0.min(z1), z0.max(z1));
            frame.extrude(lo, hi, vec![sector(&prefix, ri, ro, c - half, c + half)])
        }
        ToothForm::Triangle => {
            // 根元の半幅 + 先の半幅 = 半ピッチ。相手の歯の先が根元の平らな所にちょうど載る。
            let pitch_half = 2.0 * half;
            let tip = LAND * pitch_half;
            let root = pitch_half - tip;
            // 2 つの断面だけでは内と外の円弧の間を弦でつなぎ、円筒より内へ痩せる。途中の断面を
            // 足して円筒に沿わせる(斜面は断面の角が一直線に並ぶので平らなまま)。
            let mut sections: Vec<Profile> = (0..=LOFT_STEPS)
                .map(|j| {
                    let u = j as f64 / LOFT_STEPS as f64;
                    let a = root + (tip - root) * u;
                    frame.at(
                        z0 + (z1 - z0) * u,
                        vec![sector(&prefix, ri, ro, c - a, c + a)],
                    )
                })
                .collect();
            if z1 < z0 {
                sections.reverse();
            }
            Recipe::Loft {
                operation: Operation::New,
                sections,
                rails: vec![],
                point: None,
                at_start: false,
            }
        }
    }
}

/// 固定の側と動く側(切りの位置)の作り方。
fn recipes(shape: &Shape, frame: &Frame) -> (Recipe, Recipe) {
    let (ri, ro) = (shape.inner / 2.0, shape.outer / 2.0);
    match shape.kind {
        ClutchKind::Dog => {
            let (t, h) = (shape.thickness, shape.height);
            let pitch = 2.0 * PI / shape.teeth as f64;
            let mut fixed = vec![frame.extrude(0.0, t, vec![ring("", ri, ro)])];
            fixed.extend(
                (0..shape.teeth).map(|i| dog_tooth(shape, frame, i, i as f64 * pitch, t, t + h)),
            );
            // 動く側の円板の下の面(入りの位置では歯の先が固定の側の円板に触れる)
            let base = t + h + shape.travel();
            let mut moving = vec![frame.extrude(base, base + t, vec![ring("", ri, ro)])];
            moving.extend(
                (0..shape.teeth)
                    .map(|i| dog_tooth(shape, frame, i, (i as f64 + 0.5) * pitch, base, base - h)),
            );
            (
                Recipe::Many { parts: fixed },
                Recipe::Many { parts: moving },
            )
        }
        ClutchKind::Friction => {
            let (n, pt) = (shape.plates, shape.plate_thickness);
            let w = shape.ring_width();
            let top = |odd: bool| {
                (0..n)
                    .filter(|k| !k.is_multiple_of(2) == odd)
                    .map(|k| shape.plate_at(k) + pt)
                    .fold(0.0, f64::max)
            };
            let plate = |k: usize| {
                let (a, b) = if k.is_multiple_of(2) {
                    (ri, ro - w)
                } else {
                    (ri + w, ro)
                };
                let z = shape.plate_at(k);
                frame.extrude(z, z + pt, vec![ring(&format!("p{k}:"), a, b)])
            };
            let mut moving = vec![frame.extrude(0.0, top(false), vec![ring("hub:", ri, ri + w)])];
            moving.extend((0..n).step_by(2).map(plate));
            let mut fixed = vec![frame.extrude(
                shape.plate_at(1),
                top(true),
                vec![ring("drum:", ro - w, ro)],
            )];
            fixed.extend((1..n).step_by(2).map(plate));
            (
                Recipe::Many { parts: fixed },
                Recipe::Many { parts: moving },
            )
        }
    }
}

impl Clutch {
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

    fn shape(&self, ctx: &EvalCtx<'_>) -> Result<Shape, EvalError> {
        let dog = self.kind == ClutchKind::Dog;
        let shape = Shape {
            kind: self.kind,
            outer: length(ctx, &self.outer_diameter, "外径")?,
            inner: length(ctx, &self.inner_diameter, "内径")?,
            gap: length(ctx, &self.gap, "すき間")?,
            teeth: if dog { count(ctx, &self.teeth)? } else { 0 },
            height: if dog {
                length(ctx, &self.tooth_height, "歯の高さ")?
            } else {
                0.0
            },
            form: self.form,
            thickness: if dog {
                length(ctx, &self.thickness, "円板の厚さ")?
            } else {
                0.0
            },
            plates: if dog { 0 } else { count(ctx, &self.plates)? },
            plate_thickness: if dog {
                0.0
            } else {
                length(ctx, &self.plate_thickness, "板の厚さ")?
            },
        };
        shape.check().map_err(EvalError::InvalidData)?;
        Ok(shape)
    }
}

impl Feature for Clutch {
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
        let shape = self.shape(ctx)?;
        let (plane, center) = self.placement().origin(ctx)?;
        let phase = self
            .phase
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map_or(Ok(0.0), |s| angle(ctx, s, "回す角"))?;
        let frame = Frame {
            plane: Plane {
                origin: plane.to_world(center),
                ..plane
            },
            phase,
        };
        let (fixed, moving) = recipes(&shape, &frame);
        let reference = tooth::polar(1.0, phase);
        let axis = GearAxis {
            origin: frame.plane.origin,
            direction: plane.normal(),
            reference: std::array::from_fn(|i| {
                plane.x_axis[i] * reference[0] + plane.y_axis[i] * reference[1]
            }),
        };
        let spec = CouplingSpec {
            kind: match shape.kind {
                ClutchKind::Dog => CouplingKind::DogClutch,
                ClutchKind::Friction => CouplingKind::FrictionClutch,
            },
            input: axis,
            output: axis,
            shaft_angle: 0.0,
            engage_travel: shape.travel(),
        };
        let mut out = finish(ctx, fixed, None)?;
        out.insert(MOVING_RECIPE.into(), moving.to_value());
        out.insert(COUPLING_OUTPUT.into(), spec.to_value());
        Ok(out)
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        kmb_cad::rename(self, old, new)
    }
}

/// クラッチの動く側のボディ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClutchMoving {
    pub clutch: FeatureId,
}

impl Exprs for ClutchMoving {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        vec![]
    }
}

impl Feature for ClutchMoving {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        Ok(vec![kmb_cad::output(self.clutch, MOVING_RECIPE)])
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let recipe = Recipe::from_value(ctx.output(self.clutch, MOVING_RECIPE)?)
            .ok_or_else(|| EvalError::InvalidData("クラッチを選んでください".into()))?;
        finish(ctx, recipe, None)
    }
}

pub fn register(reg: &mut Registry) {
    use kmb_core::{Descriptor, Field};
    let dog = |f: Field| f.only("kind", "dog", "dog");
    let friction = |f: Field| f.only("kind", "friction", "dog");
    reg.register_described(
        Descriptor::new(CLUTCH, kmb_core::category::SOLID, "クラッチ")
            .icon("mechanism")
            .hint("軸の上に、固定の側と軸の向きに動く側のクラッチを別のボディで作る。動く側は切りの位置に置く")
            .aliases("くらっち clutch どぐ dog まさつ friction")
            .field(Field::choice(
                "plane.kind",
                "平面",
                &[
                    ("origin_xy", "原点の XY 平面"),
                    ("origin_yz", "原点の YZ 平面"),
                    ("origin_zx", "原点の ZX 平面"),
                ],
            ))
            .field(Field::choice(
                "kind",
                "種類",
                &[("dog", "かみ合いクラッチ"), ("friction", "摩擦板クラッチ")],
            ))
            .field(Field::expr("outer_diameter", "外径").length())
            .field(Field::expr("inner_diameter", "内径").length())
            .field(dog(Field::expr("teeth", "歯の数").unitless().step(1.0, 1.0)))
            .field(dog(Field::expr("tooth_height", "歯の高さ").length()))
            .field(dog(Field::choice(
                "form",
                "歯の形",
                &[("square", "角形"), ("triangle", "三角")],
            )))
            .field(dog(Field::expr("thickness", "円板の厚さ").length()))
            .field(friction(Field::expr("plates", "板の数").unitless().step(1.0, 1.0)))
            .field(friction(Field::expr("plate_thickness", "板の厚さ").length()))
            .field(Field::expr("gap", "すき間").length().help("入りと切りの間のすき間"))
            .field(Field::opt_output("anchor", "中心の点のスケッチ", "points"))
            .field(Field::expr("x", "中心 x").length())
            .field(Field::expr("y", "中心 y").length())
            .field(Field::opt_expr("phase", "回す角").angle())
            .create_defaults(serde_json::to_value(Clutch::default()).expect("クラッチはJSONにできる"))
            .companion(CLUTCH_MOVING, serde_json::json!({"clutch":{"$new":0}})),
        |d| {
            let c: Clutch = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(c))
        },
    );
    reg.register_described(
        kmb_cad::solid(CLUTCH_MOVING, "クラッチの動く側")
            .icon("mechanism")
            .hint("クラッチの軸の向きに動く側を別のボディで作る")
            .field(Field::output("clutch", "クラッチ", MOVING_RECIPE)),
        |d| {
            let c: ClutchMoving = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(c))
        },
    );
}

#[cfg(test)]
mod tests;
