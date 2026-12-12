//! 歯車のボディ(`cad.gear_body@1`)。歯車の輪郭の機能 1 つを読み、輪郭を歯の幅だけ押し出して
//! ボディ(`body`)を作り、輪郭の諸元に歯の幅を足した諸元(`gear`)を出す。押し出した面の名前は
//! 輪郭の区間の名前を受け継ぐ(`f<この機能>:side:t3:r0` など。押し出しと同じ決まり)。
//!
//! 歯の輪・腕・ボスをそれぞれの厚さに押し出す。腕とボスは歯の幅の中央か片側へそろえる。

use kmb_cad::{
    Exprs, Operation, Recipe, expr_refs, finish, keep_target, length, operation_fields, output,
    rename, target_inputs,
};
use kmb_core::{
    EvalCtx, EvalError, Feature, FeatureId, InputRef, Outputs, Payload, Profile, Registry,
};
use kmb_interchange::{GEAR_OUTPUT, GearSpec};
use serde::{Deserialize, Serialize};

use crate::hub::{PARTS_OUTPUT, Parts};

mod swept;
mod worm;

pub const GEAR_BODY: &str = "cad.gear_body@1";

pub(crate) const HELICAL_KIND_UNSUPPORTED: &str = "ねじれ角・ねじれの向き・やまばは、外歯か内歯の歯車だけで使えます。 / Helix angle, helix hand, and herringbone are available only for external and internal gears.";
pub(crate) const HELICAL_THICKNESS_UNSUPPORTED: &str = "はすばとやまばでは、腕とボスの厚さを歯の幅にそろえてください。異なる厚さには対応していません。 / Helical and herringbone gears require web and boss thicknesses equal to the face width. Different thicknesses are not supported.";
pub(crate) const HELICAL_SPOKE_SECTION_UNSUPPORTED: &str = "はすばとやまばの腕の断面は長方形だけです。楕円や十字の断面には対応していません。 / Helical and herringbone gears support only rectangular spoke sections. Elliptical and cross sections are not supported.";
pub(crate) const HELICAL_GROOVE_HOLES_UNSUPPORTED: &str = "軽くする穴やキー溝があるやまばは、中央の溝の幅を 0 mm にしてください。この組み合わせには対応していません。 / Herringbone gears with lightening holes or a keyway require a zero center groove width. This combination is not supported.";

/// 歯の幅をどちらへ取るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// 輪郭の平面の法線の向きへ
    #[default]
    Normal,
    /// 法線の逆へ
    Reverse,
    /// 輪郭の平面を真ん中に両側へ半分ずつ
    Symmetric,
}

/// 腕とボスを歯の幅へそろえる位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    #[default]
    Centered,
    Start,
}

/// 腕の断面。楕円と十字は断面全体を相似に細くする。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpokeSection {
    #[default]
    Rectangle,
    Ellipse,
    Cross,
}

/// 輪郭のどの部分をボディにするか。がんぎ車のアンカー、ゼネバ車の駆動車、つめ車のつめは、車と別の
/// ボディにする。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// 歯車(がんぎ車・ゼネバ車・つめ車では車)
    #[default]
    Wheel,
    /// がんぎ車と組むアンカー(輪郭の出力 `anchor`)
    Anchor,
    /// ゼネバ車の駆動車かつめ車のつめ(輪郭の出力 `mate`)
    Mate,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

fn width_default() -> String {
    String::new()
}

/// 歯車のボディの機能のデータ。例: `{"gear": 3, "width": "8 mm"}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GearBody {
    /// 歯車の輪郭の機能
    pub gear: FeatureId,
    /// ボディにする部分(がんぎ車の時だけアンカーを選べる)
    #[serde(default, skip_serializing_if = "is_default")]
    pub part: Part,
    /// 歯の幅(アンカーでは厚さ)。空欄なら鎖車は鎖幅から決め、ほかの歯車は 10 mm。
    #[serde(default = "width_default", skip_serializing_if = "String::is_empty")]
    pub width: String,
    /// 腕(ウェブ)の厚さ(空なら歯の幅)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<String>,
    /// ボスの長さ(空なら歯の幅)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss: Option<String>,
    /// 円板全体を左右で逆向きにねじる
    #[serde(default, skip_serializing_if = "is_default")]
    pub herringbone: bool,
    /// 中央の溝の幅(空か 0 なら溝なし)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub spoke_section: SpokeSection,
    #[serde(default, skip_serializing_if = "is_default")]
    pub alignment: Alignment,
    #[serde(default, skip_serializing_if = "is_default")]
    pub direction: Side,
    #[serde(default, skip_serializing_if = "is_default")]
    pub operation: Operation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<FeatureId>,
    /// 割る数(空か 0 なら割らない。今は 2 だけ)。もう片方の半分は「歯車の部品」のボディが読む
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<String>,
    /// 割る線の角(輪郭の平面の X から。空なら 0 deg)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_angle: Option<String>,
    /// 耳の幅(半径の向き。空ならボルトの穴の径の 2 倍)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lug_width: Option<String>,
    /// 耳の厚さ(割る面から片側へ。空ならボルトの穴の径の 1.5 倍)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lug_thickness: Option<String>,
    /// ボルトの通し穴の径(空ならねじの呼び M8 の通し穴の径、中級)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bolt_hole: Option<String>,
    /// 植え歯: リムにほぞ穴を開け、歯を 1 枚ずつ「歯車の部品」のボディにする
    #[serde(default, skip_serializing_if = "is_default")]
    pub inserted_teeth: bool,
    /// ほぞ穴の幅(空ならモジュールの 0.8 倍)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mortise_width: Option<String>,
    /// ほぞ穴の深さ(空ならリムの帯の 0.6 倍。帯が無ければモジュール)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mortise_depth: Option<String>,
    /// ほぞのすき間(空なら 0.1 mm)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mortise_clearance: Option<String>,
}

impl GearBody {
    pub fn new(gear: FeatureId) -> Self {
        GearBody {
            gear,
            part: Part::Wheel,
            width: width_default(),
            web: None,
            boss: None,
            herringbone: false,
            groove: None,
            spoke_section: SpokeSection::Rectangle,
            alignment: Alignment::default(),
            direction: Side::default(),
            operation: Operation::default(),
            target: None,
            split: None,
            split_angle: None,
            lug_width: None,
            lug_thickness: None,
            bolt_hole: None,
            inserted_teeth: false,
            mortise_width: None,
            mortise_depth: None,
            mortise_clearance: None,
        }
    }
}

impl GearBody {
    fn part_span(&self, from: f64, to: f64, thickness: f64) -> (f64, f64) {
        match self.alignment {
            Alignment::Centered => {
                let middle = (from + to) / 2.0;
                (middle - thickness / 2.0, middle + thickness / 2.0)
            }
            Alignment::Start if self.direction == Side::Reverse => (to - thickness, to),
            Alignment::Start => (from, from + thickness),
        }
    }
}

impl GearBody {
    /// アンカーのボディ: 輪郭の `anchor` を厚さだけ押し出す。歯車ではないので諸元は出さない。
    fn anchor(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let spec = GearSpec::from_value(ctx.output(self.gear, GEAR_OUTPUT)?).ok_or_else(|| {
            EvalError::InvalidData(format!("{} は歯車の輪郭ではありません", self.gear))
        })?;
        if spec.kind != kmb_interchange::GearKind::EscapeWheel {
            return Err(EvalError::InvalidData(
                "アンカーのボディは、種類ががんぎ車の輪郭から作ってください".into(),
            ));
        }
        let profile = Profile::from_value(ctx.output(self.gear, crate::ANCHOR_OUTPUT)?)
            .ok_or_else(|| EvalError::InvalidData("アンカーの輪郭がありません".into()))?;
        let width = if self.width.trim().is_empty() {
            10.0
        } else {
            length(ctx, &self.width, "アンカーの厚さ")?
        };
        if !width.is_finite() || width <= 0.0 {
            return Err(EvalError::InvalidData(
                "アンカーの厚さは 0 より大きくしてください".into(),
            ));
        }
        let mut warnings = Vec::new();
        for (src, what) in [
            (&self.web, "腕の厚さ"),
            (&self.boss, "ボスの長さ"),
            (&self.groove, "中央の溝の幅"),
        ] {
            if src.as_ref().is_some_and(|s| !s.trim().is_empty()) {
                warnings.push(format!("{what}はアンカーでは使いません"));
            }
        }
        if self.herringbone {
            return Err(EvalError::Other(HELICAL_KIND_UNSUPPORTED.into()));
        }
        let (from, to) = match self.direction {
            Side::Normal => (0.0, width),
            Side::Reverse => (-width, 0.0),
            Side::Symmetric => (-width / 2.0, width / 2.0),
        };
        let recipe = Recipe::Extrude {
            operation: self.operation,
            profile,
            from,
            to,
            through: false,
            stop: None,
            taper: 0.0,
        };
        let mut out = finish(ctx, recipe, self.target)?;
        kmb_core::add_warnings(&mut out, warnings);
        Ok(out)
    }
}

impl Exprs for GearBody {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        let mut v = Vec::new();
        if !self.width.trim().is_empty() {
            v.push(&mut self.width);
        }
        v.extend(
            [
                &mut self.web,
                &mut self.boss,
                &mut self.groove,
                &mut self.split,
                &mut self.split_angle,
                &mut self.lug_width,
                &mut self.lug_thickness,
                &mut self.bolt_hole,
                &mut self.mortise_width,
                &mut self.mortise_depth,
                &mut self.mortise_clearance,
            ]
            .into_iter()
            .flatten(),
        );
        v
    }
}

impl GearBody {
    /// 相手の部品(駆動車・つめ)を歯の幅だけ押し出す。駆動車の腕の円板は始まりの側へ 1 段ずらす。
    /// 歯車ではないので諸元(`gear`)は出さない。
    fn mate(&self, ctx: &mut EvalCtx<'_>, width: f64) -> Result<Outputs, EvalError> {
        let mate = crate::MateParts::from_value(ctx.output(self.gear, crate::MATE_OUTPUT)?)
            .ok_or_else(|| {
                EvalError::InvalidData(format!("{} は歯車の輪郭ではありません", self.gear))
            })?;
        if self.herringbone
            || self.web.is_some()
            || self.boss.is_some()
            || self.groove.is_some()
            || self.spoke_section != SpokeSection::Rectangle
        {
            return Err(EvalError::InvalidData(
                "駆動車とつめには腕・ボス・やまば・腕の断面を指定できません".into(),
            ));
        }
        let (from, to) = match self.direction {
            Side::Normal => (0.0, width),
            Side::Reverse => (-width, 0.0),
            Side::Symmetric => (-width / 2.0, width / 2.0),
        };
        let extrude = |profile, from, to| Recipe::Extrude {
            operation: self.operation,
            profile,
            from,
            to,
            through: false,
            stop: None,
            taper: 0.0,
        };
        let recipe = match mate.base {
            Some(base) => {
                if self.operation != Operation::New {
                    return Err(EvalError::InvalidData(
                        "駆動車は新しいボディとして作ってください".into(),
                    ));
                }
                let below = if self.direction == Side::Reverse {
                    (to, to + width)
                } else {
                    (from - width, from)
                };
                Recipe::Many {
                    parts: vec![
                        extrude(mate.profile, from, to),
                        extrude(base, below.0, below.1),
                    ],
                }
            }
            None => extrude(mate.profile, from, to),
        };
        finish(ctx, recipe, self.target)
    }
}

impl Feature for GearBody {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut v = match self.part {
            Part::Wheel | Part::Mate => vec![
                output(self.gear, "profile"),
                output(self.gear, GEAR_OUTPUT),
                output(self.gear, PARTS_OUTPUT),
            ],
            Part::Anchor => vec![
                output(self.gear, GEAR_OUTPUT),
                output(self.gear, crate::ANCHOR_OUTPUT),
            ],
        };
        if self.width.trim().is_empty() {
            v.push(output(self.gear, crate::DEFAULT_WIDTH_OUTPUT));
        }
        if self.part == Part::Mate {
            v.push(output(self.gear, crate::MATE_OUTPUT));
        }
        v.extend(target_inputs(self.operation, self.target)?);
        for i in expr_refs(self)? {
            if !v.contains(&i) {
                v.push(i);
            }
        }
        Ok(v)
    }

    fn pass_through(&self) -> Vec<(String, InputRef)> {
        keep_target(self.operation, self.target)
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        if self.part == Part::Anchor {
            return self.anchor(ctx);
        }
        let not_gear =
            || EvalError::InvalidData(format!("{} は歯車の輪郭ではありません", self.gear));
        let mut profile =
            Profile::from_value(ctx.output(self.gear, "profile")?).ok_or_else(not_gear)?;
        let mut spec =
            GearSpec::from_value(ctx.output(self.gear, GEAR_OUTPUT)?).ok_or_else(not_gear)?;
        let specified_width = if self.width.trim().is_empty() {
            let kmb_core::Value::Scalar(q) = ctx.output(self.gear, crate::DEFAULT_WIDTH_OUTPUT)?
            else {
                return Err(EvalError::InvalidData("歯の幅の既定値がありません".into()));
            };
            if q.dim != kmb_core::Dim::LENGTH {
                return Err(EvalError::InvalidData(
                    "歯の幅の既定値が長さではありません".into(),
                ));
            }
            q.value
        } else {
            length(ctx, &self.width, "歯の幅")?
        };
        if !specified_width.is_finite() || specified_width <= 0.0 {
            return Err(EvalError::InvalidData(
                "歯の幅は 0 より大きくしてください".into(),
            ));
        }
        let is_worm = spec.kind == kmb_interchange::GearKind::Worm;
        let width = if spec.kind.is_pulley() || is_worm {
            let values: Vec<_> = profile
                .regions
                .iter()
                .flat_map(|r| &r.outer.edges)
                .flat_map(|e| [e.from_point()[1], e.to_point()[1]])
                .collect();
            let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let width = hi - lo;
            if !width.is_finite() || width <= 0.0 {
                return Err(EvalError::InvalidData(
                    "ベルト車かロープ車の軸断面に幅がありません".into(),
                ));
            }
            width
        } else {
            specified_width
        };
        if is_worm {
            return self.worm(ctx, spec, width, specified_width);
        }
        if self.part == Part::Mate {
            return self.mate(ctx, specified_width);
        }
        let parts = Parts::from_value(ctx.output(self.gear, PARTS_OUTPUT)?).ok_or_else(not_gear)?;
        if !parts.layers.is_empty() {
            return self.layered(ctx, spec, &parts.layers, specified_width);
        }
        let mut warnings = Vec::new();
        let pieces = crate::piece::Shape::of(self, &spec, &profile, &parts)?;
        let (web, boss) = if spec.kind.is_pulley() {
            if (specified_width - width).abs() > 1e-9 {
                warnings.push(format!(
                    "ベルト車とロープ車の歯の幅は使いません。輪郭の幅 {width:.3} mm で作りました"
                ));
            }
            for (src, what) in [(&self.web, "腕の厚さ"), (&self.boss, "ボスの長さ")] {
                if let Some(s) = src.as_ref().filter(|s| !s.trim().is_empty()) {
                    let v = length(ctx, s, what)?;
                    if (v - width).abs() > 1e-9 {
                        warnings.push(format!(
                            "{what}はベルト車とロープ車では使いません(輪郭の幅で作りました)"
                        ));
                    }
                }
            }
            (width, width)
        } else {
            let thickness = |src: &Option<String>, what: &str| {
                let value = src
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map_or(Ok(width), |s| length(ctx, s, what))?;
                if !value.is_finite() || value <= 0.0 {
                    return Err(EvalError::InvalidData(format!(
                        "{what}は 0 より大きくしてください"
                    )));
                }
                Ok(value)
            };
            let mut web = thickness(&self.web, "腕の厚さ")?;
            let mut boss = thickness(&self.boss, "ボスの長さ")?;
            if spec.helix_angle != 0.0
                && ((web - width).abs() > 1e-9 || (boss - width).abs() > 1e-9)
            {
                return Err(EvalError::Other(HELICAL_THICKNESS_UNSUPPORTED.into()));
            }
            for (present, value, what) in [
                (parts.web.is_some(), &mut web, "腕の厚さ"),
                (parts.boss.is_some(), &mut boss, "ボスの長さ"),
            ] {
                if !present && (*value - width).abs() > 1e-9 {
                    warnings.push(format!("{what}は、その領域がないため使いません"));
                    *value = width;
                }
            }
            (web, boss)
        };
        let (from, to) = match self.direction {
            Side::Normal => (0.0, width),
            Side::Reverse => (-width, 0.0),
            Side::Symmetric => (-width / 2.0, width / 2.0),
        };
        let gap = self
            .groove
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map_or(Ok(0.0), |s| length(ctx, s, "中央の溝の幅"))?;
        if !gap.is_finite() || gap < 0.0 || gap >= width {
            return Err(EvalError::InvalidData(
                "中央の溝の幅は 0 以上、歯の幅より小さくしてください".into(),
            ));
        }
        if (self.herringbone || gap != 0.0)
            && !matches!(
                spec.kind,
                kmb_interchange::GearKind::External | kmb_interchange::GearKind::Internal
            )
        {
            return Err(EvalError::Other(HELICAL_KIND_UNSUPPORTED.into()));
        }
        if (self.herringbone || gap != 0.0) && spec.helix_angle == 0.0 {
            return Err(EvalError::InvalidData(
                "やまばには 0 deg より大きいねじれ角を指定してください".into(),
            ));
        }
        let extrude = |profile, from, to| Recipe::Extrude {
            operation: self.operation,
            profile,
            from,
            to,
            through: false,
            stop: None,
            taper: 0.0,
        };
        if spec.helix_angle != 0.0 && self.spoke_section != SpokeSection::Rectangle {
            // ねじりと腕の断面のスイープは同時に作れない。黙ってどちらかを捨てない。
            return Err(EvalError::Other(HELICAL_SPOKE_SECTION_UNSUPPORTED.into()));
        }
        let wheel = spec.kind == kmb_interchange::GearKind::WormWheel;
        let parts_web = parts.web.is_some();
        let recipe = if spec.kind == kmb_interchange::GearKind::Bevel {
            if self.direction != Side::Normal {
                return Err(EvalError::InvalidData(
                    "かさ歯車は輪郭の平面の法線の向き(円錐の頂点の向き)へ作ります。逆向きにするには置く平面を裏返してください".into(),
                ));
            }
            if self.spoke_section != SpokeSection::Rectangle {
                return Err(EvalError::InvalidData(
                    "かさ歯車に腕は付けられません(腕の断面は長方形のままにしてください)".into(),
                ));
            }
            let distance = spec.cone_distance();
            if width >= distance {
                return Err(EvalError::InvalidData(format!(
                    "歯の幅 {width:.3} mm が円錐の距離 {distance:.3} mm 以上です"
                )));
            }
            warnings.extend(crate::kinds::bevel::width_warning(width, distance));
            bevel_recipe(profile, &parts, &spec, width, boss, self.operation)
        } else if spec.helix_angle != 0.0 {
            if spec.kind == kmb_interchange::GearKind::External
                && self.herringbone
                && gap > 0.0
                && !crate::helical::concentric_holes(&profile, &spec)
            {
                return Err(EvalError::Other(HELICAL_GROOVE_HOLES_UNSUPPORTED.into()));
            }
            crate::helical::recipe(
                &profile,
                &spec,
                from,
                to,
                self.herringbone,
                gap,
                if wheel {
                    Operation::New
                } else {
                    self.operation
                },
            )
            .map_err(EvalError::InvalidData)?
        } else if self.spoke_section != SpokeSection::Rectangle {
            swept::recipe(self, &parts, width, web, boss, from, to)?
        } else if spec.kind.is_pulley() {
            let direction = spec.axis.direction;
            profile.plane.origin = [0, 1, 2].map(|i| profile.plane.origin[i] + direction[i] * from);
            Recipe::Revolve {
                operation: self.operation,
                profile,
                origin: spec.axis.origin,
                dir: direction,
                angle: std::f64::consts::TAU,
            }
        } else if (web - width).abs() < 1e-9 && (boss - width).abs() < 1e-9 {
            // 同じ厚さなら分割する前の輪郭を一度押し出し、余分な面を作らない。
            extrude(profile, from, to)
        } else {
            if self.operation == Operation::Intersect {
                return Err(EvalError::InvalidData("厚さが異なる歯車の交差には対応していません。歯の幅・腕の厚さ・ボスの長さをそろえるか、新しいボディとして作ってください".into()));
            }
            let mut recipes = vec![extrude(parts.rim, from, to)];
            for (part, size) in [(parts.web, web), (parts.boss, boss)] {
                if let Some(part) = part {
                    let (a, b) = self.part_span(from, to, size);
                    recipes.push(extrude(part, a, b));
                }
            }
            Recipe::Many { parts: recipes }
        };
        let mut out = if let Some(shape) = pieces {
            let spans = crate::piece::Spans {
                rim: (from, to),
                web: if parts_web {
                    self.part_span(from, to, web)
                } else {
                    (from, to)
                },
                boss: self.part_span(from, to, boss),
            };
            let body = finish(ctx, recipe, None)?;
            shape.make(self, ctx, body, &spec, spans, &mut warnings)?
        } else if wheel {
            if spec.helix_angle == 0.0 || spec.starts == 0 {
                return Err(EvalError::InvalidData(
                    "ウォームホイールの進み角がありません".into(),
                ));
            }
            // 進み角 tan γ = m z₁ / d₁ から相手のウォームのピッチ円の径を戻す
            let worm_diameter = spec.module * spec.starts as f64 / spec.helix_angle.tan();
            let n = spec.axis.direction;
            let base = [0, 1, 2].map(|i| spec.axis.origin[i] + n[i] * from);
            let tool = worm::wheel_tool(
                ctx,
                &spec,
                &recipe,
                base,
                width,
                worm_diameter,
                &kmb_cad::tag(ctx),
            )?;
            let body = worm::apply(ctx, tool, self.operation, self.target)?;
            Outputs::from([("body".to_string(), kmb_core::Value::Shape(body))])
        } else {
            finish(ctx, recipe, self.target)?
        };
        // 諸元の軸の点は歯の幅の始まりの側に置く
        let n = spec.axis.direction;
        spec.axis.origin = [0, 1, 2].map(|i| spec.axis.origin[i] + n[i] * from);
        spec.face_width = Some(width);
        if self.herringbone {
            spec.hand = kmb_interchange::gear::Hand::Both;
        }
        // ゼネバ車・がんぎ車・カウントホイールは、ジョイントの連動に使う曲線も出す
        if let Some(curve) = kmb_interchange::animation::LeadCurve::from_gear(&spec) {
            out.insert(
                kmb_interchange::animation::LEAD_CURVE_OUTPUT.to_string(),
                curve.to_value(),
            );
        }
        out.insert(GEAR_OUTPUT.to_string(), spec.to_value());
        kmb_core::add_warnings(&mut out, warnings);
        Ok(out)
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        rename(self, old, new)
    }
}

impl GearBody {
    /// 層で作る種類(ピン車・フェース歯車)のボディ。厚さは輪郭の欄で決まるので、歯の幅の欄は使わない。
    fn layered(
        &self,
        ctx: &mut EvalCtx<'_>,
        mut spec: GearSpec,
        layers: &[crate::hub::Layer],
        specified_width: f64,
    ) -> Result<Outputs, EvalError> {
        if self.herringbone
            || self.web.is_some()
            || self.boss.is_some()
            || self.groove.is_some()
            || self.spoke_section != SpokeSection::Rectangle
        {
            return Err(EvalError::InvalidData(format!(
                "{}には腕・ボス・やまば・腕の断面を指定できません",
                spec.kind.label()
            )));
        }
        if self.operation == Operation::Intersect {
            return Err(EvalError::InvalidData(format!(
                "{}の交差には対応していません。新しいボディ・結合・切り取りを選んでください",
                spec.kind.label()
            )));
        }
        let top = layers.iter().map(|l| l.to).fold(0.0, f64::max);
        let mut warnings = Vec::new();
        if !self.width.trim().is_empty() && (specified_width - top).abs() > 1e-9 {
            warnings.push(format!(
                "{}は歯の幅を使いません。輪郭の欄で決まる高さ {top:.3} mm で作りました",
                spec.kind.label()
            ));
        }
        let shift = |v: f64| match self.direction {
            Side::Normal => v,
            Side::Reverse => -v,
            Side::Symmetric => v - top / 2.0,
        };
        let parts = layers
            .iter()
            .map(|l| {
                let (a, b) = (shift(l.from), shift(l.to));
                Recipe::Extrude {
                    operation: self.operation,
                    profile: l.profile.clone(),
                    from: a.min(b),
                    to: a.max(b),
                    through: false,
                    stop: None,
                    taper: 0.0,
                }
            })
            .collect();
        let mut out = finish(ctx, Recipe::Many { parts }, self.target)?;
        let from = shift(0.0).min(shift(top));
        let n = spec.axis.direction;
        spec.axis.origin = [0, 1, 2].map(|i| spec.axis.origin[i] + n[i] * from);
        spec.face_width = Some(top);
        out.insert(GEAR_OUTPUT.to_string(), spec.to_value());
        kmb_core::add_warnings(&mut out, warnings);
        Ok(out)
    }

    /// ウォームのボディ。長さは輪郭の軸を含む断面の長さで、歯の幅の欄は使わない。
    fn worm(
        &self,
        ctx: &EvalCtx<'_>,
        mut spec: GearSpec,
        length: f64,
        specified: f64,
    ) -> Result<Outputs, EvalError> {
        let mut warnings = Vec::new();
        if !self.width.trim().is_empty() && (specified - length).abs() > 1e-9 {
            warnings.push(format!(
                "ウォームの歯の幅は使いません。輪郭のウォームの長さ {length:.3} mm で作りました"
            ));
        }
        if self.herringbone || self.groove.is_some() || self.web.is_some() || self.boss.is_some() {
            return Err(EvalError::InvalidData(
                "ウォームにやまば・中央の溝・腕・ボスは指定できません".into(),
            ));
        }
        let from = match self.direction {
            Side::Normal => 0.0,
            Side::Reverse => -length,
            Side::Symmetric => -length / 2.0,
        };
        let n = spec.axis.direction;
        spec.axis.origin = [0, 1, 2].map(|i| spec.axis.origin[i] + n[i] * from);
        let tool = worm::worm_tool(ctx, &spec, spec.axis.origin, length, &kmb_cad::tag(ctx))?;
        let body = worm::apply(ctx, tool, self.operation, self.target)?;
        spec.face_width = Some(length);
        let mut out: Outputs = [
            ("body".to_string(), kmb_core::Value::Shape(body)),
            (GEAR_OUTPUT.to_string(), spec.to_value()),
        ]
        .into();
        kmb_core::add_warnings(&mut out, warnings);
        Ok(out)
    }
}

/// かさ歯車: 外端の断面と、円錐の頂点へ (R − b)/R に縮めた内端の断面をロフトでつなぐ(歯は頂点へ
/// まっすぐ細くなる)。外端と内端の面は軸に直角の平面(背円錐の面でない)。ボスは外端の面から頂点と
/// 逆の向きに伸ばし、歯の内へ少し食い込ませて、同じ平面で接する和を作らない。
fn bevel_recipe(
    outer: Profile,
    parts: &Parts,
    spec: &GearSpec,
    width: f64,
    boss: f64,
    operation: Operation,
) -> Recipe {
    let (k, depth) = crate::kinds::bevel::inner(spec.cone_distance(), width, spec.cone_angle);
    let n = kmb_core::kernel::normalize(spec.axis.direction);
    let center = spec.axis.origin;
    let mut inner = outer.clone();
    inner.plane.origin =
        [0, 1, 2].map(|i| center[i] + k * (outer.plane.origin[i] - center[i]) + n[i] * depth);
    for region in &mut inner.regions {
        for ring in std::iter::once(&mut region.outer).chain(&mut region.holes) {
            for e in &mut ring.edges {
                e.segment = crate::tooth::scaled(&e.segment, k);
            }
        }
    }
    let loft = Recipe::Loft {
        operation,
        sections: vec![outer, inner],
        rails: Vec::new(),
        point: None,
        at_start: false,
    };
    match &parts.boss {
        Some(b) => Recipe::Many {
            parts: vec![
                loft,
                Recipe::Extrude {
                    operation,
                    profile: b.clone(),
                    from: -boss,
                    to: depth / 2.0,
                    through: false,
                    stop: None,
                    taper: 0.0,
                },
            ],
        },
        None => loft,
    }
}

/// 歯車のボディの種類を登録する。ツールバーには出さない(操作「歯車」が輪郭と一緒に足す)。
pub fn register(reg: &mut Registry) {
    use kmb_core::Field;
    reg.register_described(
        kmb_cad::solid(GEAR_BODY, "歯車のボディ")
            .icon("gears")
            .hint("歯車の輪郭を歯の幅だけ押し出すかねじって立体にする。やまばは中央で左右の歯すじを合わせる")
            .aliases("はぐるま gear ぎあ ぼでぃ")
            .field(Field::output("gear", "歯車の輪郭", GEAR_OUTPUT))
            .field(Field::choice("part", "作る部分", &[("wheel", "車"), ("anchor", "アンカー"), ("mate", "つめ・駆動車")]).help("がんぎ車はアンカー、つめ車はつめ、ゼネバ車は駆動車を、車と別のボディにする。両方を作る時はボディをもう 1 つ足す。厚さは歯の幅の欄で決める。駆動車はピンを支える腕の円板を、歯の幅の始まりの側へ 1 段ずらして重ねる").only_reference_of_type("gear", crate::GEAR, "kind", "escape_wheel|ratchet|geneva", "external"))
            .field(
                Field::opt_expr("width", "歯の幅")
                    .length()
                    .help("空なら鎖車は鎖の内幅の 0.93 倍か 0.95 倍、ほかの歯車は 10 mm。ベルト車とロープ車は輪郭の幅、ウォームは輪郭のウォームの長さを使い、値が違う時は注意を出す"),
            )
            .field(
                Field::opt_expr("web", "腕の厚さ")
                    .length()
                    .help("空なら歯の幅"),
            )
            .field(
                Field::opt_expr("boss", "ボスの長さ")
                    .length()
                    .help("空なら歯の幅"),
            )
            .field(Field::choice("spoke_section", "腕の断面", &[("rectangle", "長方形"), ("ellipse", "楕円"), ("cross", "十字")]).help("腕用。長方形は厚さ一定。楕円と十字は幅と厚さを同じ比で変え、先の厚さは腕の厚さ × 先の幅 / 付け根の幅。腕のある輪郭を選ぶ。楕円と十字の交差には未対応。新しいボディとして作る"))
            .field(Field::choice(
                "alignment",
                "腕とボスの位置",
                &[("centered", "中央にそろえる"), ("start", "片側にそろえる")],
            ))
            .field(Field::choice(
                "direction",
                "方向",
                &[
                    ("normal", "法線の向き"),
                    ("reverse", "逆向き"),
                    ("symmetric", "対称"),
                ],
            ))
            .field(Field::bool("herringbone", "やまば").help("はすばは腕とボスも歯の幅にそろえ、穴とキー溝を含む円板全体をねじる").only_reference_of_type("gear",crate::GEAR,"kind","external|internal","external"))
            .field(Field::opt_expr("groove", "中央の溝の幅").length().help("やまばの時に使う。0 mm なら溝なし。歯の幅より小さくする。軽くする穴やキー溝があれば 0 mm にする").only_reference_of_type("gear",crate::GEAR,"kind","external|internal","external"))
            .field(Field::opt_expr("split", "割る").unitless().step(2.0, 2.0).help("割る数。2 なら軸を通る平面で 2 つのボディに分け、リムの内側とボスの外側に耳を付けてボルトの通し穴を開ける。空か 0 なら割らない。穴は耳の外の空いた所へ抜けるので、円板は腕の厚さを歯の幅より薄くするか、ウェブを腕にする").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::opt_expr("split_angle", "割る線の角").angle().help("輪郭の平面の X から測る。空なら 0 deg").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::opt_expr("lug_width", "耳の幅").length().help("半径の向きの幅。空ならボルトの穴の径の 2 倍").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::opt_expr("lug_thickness", "耳の厚さ").length().help("割る面から片側への厚さ。空ならボルトの穴の径の 1.5 倍").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::opt_expr("bolt_hole", "ボルトの穴の径").length().help("空ならねじの呼び M8 の通し穴(中級)の径").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::bool("inserted_teeth", "植え歯").help("リムに歯の数だけ長方形のほぞ穴を開け、歯を 1 枚ずつ別のボディにする。歯の根はほぞ穴に入る長方形").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::opt_expr("mortise_width", "ほぞ穴の幅").length().help("植え歯の時に使う。空ならモジュールの 0.8 倍").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::opt_expr("mortise_depth", "ほぞ穴の深さ").length().help("植え歯の時に使う。空ならリムの帯の 0.6 倍(帯が無ければモジュール)").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .field(Field::opt_expr("mortise_clearance", "ほぞのすき間").length().help("ほぞとほぞ穴の間。幅は両側、深さは底に取る。空なら 0.1 mm").only_reference_of_type("gear", crate::GEAR, "kind", "external", "external"))
            .fields(operation_fields()),
        |d| {
            let g: GearBody = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(g))
        },
    );
    crate::piece::register(reg);
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 確かめること: 歯の幅の全方向で、腕とボスの中央そろえ・片側そろえを保つ。
    #[test]
    fn all_part_spans_preserve_alignment_for_both_short_and_long_parts() {
        for (direction, alignment, from, to, short, long) in [
            (
                Side::Normal,
                Alignment::Centered,
                0.0,
                8.0,
                (2.5, 5.5),
                (-2.0, 10.0),
            ),
            (
                Side::Reverse,
                Alignment::Centered,
                -8.0,
                0.0,
                (-5.5, -2.5),
                (-10.0, 2.0),
            ),
            (
                Side::Symmetric,
                Alignment::Centered,
                -4.0,
                4.0,
                (-1.5, 1.5),
                (-6.0, 6.0),
            ),
            (
                Side::Normal,
                Alignment::Start,
                0.0,
                8.0,
                (0.0, 3.0),
                (0.0, 12.0),
            ),
            (
                Side::Reverse,
                Alignment::Start,
                -8.0,
                0.0,
                (-3.0, 0.0),
                (-12.0, 0.0),
            ),
            (
                Side::Symmetric,
                Alignment::Start,
                -4.0,
                4.0,
                (-4.0, -1.0),
                (-4.0, 8.0),
            ),
        ] {
            let body = GearBody {
                direction,
                alignment,
                ..GearBody::new(FeatureId(1))
            };
            assert_eq!(body.part_span(from, to, 3.0), short);
            assert_eq!(body.part_span(from, to, 12.0), long);
        }
    }
}
