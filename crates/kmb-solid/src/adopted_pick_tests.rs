//! 参照と選ぶ物が、形の操作や開き直しの後も付いたままでいることを確かめる(採用分の点検で「試験だけ」と
//! 判定した物)。動かしたボディの面のスケッチの投影を開き直した時、押し引きした面に付けたスケッチと
//! 丸め、円すいの先の点。

use super::*;
use crate::tests::{TestKernel, assert_ok, final_mass, rect_sketch, registry};
use kmb_cad_modify::MOVE;
use kmb_core::{Document, FeatureId, FeatureStatus, Kernel, Op, Ref, ShapeHandle, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::{Projection, ProjectionSource, SketchPlane};
use serde_json::json;

/// 文書の最後に機能を足す。
fn push(doc: &mut Document, type_id: &str, data: serde_json::Value) -> FeatureId {
    doc.apply_edits(
        type_id,
        vec![kmb_core::Edit::Insert {
            type_id: type_id.into(),
            name: type_id.into(),
            data,
        }],
    )
    .unwrap()[0]
}

/// 機能 `id` の出力のボディ。
fn body(doc: &mut Document, k: &TestKernel, id: FeatureId) -> ShapeHandle {
    let report = doc.recompute(&registry(), &**k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
        panic!("機能 {id} が計算できていない")
    };
    let Value::Shape(h) = outputs["body"] else {
        panic!()
    };
    h
}

/// 外向きの法線が `n` で、`at` を通る平らな面の名前。
fn face(k: &dyn Kernel, h: ShapeHandle, n: [f64; 3], at: Option<[f64; 3]>) -> String {
    k.faces(h)
        .unwrap()
        .into_iter()
        .find(|f| {
            f.planar.is_some_and(|p| {
                kmb_core::kernel::dot(p.normal, n) > 0.999
                    && at.is_none_or(|a| {
                        kmb_core::kernel::dot(kmb_core::kernel::sub(a, p.point), p.normal).abs()
                            < 1e-6
                    })
            })
        })
        .unwrap_or_else(|| panic!("法線 {n:?} の面が無い"))
        .name
}

/// スケッチの知らせ(写した要素が切れた時など)。
fn sketch_warnings(report: &kmb_core::RecomputeReport, sketch: FeatureId) -> Vec<String> {
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
        panic!("スケッチが計算できていない")
    };
    kmb_core::warnings_of(outputs)
}

/// 保存して開き直す。開いた後の流れ(計算 → 前の版の面の名前を直す → 直したら計算し直す)と同じ。
fn reopen(doc: &Document, k: &TestKernel) -> Document {
    let mut d = Document::from_json(&doc.to_json()).unwrap();
    let reg = registry();
    let report = d.recompute(&reg, &**k);
    if d.rename_old_faces(&reg, &report) > 0 {
        d.recompute(&reg, &**k);
    }
    d
}

/// 確かめること: ボディを動かした後(動かしても形は変わらない)、動かしたボディの上の面に置いて、その面の
/// 手前の辺を写したスケッチから出っ張りを足す。保存して開き直しても、写した辺が「切れた」にならず、
/// 出っ張りも同じ所にできる。開き直した後に動かす量を変えても付いて来る。
#[test]
fn a_projection_on_a_moved_body_survives_reopening() {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let s = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 30.0, 20.0);
    let plate = b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(s),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    let moved = b.feature(MOVE, "移動", json!({"body": plate.0, "x": "15 mm"}));
    let mut doc = b.finish("動かした板");
    let h = body(&mut doc, &k, moved);
    let top = face(&*k, h, [0.0, 0.0, 1.0], None);
    let front = face(&*k, h, [0.0, -1.0, 0.0], None);

    // 上の面に手前の辺を写した線と、その線の端から寸法で離した 10×5 の長方形
    let mut sk = SketchBuilder::new(SketchPlane::face(moved, top.clone()));
    let a = sk.point(15.0, 0.0);
    let e = sk.point(45.0, 0.0);
    let edge = sk.line(a, e);
    let c = sk.point_from(a, "10 mm", "5 mm", [25.0, 5.0]);
    sk.rectangle(c, "10 mm", "5 mm", [25.0, 5.0, 10.0, 5.0]);
    let mut sketch = sk.build();
    sketch.projections.push(Projection {
        entity: edge,
        source: ProjectionSource::Edge {
            feature: moved,
            faces: [top, front],
        },
    });
    let sketch = push(
        &mut doc,
        kmb_sketch::SKETCH,
        serde_json::to_value(sketch).unwrap(),
    );
    push(
        &mut doc,
        EXTRUDE,
        serde_json::to_value(Extrude {
            profile: Some(sketch),
            distance: "3 mm".into(),
            operation: Operation::Join,
            target: Some(moved),
            ..Default::default()
        })
        .unwrap(),
    );
    let want = 30.0 * 20.0 * 10.0 + 10.0 * 5.0 * 3.0;
    let m = final_mass(&mut doc, &k);
    assert!((m.volume - want).abs() < 1e-3, "{}", m.volume);
    assert!((m.min[0] - 15.0).abs() < 0.1, "{m:?}");

    // 開き直す(2 回続けても同じ)
    let mut doc = reopen(&reopen(&doc, &k), &k);
    let report = doc.recompute(&registry(), &*k);
    assert_ok(&report);
    let warnings = sketch_warnings(&report, sketch);
    assert!(warnings.is_empty(), "開き直すと知らせが出た: {warnings:?}");
    let m = final_mass(&mut doc, &k);
    assert!((m.volume - want).abs() < 1e-3, "{}", m.volume);

    // 開き直した後に動かす量を変えても、スケッチと出っ張りが付いて来る
    let mut data = doc.data().feature(moved).unwrap().data.clone();
    data["x"] = json!("40 mm");
    data["y"] = json!("-7 mm");
    doc.apply(kmb_core::Transaction::new(
        "移動",
        vec![Op::SetFeatureData { id: moved, data }],
    ))
    .unwrap();
    let report = doc.recompute(&registry(), &*k);
    assert_ok(&report);
    let warnings = sketch_warnings(&report, sketch);
    assert!(warnings.is_empty(), "{warnings:?}");
    let m = final_mass(&mut doc, &k);
    assert!((m.volume - want).abs() < 1e-3, "{}", m.volume);
    assert!(
        (m.min[0] - 40.0).abs() < 0.1 && (m.min[1] + 7.0).abs() < 0.1,
        "{m:?}"
    );
}

/// 板の上の面を押し引きした文書(面の押し出し `dist` の結合)と、板と押し引きの機能。
fn pressed_plate(dist: &str) -> (Document, FeatureId, FeatureId) {
    let mut b = DocBuilder::new();
    let s = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 30.0, 20.0);
    let plate = b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(s),
            distance: "5 mm".into(),
            ..Default::default()
        },
    );
    let press = b.feature(
        EXTRUDE,
        "押し引き",
        Extrude {
            source: Source::Faces,
            faces: vec![Ref::Face {
                feature: plate,
                face: format!("f{}:end", plate.0),
            }],
            distance: dist.into(),
            operation: Operation::Join,
            target: Some(plate),
            ..Default::default()
        },
    );
    (b.finish("押し引き"), plate, press)
}

/// 押し引きの距離を変える(`cut` なら逆向きに押し込んで切り取る)。
fn set_press(doc: &mut Document, press: FeatureId, dist: &str, cut: bool) {
    let mut data: Extrude =
        serde_json::from_value(doc.data().feature(press).unwrap().data.clone()).unwrap();
    data.distance = dist.into();
    (data.direction, data.operation) = if cut {
        (Direction::Reverse, Operation::Cut)
    } else {
        (Direction::Normal, Operation::Join)
    };
    doc.apply(kmb_core::Transaction::new(
        "押し引き",
        vec![Op::SetFeatureData {
            id: press,
            data: serde_json::to_value(data).unwrap(),
        }],
    ))
    .unwrap();
}

/// 確かめること: 押し引きした上の面に置いたスケッチ(手前の辺を写した線と、線から寸法で離した長方形)と、
/// 押し引きした面の奥の辺の丸めが、引く距離を変えても、開き直しても、
/// 同じ面と辺に付いて来る。置いた面が動いた時の「確かめてください」の知らせは出てよいが、写した辺が
/// 見つからない知らせは出ない。
#[test]
fn a_sketch_and_a_fillet_on_a_pressed_face_follow_the_press() {
    // 面の押し出しは SMLib だけで作る操作なので、truck の回でも SMLib で流す
    let k = TestKernel::Smlib(kmb_kernel_smlib::SmlibKernel::new());
    let (mut doc, _plate, press) = pressed_plate("4 mm");
    let h = body(&mut doc, &k, press);
    let top = face(&*k, h, [0.0, 0.0, 1.0], None);
    let front = face(&*k, h, [0.0, -1.0, 0.0], Some([0.0, 0.0, 9.0]));
    let back = face(&*k, h, [0.0, 1.0, 0.0], Some([0.0, 20.0, 9.0]));

    let mut sk = SketchBuilder::new(SketchPlane::face(press, top.clone()));
    let a = sk.point(0.0, 0.0);
    let e = sk.point(30.0, 0.0);
    let edge = sk.line(a, e);
    let c = sk.point_from(a, "10 mm", "5 mm", [10.0, 5.0]);
    sk.rectangle(c, "10 mm", "5 mm", [10.0, 5.0, 10.0, 5.0]);
    let mut sketch = sk.build();
    sketch.projections.push(Projection {
        entity: edge,
        source: ProjectionSource::Edge {
            feature: press,
            faces: [top.clone(), front],
        },
    });
    let sketch = push(
        &mut doc,
        kmb_sketch::SKETCH,
        serde_json::to_value(sketch).unwrap(),
    );
    let fillet = push(
        &mut doc,
        FILLET,
        json!({"target": press.0, "rows": [{"edges": [{"kind": "edge", "feature": press.0, "faces": [top, back]}],
            "radius": "2 mm"}]}),
    );
    push(
        &mut doc,
        EXTRUDE,
        serde_json::to_value(Extrude {
            profile: Some(sketch),
            distance: "3 mm".into(),
            operation: Operation::Join,
            target: Some(fillet),
            ..Default::default()
        })
        .unwrap(),
    );
    let round = 2.0 * 2.0 * (1.0 - std::f64::consts::PI / 4.0) * 30.0;
    for (dist, height, reopened) in [
        ("4 mm", 9.0, false),
        ("10 mm", 15.0, false),
        ("2 mm", 7.0, false),
        ("2 mm", 7.0, true),
        ("7 mm", 12.0, true),
    ] {
        if reopened {
            doc = reopen(&doc, &k);
        }
        set_press(&mut doc, press, dist, false);
        let report = doc.recompute(&registry(), &*k);
        assert_ok(&report);
        let warnings: Vec<String> = sketch_warnings(&report, sketch)
            .into_iter()
            .filter(|w| !w.contains("前の変更で"))
            .collect();
        assert!(warnings.is_empty(), "{dist}: {warnings:?}");
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
            panic!()
        };
        let p = kmb_sketch::profile_value(&outputs["profile"]).unwrap();
        assert!(
            (p.plane.origin[2] - height).abs() < 1e-9,
            "{dist}: {:?}",
            p.plane
        );
        let m = final_mass(&mut doc, &k);
        let want = 30.0 * 20.0 * height - round + 10.0 * 5.0 * 3.0;
        assert!(
            (m.volume - want).abs() < 0.5,
            "{dist}: {} vs {want}",
            m.volume
        );
        assert!((m.max[2] - height - 3.0).abs() < 0.1, "{m:?}");
    }

    // 引いていた面を押し込みに替える(逆向きの切り取り)と、上の面は押し出しの道具の反対の端の名前に
    // なるので、スケッチは参照が切れた誤りで止まる(別の面へ黙って付け替えない)。押し引きの向きを
    // 替えても同じ名前で指せるようになったら、この段を「付いて来る」に直す。
    set_press(&mut doc, press, "2 mm", true);
    let report = doc.recompute(&registry(), &*k);
    let err = format!("{:?}", report.feature(sketch));
    assert!(err.contains("参照が切れています"), "{err}");
}

/// 確かめること: 円すい(三角形を軸まわりに回した形)の先は、SMLib の形では角に出ない(角は辺の端から
/// 集めるが、先には辺が来ない)。代わりに輪郭のスケッチの先の点を点の参照にすれば、高さを変えても
/// 新しい先の位置へ付いて来る(点から点の移動で、小さな箱の角を先へ合わせる)。
#[test]
fn the_tip_of_a_cone_is_reached_through_its_sketch_point() {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    b.param("height", "15 mm");
    // ZX 平面(スケッチの X が世界の z、Y が世界の x)に、軸の上の底の中心・底の縁・先の三角形
    let mut sk = SketchBuilder::new(SketchPlane::Zx);
    let o = sk.fixed_point(0.0, 0.0);
    let r = sk.point_from(o, "0 mm", "10 mm", [0.0, 10.0]);
    let tip = sk.point_from(o, "height", "0 mm", [15.0, 0.0]);
    sk.line(o, r);
    sk.line(r, tip);
    sk.line(tip, o);
    let s = b.sketch("三角形", sk);
    let cone = b.feature(
        REVOLVE,
        "円すい",
        Revolve {
            profile: Some(s),
            axis: Axis::SketchX,
            angle: "360 deg".into(),
            ..Default::default()
        },
    );
    let bs = rect_sketch(&mut b, SketchPlane::Xy, 30.0, 0.0, 4.0, 4.0);
    let cube = b.feature(
        EXTRUDE,
        "箱",
        Extrude {
            profile: Some(bs),
            distance: "4 mm".into(),
            ..Default::default()
        },
    );
    let m = b.feature(
        MOVE,
        "先へ",
        json!({"body": cube.0, "mode": "point_to_point", "from_point": [30, 0, 0],
            "to_ref": {"kind": "sketch", "sketch": s.0, "point": tip.0}}),
    );
    let mut doc = b.finish("円すい");
    let h = body(&mut doc, &k, cone);
    let v = k.volume(h).unwrap();
    let want = std::f64::consts::PI * 100.0 * 15.0 / 3.0;
    assert!((v - want).abs() < 1e-2 * want, "{v} vs {want}");
    if !k.is_truck() {
        let corners = kmb_core::vertices(&*k, h);
        assert!(
            corners.is_empty(),
            "先が角に出るようになった。先を角の名前で指す試験に直す: {corners:?}"
        );
    }
    for height in [15.0, 25.0] {
        let id = doc.data().param_by_name("height").unwrap().id;
        doc.apply(kmb_core::Transaction::new(
            "高さ",
            vec![Op::SetParamExpr {
                id,
                expr: format!("{height} mm"),
            }],
        ))
        .unwrap();
        let h = body(&mut doc, &k, m);
        let lo = kmb_core::vertices(&*k, h)
            .iter()
            .fold([f64::MAX; 3], |lo, v| [0, 1, 2].map(|i| lo[i].min(v.at[i])));
        assert!(
            lo[0].abs() < 1e-6 && lo[1].abs() < 1e-6 && (lo[2] - height).abs() < 1e-6,
            "箱の角が先({height})に無い: {lo:?}"
        );
    }
}
