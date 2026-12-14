//! 確かめること: 押し出しが領域を選んだ後でスケッチの線を足したり破断したりしても、押し出しが
//! 元の領域を見失わず、同じ形のまま再計算できる。

use super::*;
use kmb_core::{
    Document, FeatureEntry, FeatureId, FeatureStatus, Modules, Op, ProfileFaces, Transaction,
    Value, point_in_polygon,
};
use serde_json::json;

const EXTRUDE: &str = "solid.extrude@1";

fn insert(doc: &mut Document, type_id: &str, data: serde_json::Value) -> FeatureId {
    let id = doc.alloc_feature_id();
    doc.apply(Transaction::new(
        "試験の形",
        vec![Op::InsertFeature {
            index: None,
            entry: FeatureEntry {
                id,
                type_id: type_id.into(),
                name: format!("形{}", id.0),
                data,
                suppressed: false,
                pin_bodies: false,
            },
        }],
    ))
    .unwrap();
    id
}

fn set(doc: &mut Document, id: FeatureId, data: serde_json::Value) {
    doc.apply(Transaction::new(
        "線を足す",
        vec![Op::SetFeatureData { id, data }],
    ))
    .unwrap();
}

/// 角 `a`・`b` の長方形の 4 辺(点を共有する)。
fn rectangle(sketch: &mut Sketch, a: [f64; 2], b: [f64; 2]) -> Vec<EntityId> {
    let p = [
        sketch.add_point(a[0], a[1]),
        sketch.add_point(b[0], a[1]),
        sketch.add_point(b[0], b[1]),
        sketch.add_point(a[0], b[1]),
    ];
    (0..4)
        .map(|i| sketch.add_line(p[i], p[(i + 1) % 4]))
        .collect()
}

fn line(sketch: &mut Sketch, a: [f64; 2], b: [f64; 2]) -> EntityId {
    let (a, b) = (sketch.add_point(a[0], a[1]), sketch.add_point(b[0], b[1]));
    sketch.add_line(a, b)
}

/// 再計算して、スケッチの領域のうち点 `at` を含む物の名前を返す。
fn key_at(doc: &mut Document, modules: &Modules, sketch: FeatureId, at: [f64; 2]) -> String {
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
        panic!("{report:?}")
    };
    let faces = ProfileFaces::from_value(&outputs["faces"]).unwrap();
    let inside: Vec<_> = faces
        .faces
        .iter()
        .filter(|f| {
            let outer: Vec<_> = f
                .region
                .outer
                .edges
                .iter()
                .map(|e| e.from_point())
                .collect();
            point_in_polygon(at, &outer)
        })
        .collect();
    assert_eq!(
        inside.len(),
        1,
        "{:?}",
        faces.faces.iter().map(|f| &f.key).collect::<Vec<_>>()
    );
    inside[0].key.clone()
}

/// 押し出しを再計算した体積。失敗した時は誤りの文。
fn volume(doc: &mut Document, modules: &Modules, extrude: FeatureId) -> Result<f64, String> {
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    match report.feature(extrude) {
        Some(FeatureStatus::Ok { outputs, .. }) => {
            let Value::Shape(body) = outputs["body"] else {
                panic!("{outputs:?}")
            };
            Ok(modules.kernel.mass(body).unwrap().volume)
        }
        other => Err(format!("{other:?}")),
    }
}

/// スケッチ `before` の点 `at` の領域を押し出し、スケッチを `after` に変えても同じ体積で押し出せるか。
fn keeps_region(before: &Sketch, after: &Sketch, at: [f64; 2], expected: f64) {
    let modules = kmb_bundle::modules();
    let mut doc = Document::new();
    let sketch = insert(&mut doc, SKETCH, serde_json::to_value(before).unwrap());
    let key = key_at(&mut doc, &modules, sketch, at);
    let extrude = insert(
        &mut doc,
        EXTRUDE,
        json!({"profile": sketch.0, "regions": [key], "distance": "5 mm"}),
    );
    let first = volume(&mut doc, &modules, extrude).unwrap();
    assert!((first - expected).abs() < 1e-6, "{first}");
    set(&mut doc, sketch, serde_json::to_value(after).unwrap());
    let then = volume(&mut doc, &modules, extrude)
        .unwrap_or_else(|e| panic!("線を変えた後の押し出し({key}): {e}"));
    assert!((then - expected).abs() < 1e-6, "{then} ≠ {expected}");
}

#[test]
fn a_line_across_the_picked_region_keeps_the_same_extrusion() {
    // 長方形と離れた円。長方形だけを選んで押し出し、後から細い所を横切る線で 2 つに分ける
    let mut before = Sketch::default();
    rectangle(&mut before, [0.0, 0.0], [40.0, 10.0]);
    let c = before.add_point(60.0, 5.0);
    before.add_circle(c, 3.0);
    let mut after = before.clone();
    line(&mut after, [20.0, -2.0], [20.0, 12.0]);
    keeps_region(&before, &after, [5.0, 5.0], 40.0 * 10.0 * 5.0);
}

#[test]
fn breaking_an_offset_outline_keeps_the_same_extrusion() {
    // 長方形を内へ 5 mm オフセットし、縦の線で左右に分けた内側の左を押し出す。後から
    // オフセットした上の辺を破断で分ける
    let mut before = Sketch::default();
    let outer = rectangle(&mut before, [0.0, 0.0], [40.0, 20.0]);
    let inner = before.offset(&outer, 5.0, "5 mm", false);
    assert_eq!(inner.len(), 4, "{inner:?}");
    line(&mut before, [20.0, -5.0], [20.0, 25.0]);
    let top = *inner
        .iter()
        .find(|id| {
            let Some(Entity::Line { a, b, .. }) = before.entity(**id) else {
                return false;
            };
            let (a, b) = (before.pos(*a).unwrap(), before.pos(*b).unwrap());
            (a[1] - 15.0).abs() < 1e-9 && (b[1] - 15.0).abs() < 1e-9
        })
        .expect("内側の上の辺");
    let mut after = before.clone();
    assert!(after.break_at(top, [10.0, 15.0]).len() >= 2);
    keeps_region(&before, &after, [10.0, 10.0], 15.0 * 10.0 * 5.0);
}

#[test]
fn a_region_whose_lines_are_gone_is_an_error_not_another_region() {
    // 長方形の 1 辺を消すと、選んだ線で囲まれた所が無くなる。円の領域へ付け替えずに誤りにする
    let mut before = Sketch::default();
    let rect = rectangle(&mut before, [0.0, 0.0], [40.0, 10.0]);
    let c = before.add_point(60.0, 5.0);
    before.add_circle(c, 3.0);
    let mut after = before.clone();
    after.remove_entities(&[rect[1]]);
    let modules = kmb_bundle::modules();
    let mut doc = Document::new();
    let sketch = insert(&mut doc, SKETCH, serde_json::to_value(&before).unwrap());
    let key = key_at(&mut doc, &modules, sketch, [5.0, 5.0]);
    let extrude = insert(
        &mut doc,
        EXTRUDE,
        json!({"profile": sketch.0, "regions": [key], "distance": "5 mm"}),
    );
    assert!(volume(&mut doc, &modules, extrude).is_ok());
    set(&mut doc, sketch, serde_json::to_value(&after).unwrap());
    let e = volume(&mut doc, &modules, extrude).unwrap_err();
    assert!(e.contains("選び直してください"), "{e}");
}
