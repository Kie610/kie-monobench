//! 確かめること: 丸めた角を含む面の写しが閉じ、大きなすき間は閉じない。

use super::*;
use kmb_core::{
    Context, Document, FacePick, FeatureEntry, FeatureId, FeatureStatus, Modules, Op, Outcome,
    Plane, Transaction,
};
use serde_json::json;

fn rounded_rectangle(scale: f64) -> Sketch {
    let mut sketch = Sketch::default();
    let corners = [
        ([36.0, 4.0], [36.0, 0.0], [40.0, 4.0]),
        ([36.0, 26.0], [40.0, 26.0], [36.0, 30.0]),
        ([4.0, 26.0], [4.0, 30.0], [0.0, 26.0]),
        ([4.0, 4.0], [0.0, 4.0], [4.0, 0.0]),
    ];
    let points: Vec<_> = corners
        .into_iter()
        .map(|(c, a, b)| {
            let mut point = |p: [f64; 2]| sketch.add_point(p[0] * scale, p[1] * scale);
            (point(c), point(a), point(b))
        })
        .collect();
    for (i, &(center, start, end)) in points.iter().enumerate() {
        sketch.add_line(points[(i + 3) % 4].2, start);
        sketch.add_arc(center, start, end);
    }
    sketch
}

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

fn sketch_on_cap(
    doc: &mut Document,
    modules: &Modules,
    body: FeatureId,
    cap: &str,
    expected_area: f64,
) -> FeatureId {
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    assert_eq!(report.error_count(), 0, "{report:?}");
    let pick = FacePick {
        feature: body,
        face: format!("f{}:{cap}", body.0),
    };
    let mut context = Context::new(doc.data(), &report, &modules.registry, &modules.kernel);
    context.selected = Some(body);
    context.picked = Some(&pick);
    let Outcome::Change { label, edits } =
        modules.extensions.run(SKETCH_ON_FACE, &context).unwrap()
    else {
        panic!("面にスケッチを置く操作が文書を変えませんでした");
    };
    let added = doc.apply_edits(&label, edits).unwrap();
    assert_eq!(added.len(), 1);
    one_region(doc, modules, added[0], expected_area);
    added[0]
}

/// 面のスケッチ `sketch` の輪郭が、穴の無い面積 `expected_area` の領域 1 つで、端の開いた線が無い。
fn one_region(doc: &mut Document, modules: &Modules, sketch: FeatureId, expected_area: f64) {
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    assert_eq!(report.error_count(), 0, "{report:?}");
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
        panic!("面のスケッチの計算が通りませんでした");
    };
    let profile = profile_value(&outputs["profile"]).unwrap();
    assert_eq!(profile.regions.len(), 1, "{profile:?}");
    assert!(profile.regions[0].holes.is_empty());
    let area = profile.regions[0].outer.signed_area();
    assert!(
        (area - expected_area).abs() < expected_area * 0.002,
        "{area}"
    );
    let sketch: Sketch =
        serde_json::from_value(doc.data().feature(sketch).unwrap().data.clone()).unwrap();
    assert!(!sketch.projections.is_empty());
    let solution = solve(&sketch, &Default::default()).unwrap();
    assert!(open_ends_of(&sketch, &solution).is_empty());
}

#[test]
fn a_plain_box_cap_still_projects_to_one_closed_region() {
    let mut sketch = Sketch::default();
    let points: Vec<_> = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]]
        .into_iter()
        .map(|p| sketch.add_point(p[0], p[1]))
        .collect();
    for i in 0..4 {
        sketch.add_line(points[i], points[(i + 1) % 4]);
    }
    let mut doc = Document::new();
    let profile = insert(&mut doc, SKETCH, serde_json::to_value(sketch).unwrap());
    let body = insert(
        &mut doc,
        "solid.extrude@1",
        json!({"profile": profile, "distance": "20 mm"}),
    );
    let modules = kmb_bundle::modules();
    sketch_on_cap(&mut doc, &modules, body, "end", 1200.0);
}

fn projected_with_gap(scale: f64, gap: f64) -> Sketch {
    use kmb_core::Segment;
    let source = rounded_rectangle(scale);
    let solution = solve(&source, &Default::default()).unwrap();
    let (profile, unused) = profile_of(&source, &solution, Plane::XY);
    assert!(unused.is_empty());
    assert_eq!(profile.regions.len(), 1);
    let mut sketch = Sketch::default();
    let mut shifted = false;
    for (i, edge) in profile.regions[0].outer.edges.iter().enumerate() {
        let shape = match edge.segment.clone() {
            Segment::Line { mut a, b } => {
                if !shifted {
                    a[0] += gap;
                    shifted = true;
                }
                RefShape::Line(a, b)
            }
            Segment::Arc {
                center,
                radius,
                start,
                end,
            } => {
                let at = |a: f64| [center[0] + radius * a.cos(), center[1] + radius * a.sin()];
                RefShape::Circle {
                    center,
                    radius,
                    arc: Some((at(start), at(end))),
                }
            }
            Segment::Circle { .. } => unreachable!(),
        };
        sketch.add_projection_as(
            &RefItem {
                source: ProjectionSource::Edge {
                    feature: FeatureId(999),
                    faces: ["cap".into(), format!("side{i}")],
                },
                shape,
            },
            false,
        );
    }
    assert!(shifted);
    sketch
}

#[test]
fn projected_rounded_edges_close_for_tiny_gaps() {
    for scale in [0.1, 1.0, 10.0] {
        let sketch = projected_with_gap(scale, scale * 1e-8);
        let solution = solve(&sketch, &Default::default()).unwrap();
        let (profile, unused) = profile_of(&sketch, &solution, Plane::XY);
        assert_eq!(profile.regions.len(), 1, "倍率 {scale}");
        assert!(unused.is_empty());
        assert!(open_ends_of(&sketch, &solution).is_empty());
    }
}

#[test]
fn projected_rounded_edges_keep_large_gaps_open() {
    for scale in [0.1, 1.0, 10.0] {
        let sketch = projected_with_gap(scale, scale * 1e-2);
        let solution = solve(&sketch, &Default::default()).unwrap();
        let (profile, unused) = profile_of(&sketch, &solution, Plane::XY);
        assert!(profile.regions.is_empty(), "倍率 {scale}");
        assert!(!unused.is_empty());
        assert!(!open_ends_of(&sketch, &solution).is_empty());
    }
}

fn top_circle(radius: f64) -> serde_json::Value {
    let mut circle = Sketch::default();
    let c = circle.add_point(20.0, 15.0);
    circle.add_circle(c, radius);
    circle.offset = Some("30 mm".into());
    serde_json::to_value(circle).unwrap()
}

/// 丸めた角の四角(40×30 mm、角の半径 4 mm)から、30 mm 上の半径 12 mm の円へのロフト。
/// 返すのは文書・上の円のスケッチ・ロフト。
fn rounded_loft() -> (Document, FeatureId, FeatureId) {
    let mut doc = Document::new();
    let base = insert(
        &mut doc,
        SKETCH,
        serde_json::to_value(rounded_rectangle(1.0)).unwrap(),
    );
    let top = insert(&mut doc, SKETCH, top_circle(12.0));
    let loft = insert(
        &mut doc,
        "solid.loft@1",
        json!({"sections":[{"profile":base},{"profile":top}],"operation":"new"}),
    );
    (doc, top, loft)
}

/// ロフトの端の面の辺は、まっすぐな辺も円弧も曲がった辺として来る。それでも面の縁が閉じた輪郭になり、
/// 元の寸法を変えると付いて行く。
#[test]
fn a_rounded_loft_cap_projects_to_one_closed_region() {
    use std::f64::consts::PI;
    let modules = kmb_bundle::modules();
    let (mut doc, _, loft) = rounded_loft();
    let rounded = 40.0 * 30.0 - (16.0 - PI * 4.0) * 4.0;
    sketch_on_cap(&mut doc, &modules, loft, "start", rounded);
    let (mut doc, top, loft) = rounded_loft();
    let sketch = sketch_on_cap(&mut doc, &modules, loft, "end", PI * 144.0);
    doc.apply(Transaction::new(
        "円を小さく",
        vec![Op::SetFeatureData {
            id: top,
            data: top_circle(10.0),
        }],
    ))
    .unwrap();
    one_region(&mut doc, &modules, sketch, PI * 100.0);
}

fn polyline(f: impl Fn(f64) -> [f64; 3]) -> Vec<[f64; 3]> {
    (0..=32).map(|i| f(i as f64 / 32.0)).collect()
}

fn curve_edge(curve: Vec<[f64; 3]>) -> kmb_core::EdgeInfo {
    kmb_core::EdgeInfo {
        faces: ["cap".into(), "side".into()],
        a: curve[0],
        b: curve[curve.len() - 1],
        convex: true,
        seam: Default::default(),
        arc: None,
        curve,
    }
}

#[test]
fn curved_edges_on_lines_and_flat_circles_become_lines_and_arcs_at_any_size() {
    use std::f64::consts::PI;
    let plane = Plane::XY.offset(5.0);
    let f = FeatureId(1);
    for s in [0.1, 1.0, 10.0] {
        let line = curve_edge(polyline(|t| [s * 4.0 * t, s * 3.0 * t, 5.0]));
        let refs = super::reference::curve_refs(&line, f, &plane);
        assert!(
            matches!(refs[..], [RefItem { shape: RefShape::Line(a, b), .. }]
                if a == [0.0, 0.0] && (b[0] - 4.0 * s).abs() < 1e-12),
            "{refs:?}"
        );
        // 時計回りにたどる 4 分の 1 の円弧は、反時計回りの (終点, 始点) になる
        let arc = curve_edge(polyline(|t| {
            let a = PI / 2.0 * (1.0 - t);
            [s * (1.0 + 2.0 * a.cos()), s * 2.0 * a.sin(), 5.0]
        }));
        let refs = super::reference::curve_refs(&arc, f, &plane);
        let [
            RefItem {
                shape:
                    RefShape::Circle {
                        center,
                        radius,
                        arc: Some((from, to)),
                    },
                ..
            },
            RefItem {
                shape: RefShape::Point(mid),
                ..
            },
        ] = refs[..]
        else {
            panic!("{refs:?}");
        };
        assert!((center[0] - s).abs() < 1e-9 * s && center[1].abs() < 1e-9 * s);
        assert!((radius - 2.0 * s).abs() < 1e-9 * s);
        assert!((from[0] - 3.0 * s).abs() < 1e-9 * s && (to[1] - 2.0 * s).abs() < 1e-9 * s);
        assert_eq!(mid, center);
        let full = curve_edge(polyline(|t| {
            let a = 2.0 * PI * t;
            [s * a.cos(), s * a.sin(), 5.0]
        }));
        let refs = super::reference::curve_refs(&full, f, &plane);
        assert!(
            matches!(refs[0].shape, RefShape::Circle { arc: None, .. }),
            "{refs:?}"
        );
        // 円でも直線でもない曲線と、平面に斜めの円は写さない(大きさによらない)
        let bent = curve_edge(polyline(|t| [s * t, s * 1e-4 * (2.0 * PI * t).sin(), 5.0]));
        assert!(super::reference::curve_refs(&bent, f, &plane).is_empty());
        let tilted = curve_edge(polyline(|t| {
            let a = PI * t;
            [s * a.cos(), s * a.sin() * 0.8, 5.0 + s * a.sin() * 0.6]
        }));
        assert!(super::reference::curve_refs(&tilted, f, &plane).is_empty());
    }
}

/// スケッチの平面に垂直な面の上の曲がった辺は、平面へ写すと 1 本の線に重なる。その線として写す
/// (欠けさせない)。斜めの円(写すと楕円)は今まで通り写さない。
#[test]
fn a_curve_on_a_face_perpendicular_to_the_plane_projects_to_the_line_it_covers() {
    use std::f64::consts::PI;
    let plane = Plane::XY.offset(5.0);
    let f = FeatureId(1);
    for s in [0.1, 1.0, 10.0] {
        // XZ の平面の半円(上に膨らむ)。写すと x = -s〜s の線
        let half = curve_edge(polyline(|t| {
            let a = PI * t;
            [s * a.cos(), 2.0, 5.0 + s * a.sin()]
        }));
        let refs = super::reference::curve_refs(&half, f, &plane);
        let [
            RefItem {
                shape: RefShape::Line(a, b),
                ..
            },
        ] = refs[..]
        else {
            panic!("{refs:?}");
        };
        let (lo, hi) = (a[0].min(b[0]), a[0].max(b[0]));
        assert!(
            (lo + s).abs() < 1e-9 * s && (hi - s).abs() < 1e-9 * s,
            "{refs:?}"
        );
        assert!((a[1] - 2.0).abs() < 1e-12 && (b[1] - 2.0).abs() < 1e-12);
        // 平面に垂直な波の線も、写ると線
        let wave = curve_edge(polyline(|t| [s * t, s * t, 5.0 + s * (2.0 * PI * t).sin()]));
        assert!(
            matches!(
                super::reference::curve_refs(&wave, f, &plane)[..],
                [RefItem {
                    shape: RefShape::Line(..),
                    ..
                }]
            ),
            "{s}"
        );
    }
}

/// X の向きに寝た円柱(YZ の平面の円を押し出した物)の端の面は、XY の平面に垂直。その縁の円は
/// XY の平面へ写すと直径の長さの線になり、投影の参照に入る(面の縁を写すと欠けない)。
#[test]
fn the_circle_of_a_cap_perpendicular_to_the_plane_projects_to_a_line() {
    let mut circle = Sketch {
        plane: SketchPlane::Yz,
        ..Sketch::default()
    };
    let c = circle.add_point(0.0, 10.0);
    circle.add_circle(c, 5.0);
    let mut doc = Document::new();
    let profile = insert(&mut doc, SKETCH, serde_json::to_value(circle).unwrap());
    let body = insert(
        &mut doc,
        "solid.extrude@1",
        json!({"profile": profile, "distance": "20 mm"}),
    );
    let modules = kmb_bundle::modules();
    let report = doc.recompute(&modules.registry, modules.kernel.as_ref());
    assert_eq!(report.error_count(), 0, "{report:?}");
    let (_, shape) = kmb_core::visible_bodies_before(doc.data(), &modules.registry, &report, None)
        .into_iter()
        .find(|(f, _)| *f == body)
        .expect("円柱");
    for refs in [
        flat_circle_refs(modules.kernel.as_ref(), body, shape, &Plane::XY),
        body_edge_refs(modules.kernel.as_ref(), body, shape, &Plane::XY),
    ] {
        // 両端の面の円が、x = 0 と x = 20 の y = -5〜5 の線になる
        for x in [0.0, 20.0] {
            let found = refs.iter().any(|r| match r.shape {
                RefShape::Line(a, b) => {
                    (a[0] - x).abs() < 1e-6
                        && (b[0] - x).abs() < 1e-6
                        && (a[1].min(b[1]) + 5.0).abs() < 1e-6
                        && (a[1].max(b[1]) - 5.0).abs() < 1e-6
                        && matches!(r.source, ProjectionSource::Edge { .. })
                }
                _ => false,
            });
            assert!(found, "x = {x} の端の円: {refs:?}");
        }
    }
}
