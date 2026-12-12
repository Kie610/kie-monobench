//! 割り歯車の半分と植え歯の歯を、歯車のボディと別のボディにする。「1 つの機能 = 1 つのボディ」なので、
//! 歯車のボディは 1 つ目の半分(植え歯だけならほぞ穴を開けた輪)を自分のボディにし、もう片方の半分を
//! 出力 `half`、i 枚目の歯を出力 `tooth<i>` に出す。歯車の部品(`cad.gear_piece@1`)はその出力を
//! 読んでボディにするだけで、形の欄を持たない(寸法は歯車のボディの方で直す)。歯数を減らして消えた
//! 歯を読む部品は、参照切れで止まる(別の歯へ付け替えない)。

use crate::body::GearBody;
use crate::hub::Parts;
use crate::{mortise, split};
use kmb_cad::{angle, count, length, output};
use kmb_core::{
    EvalCtx, EvalError, Feature, FeatureId, InputRef, Outputs, Profile, ProfileLoop, Registry,
    Value,
};
use kmb_interchange::{GearKind, GearSpec};
use serde::{Deserialize, Serialize};

pub const GEAR_PIECE: &str = "cad.gear_piece@1";
/// 割ったもう片方の半分の出力。
pub const HALF_OUTPUT: &str = "half";

/// i 枚目の植え歯の出力の名前。
pub fn tooth_output(i: usize) -> String {
    format!("tooth{i}")
}

const UNSUPPORTED: &str = "割る・植え歯は、ねじれ角の無い外歯の歯車を新しいボディとして作る時だけ使えます。 / Split gears and inserted teeth are available only for spur external gears created as a new body.";

/// 割りと植え歯の分け方を決めるのに要る輪郭の大きさ(mm)。
pub(crate) struct Shape {
    root: f64,
    tip: f64,
    rim_inner: Option<f64>,
    boss_outer: Option<f64>,
    bore: f64,
    spokes: bool,
    plane: kmb_core::Plane,
}

/// 軸の向きの範囲(輪郭の平面からの距離)。
pub(crate) struct Spans {
    pub rim: (f64, f64),
    pub web: (f64, f64),
    pub boss: (f64, f64),
}

fn radii(ring: &ProfileLoop) -> (f64, f64) {
    ring.edges
        .iter()
        .flat_map(|e| e.polyline(256))
        .map(|p| p[0].hypot(p[1]))
        .fold((f64::INFINITY, 0.0), |(lo, hi), r| (lo.min(r), hi.max(r)))
}

fn opt<'a>(src: &'a Option<String>) -> Option<&'a str> {
    src.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

impl Shape {
    /// 割りか植え歯を使うなら輪郭の大きさを返す。使えない種類・演算は誤り。
    pub(crate) fn of(
        body: &GearBody,
        spec: &GearSpec,
        profile: &Profile,
        parts: &Parts,
    ) -> Result<Option<Shape>, EvalError> {
        if opt(&body.split).is_none() && !body.inserted_teeth {
            return Ok(None);
        }
        if spec.kind != GearKind::External
            || spec.helix_angle != 0.0
            || body.herringbone
            || body.operation != kmb_cad::Operation::New
        {
            return Err(EvalError::Other(UNSUPPORTED.into()));
        }
        let outer = profile
            .regions
            .first()
            .map(|r| radii(&r.outer))
            .ok_or_else(|| EvalError::InvalidData("歯車の輪郭が空です".into()))?;
        // 軸の穴は輪郭の穴のうち一番内の物(腕の間の穴より内)
        let bore = profile
            .regions
            .iter()
            .flat_map(|r| &r.holes)
            .map(|h| radii(h).1)
            .fold(f64::INFINITY, f64::min);
        let rim_inner = parts
            .web
            .as_ref()
            .and_then(|_| parts.rim.regions.first())
            .and_then(|r| r.holes.iter().map(|h| radii(h).0).reduce(f64::max));
        let boss_outer = parts
            .boss
            .as_ref()
            .and_then(|b| b.regions.first())
            .map(|r| radii(&r.outer).1);
        Ok(Some(Shape {
            root: outer.0,
            tip: outer.1,
            rim_inner,
            boss_outer,
            bore: if bore.is_finite() { bore } else { 0.0 },
            spokes: parts.spokes.is_some(),
            plane: profile.plane,
        }))
    }

    /// 歯車のボディ `body`(`finish` の出力)を植え歯と割りで分け、出力を作り直す。
    pub(crate) fn make(
        &self,
        g: &GearBody,
        ctx: &EvalCtx<'_>,
        mut out: Outputs,
        spec: &GearSpec,
        spans: Spans,
        warnings: &mut Vec<String>,
    ) -> Result<Outputs, EvalError> {
        let Some(Value::Shape(mut shape)) = out.remove("body") else {
            return Err(EvalError::InvalidData("歯車のボディがありません".into()));
        };
        // 分けた後の形は押し出しの手順と一致しないので、手順の出力は出さない
        out.remove("recipe");
        let kernel = ctx.kernel();
        let tag = kmb_cad::tag(ctx);
        let bad = |e: String| EvalError::InvalidData(e);
        if g.inserted_teeth {
            let (w0, d0) = mortise::defaults(spec.module, self.root, self.rim_inner);
            let get = |src: &Option<String>, what: &str, d: f64| {
                opt(src).map_or(Ok(d), |s| length(ctx, s, what))
            };
            let layout = mortise::layout(&mortise::Input {
                teeth: spec.teeth,
                module: spec.module,
                phase: spec.phase,
                root: self.root,
                tip: self.tip,
                rim_inner: self.rim_inner,
                width: get(&g.mortise_width, "ほぞ穴の幅", w0)?,
                depth: get(&g.mortise_depth, "ほぞ穴の深さ", d0)?,
                clearance: get(&g.mortise_clearance, "ほぞのすき間", 0.1)?,
            })
            .map_err(bad)?;
            let (rim, teeth) = mortise::apply(kernel, shape, self.plane, &layout, spans.rim, &tag)?;
            shape = rim;
            for (i, t) in teeth.into_iter().enumerate() {
                out.insert(tooth_output(i), Value::Shape(t));
            }
        }
        if let Some(src) = opt(&g.split) {
            let n = count(ctx, src)?;
            if n != 0 {
                if n != split::PIECES {
                    return Err(bad(format!(
                        "割る数は {} だけです(0 か空なら割らない)",
                        split::PIECES
                    )));
                }
                let hole = match opt(&g.bolt_hole) {
                    Some(s) => length(ctx, s, "ボルトの穴の径")?,
                    None => kmb_cad::thread_size::thread("M8")
                        .map(|t| t.clearance[1])
                        .ok_or_else(|| bad("ねじの表に M8 がありません".into()))?,
                };
                let lug_width = match opt(&g.lug_width) {
                    Some(s) => length(ctx, s, "耳の幅")?,
                    None => 2.0 * hole,
                };
                let lug_thickness = match opt(&g.lug_thickness) {
                    Some(s) => length(ctx, s, "耳の厚さ")?,
                    None => 1.5 * hole,
                };
                let a = opt(&g.split_angle).map_or(Ok(0.0), |s| angle(ctx, s, "割る線の角"))?;
                let layout = split::layout(&split::Input {
                    angle: a,
                    root: self.root,
                    rim_inner: self.rim_inner,
                    boss_outer: self.boss_outer,
                    bore: self.bore,
                    rim_span: spans.rim,
                    web_span: spans.web,
                    boss_span: spans.boss,
                    spokes: self.spokes,
                    lug_width,
                    lug_thickness,
                    hole,
                })
                .map_err(bad)?;
                warnings.extend(layout.warnings.iter().cloned());
                let extent = 4.0
                    * (self.tip
                        + (spans.rim.1 - spans.rim.0).abs()
                        + (spans.boss.1 - spans.boss.0).abs());
                let (a, b) = split::apply(
                    kernel,
                    shape,
                    self.plane,
                    &layout,
                    lug_thickness,
                    hole,
                    extent,
                    &tag,
                )?;
                shape = a;
                out.insert(HALF_OUTPUT.into(), Value::Shape(b));
            }
        }
        out.insert("body".into(), Value::Shape(shape));
        Ok(out)
    }
}

/// どの部品か。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceKind {
    /// 割ったもう片方の半分
    #[default]
    Half,
    /// 植え歯の歯(`index` 枚目)
    Tooth,
}

/// 歯車の部品の機能のデータ。例: `{"of": 4, "piece": "tooth", "index": 3}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GearPiece {
    /// 部品を出す歯車のボディ
    pub of: FeatureId,
    #[serde(default)]
    pub piece: PieceKind,
    #[serde(default)]
    pub index: usize,
}

impl GearPiece {
    fn slot(&self) -> String {
        match self.piece {
            PieceKind::Half => HALF_OUTPUT.into(),
            PieceKind::Tooth => tooth_output(self.index),
        }
    }
}

impl Feature for GearPiece {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        Ok(vec![output(self.of, &self.slot())])
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        match ctx.output(self.of, &self.slot())? {
            Value::Shape(h) => Ok([("body".to_string(), Value::Shape(*h))].into()),
            _ => Err(EvalError::InvalidData(format!(
                "{} は割るか植え歯にした歯車のボディではありません",
                self.of
            ))),
        }
    }
}

pub fn register(reg: &mut Registry) {
    use kmb_core::Field;
    reg.register_described(
        kmb_cad::solid(GEAR_PIECE, "歯車の部品")
            .icon("gears")
            .hint("割り歯車のもう片方の半分か、植え歯の 1 枚の歯。寸法は元の歯車のボディで直す")
            .aliases("はぐるま 歯車 わりはぐるま 割り歯車 うえば 植え歯 gear piece")
            .field(
                Field::info("of", "歯車のボディ")
                    .help("この部品を出す歯車のボディ。割る線や、ほぞ穴の寸法はそちらで直す"),
            ),
        |d| {
            let g: GearPiece = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(g))
        },
    );
}
