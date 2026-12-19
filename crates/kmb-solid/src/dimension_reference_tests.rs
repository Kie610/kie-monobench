//! 寸法を変えた後も、付けた物が同じ面・辺に付いたまま(付けられない時は止める)。
//! - 2 つの寸法を一度に変えても、面に置いたスケッチはその面の同じ所に残る
//! - 2 度出会う 2 つの面の間の辺を 2 本とも写せ、寸法を変えた後もそれぞれ自分の辺に付く
//! - 回して置いた軸に足したねじの溝の始まりは、回す角度を変えると軸と一緒に回る

use crate::tests::{TestKernel, assert_ok, registry};
use crate::*;
use kmb_core::{Document, FeatureId, FeatureStatus, Op, ShapeHandle, Transaction, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::{FaceOrigin, SketchPlane};
use serde_json::json;

fn insert(doc: &mut Document, kind: &str, data: impl serde::Serialize) -> FeatureId {
    doc.apply_edits(
        "機能",
        vec![kmb_core::Edit::Insert {
            type_id: kind.into(),
            name: "寸法の試験".into(),
            data: serde_json::to_value(data).unwrap(),
        }],
    )
    .unwrap()[0]
}

fn body(report: &kmb_core::RecomputeReport, id: FeatureId) -> ShapeHandle {
    match report.feature(id) {
        Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
            Value::Shape(h) => h,
            ref other => panic!("ボディがない: {other:?}"),
        },
        other => panic!("機能を作れない: {other:?}"),
    }
}

/// 寸法 `values`(名前と式)を 1 回の変更でまとめて変える。
fn set_params(doc: &mut Document, values: &[(&str, &str)]) {
    let ops = values
        .iter()
        .map(|(name, expr)| Op::SetParamExpr {
            id: doc.data().param_by_name(name).unwrap().id,
            expr: (*expr).into(),
        })
        .collect();
    doc.apply(Transaction::new("寸法", ops)).unwrap();
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

/// 外形の箱の端が `b` か。truck は外形の箱の各軸の両側に 0.05 mm の余白を足す。
fn near_box(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.06
}

/// 幅 `w`・高さ `h` の箱(奥行き 20)の右の面(法線 +X)に四角を置いて 3 mm 押し出す。幅と高さを
/// 1 回の変更でまとめて変えても、押し出しは右の面の同じ所(下の角から同じ距離)に付いて来る。
#[test]
fn a_sketch_on_a_face_stays_when_two_sizes_change_at_once() {
    let k = TestKernel::new();
    let reg = registry();
    let mut b = DocBuilder::new();
    b.param("w", "30 mm");
    b.param("h", "10 mm");
    let mut s = SketchBuilder::xy();
    let origin = s.fixed_point(0.0, 0.0);
    s.rectangle(origin, "w", "20 mm", [0.0, 0.0, 30.0, 20.0]);
    let outline = b.sketch("箱の形", s);
    let boxed = b.feature(
        EXTRUDE,
        "箱",
        Extrude {
            profile: Some(outline),
            distance: "h".into(),
            ..Default::default()
        },
    );
    let mut doc = b.finish("箱");
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let right = k
        .faces(body(&report, boxed))
        .unwrap()
        .into_iter()
        .find(|f| f.planar.as_ref().is_some_and(|p| near(p.normal[0], 1.0)))
        .expect("右の面")
        .name;
    let mut pad = kmb_sketch::Sketch {
        plane: SketchPlane::Face {
            feature: boxed,
            face: right,
            origin: FaceOrigin::World,
        },
        ..Default::default()
    };
    let p = [[5.0, 2.0], [9.0, 2.0], [9.0, 5.0], [5.0, 5.0]].map(|[x, y]| pad.add_point(x, y));
    for i in 0..4 {
        pad.add_line(p[i], p[(i + 1) % 4]);
    }
    let pad = insert(&mut doc, kmb_sketch::SKETCH, pad);
    let up = insert(
        &mut doc,
        EXTRUDE,
        Extrude {
            profile: Some(pad),
            distance: "3 mm".into(),
            ..Default::default()
        },
    );
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let (lo0, hi0) = k.bounds(body(&report, up)).unwrap();
    assert!(
        near_box(lo0[0], 30.0) && near_box(hi0[0], 33.0),
        "{lo0:?} {hi0:?}"
    );
    for (w, h) in [(40.0, 14.0), (25.0, 8.0)] {
        set_params(
            &mut doc,
            &[("w", &format!("{w} mm")), ("h", &format!("{h} mm"))],
        );
        let report = doc.recompute(&reg, &*k);
        assert_ok(&report);
        let (lo, hi) = k.bounds(body(&report, up)).unwrap();
        assert!(
            near_box(lo[0], w) && near_box(hi[0], w + 3.0),
            "幅 {w}・高さ {h}: 右の面から離れた {lo:?} {hi:?}"
        );
        for i in 1..3 {
            assert!(
                near_box(lo[i], lo0[i]) && near_box(hi[i], hi0[i]),
                "幅 {w}・高さ {h}: 右の面の上で位置がずれた {lo:?} {hi:?}(前 {lo0:?} {hi0:?})"
            );
        }
    }
}

/// 直径 `d`・高さ 10 の円柱の上を、幅 `w` の溝が X の向きに横切る(底は高さ 6)。溝の底の面と円柱の
/// 側面は左右の 2 本の円弧で出会う。XY 平面のスケッチに 2 本とも写せ、直径と溝の幅を変えて
/// 開き直しても、左の写しは左の円弧に、右の写しは右の円弧に付く。
#[test]
fn both_edges_between_two_faces_that_meet_twice_project_and_keep_their_side() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない");
    }
    let reg = registry();
    let mut b = DocBuilder::new();
    b.param("d", "20 mm");
    b.param("w", "6 mm");
    let mut s = SketchBuilder::xy();
    let center = s.fixed_point(0.0, 0.0);
    s.circle(center, "d", 10.0);
    let disk = b.sketch("円柱の形", s);
    let cylinder = b.feature(
        EXTRUDE,
        "円柱",
        Extrude {
            profile: Some(disk),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    // ZX 平面のスケッチの X は世界の Z、Y は世界の X。溝は Z 6〜14、X -20〜20 を Y の両側へ w/2 ずつ
    let mut s = SketchBuilder::zx();
    let corner = s.fixed_point(6.0, -20.0);
    s.rectangle(corner, "8 mm", "40 mm", [6.0, -20.0, 8.0, 40.0]);
    let slot = b.sketch("溝の形", s);
    let cut = b.feature(
        EXTRUDE,
        "溝",
        Extrude {
            profile: Some(slot),
            distance: "w".into(),
            direction: kmb_cad::Direction::Symmetric,
            operation: kmb_cad::Operation::Cut,
            target: Some(cylinder),
            ..Default::default()
        },
    );
    let mut doc = b.finish("溝のある円柱");
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let shape = body(&report, cut);
    // 溝の底(高さ 6 の平らな面)と円柱の側面の間の円弧。右側は円柱の継ぎ目でさらに 2 つに分かれる
    let floor_arcs: Vec<_> = k
        .arc_edges(shape)
        .unwrap()
        .into_iter()
        .filter(|e| e.arc.is_some() && near(e.a[2], 6.0) && near(e.b[2], 6.0))
        .collect();
    let faces = floor_arcs[0].faces.clone();
    assert!(
        floor_arcs.iter().all(|e| e.faces == faces)
            && floor_arcs.iter().any(|e| e.a[0] < 0.0)
            && floor_arcs.iter().any(|e| e.a[0] > 0.0),
        "溝の底と側面が左右で 2 度出会う形になっていない: {:?}",
        floor_arcs
            .iter()
            .map(|e| (&e.faces, e.a, e.b))
            .collect::<Vec<_>>()
    );
    let refs = kmb_sketch::body_refs(&*k, cut, shape, &kmb_core::Plane::XY);
    let arcs: Vec<_> = refs
        .iter()
        .filter(|r| {
            matches!(&r.source, kmb_sketch::ProjectionSource::Edge { faces: f, .. } if *f == faces)
        })
        .collect();
    assert_eq!(arcs.len(), floor_arcs.len(), "写せる円弧: {arcs:?}");
    let mut sketch = kmb_sketch::Sketch::default();
    let entities: Vec<_> = arcs.iter().map(|r| sketch.add_projection(r)).collect();
    let mut distinct = entities.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        arcs.len(),
        "同じ 2 つの面の間の別の円弧が、先に写した円弧の写しになった: {entities:?}"
    );
    // 同じ円弧をもう一度写すと、前の写しを使い回す
    assert_eq!(sketch.add_projection(arcs[0]), entities[0]);
    let sketch_id = insert(&mut doc, kmb_sketch::SKETCH, &sketch);
    // 開き直した(再計算した)スケッチの写した円弧の端と弧の真ん中の X
    let arcs_now = |report: &kmb_core::RecomputeReport| -> Vec<([[f64; 2]; 2], f64)> {
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch_id) else {
            panic!("スケッチ: {:?}", report.feature(sketch_id));
        };
        let items = <kmb_sketch::SketchItems as kmb_core::Payload>::from_value(&outputs["items"])
            .expect("スケッチの要素");
        entities
            .iter()
            .map(|id| {
                let item = items
                    .items
                    .iter()
                    .find(|i| i.entity == *id)
                    .expect("写した円弧");
                let kmb_sketch::ItemShape::Arc { center, start, end } = item.shape else {
                    panic!("円弧でない: {item:?}");
                };
                let a0 = (start[1] - center[1]).atan2(start[0] - center[0]);
                let a1 = (end[1] - center[1]).atan2(end[0] - center[0]);
                let m = a0 + (a1 - a0).rem_euclid(std::f64::consts::TAU) / 2.0;
                ([start, end], m.cos())
            })
            .collect()
    };
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let before = arcs_now(&report);
    for (d, w) in [(30.0, 8.0), (16.0, 4.0)] {
        set_params(
            &mut doc,
            &[("d", &format!("{d} mm")), ("w", &format!("{w} mm"))],
        );
        let report = doc.recompute(&reg, &*k);
        assert_ok(&report);
        if let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch_id) {
            let warnings = kmb_core::warnings_of(outputs);
            assert!(warnings.is_empty(), "直径 {d}・幅 {w}: {warnings:?}");
        }
        for (now, was) in arcs_now(&report).into_iter().zip(&before) {
            assert_eq!(
                now.1.signum(),
                was.1.signum(),
                "直径 {d}・幅 {w}: 写しが反対側の円弧へ移った {now:?}(前 {was:?})"
            );
            for p in now.0 {
                assert!(
                    near(p[0].hypot(p[1]), d / 2.0)
                        && (near(p[1].abs(), w / 2.0) || near(p[1], 0.0)),
                    "直径 {d}・幅 {w}: 写しの端が溝の底の円弧の端に無い {p:?}"
                );
            }
        }
    }
}

/// 軸(直径 6・高さ 12)を Z のまわりに `a` だけ回して置き、M6 のねじの山を足す。上の端の面での溝の
/// 角の点の向きは、`a` を変えると同じだけ回る(ねじの溝の始まりが軸と一緒に回る)。
#[test]
fn a_thread_on_a_turned_shaft_starts_at_the_same_place_on_the_shaft() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    let reg = registry();
    let mut b = DocBuilder::new();
    b.param("a", "0 deg");
    let mut s = SketchBuilder::xy();
    let center = s.fixed_point(0.0, 0.0);
    s.circle(center, "6 mm", 3.0);
    let disk = b.sketch("軸の形", s);
    let shaft = b.feature(
        EXTRUDE,
        "軸",
        Extrude {
            profile: Some(disk),
            distance: "12 mm".into(),
            ..Default::default()
        },
    );
    let turned = b.feature(
        kmb_cad_modify::MOVE,
        "回す",
        json!({"body": shaft.0, "mode": "rotate", "origin": [0.0, 0.0, 0.0],
            "axis": [0.0, 0.0, 1.0], "angle": "a"}),
    );
    let mut doc = b.finish("回した軸");
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let face = k
        .arc_edges(body(&report, turned))
        .unwrap()
        .into_iter()
        .find_map(|e| e.arc.map(|_| e.faces[1].clone()))
        .expect("軸の側面");
    let thread = insert(
        &mut doc,
        THREAD,
        json!({"target": turned.0, "face": face, "size": "M6", "form": "modeled", "length": "8 mm"}),
    );
    // 上の端の面(高さ 12)に乗る角の点の向き(度、0〜360)
    let top_angles = |doc: &mut Document| -> Vec<f64> {
        let report = doc.recompute(&reg, &*k);
        assert_ok(&report);
        let h = body(&report, thread);
        let mut points = Vec::new();
        for e in k
            .edges(h)
            .unwrap()
            .into_iter()
            .chain(k.arc_edges(h).unwrap())
            .chain(k.curve_edges(h).unwrap())
        {
            points.extend([e.a, e.b]);
        }
        let mut angles: Vec<f64> = points
            .into_iter()
            .filter(|p| near(p[2], 12.0) && p[0].hypot(p[1]) > 1e-3)
            .map(|p| p[1].atan2(p[0]).to_degrees().rem_euclid(360.0))
            .collect();
        angles.sort_by(f64::total_cmp);
        angles.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        angles
    };
    let start = top_angles(&mut doc);
    assert!(!start.is_empty(), "上の端に溝の角が無い");
    for a in [40.0, 130.0] {
        set_params(&mut doc, &[("a", &format!("{a} deg"))]);
        let turned_angles = top_angles(&mut doc);
        let mut expected: Vec<f64> = start.iter().map(|x| (x + a).rem_euclid(360.0)).collect();
        expected.sort_by(f64::total_cmp);
        let same = turned_angles.len() == expected.len()
            && turned_angles.iter().zip(&expected).all(|(x, y)| {
                let d = (x - y).rem_euclid(360.0);
                d.min(360.0 - d) < 1e-2
            });
        assert!(
            same,
            "{a}° 回した: 溝の始まりが軸と一緒に回らない {turned_angles:?}(回る前 {start:?})"
        );
    }
}
