//! 確かめること: 角の丸めや長穴の端にはさまれた線が裏返る大きさにすると、寸法を直す時は断り、パラメータで
//! 変わった時は理由の付いた「満たせない拘束」になる。値を戻すと初めの形に戻る。

use crate::ConstraintKind as K;
use crate::*;
use std::collections::HashMap;

/// パラメータ `w` を全長か幅に使う図。
struct Shape {
    s: Sketch,
    sized: ConstraintId,
}

/// 100 × 50 mm・半径 10 mm の角丸の長方形。幅がパラメータ `w`。
fn rounded() -> Shape {
    let mut s = Sketch::default();
    let (l, _) = s
        .add_rounded_rectangle((None, [0.0, 0.0]), (None, [100.0, 50.0]), 10.0, "10 mm")
        .expect("描ける");
    s.rounded_rectangle_size(l, Some("w"), Some("50 mm"));
    let sized = s.constraints[s.constraints.len() - 2].id;
    Shape { s, sized }
}

/// 全長がパラメータ `w`(初めは 100 mm)、幅 20 mm の長穴。
fn slot() -> Shape {
    let mut s = Sketch::default();
    let [_, _, left, _] = s
        .add_overall_slot((None, [0.0, 0.0]), (None, [100.0, 0.0]), 10.0)
        .expect("描ける");
    let line = s.entities.last().expect("全長の補助線").id();
    s.add_constraint(K::Diameter {
        circle: left,
        value: "20 mm".into(),
    });
    let sized = s.add_constraint(K::Length {
        line,
        value: "w".into(),
    });
    Shape { s, sized }
}

impl Shape {
    fn values(&self, w: f64) -> HashMap<ConstraintId, f64> {
        let lookup = |n: &str| (n == "w").then(|| kmb_core::Quantity::mm(w));
        dimension_values(&self.s, &lookup).expect("寸法が読める")
    }

    /// パラメータ `w` を変えて、保存された形から解く。
    fn at(&self, w: f64) -> Solution {
        solve(&self.s, &self.values(w)).expect("解ける")
    }

    /// 寸法を `w` から `to` へ直そうとした時の、断る理由。
    fn edit(&self, w: f64, to: f64) -> Option<String> {
        collapse_after(&self.s, &self.values(w), &self.s, &self.values(to)).map(|m| m.id)
    }

    /// 輪郭の横の大きさ(両端の円弧の外側まで。丸みの半径は 10 mm)。
    fn width(&self, sol: &Solution) -> f64 {
        let centers = self.s.entities.iter().filter_map(|e| match e {
            Entity::Arc { center, .. } => Some(sol.points[center][0]),
            _ => None,
        });
        let (lo, hi) = centers.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        hi - lo + 20.0
    }

    fn regions(&self, sol: &Solution) -> usize {
        profile_of(&self.s, sol, kmb_core::Plane::XY)
            .0
            .regions
            .len()
    }
}

fn conflicting(sol: &Solution) -> Vec<ConstraintId> {
    match &sol.status {
        SolveStatus::Inconsistent { conflicting } => conflicting.clone(),
        _ => vec![],
    }
}

#[test]
fn a_parameter_that_folds_the_outline_is_reported_and_going_back_restores_it() {
    for (name, t) in [("角丸の長方形", rounded()), ("長穴", slot())] {
        let first = t.at(100.0);
        for w in [19.9, 15.0, 5.0] {
            let sol = t.at(w);
            assert_eq!(conflicting(&sol), [t.sized], "{name}: {w}");
            assert!(!sol.folded.is_empty(), "{name}: {w}");
            // 位置は変える前のまま(裏返った形を渡さない)
            assert_eq!(sol.points, first.points, "{name}: {w}");
            let why = inconsistency_reason(&t.s, &sol).expect("理由");
            assert!(why.contains("裏返る大きさ"), "{why}");
        }
        for w in [20.5, 60.0, 140.0] {
            let sol = t.at(w);
            assert_eq!(conflicting(&sol), [], "{name}: {w}");
            assert_eq!(t.regions(&sol), 1, "{name}: {w}");
        }
        assert_eq!(t.at(100.0).points, first.points, "{name}");
    }
}

#[test]
fn editing_a_dimension_that_folds_the_outline_is_refused() {
    let short = Some("feature-sketch-refuse-short-slot".to_string());
    let fold = Some("feature-sketch-refuse-fold".to_string());
    let point = Some("feature-sketch-refuse-collapse".to_string());
    for (name, t, why) in [("角丸の長方形", rounded(), fold), ("長穴", slot(), short)] {
        for to in [19.9, 15.0, 5.0] {
            assert_eq!(t.edit(100.0, to), why, "{name}: {to}");
        }
        assert_eq!(t.edit(100.0, 20.0), point, "{name}: 線の長さが 0");
        for to in [20.5, 60.0, 140.0] {
            assert_eq!(t.edit(100.0, to), None, "{name}: {to}");
        }
        // 既に裏返る大きさの図は、別の値へ直すのを止めない
        for to in [10.0, 100.0] {
            assert_eq!(t.edit(15.0, to), None, "{name}: 15 から {to}");
        }
    }
}

/// 寸法を後から付ける時も同じに断る。
#[test]
fn adding_a_dimension_that_folds_the_outline_is_refused() {
    let mut t = rounded();
    let kind = t.s.constraints.iter().find(|c| c.id == t.sized);
    let kind = kind.expect("幅の寸法").kind.clone();
    t.s.constraints.retain(|c| c.id != t.sized);
    let values = t.values(100.0);
    let why = |v: f64| refusal(&t.s, &values, &kind, Some(v)).map(|m| m.id);
    assert_eq!(why(15.0), Some("feature-sketch-refuse-fold".into()));
    assert_eq!(why(60.0), None);
}

/// ちょうど丸みの直径と同じ大きさは、線が点になるだけで裏返らない。輪郭は 1 つのまま解け、その形を
/// 保存した後でも、広げれば線が元の向きに開き、狭めれば裏返らずに知らせる。
#[test]
fn exactly_the_diameter_is_solved_and_opens_the_same_way_again() {
    for (name, t) in [("角丸の長方形", rounded()), ("長穴", slot())] {
        let sol = t.at(20.0);
        assert_eq!(conflicting(&sol), [], "{name}");
        assert_eq!(t.regions(&sol), 1, "{name}");
        let mut closed = Shape {
            s: t.s.clone(),
            sized: t.sized,
        };
        closed.s.adopt_solution(&sol);
        let sol = closed.at(60.0);
        assert_eq!(conflicting(&sol), [], "{name}");
        assert_eq!(closed.regions(&sol), 1, "{name}");
        assert!((closed.width(&sol) - 60.0).abs() < 1e-6, "{name}");
        let sol = closed.at(15.0);
        assert!(!sol.folded.is_empty(), "{name}: {:?}", sol.status);
    }
}

/// パラメータで裏返る大きさになったら、押し出しだけを誤りにし、変える前の大きさのボディを黙って残さない。
/// スケッチは解と理由を持ち、値を戻せばボディも戻る。
#[test]
fn a_folded_sketch_stops_only_what_is_built_on_it() {
    use kmb_core::{Document, FeatureEntry, FeatureStatus, Op, Param, Transaction, Value};
    let modules = kmb_bundle::modules();
    let mut doc = Document::new();
    let width = doc.alloc_param_id();
    let [sketch, body] = [doc.alloc_feature_id(), doc.alloc_feature_id()];
    let feature = |id, type_id: &str, data| Op::InsertFeature {
        index: None,
        entry: FeatureEntry {
            id,
            type_id: type_id.into(),
            name: type_id.into(),
            data,
            suppressed: false,
            pin_bodies: false,
        },
    };
    let extrude = serde_json::json!({"profile": sketch.0, "distance": "5 mm"});
    doc.apply(Transaction::new(
        "準備",
        vec![
            Op::AddParam {
                index: None,
                param: Param::new(width, "w", "100 mm"),
            },
            feature(sketch, SKETCH, serde_json::to_value(rounded().s).unwrap()),
            feature(body, "solid.extrude@1", extrude),
        ],
    ))
    .unwrap();
    for (w, whole) in [("100 mm", true), ("15 mm", false), ("100 mm", true)] {
        let op = Op::SetParamExpr {
            id: width,
            expr: w.into(),
        };
        doc.apply(Transaction::new("幅", vec![op])).unwrap();
        let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
            panic!("{w}: スケッチは解を持つ");
        };
        assert_eq!(outputs.contains_key("diagnosis"), !whole, "{w}");
        match report.feature(body) {
            Some(FeatureStatus::Ok { outputs, .. }) => {
                let Value::Shape(shape) = outputs["body"] else {
                    panic!("{outputs:?}")
                };
                let v = modules.kernel.mass(shape).unwrap().volume;
                let corners = (4.0 - std::f64::consts::PI) * 100.0;
                assert!(
                    whole && (v - (5000.0 - corners) * 5.0).abs() < 1e-3,
                    "{w}: {v}"
                );
            }
            other => assert!(!whole, "{w}: {other:?}"),
        }
    }
}
