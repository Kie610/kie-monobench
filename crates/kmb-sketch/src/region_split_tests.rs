//! 確かめること: 押し出しが領域を選んだ後でスケッチの線を足したり破断したりしても、押し出しが
//! 元の領域を見失わず、同じ形のまま再計算できる。使っていた線が無くなれば、別の線を使わずに止まる。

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

/// 機能 `id` のボディ。
fn body(doc: &mut Document, modules: &Modules, id: FeatureId) -> kmb_core::ShapeHandle {
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
        panic!("{report:?}")
    };
    let Value::Shape(body) = outputs["body"] else {
        panic!("{outputs:?}")
    };
    body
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

/// 選んだ領域を囲む線をトリムで全部消すと、周りや隣の領域・同じ所に描き直した線へ付け替えずに止まる。
#[test]
fn trimming_every_line_of_the_picked_region_is_an_error_not_another_region() {
    let mut before = Sketch::default();
    rectangle(&mut before, [-10.0, -10.0], [60.0, 40.0]);
    let inner = rectangle(&mut before, [0.0, 0.0], [20.0, 10.0]);
    // 内の長方形の右の辺を分け合う隣の領域
    let (a, b) = before.entity(inner[1]).unwrap().ends().unwrap();
    let (c, d) = (before.add_point(35.0, 0.0), before.add_point(35.0, 10.0));
    for (p, q) in [(a, c), (c, d), (d, b)] {
        before.add_line(p, q);
    }
    let trimmed = |ids: &[EntityId]| {
        let mut s = before.clone();
        for id in ids {
            let (a, b) = s.entity(*id).unwrap().ends().unwrap();
            let (a, b) = (s.pos(a).unwrap(), s.pos(b).unwrap());
            assert!(s.trim(*id, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]));
        }
        s
    };
    let own = trimmed(&[inner[0], inner[2], inner[3]]);
    let all = trimmed(&inner);
    let mut again = all.clone();
    rectangle(&mut again, [0.0, 0.0], [20.0, 10.0]);
    let modules = kmb_bundle::modules();
    let mut doc = Document::new();
    let sketch = insert(&mut doc, SKETCH, serde_json::to_value(&before).unwrap());
    let key = inner
        .iter()
        .map(|id| format!("e{}", id.0))
        .collect::<Vec<_>>();
    let extrude = insert(
        &mut doc,
        EXTRUDE,
        json!({"profile": sketch.0, "regions": [key.join("+")], "distance": "5 mm"}),
    );
    let v = volume(&mut doc, &modules, extrude).unwrap();
    assert!((v - 1000.0).abs() < 1e-6, "{v}");
    for (what, after) in [
        ("隣だけが残る", own),
        ("周りが残る", all),
        ("描き直す", again),
    ] {
        set(&mut doc, sketch, serde_json::to_value(&after).unwrap());
        let e = volume(&mut doc, &modules, extrude).unwrap_err();
        assert!(e.contains("選び直してください"), "{what}: {e}");
    }
}

/// 回転の軸に使った線をトリムで消すと、残った別の線を軸にせず、理由を出して止まる。
#[test]
fn trimming_the_axis_line_does_not_turn_about_another_line() {
    let mut before = Sketch::default();
    rectangle(&mut before, [10.0, 0.0], [20.0, 10.0]);
    let axis = line(&mut before, [0.0, 0.0], [0.0, 30.0]);
    line(&mut before, [-30.0, 0.0], [-30.0, 30.0]);
    let (a, b) = before.entity(axis).unwrap().ends().unwrap();
    let modules = kmb_bundle::modules();
    let mut doc = Document::new();
    let sketch = insert(&mut doc, SKETCH, serde_json::to_value(&before).unwrap());
    let key = key_at(&mut doc, &modules, sketch, [15.0, 5.0]);
    let revolve = insert(
        &mut doc,
        "solid.revolve@1",
        json!({
            "profile": sketch.0, "regions": [key], "angle": "360 deg",
            "axis": {"kind": "points", "a": a.0, "b": b.0},
        }),
    );
    assert!(volume(&mut doc, &modules, revolve).is_ok());
    let mut after = before.clone();
    assert!(after.trim(axis, [0.0, 15.0]));
    set(&mut doc, sketch, serde_json::to_value(&after).unwrap());
    let e = volume(&mut doc, &modules, revolve).unwrap_err();
    assert!(e.contains("スケッチにありません"), "{e}");
}

/// 丸めた箱の上の面の縁を写してオフセットした輪郭は、箱の丸めの半径を変えても 2 mm 離れたまま付いて来る。
#[test]
fn the_offset_of_a_rounded_rim_follows_the_radius_of_the_body() {
    let modules = kmb_bundle::modules();
    let k = modules.kernel.as_ref();
    if k.name() == "truck" {
        kmb_contract::skip!("truck はフィレットに対応していない");
    }
    // (外へずらすか、角を丸めるか、初めの半径、変えた後の半径)
    for (outward, round, start, radii) in [
        (true, false, 3.0, [10.0, 0.5]),
        (true, true, 0.5, [10.0, 0.5]),
        (false, false, 3.0, [10.0, 2.5]),
    ] {
        let mut doc = Document::new();
        let mut base = Sketch::default();
        rectangle(&mut base, [0.0, 0.0], [40.0, 24.0]);
        let base = insert(&mut doc, SKETCH, serde_json::to_value(&base).unwrap());
        let block = insert(
            &mut doc,
            EXTRUDE,
            json!({"profile": base.0, "distance": "10 mm"}),
        );
        let h = body(&mut doc, &modules, block);
        let upright: Vec<_> = k
            .edges(h)
            .unwrap()
            .into_iter()
            .filter(|e| (e.a[2] - e.b[2]).abs() > 5.0)
            .map(|e| json!({"kind": "edge", "feature": block.0, "faces": e.faces}))
            .collect();
        assert_eq!(upright.len(), 4);
        let rounded = |r: f64| json!({"target": block.0, "rows": [{"edges": upright, "radius": format!("{r} mm")}]});
        let fillet = insert(&mut doc, "solid.fillet@1", rounded(start));
        let h = body(&mut doc, &modules, fillet);
        let up = |f: &kmb_core::kernel::FaceInfo| f.planar.is_some_and(|p| p.normal[2] > 0.9);
        let top = k.faces(h).unwrap().into_iter().find(up).unwrap().name;
        let origin = default_origin(k, h, &top);
        let (plane, _) = face_plane(k, h, &top, &origin).unwrap();
        let mut rim = Sketch {
            plane: SketchPlane::Face {
                feature: fillet,
                face: top.clone(),
                origin,
            },
            ..Default::default()
        };
        let source: Vec<_> = body_edge_refs(k, fillet, h, &plane)
            .iter()
            .filter(|r| matches!(&r.source, ProjectionSource::Edge { faces, .. } if faces.contains(&top)))
            .map(|r| rim.add_projection(r))
            .collect();
        assert_eq!(source.len(), 8);
        let copy = rim.offset_corners(&source, 2.0, "2 mm", outward, round);
        assert_eq!(copy.len(), 8, "接する継ぎ目に円弧を足さない");
        let rim = insert(&mut doc, SKETCH, serde_json::to_value(&rim).unwrap());
        let pad = insert(
            &mut doc,
            EXTRUDE,
            json!({"profile": rim.0, "distance": "1 mm", "operation": "new"}),
        );
        for r in [start].into_iter().chain(radii) {
            set(&mut doc, fillet, rounded(r));
            let d = if outward { 2.0 } else { -2.0 };
            let (w, h, c) = (40.0 + 2.0 * d, 24.0 + 2.0 * d, r + d);
            let want = w * h - (4.0 - std::f64::consts::PI) * c * c;
            let what = format!("外 {outward} 丸め {round} 半径 {start} → {r}");
            let v = volume(&mut doc, &modules, pad).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert!((v - want).abs() < 1e-4 * want, "{what}: {v} ≠ {want}");
        }
    }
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

/// x 方向に 20 mm おきに並べる、半径 3 mm の円の直線のパターン。数は式 `count`。
fn circle_row(sketch: &mut Sketch, at: [f64; 2], count: &str) {
    let c = sketch.add_point(at[0], at[1]);
    sketch.add_constraint(ConstraintKind::Fix { point: c });
    let circle = sketch.add_circle(c, 3.0);
    let row = |axis, count| PatternDirection {
        axis: PatternAxis::Angle(axis),
        count,
        distance: 20.0,
        distance_type: DistanceType::Spacing,
        symmetric: false,
    };
    sketch
        .add_rectangular_pattern(RectangularPattern {
            entities: vec![circle],
            suppressed: vec![],
            directions: [row(0.0, 1), row(std::f64::consts::FRAC_PI_2, 1)],
        })
        .unwrap();
    let p = sketch.patterns.last_mut().unwrap();
    let Some(PatternExpressions::Rectangular { directions }) = &mut p.expressions else {
        panic!("{:?}", p.expressions)
    };
    directions[0].count = count.into();
}

fn set_param(doc: &mut Document, name: &str, expr: &str) {
    let id = doc.data().param_by_name(name).unwrap().id;
    doc.apply(Transaction::new(
        "数",
        vec![Op::SetParamExpr {
            id,
            expr: expr.into(),
        }],
    ))
    .unwrap();
}

/// 再計算して、中心 `at`・半径 3 mm の円の領域の名前を返す。
fn circle_key(doc: &mut Document, modules: &Modules, sketch: FeatureId, at: [f64; 2]) -> String {
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
        panic!("{report:?}")
    };
    let faces = ProfileFaces::from_value(&outputs["faces"]).unwrap();
    let on: Vec<_> = faces
        .faces
        .iter()
        .filter(|f| {
            f.region.outer.edges.iter().all(|e| {
                let p = e.from_point();
                ((p[0] - at[0]).hypot(p[1] - at[1]) - 3.0).abs() < 1e-6
            })
        })
        .collect();
    assert_eq!(
        on.len(),
        1,
        "{:?}",
        faces.faces.iter().map(|f| &f.key).collect::<Vec<_>>()
    );
    on[0].key.clone()
}

/// 押し出しの重心(x, y)。失敗した時は誤りの文。
fn centroid(doc: &mut Document, modules: &Modules, extrude: FeatureId) -> Result<[f64; 2], String> {
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    match report.feature(extrude) {
        Some(FeatureStatus::Ok { outputs, .. }) => {
            let Value::Shape(body) = outputs["body"] else {
                panic!("{outputs:?}")
            };
            let c = modules.kernel.mass(body).unwrap().centroid.expect("重心");
            Ok([c[0], c[1]])
        }
        other => Err(format!("{other:?}")),
    }
}

#[test]
fn changing_another_patterns_count_keeps_the_picked_copy() {
    // 円を x 方向に並べるパターンを 2 列(下の列の数は a、上の列の数は b)。保存した写しは無く、
    // 写しは式の値から作る。上の列の右端の写しを押し出し、下の列の数を増やしても同じ円のまま
    let mut s = Sketch::default();
    circle_row(&mut s, [0.0, 0.0], "a");
    circle_row(&mut s, [0.0, 50.0], "b");
    let modules = kmb_bundle::modules();
    let mut doc = Document::new();
    let (pa, pb) = (doc.alloc_param_id(), doc.alloc_param_id());
    doc.apply(Transaction::new(
        "数",
        vec![
            Op::AddParam {
                index: None,
                param: kmb_core::Param::new(pa, "a", "2"),
            },
            Op::AddParam {
                index: None,
                param: kmb_core::Param::new(pb, "b", "3"),
            },
        ],
    ))
    .unwrap();
    let sketch = insert(&mut doc, SKETCH, serde_json::to_value(&s).unwrap());
    let key = circle_key(&mut doc, &modules, sketch, [40.0, 50.0]);
    let extrude = insert(
        &mut doc,
        EXTRUDE,
        json!({"profile": sketch.0, "regions": [key], "distance": "5 mm"}),
    );
    let at = centroid(&mut doc, &modules, extrude).unwrap();
    assert!(
        (at[0] - 40.0).abs() < 1e-3 && (at[1] - 50.0).abs() < 1e-3,
        "{at:?}"
    );
    for a in ["3", "1", "5"] {
        set_param(&mut doc, "a", a);
        let at = centroid(&mut doc, &modules, extrude)
            .unwrap_or_else(|e| panic!("a = {a} の後の押し出し({key}): {e}"));
        assert!(
            (at[0] - 40.0).abs() < 1e-3 && (at[1] - 50.0).abs() < 1e-3,
            "a = {a} で押し出した円が ({}, {}) に替わった",
            at[0],
            at[1]
        );
    }
}

#[test]
fn removing_the_picked_copy_is_an_error_not_another_copy() {
    // 列の数を減らして選んだ写しが消えたら、残った円へ付け替えずに誤りにする。数を戻せば元の円に戻る
    let mut s = Sketch::default();
    circle_row(&mut s, [0.0, 0.0], "n");
    let modules = kmb_bundle::modules();
    let mut doc = Document::new();
    let p = doc.alloc_param_id();
    doc.apply(Transaction::new(
        "数",
        vec![Op::AddParam {
            index: None,
            param: kmb_core::Param::new(p, "n", "3"),
        }],
    ))
    .unwrap();
    let sketch = insert(&mut doc, SKETCH, serde_json::to_value(&s).unwrap());
    let key = circle_key(&mut doc, &modules, sketch, [40.0, 0.0]);
    let extrude = insert(
        &mut doc,
        EXTRUDE,
        json!({"profile": sketch.0, "regions": [key], "distance": "5 mm"}),
    );
    assert!(centroid(&mut doc, &modules, extrude).is_ok());
    set_param(&mut doc, "n", "2");
    let e = centroid(&mut doc, &modules, extrude).unwrap_err();
    assert!(e.contains("選び直してください"), "{e}");
    set_param(&mut doc, "n", "4");
    let at = centroid(&mut doc, &modules, extrude).unwrap();
    assert!((at[0] - 40.0).abs() < 1e-3 && at[1].abs() < 1e-3, "{at:?}");
}
