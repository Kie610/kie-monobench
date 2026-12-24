//! 確かめること: スケッチの平面に垂直な面を、端から端の 1 本の線分か、円・円弧として写す。寸法を
//! 変えると付いて行き、面が無くなったら前の位置のまま知らせる。曲がった面は理由を返して断る。

use super::*;
use crate::{Entity, EntityId, SKETCH, Sketch, SketchPlane, Spot, body_edge_refs, solve};
use kmb_core::{
    Document, FeatureEntry, FeatureStatus, Modules, Op, Payload, RecomputeReport, ShapeHandle,
    Transaction, warnings_of,
};
use serde_json::json;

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

fn set(doc: &mut Document, id: FeatureId, sketch: &Sketch) {
    doc.apply(Transaction::new(
        "形を直す",
        vec![Op::SetFeatureData {
            id,
            data: serde_json::to_value(sketch).unwrap(),
        }],
    ))
    .unwrap();
}

fn outline(plane: SketchPlane, corners: &[P2]) -> Sketch {
    let mut s = Sketch {
        plane,
        ..Sketch::default()
    };
    let p: Vec<EntityId> = corners.iter().map(|c| s.add_point(c[0], c[1])).collect();
    for i in 0..p.len() {
        s.add_line(p[i], p[(i + 1) % p.len()]);
    }
    s
}

/// 高さ 10 と 4 の段がある L 字(幅 `w`)。YZ の平面に描き、X の向きに押し出す。
fn step(w: f64) -> Sketch {
    outline(
        SketchPlane::Yz,
        &[
            [0.0, 0.0],
            [w, 0.0],
            [w, 4.0],
            [8.0, 4.0],
            [8.0, 10.0],
            [0.0, 10.0],
        ],
    )
}

/// 輪郭を 30 mm 押し出した文書(輪郭のスケッチとボディの番号)。
fn extruded(profile: &Sketch) -> (Document, FeatureId, FeatureId) {
    let mut doc = Document::new();
    let sketch = insert(&mut doc, SKETCH, serde_json::to_value(profile).unwrap());
    let body = insert(
        &mut doc,
        "solid.extrude@1",
        json!({"profile": sketch, "distance": "30 mm"}),
    );
    (doc, sketch, body)
}

fn compute(doc: &mut Document, m: &Modules) -> RecomputeReport {
    let report = doc.recompute(&m.registry, m.kernel.as_ref());
    assert_eq!(report.error_count(), 0, "{report:?}");
    report
}

fn shape_of(doc: &Document, m: &Modules, report: &RecomputeReport, body: FeatureId) -> ShapeHandle {
    kmb_core::visible_bodies_before(doc.data(), &m.registry, report, None)
        .into_iter()
        .find(|(f, _)| *f == body)
        .expect("ボディ")
        .1
}

fn traces_of(profile: &Sketch, plane: &Plane) -> Vec<FaceTrace> {
    let m = kmb_bundle::modules();
    let (mut doc, _, body) = extruded(profile);
    let report = compute(&mut doc, &m);
    let h = shape_of(&doc, &m, &report, body);
    let mesh = m.kernel.mesh(h, BODY_MESH_TOL).unwrap();
    let edges = body_edge_refs(m.kernel.as_ref(), body, h, plane);
    face_traces(&mesh, plane, body, &edges)
}

/// 線分の跡のうち、`x` の位置にあって y の向きに伸びる物。
fn line_at(traces: &[FaceTrace], x: f64) -> RefItem {
    traces
        .iter()
        .filter_map(|t| t.item.clone().ok())
        .find(|r| {
            matches!(r.shape, RefShape::Line(a, b)
                if (a[0] - x).abs() < 1e-6 && (b[0] - x).abs() < 1e-6)
        })
        .unwrap_or_else(|| panic!("x = {x} の面の跡: {traces:?}"))
}

fn span(shape: RefShape) -> (P2, P2) {
    match shape {
        RefShape::Line(a, b) if a[1] <= b[1] => (a, b),
        RefShape::Line(a, b) => (b, a),
        _ => panic!("線分でない {shape:?}"),
    }
}

fn near(a: P2, b: P2) -> bool {
    len(sub(a, b)) < 1e-6
}

/// L 字の面を写したスケッチの線の両端と、計算の警告。
fn written(doc: &mut Document, m: &Modules, sketch: FeatureId) -> ((P2, P2), Vec<String>) {
    let report = compute(doc, m);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
        panic!("{report:?}");
    };
    let items = crate::SketchItems::from_value(&outputs["items"]).unwrap();
    let refs = crate::sketch_refs(&items, sketch, &Plane::XY);
    let line = refs
        .iter()
        .find(|r| matches!(r.shape, RefShape::Line(..)))
        .expect("写した線");
    (span(line.shape), warnings_of(outputs))
}

#[test]
fn a_stepped_face_becomes_one_line_that_follows_the_body_and_never_jumps_to_another_face() {
    let m = kmb_bundle::modules();
    let traces = traces_of(&step(20.0), &Plane::XY);
    let item = line_at(&traces, 30.0);
    let (a, b) = span(item.shape);
    assert!(near(a, [30.0, 0.0]) && near(b, [30.0, 20.0]), "{a:?} {b:?}");

    let (mut doc, profile, body) = extruded(&step(20.0));
    let mut s = Sketch::default();
    let id = s.add_projection_as(&item, false);
    assert!(matches!(s.entity(id), Some(Entity::Line { .. })));
    // 保存して開き直しても同じ
    let text = serde_json::to_string(&s).unwrap();
    assert!(text.contains(r#""from":"face_trace""#), "{text}");
    assert_eq!(serde_json::from_str::<Sketch>(&text).unwrap(), s);
    let later = insert(&mut doc, SKETCH, serde_json::to_value(&s).unwrap());
    assert_eq!(item.source.feature(), Some(body));
    let (line, warnings) = written(&mut doc, &m, later);
    assert!(near(line.0, [30.0, 0.0]) && near(line.1, [30.0, 20.0]));
    assert!(warnings.is_empty(), "{warnings:?}");
    // 幅を変えると付いて行く
    set(&mut doc, profile, &step(26.0));
    let (line, warnings) = written(&mut doc, &m, later);
    assert!(
        near(line.0, [30.0, 0.0]) && near(line.1, [30.0, 26.0]),
        "{line:?}"
    );
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_trace_whose_face_is_gone_stays_put_with_a_warning() {
    let m = kmb_bundle::modules();
    let square = outline(
        SketchPlane::Xy,
        &[[0.0, 0.0], [12.0, 0.0], [12.0, 9.0], [0.0, 9.0]],
    );
    let item = line_at(&traces_of(&square, &Plane::XY), 12.0);
    let (mut doc, profile, _) = extruded(&square);
    let mut s = Sketch::default();
    s.add_projection_as(&item, false);
    let later = insert(&mut doc, SKETCH, serde_json::to_value(&s).unwrap());
    let (before, warnings) = written(&mut doc, &m, later);
    assert!(warnings.is_empty(), "{warnings:?}");
    // 写した面(x = 12)の線を消し、別の線でつないで三角形にする
    let mut cut = square.clone();
    let (p, q) = (cut.entities[1].id(), cut.entities[2].id());
    let side = cut
        .entities
        .iter()
        .find(|e| matches!(e, Entity::Line { a, b, .. } if *a == p && *b == q))
        .unwrap()
        .id();
    let top = cut
        .entities
        .iter()
        .find(|e| matches!(e, Entity::Line { a, .. } if *a == q))
        .unwrap()
        .id();
    cut.remove_entities(&[side, top]);
    let last = cut.entities[2].id();
    cut.add_line(p, last);
    set(&mut doc, profile, &cut);
    let (after, warnings) = written(&mut doc, &m, later);
    assert!(
        near(after.0, before.0) && near(after.1, before.1),
        "{after:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("元の面が見つかりません")),
        "{warnings:?}"
    );
}

#[test]
fn an_upright_cylinder_becomes_a_circle_or_an_arc() {
    let mut round = Sketch::default();
    let c = round.add_point(3.0, 4.0);
    round.add_circle(c, 5.0);
    let traces = traces_of(&round, &Plane::XY);
    assert!(
        matches!(&traces[..], [FaceTrace { item: Ok(RefItem { shape: RefShape::Circle { center, radius, arc: None }, .. }), .. }]
            if near(*center, [3.0, 4.0]) && (radius - 5.0).abs() < 1e-6),
        "{traces:?}"
    );
    // 4 分の 1 の扇
    let mut fan = Sketch::default();
    let [c, a, b] = [[0.0, 0.0], [5.0, 0.0], [0.0, 5.0]].map(|p| fan.add_point(p[0], p[1]));
    fan.add_line(c, a);
    fan.add_arc(c, a, b);
    fan.add_line(b, c);
    let traces = traces_of(&fan, &Plane::XY);
    assert_eq!(traces.len(), 3, "{traces:?}");
    assert!(
        traces.iter().any(|t| matches!(&t.item, Ok(RefItem {
            shape: RefShape::Circle { arc: Some((s, e)), .. }, ..
        }) if near(*s, [5.0, 0.0]) && near(*e, [0.0, 5.0]))),
        "{traces:?}"
    );
}

#[test]
fn an_upright_curved_face_is_refused_and_tilted_faces_far_from_the_origin_are_told_apart() {
    let mut wave = Sketch::default();
    let ends: Vec<Spot> = [[0.0, 0.0], [10.0, 4.0], [20.0, -3.0], [30.0, 0.0]]
        .into_iter()
        .map(|p| (None, p))
        .collect();
    let id = wave.add_spline(&ends, false, false).unwrap();
    let Some(Entity::Spline { points, .. }) = wave.entity(id).cloned() else {
        panic!()
    };
    let [p, q] = [[30.0, 20.0], [0.0, 20.0]].map(|p| wave.add_point(p[0], p[1]));
    wave.add_line(points[3], p);
    wave.add_line(p, q);
    wave.add_line(q, points[0]);
    assert!(solve(&wave, &Default::default()).is_ok());
    let traces = traces_of(&wave, &Plane::XY);
    let refused: Vec<_> = traces.iter().filter_map(|t| t.item.clone().err()).collect();
    assert_eq!(refused, [CURVED], "{traces:?}");
    assert_eq!(traces.len(), 4);

    // 原点から離れて傾いた箱: 網の座標の丸めがあっても、側面の 4 つが垂直と分かる
    let (sin, cos) = 0.5f64.sin_cos();
    let turned: Vec<P2> = [[0.0, 0.0], [12.0, 0.0], [12.0, 9.0], [0.0, 9.0]]
        .iter()
        .map(|p| {
            [
                400.0 + p[0] * cos - p[1] * sin,
                -300.0 + p[0] * sin + p[1] * cos,
            ]
        })
        .collect();
    let box_ = outline(SketchPlane::Xy, &turned);
    let mut lengths: Vec<f64> = traces_of(&box_, &Plane::XY)
        .iter()
        .map(|t| match t.item.as_ref().unwrap().shape {
            RefShape::Line(a, b) => len(sub(a, b)),
            _ => panic!(),
        })
        .collect();
    lengths.sort_by(f64::total_cmp);
    assert_eq!(lengths.len(), 4);
    for (got, want) in lengths.iter().zip([9.0, 9.0, 12.0, 12.0]) {
        assert!((got - want).abs() < 1e-6, "{lengths:?}");
    }
    // 平面を 0.1 度傾けると、側面のうち傾いた向きの 2 つは垂直でなくなる
    let tilt = 0.1f64.to_radians();
    let plane = Plane {
        origin: [0.0; 3],
        x_axis: [cos, sin, 0.0],
        y_axis: [-sin * tilt.cos(), cos * tilt.cos(), tilt.sin()],
    };
    assert_eq!(traces_of(&box_, &plane).len(), 2);
}

#[test]
fn arcs_of_a_split_rim_are_joined_and_gaps_are_refused() {
    let at = |deg: f64| {
        let a = deg.to_radians();
        [2.0 * a.cos(), 2.0 * a.sin()]
    };
    let c = [0.0, 0.0];
    let face: Vec<P2> = (0..=9).map(|i| at(i as f64 * 20.0 - 30.0)).collect();
    // 0 度をまたいで、つながる・重なる 3 本
    let arcs = [
        (at(60.0), at(150.0)),
        (at(-30.0), at(20.0)),
        (at(20.0), at(80.0)),
    ];
    let Some(Some((s, e))) = joined(c, &arcs, &face, 1e-6) else {
        panic!()
    };
    assert!(near(s, at(-30.0)) && near(e, at(150.0)));
    // すき間がある・面が縁より広い時は決めない
    assert_eq!(joined(c, &arcs[..2], &face, 1e-6), None);
    assert_eq!(joined(c, &arcs[1..], &face, 1e-6), None);
    let halves = [(at(0.0), at(180.0)), (at(180.0), at(360.0))];
    assert_eq!(joined(c, &halves, &face, 1e-6), Some(None));
}

#[test]
fn a_line_of_sight_stops_at_the_first_face() {
    // x = 0 の面(手前)と x = 5 の面(奥)。どちらも y・z が 0〜10
    let mut mesh = Mesh::default();
    for (k, x) in [0.0f32, 5.0].into_iter().enumerate() {
        let base = mesh.positions.len() as u32;
        mesh.positions.extend([
            [x, 0.0, 0.0],
            [x, 10.0, 0.0],
            [x, 10.0, 10.0],
            [x, 0.0, 10.0],
        ]);
        mesh.triangles
            .extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
        mesh.triangle_faces.extend([k as u32; 2]);
        mesh.face_names.push(["front", "back"][k].into());
    }
    let look = |y: f64, from: f64| face_along(&mesh, [-3.0, y, 5.0], [1.0, 0.0, 0.0], from);
    assert_eq!(look(5.0, 0.0), Some(("front".into(), 3.0)));
    // 視点より手前の面は飛ばす
    assert_eq!(look(5.0, 4.0), Some(("back".into(), 8.0)));
    assert_eq!(look(11.0, 0.0), None);
    let along = face_along(&mesh, [-3.0, 5.0, 5.0], [0.0, 1.0, 0.0], f64::NEG_INFINITY);
    assert_eq!(along, None);
}
