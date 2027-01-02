//! 2D スケッチ。要素(点・線分・円・円弧・楕円・スプライン・円錐曲線)と拘束を持ち、寸法は式で
//! パラメータを参照できる。楕円・スプライン・円錐曲線は、輪郭や彫刻の線に出す時に線分と円弧の
//! 並び(バイアーク、許容差 [`ARC_TOLERANCE`])にする。
//!
//! タイムラインには `cad.sketch@1` として載る。出力は `sketch` スロットに
//! [`SOLUTION_TYPE`] 型の [`Solution`]、`profile` スロットに [`PROFILE_TYPE`] 型の
//! 閉じた輪郭([`kmb_core::Profile`])、`curves` スロットに補助線でない線の全部
//! ([`kmb_core::Curves`]。彫刻に使う)、`paths` スロットに [`PATHS_TYPE`] 型の、補助線も含めた
//! 線分・円弧・円と要素の番号(文字を沿わせる線に使う)、`points` スロットにコアの点の集まり
//! ([`kmb_core::Points`]。穴や回転の軸が読む)を入れる。他のモジュールは `points`・`profile`・
//! `curves` だけを読めば、この crate に依存しなくて済む。

mod arrange;
mod auto_constrain;
mod chain;
mod clip;
mod collapse;
mod commands;
mod corner;
mod curve;
mod curve_corner;
#[cfg(test)]
mod datum_projection_tests;
mod dimension;
mod display;
mod draw;
mod draw_core;
mod edit;
mod ends;
mod face_trace;
mod find;
mod follow;
mod free_offset;
mod freeform;
mod geom;
mod groups;
mod hold;
mod import;
mod joints;
mod label;
mod model;
mod modify;
mod names;
mod offset;
mod offset_copy;
mod offset_follow;
mod origin;
mod pattern;
mod pattern_expr;
#[cfg(test)]
mod pattern_expr_tests;
mod profile;
mod projected_corner;
mod reference;
mod section;
mod silhouette;
mod solver;
mod tools;
mod zero_length;

pub use auto_constrain::{
    AUTO_ANGLE_DEG, AUTO_GAP, AutoGroup, AutoOptions, AutoResult, Suggestion,
    apply as apply_suggestions, auto_constrain, measured_values, with_origin,
};
pub use clip::Clip;
pub use collapse::{COLLAPSE_MM, FAR_MM, collapse_after, collapse_reason, collapsed, refusal};
pub use commands::{
    ADD_SKETCH, REDEFINE_PLANE, SKETCH_ON_FACE, SketchCommands, insert_feature, insert_file,
    insert_imported, picked_sketch_plane, selected_sketch,
};
pub use curve::{
    conic_preview, ellipse_minor_point, ellipse_preview, spline_preview, spline_preview_degree,
};
pub use dimension::{
    DimensionPreview, describe, dimension_for, measure, own_end, preview_dimension, radius,
};
pub use display::{DISPLAY_SETTINGS, DimFormat, MAX_DIGITS, SketchSettings, dim_format};
pub use draw::{circle_tangent_to_lines, circumcenter};
pub use draw_core::edge_polygon_preview;
pub use edit::{Hit, refs};
pub use ends::{LooseEnds, loose_ends, on_curve, tie_ends};
pub use face_trace::{FaceTrace, face_along, face_trace_refs, face_traces};
pub use import::{
    APPROX_TOL, Affine, Imported, Place, Shape, WELD_TOL, approximate, approximate_tol,
    ellipse_from_conjugate, shapes_bounds, transform_shape,
};
pub use joints::CornerRefusal;
pub use kmb_sketch_solver::curve::ARC_TOLERANCE;
pub use label::line_crossing;
pub use model::{
    Constraint, ConstraintId, ConstraintKind, Entity, EntityId, FaceOrigin, ID_LIMIT, NextIds,
    OffsetPart, Projection, ProjectionSource, Sketch, SketchPlane,
};
pub use modify::{Chamfer, Continuity, Links, Moved, Transform};
pub use offset::OFFSET_BRANCHES;
pub use offset_copy::CopyFit;
pub use origin::{
    Corner, FaceSpot, corner_spot, default_origin, face_plane, face_spots, gear_origin,
};
pub use pattern::{
    AngularSpacing, CircularPattern, DistanceType, Pattern, PatternAxis, PatternCenter,
    PatternCopy, PatternDef, PatternDirection, PatternId, RectangularPattern,
};
pub use pattern_expr::{COPY_ID_BASE, DirectionExpressions, PatternExpressions};
pub use profile::{
    curves_of, entity_segments, faces_of, interior_point, open_ends_of, outline_within, profile_of,
    regions_of_segments, winding,
};
pub use reference::{
    ITEMS_TYPE, ItemShape, RefItem, RefShape, Refreshed, SketchItem, SketchItems, body_edge_refs,
    body_refs, datum_axis_ref, ends_keep_order, flat_circle_refs, origin_ref, refresh_projections,
    refresh_projections_with_values, sketch_items, sketch_refs,
};
pub use section::{SECTION_TOL, section, section_pieces, section_refs, section_segments};
pub use silhouette::{BODY_MESH_TOL, face_under, samples as reference_samples, silhouette_refs};
pub use solver::{
    FreedomReport, NO_SHAPE, SketchError, Solution, SolveStatus, freedom_report,
    inconsistency_reason, redundant_with, solve, solve_dragging,
};
pub use tools::Spot;
pub use zero_length::ZeroSpan;

/// 寸法の名前と式の部品。3D スケッチ(kmb-sketch-3d)も同じ決まりで名前を付け、式を計算する。
pub mod dims {
    pub use crate::label::scaled;
    pub use crate::names::{
        DimConstraint, DimExpr, checked, dim_exprs, eval_dims, is_own_name, name_dims, rename_in,
        set_dim_value,
    };
}

use kmb_core::{
    Dim, EvalCtx, EvalError, Feature, InputRef, Outputs, Payload, Plane, Profile, Registry, Value,
    expr_inputs,
};
use std::collections::HashMap;

pub const SKETCH: &str = "cad.sketch@1";
pub const SOLUTION_TYPE: &str = "sketch.solution@1";
pub const PROFILE_TYPE: &str = kmb_core::PROFILE_TYPE;
/// 補助線も含めた線分・円弧・円と要素の番号(`Vec<(EntityId, Segment)>`)。コアの
/// [`kmb_core::Lines`] と同じ形で、ほかの機能(スイープの経路)はコアの型で読む
pub const PATHS_TYPE: &str = kmb_core::LINES_TYPE;

pub fn register(reg: &mut Registry) {
    reg.register_described(
        kmb_core::Descriptor::new(SKETCH, kmb_core::category::SKETCH, "スケッチ")
            .icon("sketch")
            .hint("平面の上に線と円を描き、拘束と寸法で形を決める")
            .aliases("すけっち sketch")
            .retarget(kmb_core::Retarget::Plane {
                key: "plane".into(),
            })
            .field(freedom_field())
            .no_raw_editor(),
        |d| {
            let s: Sketch = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(s))
        },
    );
}

/// 専用の編集器で、解から求めた自由度を表示する読み取り専用の欄。文書へ値は保存しない。
pub fn freedom_field() -> kmb_core::Field {
    kmb_core::Field::info("freedom","自由度")
        .help("全体の自由度と、自由な要素の番号・自由度を表示します。行にかざすと光り、クリックすると強調が残ります。同じ動きを共有する要素があるので、各行の数は合計できません。")
}

/// 出力の値から輪郭を取り出す。
pub fn profile_value(v: &Value) -> Option<Profile> {
    Profile::from_value(v)
}

/// スケッチの平面を、面の参照ならカーネルに問い合わせて求める。
pub fn resolve_plane(plane: &SketchPlane, ctx: &EvalCtx<'_>) -> Result<Plane, EvalError> {
    resolve_plane_noting(plane, ctx).map(|(p, _)| p)
}

/// [`resolve_plane`] と、面の上のスケッチの原点の角が見つからなかった時の知らせ。
pub fn resolve_plane_noting(
    plane: &SketchPlane,
    ctx: &EvalCtx<'_>,
) -> Result<(Plane, Option<String>), EvalError> {
    Ok(match plane {
        SketchPlane::Xy => (Plane::XY, None),
        SketchPlane::Yz => (Plane::YZ, None),
        SketchPlane::Zx => (Plane::ZX, None),
        SketchPlane::Face {
            feature,
            face,
            origin,
        } => {
            let shape = match ctx.output(*feature, "body")? {
                Value::Shape(h) => *h,
                _ => {
                    return Err(EvalError::InvalidData(
                        "参照先がソリッドではありません".into(),
                    ));
                }
            };
            face_plane(ctx.kernel(), shape, face, origin).map_err(EvalError::InvalidData)?
        }
        SketchPlane::Datum { feature } => (kmb_interchange::datum_plane(ctx, *feature)?, None),
    })
}

/// 面に置いたスケッチを計算した時の置き場(`placed` の出力)。次の計算で前の結果
/// ([`kmb_core::EvalCtx::previous`])と比べ、置いた面が動いたことを知らせるためだけに持つ派生物で、
/// 文書には保存しない。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Placed {
    /// スケッチが指している面の名前(文書に書いた名前)
    face: String,
    origin: FaceOrigin,
    /// 面から求めた平面(スケッチ自身のオフセットを足す前)
    plane: Plane,
}

impl Payload for Placed {
    const TYPE: &'static str = "sketch.placed@1";
}

/// 置いた面が前の計算から動いた・向きが変わった時の知らせ。面と原点の指し方が前と同じ時だけ比べる
/// (スケッチ自身で面や原点を選び直した時は知らせない)。面が見つからない時は誤りで止めるので、
/// ここに来るのは面が見つかって位置だけが変わった時。誤りにはせず、描いた線の位置を確かめるよう促す。
fn moved_face_note(now: &Placed, before: Option<&Value>) -> Option<String> {
    let before = Placed::from_value(before?)?;
    if before.face != now.face || before.origin != now.origin {
        return None;
    }
    let (a, b) = (before.plane, now.plane);
    let moved = (0..3)
        .map(|i| (b.origin[i] - a.origin[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let turned = dot(a.x_axis, b.x_axis) < 1.0 - 1e-9 || dot(a.y_axis, b.y_axis) < 1.0 - 1e-9;
    if turned {
        Some(format!(
            "置いた面 {} の向きが前の変更で変わり、スケッチも一緒に向きを変えました。描いた線の位置を確かめてください",
            now.face
        ))
    } else if moved > 1e-6 {
        Some(format!(
            "置いた面 {} が前の変更で {moved:.2} mm 動き、スケッチも一緒に動きました。描いた線の位置を確かめてください",
            now.face
        ))
    } else {
        None
    }
}

/// 補助線も含めた線分・円弧・円と要素の番号(`paths` の出力)。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Paths(pub Vec<(EntityId, kmb_core::Segment)>);

impl Payload for Paths {
    const TYPE: &'static str = PATHS_TYPE;
}

impl Payload for Solution {
    const TYPE: &'static str = SOLUTION_TYPE;
}

/// 解けない時だけ付ける派生出力の説明。既存の解と保存する文書の形は変えない。
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
struct SolveDiagnosis(String);

impl Payload for SolveDiagnosis {
    const TYPE: &'static str = "sketch.diagnosis@1";
}

/// 元に付いて行けない写した要素の番号の派生出力。ある時だけ付ける([`STRAYED_OUTPUT`]・[`DRAGGED_OUTPUT`])。
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
struct Strayed(Vec<EntityId>);

impl Payload for Strayed {
    const TYPE: &'static str = "sketch.strayed@1";
}

/// 元の形から離れた写した要素の出力の名前(画面がその線を見分けて描く)。
pub const STRAYED_OUTPUT: &str = "strayed";

/// 元の形が見つからず、端でつながるほかの写した要素と一緒に動いた要素の出力の名前(画面の欄が使う)。
pub const DRAGGED_OUTPUT: &str = "dragged";

/// 出力 [`STRAYED_OUTPUT`]・[`DRAGGED_OUTPUT`] の中身。
pub fn strayed_of(value: &Value) -> Vec<EntityId> {
    Strayed::from_value(value).map_or_else(Vec::new, |s| s.0)
}

/// 破断で分けた片と元の線、パターンの写しと元の線の対応を、出力の線の名前(`e21` → `e13`)にしたもの。
fn split_curves(sketch: &Sketch) -> kmb_interchange::split::SplitCurves {
    let named =
        |(line, from): (&EntityId, &EntityId)| (format!("e{}", line.0), format!("e{}", from.0));
    let copies = sketch.patterns.iter().flat_map(|p| {
        let all = p.copies.iter().chain(&p.dropped);
        all.flat_map(|c| c.entities.iter().zip(&c.from))
    });
    kmb_interchange::split::SplitCurves {
        pieces: sketch.split_from.iter().map(named).collect(),
        copies: copies.map(named).collect(),
        made_from: (!sketch.patterns.is_empty()).then_some(COPY_ID_BASE),
    }
}

/// 出力の値から、補助線も含めた線を取り出す。
pub fn paths_of(v: &Value) -> Option<Vec<(EntityId, kmb_core::Segment)>> {
    Paths::from_value(v).map(|p| p.0)
}

/// 出力の値から解を取り出す。
pub fn solution_of(v: &Value) -> Option<Solution> {
    Solution::from_value(v)
}

/// 解の点を、コアの点の集まりにする。
pub fn points_of(sol: &Solution, plane: Plane) -> kmb_core::Points {
    kmb_core::Points {
        plane,
        points: sol
            .points
            .iter()
            .map(|(id, p)| (kmb_core::PointId(id.0), *p))
            .collect(),
        lone: sol.lone.iter().map(|id| kmb_core::PointId(id.0)).collect(),
    }
}

impl Feature for Sketch {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut out: Vec<InputRef> = self.plane.inputs();
        for f in self.projections.iter().filter_map(|p| p.source.feature()) {
            let i = InputRef::Output {
                feature: f,
                slot: "body".into(),
            };
            if !out.contains(&i) {
                out.push(i);
            }
        }
        // 別のスケッチから写した要素は、そのスケッチの要素の出力を読む(K8)
        for f in self.projections.iter().filter_map(|p| p.source.sketch()) {
            let i = InputRef::Output {
                feature: f,
                slot: "items".into(),
            };
            if !out.contains(&i) {
                out.push(i);
            }
        }
        for feature in self
            .projections
            .iter()
            .filter_map(|p| p.source.datum_axis())
        {
            let input = InputRef::Output {
                feature,
                slot: kmb_interchange::DATUM_OUTPUT.into(),
            };
            if !out.contains(&input) {
                out.push(input);
            }
        }
        let offset = self.offset.as_deref();
        let values = self
            .constraints
            .iter()
            .filter(|c| !c.reference)
            .filter_map(|c| c.kind.value());
        for v in offset.into_iter().chain(values).chain(
            self.patterns
                .iter()
                .filter_map(|p| p.expressions.as_ref())
                .flat_map(|e| e.fields().into_iter().map(|f| f.expr)),
        ) {
            for i in expr_inputs(v)? {
                // 同じスケッチの寸法の名前は、スケッチの中で解く
                let own = matches!(&i, InputRef::Param { name } if self.is_own_name(name));
                if !own && !out.contains(&i) {
                    out.push(i);
                }
            }
        }
        Ok(out)
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let values =
            dimension_values(self, &|n| ctx.param(n).ok()).map_err(EvalError::InvalidData)?;
        let (base, noted) = resolve_plane_noting(&self.plane, ctx)?;
        let placed = match &self.plane {
            SketchPlane::Face { face, origin, .. } => Some(Placed {
                face: face.clone(),
                origin: origin.clone(),
                plane: base,
            }),
            _ => None,
        };
        let plane = match &self.offset {
            Some(src) => base.offset(
                offset_value(src, &|s| ctx.expr(s).map_err(|e| e.to_string()))
                    .map_err(EvalError::InvalidData)?,
            ),
            None => base,
        };
        let mut strayed = Vec::new();
        let mut dragged = Vec::new();
        // 写した要素の位置を元の形から取り直す(元の寸法を変えると、描いた形がついてくる)
        let mut sketch = self.clone();
        let mut warnings: Vec<String> = noted.into_iter().collect();
        warnings.extend(
            placed
                .as_ref()
                .and_then(|p| moved_face_note(p, ctx.previous("placed"))),
        );
        if !sketch.projections.is_empty() {
            let mut refs = vec![origin_ref(&plane)];
            let mut bodies: Vec<kmb_core::FeatureId> = sketch
                .projections
                .iter()
                .filter_map(|p| p.source.feature())
                .collect();
            bodies.sort();
            bodies.dedup();
            for f in bodies {
                if let Value::Shape(h) = ctx.output(f, "body")? {
                    let h = *h;
                    let edges = body_refs(ctx.kernel(), f, h, &plane);
                    // 面の縁を写した辺は、平面から遠い面の辺のこともある
                    let rims = body_edge_refs(ctx.kernel(), f, h, &plane);
                    // 交差とシルエットと垂直な面の跡は網から求め直す(画面と同じ細かさで、線の数え方をそろえる)
                    let uses = |pick: fn(&ProjectionSource) -> bool| {
                        sketch
                            .projections
                            .iter()
                            .any(|p| p.source.feature() == Some(f) && pick(&p.source))
                    };
                    let section = uses(|s| matches!(s, ProjectionSource::Section { .. }));
                    let outline = uses(|s| matches!(s, ProjectionSource::Silhouette { .. }));
                    let traces = uses(|s| matches!(s, ProjectionSource::FaceTrace { .. }));
                    if (section || outline || traces)
                        && let Ok(mesh) = ctx.kernel().mesh(h, BODY_MESH_TOL)
                    {
                        if section {
                            refs.extend(section_refs(&mesh, &plane, f));
                        }
                        if outline {
                            refs.extend(silhouette_refs(&mesh, &plane, f, &edges));
                        }
                        if traces {
                            refs.extend(face_trace_refs(&mesh, &plane, f, &rims));
                        }
                    }
                    refs.extend(edges);
                    refs.extend(rims);
                }
            }
            let mut sketches: Vec<kmb_core::FeatureId> = sketch
                .projections
                .iter()
                .filter_map(|p| p.source.sketch())
                .collect();
            sketches.sort();
            sketches.dedup();
            for f in sketches {
                if let Some(items) = SketchItems::from_value(ctx.output(f, "items")?) {
                    refs.extend(sketch_refs(&items, f, &plane));
                }
            }
            for pr in &sketch.projections {
                if let Some(f) = pr.source.datum_axis() {
                    let axis = kmb_interchange::DatumAxis::from_value(
                        ctx.output(f, kmb_interchange::DATUM_OUTPUT)?,
                    )
                    .ok_or_else(|| {
                        EvalError::InvalidData(format!(
                            "投影元 {} は作業軸ではありません。作業軸を選び直してください",
                            f.0
                        ))
                    })?;
                    refs.push(datum_axis_ref(axis, f, &plane).map_err(EvalError::InvalidData)?);
                }
            }
            let refreshed = refresh_projections_with_values(&mut sketch, &refs, &values)
                .map_err(EvalError::InvalidData)?;
            let lost = refreshed.lost;
            strayed = refreshed.strayed;
            dragged = refreshed.dragged;
            if sketch
                .projections
                .iter()
                .any(|p| p.source.datum_axis().is_some() && lost.contains(&p.entity))
            {
                return Err(EvalError::InvalidData("作業軸の投影が線から点、または点から線に変わりました。投影を選び直してください".into()));
            }
            let names = |ids: &[EntityId]| {
                let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
                ids.join(", ")
            };
            let (moved, still): (Vec<EntityId>, Vec<EntityId>) =
                lost.iter().partition(|e| dragged.contains(e));
            for (ids, place) in [
                (still, "前の位置のまま"),
                (moved, "端でつながるほかの写した線と一緒に動きました"),
            ] {
                if !ids.is_empty() {
                    let faces = sketch
                        .projections
                        .iter()
                        .filter(|p| ids.contains(&p.entity))
                        .filter(|p| matches!(p.source, ProjectionSource::FaceTrace { .. }))
                        .count();
                    let what = match faces {
                        0 => "辺や角",
                        n if n == ids.len() => "面",
                        _ => "辺・角・面",
                    };
                    warnings.push(format!(
                        "写した要素 {} の元の{what}が見つかりません({place})",
                        names(&ids)
                    ));
                }
            }
            if !strayed.is_empty() {
                warnings.push(format!(
                    "写した要素 {} が元の辺から離れています(端でつながるほかの写した線に合わせました)。消して写し直してください",
                    names(&strayed)
                ));
            }
        }
        let sketch = sketch
            .evaluated_patterns(&values)
            .map_err(EvalError::InvalidData)?;
        let sketch = &sketch;
        let solution = solve(sketch, &values).map_err(|e| EvalError::InvalidData(e.to_string()))?;
        // 壊れたスプライン(点が足りない・節点が壊れている・点が重なる)は黙って消さず、このスケッチと
        // その下流だけを誤りにする(ほかの機能は計算する)
        if let Some(reason) = sketch.spline_fault(&solution) {
            return Err(EvalError::InvalidData(reason));
        }
        let (profile, _) = profile_of(&default_profile_sketch(sketch), &solution, plane);
        let faces = faces_of(sketch, &solution, plane);
        let curves = curves_of(sketch, &solution, plane);
        let paths = Paths(entity_segments(sketch, &solution, true));
        let items = sketch_items(sketch, &solution, plane);
        let mut out: Outputs = [
            ("points".to_string(), points_of(&solution, plane).to_value()),
            ("sketch".to_string(), solution.to_value()),
            ("profile".to_string(), profile.to_value()),
            ("faces".to_string(), faces.to_value()),
            ("curves".to_string(), curves.to_value()),
            ("paths".to_string(), paths.to_value()),
            ("items".to_string(), items.to_value()),
            (
                kmb_interchange::split::SPLIT_OUTPUT.to_string(),
                split_curves(sketch).to_value(),
            ),
        ]
        .into();
        if let Some(reason) = inconsistency_reason(sketch, &solution) {
            // 解けない時の位置は寸法と合わない。そのまま後ろの機能に渡すと、寸法と違う大きさの形が黙って
            // できるので使わせない(解と線は残し、スケッチを見て直せるようにする)
            kmb_core::withhold(
                &mut out,
                format!("スケッチの寸法か拘束を直してください。{reason}"),
            );
            out.insert("diagnosis".into(), SolveDiagnosis(reason).to_value());
        }
        if let Some(p) = placed {
            out.insert("placed".into(), p.to_value());
        }
        for (name, ids) in [(STRAYED_OUTPUT, strayed), (DRAGGED_OUTPUT, dragged)] {
            if !ids.is_empty() {
                out.insert(name.into(), Strayed(ids).to_value());
            }
        }
        kmb_core::add_warnings(&mut out, warnings);
        Ok(out)
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        Ok(self
            .renamed(old, new)?
            .map(|s| serde_json::to_value(&s).expect("スケッチは JSON にできる")))
    }

    fn model_params(&self) -> Vec<kmb_core::ModelParam> {
        Sketch::model_params(self)
    }

    fn name_model_params(&self, names: &mut kmb_core::Names) -> Option<serde_json::Value> {
        self.with_dim_names(names)
            .map(|s| serde_json::to_value(&s).expect("スケッチは JSON にできる"))
    }

    fn set_model_param(&self, name: &str, expr: &str) -> Option<serde_json::Value> {
        self.with_dim_value(name, expr)
            .map(|s| serde_json::to_value(&s).expect("スケッチは JSON にできる"))
    }
}

/// 既定の輪郭(押し出しで領域を選ばない時の `profile`)に使う形。置いた面の縁を写した線(面に
/// スケッチを作った時の自動の投影。K7)は、ほかに描いた線があれば補助線とみなす。面の上に円を描いて
/// 領域を選ばずに押し出すと、前と同じく円だけを押し出す。領域を選べば(`faces`)面の縁で囲まれた
/// 領域も押し出せる(Kie の決定 2026-10-19: 面の縁は押し出せる輪郭として写す)。
fn default_profile_sketch(sketch: &Sketch) -> std::borrow::Cow<'_, Sketch> {
    let SketchPlane::Face { feature, face, .. } = &sketch.plane else {
        return std::borrow::Cow::Borrowed(sketch);
    };
    let outline: Vec<EntityId> = sketch
        .projections
        .iter()
        .filter(|p| {
            matches!(&p.source, ProjectionSource::Edge { feature: f, faces } if f == feature && faces.contains(face))
        })
        .map(|p| p.entity)
        .collect();
    let drawn = sketch
        .entities
        .iter()
        .any(|e| e.is_curve() && !e.is_construction() && !outline.contains(&e.id()));
    if outline.is_empty() || !drawn {
        return std::borrow::Cow::Borrowed(sketch);
    }
    let mut s = sketch.clone();
    for e in &mut s.entities {
        if outline.contains(&e.id())
            && let Some(c) = e.construction_mut()
        {
            *c = true;
        }
    }
    std::borrow::Cow::Owned(s)
}

/// 平面からずらす距離の式を mm にする(長さの単位でなければ誤り)。
pub fn offset_value(
    src: &str,
    eval: &dyn Fn(&str) -> Result<kmb_core::Quantity, String>,
) -> Result<f64, String> {
    let q = eval(src)?;
    if q.dim != Dim::LENGTH {
        return Err(format!(
            "平面からの距離 `{src}` は長さの単位が必要です(値: {q})"
        ));
    }
    Ok(q.value)
}

/// 寸法の式を評価し、ソルバに渡す値(長さは mm、角度は rad)にする。`lookup` はパラメータの
/// 名前から値を引く(同じスケッチの寸法の名前はスケッチの中で解く)。単位の無い値は mm
/// (角度は deg)として読む。単位の次元が違う式や、負の長さは誤りにする。参照寸法は解かないので
/// 値を求めない。
pub fn dimension_values(
    sketch: &Sketch,
    lookup: &dyn Fn(&str) -> Option<kmb_core::Quantity>,
) -> Result<HashMap<ConstraintId, f64>, String> {
    let dims = sketch.dim_exprs()?;
    let qs = names::eval_dims(&dims, lookup)?;
    let mut values = HashMap::new();
    for d in &dims {
        let q = qs[&d.id];
        let v = if let Some(max) = d.count_max {
            if !q.dim.is_none()
                || !q.value.is_finite()
                || q.value.fract() != 0.0
                || q.value < 1.0
                || q.value > max as f64
            {
                return Err(format!(
                    "パターンの数 `{}` は単位なしの 1〜{max} の整数にしてください",
                    d.expr
                ));
            }
            q.value
        } else {
            d.checked(q)?
        };
        values.insert(d.id, v);
    }
    Ok(values)
}

/// この crate の名乗り(登録する種類と操作)。組み立て(kmb-bundle)が 1 回だけ並べる。
pub fn module() -> kmb_core::Module {
    // 設定の入れ物は組み立てごとに 1 つ。スケッチの編集器(画面)は共有の値で読む
    let commands = SketchCommands::default();
    let shared = commands.store.clone();
    kmb_core::Module::new("kmb-sketch", move |reg| {
        register(reg);
        reg.provide(shared.clone());
    })
    .with_extension(commands)
    .with_extension(find::SketchFind)
}

#[cfg(test)]
mod arc_length_tests;
#[cfg(test)]
mod auto_constrain_tests;
#[cfg(test)]
mod broken_spline_tests;
#[cfg(test)]
mod dimension_tests;
#[cfg(test)]
mod draw_core_tests;
#[cfg(test)]
mod equal_corner_tests;
#[cfg(test)]
mod face_projection_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod held_length_tests;
#[cfg(test)]
mod id_range_tests;
#[cfg(test)]
mod io_tests;
#[cfg(test)]
mod keep_direction_tests;
#[cfg(test)]
mod keep_drawn_tests;
#[cfg(test)]
mod keep_shape_tests;
#[cfg(test)]
mod kept_after_edit_tests;
#[cfg(test)]
mod names_tests;
#[cfg(test)]
mod offset_corner_tests;
#[cfg(test)]
mod projected_drive_tests;
#[cfg(test)]
mod projected_extend_tests;
#[cfg(test)]
mod projected_outline_tests;
#[cfg(test)]
mod region_split_tests;
#[cfg(test)]
mod section_tests;
#[cfg(test)]
mod short_edge_offset_tests;
#[cfg(test)]
mod silhouette_tests;
#[cfg(test)]
mod symmetric_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod touching_circles_tests;

#[cfg(test)]
mod plane_arg_help_tests;

#[cfg(test)]
mod constraint_summary_tests;
#[cfg(test)]
mod endpoint_trim_tests;
#[cfg(test)]
mod extend_shared_end_tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod follow_change_tests;
#[cfg(test)]
mod kept_when_edited_tests;
#[cfg(test)]
mod near_miss_tests;
#[cfg(test)]
mod offset_source_cut_tests;
#[cfg(test)]
mod overall_slot_tests;
#[cfg(test)]
mod removal_connection_tests;
#[cfg(test)]
mod reused_lines_tests;
#[cfg(test)]
mod semicircle_radius_tests;
#[cfg(test)]
mod small_drift_tests;
#[cfg(test)]
mod split_source_tests;
#[cfg(test)]
mod unsolved_tests;
#[cfg(test)]
mod zero_dimension_tests;
#[cfg(test)]
mod zero_length_tests;
