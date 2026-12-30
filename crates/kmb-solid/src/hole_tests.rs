//! 穴(kmb-cad-hole)の種類と寸法の通しの試験。

use super::*;
use crate::tests::*;
use kmb_core::{Document, FeatureStatus};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;

fn cyl(r: f64, h: f64) -> f64 {
    std::f64::consts::PI * r * r * h
}

fn cone(r1: f64, r2: f64, h: f64) -> f64 {
    std::f64::consts::PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

#[test]
fn counterbored_clearance_hole_takes_its_sizes_from_the_thread_table() {
    let k = TestKernel::new();
    // M3 の通し穴(中 3.4)、ザグリ 6.5 × 3.3、貫通
    let mut doc = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            kind: HoleKind::Counterbore,
            tap: Tap::Clearance,
            size: Some("M3".into()),
            ..Hole::new(t, s)
        },
        false,
    );
    let v = removed(&mut doc, &k);
    let expect = cyl(1.7, 10.0) + cyl(3.25, 3.3) - cyl(1.7, 3.3);
    assert!(close(v, expect, 1e-2), "{v} vs {expect}");
    // ザグリの壁の面に名前がある(後の機能が参照できる)
    let reg = registry();
    let report = doc.recompute(&reg, &*k);
    let bodies = visible_bodies(doc.data(), &reg, &report);
    let names: Vec<String> = k
        .faces(bodies[0].1)
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert!(
        names
            .iter()
            .any(|n| n.contains(":side:p") && n.contains("_counterbore")),
        "{names:?}"
    );
}

#[test]
fn countersink_and_drill_point_follow_their_angles() {
    let k = TestKernel::new();
    // 径 5、深さ 8 の止まり穴、皿 10 × 90°(深さ 2.5)、平らな底
    let mut doc = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            diameter: "5 mm".into(),
            depth: Some("8 mm".into()),
            kind: HoleKind::Countersink,
            countersink_diameter: Some("10 mm".into()),
            ..Hole::new(t, s)
        },
        false,
    );
    // truck は円すいの回転面とのブーリアンが安定しない(同じ形でも実行ごとに通ったり
    // 失敗したりする。表の並びが実行ごとに変わるため。実測)。truck では、失敗しても
    // パニックせず誤りとして知らせることだけを確かめる
    if let Some(v) = removed_or_reported(&mut doc, &k) {
        let expect = cone(5.0, 2.5, 2.5) + cyl(2.5, 8.0 - 2.5);
        assert!(close(v, expect, 1e-2), "{v} vs {expect}");
    }
    // M4 のネジ穴(下穴 3.3)、深さ 6、ドリルの先 118°
    let mut doc = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            depth: Some("6 mm".into()),
            tip: Tip::Angled,
            tap: Tap::Tapped,
            size: Some("M4".into()),
            ..Hole::new(t, s)
        },
        false,
    );
    if let Some(v) = removed_or_reported(&mut doc, &k) {
        let r: f64 = 1.65;
        let expect = cyl(r, 6.0) + cone(r, 0.0, r / 59f64.to_radians().tan());
        assert!(close(v, expect, 1e-2), "{v} vs {expect}");
    }
}

#[test]
fn a_tapped_hole_takes_a_typed_size_outside_the_table() {
    // 表(M2〜M12 並目)に無い呼びも打てばネジ穴になる: 細目 M6×0.75 は下穴 5.25、M16 は 14
    let k = TestKernel::new();
    let tapped = |size: &str, tap: Tap| {
        plate_with_hole(
            &[[15.0, 10.0]],
            |t, s, points| Hole {
                points,
                tap,
                size: Some(size.into()),
                ..Hole::new(t, s)
            },
            false,
        )
    };
    for (size, d) in [("M6x0.75", 5.25), ("m16", 14.0), ("M6", 5.0)] {
        let v = removed(&mut tapped(size, Tap::Tapped), &k);
        let expect = cyl(d / 2.0, 10.0);
        assert!(close(v, expect, 1e-2), "{size}: {v} vs {expect}");
    }
    // 通し穴は表の呼びだけ。読めない呼びと一緒に、理由を出して止まる
    for (size, tap, want) in [
        ("M18", Tap::Clearance, "通し穴の径は表の"),
        ("M7", Tap::Tapped, "読めません"),
    ] {
        let mut doc = tapped(size, tap);
        let report = doc.recompute(&registry(), &*k);
        let text = format!("{:?}", report.features.last().unwrap().status);
        assert!(text.contains(want), "{size}: {text}");
    }
}

#[test]
fn a_tapped_hole_marks_its_wall_for_the_thread_shading() {
    // ネジ穴は、下穴の壁にねじ山の陰影を付ける印を出す(穴の口から深さまで、ピッチは呼びの物)
    let k = TestKernel::new();
    let mut doc = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            depth: Some("6 mm".into()),
            tap: Tap::Tapped,
            size: Some("M6x0.75".into()),
            ..Hole::new(t, s)
        },
        false,
    );
    let report = doc.recompute(&registry(), &*k);
    let last = report.features.last().unwrap();
    let kmb_core::FeatureStatus::Ok { outputs, .. } = &last.status else {
        panic!("{:?}", last.status);
    };
    let marks = <kmb_interchange::ThreadMarks as kmb_core::Payload>::from_value(
        &outputs[kmb_interchange::THREAD_MARKS_OUTPUT],
    )
    .expect("ねじの印");
    let [m] = marks.marks[..] else {
        panic!("{marks:?}");
    };
    assert!(m.internal);
    assert!((m.radius - 5.25 / 2.0).abs() < 1e-9, "{m:?}");
    assert!((m.pitch - 0.75).abs() < 1e-9 && (m.length - 6.0).abs() < 1e-9);
    // 板の上の面(z = 10)の (15, 10) から下へ
    assert!(
        m.start
            .iter()
            .zip([15.0, 10.0, 10.0])
            .all(|(a, b)| (a - b).abs() < 1e-6)
    );
    assert!((m.axis[2] + 1.0).abs() < 1e-9, "{m:?}");
    // ねじでない穴は印を出さない
    let mut plain = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            diameter: "5 mm".into(),
            ..Hole::new(t, s)
        },
        false,
    );
    let report = plain.recompute(&registry(), &*k);
    let kmb_core::FeatureStatus::Ok { outputs, .. } = &report.features.last().unwrap().status
    else {
        panic!("穴が開かない");
    };
    assert!(!outputs.contains_key(kmb_interchange::THREAD_MARKS_OUTPUT));
}

#[test]
fn counterbored_holes_on_several_points_can_be_patterned() {
    let k = TestKernel::new();
    let hole = |t, s, points| Hole {
        points,
        diameter: "4 mm".into(),
        kind: HoleKind::Counterbore,
        counterbore_diameter: Some("7 mm".into()),
        counterbore_depth: Some("3 mm".into()),
        ..Hole::new(t, s)
    };
    let one = cyl(2.0, 10.0) + cyl(3.5, 3.0) - cyl(2.0, 3.0);
    let mut doc = plate_with_hole(&[[5.0, 5.0], [5.0, 15.0]], hole, false);
    let v = removed(&mut doc, &k);
    assert!(close(v, 2.0 * one, 1e-2), "{v} vs {}", 2.0 * one);
    // パターンで右へ 10 mm 並べると 4 つ
    let mut doc = plate_with_hole(&[[5.0, 5.0], [5.0, 15.0]], hole, true);
    let v = removed(&mut doc, &k);
    assert!(close(v, 4.0 * one, 1e-2), "{v} vs {}", 4.0 * one);
}

#[test]
fn hole_sizes_that_do_not_fit_are_reported() {
    let k = TestKernel::new();
    let reg = registry();
    let mut doc = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            diameter: "5 mm".into(),
            kind: HoleKind::Counterbore,
            counterbore_diameter: Some("4 mm".into()),
            ..Hole::new(t, s)
        },
        false,
    );
    let report = doc.recompute(&reg, &*k);
    let st = &report
        .features
        .iter()
        .find(|f| f.name == "穴")
        .unwrap()
        .status;
    assert!(format!("{st:?}").contains("ザグリの径"), "{st:?}");
    let mut doc = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            tap: Tap::Tapped,
            size: Some("M7".into()),
            ..Hole::new(t, s)
        },
        false,
    );
    let report = doc.recompute(&reg, &*k);
    let st = &report
        .features
        .iter()
        .find(|f| f.name == "穴")
        .unwrap()
        .status;
    assert!(format!("{st:?}").contains("M7"), "{st:?}");
}

#[test]
fn expanded_thread_tapped_holes_use_all_families_and_survive_reopening() {
    use kmb_samples::sample::{DocBuilder, SketchBuilder};
    use kmb_sketch::SketchPlane;
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は曲面を網で近似するため、M14 ねじ穴の体積が 0.183 mm³ ずれる");
    }
    for (name, diameter) in [
        ("M14", 12.0),
        ("M16", 14.0),
        ("M20", 17.5),
        ("M24", 21.0),
        ("M30", 26.5),
        ("1/4-20 UNC", 0.201 * 25.4),
        ("#10-32 UNF", 0.159 * 25.4),
        ("G1/8", 8.8),
        ("Rp1/4", 11.8),
        ("M6x1", 5.0),
    ] {
        let mut b = DocBuilder::new();
        let sketch = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 100.0, 80.0);
        let plate = b.feature(
            EXTRUDE,
            "板",
            Extrude {
                profile: Some(sketch),
                distance: "12 mm".into(),
                ..Default::default()
            },
        );
        let mut points = SketchBuilder::new(SketchPlane::face(plate, format!("f{}:end", plate.0)));
        let point = points.fixed_point(50.0, 40.0);
        let sketch = b.feature(kmb_sketch::SKETCH, "穴の位置", points.build());
        b.feature(
            HOLE,
            "ねじ穴",
            Hole {
                points: vec![kmb_core::PointId(point.0)],
                tap: Tap::Tapped,
                size: Some(name.into()),
                depth: Some("8 mm".into()),
                ..Hole::new(plate, sketch)
            },
        );
        let mut doc = b.finish("ねじの族");
        let expected = 100.0 * 80.0 * 12.0 - cyl(diameter / 2.0, 8.0);
        for reopen in [false, true] {
            if reopen {
                doc = kmb_core::Document::from_json(&doc.to_json()).unwrap();
            }
            let report = doc.recompute(&registry(), &*k);
            assert_ok(&report);
            let bodies = visible_bodies(doc.data(), &registry(), &report);
            assert_eq!(bodies.len(), 1);
            let volume = k.mass(bodies[0].1).unwrap().volume;
            assert!(
                (volume - expected).abs() < 0.01,
                "{name}: {volume} vs {expected}"
            );
        }
    }
}

#[test]
fn expanded_thread_attributes_use_the_shared_action_without_changing_the_shape() {
    use kmb_core::{Context, Extensions, Kernel, Outcome, ProblemKind};
    use kmb_samples::sample::{DocBuilder, SketchBuilder};
    use kmb_sketch::SketchPlane;
    use std::sync::Arc;
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck は円筒の面を選ぶための円の辺を列挙しない");
    }
    let k: Arc<dyn Kernel> = match kernel {
        TestKernel::Smlib(k) => Arc::new(k),
        TestKernel::Truck(k) => Arc::new(k),
    };
    let reg = registry();
    let actions = Extensions(vec![Arc::new(kmb_cad_hole::thread::ThreadCommands)]);
    for (name, diameter) in [
        ("M24", None),
        ("M30", None),
        ("1/4-20 UNC", None),
        ("#10-32 UNF", None),
        ("G1/4", None),
        ("Rp1/4", None),
        ("M10", Some(9.7)),
        ("M8", Some(7.9)),
    ] {
        let size = kmb_cad_hole::thread::parse_size(name).unwrap();
        let diameter = diameter.unwrap_or(size.major);
        let mut b = DocBuilder::new();
        let mut circle = SketchBuilder::new(SketchPlane::Xy);
        let center = circle.fixed_point(0.0, 0.0);
        if name.starts_with("Rp") {
            circle.circle(
                center,
                &format!("{} mm", size.major + 8.0),
                size.major / 2.0 + 4.0,
            );
        }
        circle.circle(center, &format!("{diameter} mm"), diameter / 2.0);
        let sketch = b.feature(kmb_sketch::SKETCH, "円", circle.build());
        let cylinder = b.feature(
            EXTRUDE,
            "円筒",
            Extrude {
                profile: Some(sketch),
                distance: "10 mm".into(),
                ..Default::default()
            },
        );
        let mut doc = b.finish("ねじ属性");
        let report = doc.recompute(&reg, k.as_ref());
        assert_ok(&report);
        let body = visible_bodies(doc.data(), &reg, &report)[0].1;
        let volume = k.mass(body).unwrap().volume;
        let face = k
            .arc_edges(body)
            .unwrap()
            .into_iter()
            .find(|edge| {
                kmb_cad_hole::thread::cylinder_of(k.as_ref(), body, &edge.faces[1]).is_ok_and(|c| {
                    c.internal == name.starts_with("Rp") && (c.diameter - diameter).abs() < 1e-4
                })
            })
            .unwrap()
            .faces[1]
            .clone();
        let mut args = serde_json::json!({"feature":cylinder.0,"face":face});
        if diameter == size.major {
            args["size"] = serde_json::json!(name);
        }
        let cx = Context {
            args: &args,
            ..Context::new(doc.data(), &report, &reg, &k)
        };
        let Outcome::Change { label, edits } = actions.run(THREAD_ON_FACE, &cx).unwrap() else {
            panic!()
        };
        let bad = serde_json::json!({"feature":cylinder.0,"face":face,"size":name,"unknown":true});
        let invalid = Context { args: &bad, ..cx };
        assert_eq!(
            actions.run(THREAD_ON_FACE, &invalid).err().unwrap().kind,
            ProblemKind::Input
        );
        doc.apply_edits(&label, edits).unwrap();
        let saved = doc.to_json();
        let mut doc = kmb_core::Document::from_json(&saved).unwrap();
        assert_eq!(doc.to_json(), saved);
        let report = doc.recompute(&reg, k.as_ref());
        assert_ok(&report);
        let bodies = visible_bodies(doc.data(), &reg, &report);
        assert_eq!(bodies.len(), 1);
        assert!((k.mass(bodies[0].1).unwrap().volume - volume).abs() < 1e-5);
        assert_eq!(
            doc.data().features.last().unwrap().data["size"],
            size.name()
        );
    }
}

fn legacy_thread_recess_volume(
    kind: &str,
    name: &str,
    countersink_diameter: Option<f64>,
    k: &TestKernel,
) -> (f64, kmb_interchange::HoleInfo) {
    use kmb_samples::sample::{DocBuilder, SketchBuilder};
    use kmb_sketch::SketchPlane;
    let mut b = DocBuilder::new();
    let sketch = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 100.0, 80.0);
    let plate = b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(sketch),
            distance: "60 mm".into(),
            ..Default::default()
        },
    );
    let mut points = SketchBuilder::new(SketchPlane::face(plate, format!("f{}:end", plate.0)));
    let point = points.fixed_point(50.0, 40.0);
    let sketch = b.feature(kmb_sketch::SKETCH, "穴の位置", points.build());
    let mut hole = serde_json::json!({
        "target":plate.0,"sketch":sketch.0,"points":[point.0],
        "kind":kind,"tap":"tapped","size":name,"depth":"40 mm"
    });
    if let Some(diameter) = countersink_diameter {
        hole["countersink_diameter"] = serde_json::json!(format!("{diameter} mm"));
        hole["countersink_angle"] = serde_json::json!("90 deg");
    }
    b.feature("solid.hole@1", "既定の径の穴", hole);
    let mut doc = kmb_core::Document::from_json(&b.finish("保存した穴").to_json()).unwrap();
    let reg = registry();
    let report = doc.recompute(&reg, &**k);
    assert_ok(&report);
    let bodies = visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 1);
    let last = report.features.last().unwrap();
    let kmb_core::FeatureStatus::Ok { outputs, .. } = &last.status else {
        panic!("{:?}", last.status);
    };
    let info = <kmb_interchange::HoleInfo as kmb_core::Payload>::from_value(
        &outputs[kmb_interchange::HOLE_OUTPUT],
    )
    .unwrap();
    (k.mass(bodies[0].1).unwrap().volume, info)
}

#[test]
fn legacy_thread_counterbore_keeps_the_omitted_diameter_and_depth() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!(
            "truck は曲面を網で近似するため、M14 ザグリの除去体積が 0.613 mm³ ずれる"
        );
    }
    for (name, diameter) in [
        ("M14", 12.0),
        ("M16", 14.0),
        ("M20", 17.5),
        ("M24", 21.0),
        ("M30", 26.5),
    ] {
        let r = diameter / 2.0;
        let removed = cyl(r, 40.0) + cyl(diameter * 0.9, diameter) - cyl(r, diameter);
        let actual =
            100.0 * 80.0 * 60.0 - legacy_thread_recess_volume("counterbore", name, None, &k).0;
        assert!(
            (actual - removed).abs() < 0.01,
            "{name}: {actual} vs {removed}"
        );
    }
}

#[test]
fn legacy_thread_countersink_keeps_the_omitted_diameter() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は省略寸法の皿穴のブーリアンで閉じたシェルを作れない");
    }
    // 保存した省略値は、同じカーネルで固定寸法を明示した穴と同じ形になる。
    for (name, diameter, countersink) in [
        ("M14", 12.0, 24.0),
        ("M16", 14.0, 28.0),
        ("M20", 17.5, 35.0),
        ("M24", 21.0, 42.0),
        ("M30", 26.5, 53.0),
    ] {
        let (actual, info) = legacy_thread_recess_volume("countersink", name, None, &k);
        let (expected, _) = legacy_thread_recess_volume("countersink", name, Some(countersink), &k);
        assert!((info.diameter - diameter).abs() < 1e-9, "{name}: {info:?}");
        let (actual_diameter, angle) = info.countersink.unwrap();
        assert!((actual_diameter - countersink).abs() < 1e-9, "{name}");
        assert!((angle - 90f64.to_radians()).abs() < 1e-9, "{name}");
        assert!(
            (actual - expected).abs() < 0.01,
            "{name}: {actual} vs {expected}"
        );
    }
}

#[test]
fn expanded_thread_hole_actions_create_the_new_recess_defaults() {
    use kmb_core::{Context, Extensions, Kernel, Outcome};
    use kmb_samples::sample::DocBuilder;
    use kmb_sketch::SketchPlane;
    use std::sync::Arc;
    let k: Arc<dyn Kernel> = Arc::new(kmb_kernel_smlib::SmlibKernel::new());
    let mut b = DocBuilder::new();
    let sketch = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 100.0, 80.0);
    let body = b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(sketch),
            distance: "60 mm".into(),
            ..Default::default()
        },
    );
    let mut doc = b.finish("表のザグリ");
    let reg = registry();
    let report = doc.recompute(&reg, k.as_ref());
    assert_ok(&report);
    let actions = Extensions(vec![Arc::new(kmb_cad_hole::HoleCommands)]);
    let args = serde_json::json!({"feature":body.0,"face":format!("f{}:end",body.0),"point":[50.0,40.0,60.0],"kind":"counterbore","tap":"tapped","size":"M16","depth":"40 mm"});
    let cx = Context {
        args: &args,
        ..Context::new(doc.data(), &report, &reg, &k)
    };
    let Outcome::Change { label, edits } = actions.run(kmb_cad_hole::HOLE_ON_FACE, &cx).unwrap()
    else {
        panic!()
    };
    doc.apply_edits(&label, edits).unwrap();
    assert_eq!(
        doc.data().features.last().unwrap().data["standard_recesses"],
        true
    );
    let report = doc.recompute(&reg, k.as_ref());
    assert_ok(&report);
    let bodies = visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 1);
    let removed = 100.0 * 80.0 * 60.0 - k.mass(bodies[0].1).unwrap().volume;
    let expected = cyl(7.0, 40.0) + cyl(13.0, 17.0) - cyl(7.0, 17.0);
    assert!((removed - expected).abs() < 0.01, "{removed} vs {expected}");
}

fn thread_length_document(
    length: Option<&str>,
    depth: Option<&str>,
    tip: Tip,
) -> kmb_core::Document {
    plate_with_hole(
        &[[15.0, 10.0]],
        |target, sketch, points| Hole {
            points,
            tap: Tap::Tapped,
            size: Some("M4".into()),
            depth: depth.map(str::to_string),
            thread_depth: length.map(str::to_string),
            tip,
            ..Hole::new(target, sketch)
        },
        false,
    )
}

fn thread_length_result(
    doc: &mut kmb_core::Document,
    k: &TestKernel,
) -> (f64, kmb_interchange::HoleInfo, kmb_interchange::ThreadMarks) {
    use kmb_core::Payload;
    let reg = registry();
    let report = doc.recompute(&reg, &**k);
    assert_ok(&report);
    let kmb_core::FeatureStatus::Ok { outputs, .. } = &report.features.last().unwrap().status
    else {
        panic!("穴が必要です")
    };
    let info =
        kmb_interchange::HoleInfo::from_value(&outputs[kmb_interchange::HOLE_OUTPUT]).unwrap();
    let marks =
        kmb_interchange::ThreadMarks::from_value(&outputs[kmb_interchange::THREAD_MARKS_OUTPUT])
            .unwrap();
    let body = visible_bodies(doc.data(), &reg, &report)[0].1;
    (k.volume(body).unwrap(), info, marks)
}

#[test]
fn a_tapped_thread_length_is_saved_and_reported_without_changing_the_hole() {
    let k = TestKernel::new();
    let mut old = thread_length_document(None, Some("8 mm"), Tip::Flat);
    let (volume, old_info, old_marks) = thread_length_result(&mut old, &k);
    assert_eq!(old_info.thread_depth, None);
    assert_eq!(old_marks.marks[0].length, 8.0);
    let mut doc = thread_length_document(Some("5 mm"), Some("8 mm"), Tip::Flat);
    let (after, info, marks) = thread_length_result(&mut doc, &k);
    assert!((volume - after).abs() < 1e-8);
    assert_eq!(info.thread_depth, Some(5.0));
    assert_eq!(marks.marks[0].length, 5.0);
    let saved = doc.to_json();
    let mut restored = kmb_core::Document::from_json(&saved).unwrap();
    let (reopened, restored_info, restored_marks) = thread_length_result(&mut restored, &k);
    assert!((reopened - after).abs() < 1e-8);
    assert_eq!(info, restored_info);
    assert_eq!(marks, restored_marks);
}

#[test]
fn tapped_thread_length_rejects_nonpositive_values_and_the_drill_point_allowance() {
    let k = TestKernel::new();
    let reg = registry();
    for length in ["0 mm", "-1 mm", "8.1 mm"] {
        let mut doc = thread_length_document(Some(length), Some("8 mm"), Tip::Angled);
        let r = doc.recompute(&reg, &*k);
        let kmb_core::FeatureStatus::Error { message } = &r.features.last().unwrap().status else {
            panic!("{r:?}")
        };
        assert!(message.contains("ねじ部の長さ"), "{message}");
        assert!(
            message.contains(if length == "8.1 mm" {
                "穴の深さ以下"
            } else {
                "0 より大きく"
            }),
            "{message}"
        );
    }
    let mut equal = thread_length_document(Some("8 mm"), Some("8 mm"), Tip::Flat);
    assert_eq!(
        thread_length_result(&mut equal, &k).1.thread_depth,
        Some(8.0)
    );
    // 貫通では外形の箱から穴の位置の材料の厚さを断定しない。
    let mut through = thread_length_document(Some("100 mm"), None, Tip::Flat);
    assert_eq!(
        thread_length_result(&mut through, &k).1.thread_depth,
        Some(100.0)
    );
}

#[test]
fn tapped_thread_length_follows_parameter_changes_and_renaming() {
    let k = TestKernel::new();
    let reg = registry();
    let mut doc = thread_length_document(Some("tap_length"), Some("8 mm"), Tip::Flat);
    let param = doc.alloc_param_id();
    doc.apply(kmb_core::Transaction::new(
        "長さ",
        vec![kmb_core::Op::AddParam {
            index: None,
            param: kmb_core::Param::new(param, "tap_length", "4 mm"),
        }],
    ))
    .unwrap();
    let (volume, info, _) = thread_length_result(&mut doc, &k);
    assert_eq!(info.thread_depth, Some(4.0));
    doc.apply(kmb_core::Transaction::new(
        "長さを変更",
        vec![kmb_core::Op::SetParamExpr {
            id: param,
            expr: "6 mm".into(),
        }],
    ))
    .unwrap();
    let (changed, info, _) = thread_length_result(&mut doc, &k);
    assert!((volume - changed).abs() < 1e-8);
    assert_eq!(info.thread_depth, Some(6.0));
    doc.rename_param(&reg, param, "thread_length").unwrap();
    assert_eq!(
        doc.data().features.last().unwrap().data["thread_depth"],
        "thread_length"
    );
    assert_eq!(thread_length_result(&mut doc, &k).1.thread_depth, Some(6.0));
}

#[test]
fn the_hole_action_accepts_a_unitful_thread_length() {
    use kmb_core::{Context, Extensions, Kernel, Outcome};
    use std::sync::Arc;
    let k: Arc<dyn Kernel> = Arc::new(kmb_kernel_smlib::SmlibKernel::new());
    let mut doc = thread_length_document(None, Some("8 mm"), Tip::Flat);
    let reg = registry();
    let report = doc.recompute(&reg, k.as_ref());
    assert_ok(&report);
    let body = doc
        .data()
        .features
        .iter()
        .find(|f| f.type_id == EXTRUDE)
        .unwrap()
        .id;
    let actions = Extensions(vec![Arc::new(kmb_cad_hole::HoleCommands)]);
    let args = serde_json::json!({
        "feature":body, "face":format!("f{}:end",body.0), "point":[5.0,5.0,10.0],
        "tap":"tapped", "size":"M4", "depth":"8 mm", "thread_depth":"0.2 in",
    });
    let cx = Context {
        args: &args,
        ..Context::new(doc.data(), &report, &reg, &k)
    };
    let Outcome::Change { label, edits } = actions.run(kmb_cad_hole::HOLE_ON_FACE, &cx).unwrap()
    else {
        panic!("穴を作る変更が必要です")
    };
    doc.apply_edits(&label, edits).unwrap();
    assert_eq!(
        doc.data().features.last().unwrap().data["thread_depth"],
        "5.08 mm"
    );
    let r = doc.recompute(&reg, k.as_ref());
    assert_ok(&r);
    let kmb_core::FeatureStatus::Ok { outputs, .. } = &r.features.last().unwrap().status else {
        panic!("穴が必要です")
    };
    let info = <kmb_interchange::HoleInfo as kmb_core::Payload>::from_value(
        &outputs[kmb_interchange::HOLE_OUTPUT],
    )
    .unwrap();
    assert_eq!(info.thread_depth, Some(5.08));
}

/// 板(30×20×10)の右の端 x 20〜30 に高さ 20 の壁を結合した段の、下の段の上面(z = 10)に穴を開ける。
fn step_with_hole(
    points: &[[f64; 2]],
    hole: impl Fn(kmb_core::FeatureId, kmb_core::FeatureId, Vec<kmb_core::PointId>) -> Hole,
) -> Document {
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
    let ws = rect_sketch(&mut b, SketchPlane::Xy, 20.0, 0.0, 10.0, 20.0);
    b.feature(
        EXTRUDE,
        "壁",
        Extrude {
            profile: Some(ws),
            distance: "20 mm".into(),
            operation: Operation::Join,
            target: Some(plate),
            ..Default::default()
        },
    );
    let mut s = SketchBuilder::new(SketchPlane::face(plate, format!("f{}:end", plate.0)));
    let o = s.fixed_point(0.0, 0.0);
    let ids: Vec<kmb_core::PointId> = points
        .iter()
        .map(|p| {
            let c = s.point_from(o, &format!("{} mm", p[0]), &format!("{} mm", p[1]), *p);
            kmb_core::PointId(c.0)
        })
        .collect();
    let hs = b.feature(kmb_sketch::SKETCH, "穴の位置", s.build());
    b.feature(HOLE, "穴", hole(plate, hs, ids));
    b.finish("段と穴")
}

/// 段の壁の近くの皿穴は、皿を穴を開ける面の高さで止め、面より上の壁を削らない。
/// 皿(径 10)は壁へ 1 mm 入るが、面より下はどこも材料の中なので、削る体積は壁の無い板と同じ。
#[test]
fn a_countersink_next_to_a_wall_stops_at_the_face() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円すいの回転面とのブーリアンが安定しない(皿の試験と同じ)");
    }
    let csk = |t, s, points| Hole {
        points,
        diameter: "5 mm".into(),
        depth: Some("8 mm".into()),
        kind: HoleKind::Countersink,
        countersink_diameter: Some("10 mm".into()),
        ..Hole::new(t, s)
    };
    let expect = cone(5.0, 2.5, 2.5) + cyl(2.5, 8.0 - 2.5);
    for x in [16.0, 14.0] {
        let mut doc = step_with_hole(&[[x, 10.0]], csk);
        let v = 30.0 * 20.0 * 10.0 + 10.0 * 20.0 * 10.0 - final_mass(&mut doc, &k).volume;
        assert!(close(v, expect, 1e-6), "x = {x}: {v} vs {expect}");
    }
}

fn hole_status(doc: &mut Document, k: &TestKernel) -> FeatureStatus {
    let report = doc.recompute(&registry(), &**k);
    report
        .features
        .iter()
        .find(|f| f.name == "穴")
        .unwrap()
        .status
        .clone()
}

/// 穴がボディを丸ごと取り除く時は、黙って空にせず、理由を出して穴を誤りにする。
#[test]
fn a_hole_that_removes_the_whole_body_is_an_error() {
    let k = TestKernel::new();
    let mut doc = plate_with_hole(
        &[[15.0, 10.0]],
        |t, s, points| Hole {
            points,
            diameter: "60 mm".into(),
            ..Hole::new(t, s)
        },
        false,
    );
    let FeatureStatus::Error { message } = hole_status(&mut doc, &k) else {
        panic!("誤りになっていません");
    };
    assert!(message.contains("丸ごと"), "{message}");
}

/// 穴でボディの塊の数が変わる(離れた塊を丸ごと取り除く・ボディが分かれる)時は、形は作って注意で
/// 知らせる。塊の数が変わらない普通の穴では知らせない。
#[test]
fn a_hole_that_changes_the_number_of_pieces_warns() {
    let k = TestKernel::new();
    let warnings = |doc: &mut Document| {
        let FeatureStatus::Ok { outputs, .. } = hole_status(doc, &k) else {
            panic!("穴が通りません");
        };
        kmb_core::warnings_of(&outputs)
    };
    // 径 22 の貫通穴は幅 20 の板を左右 2 つの塊に分ける
    let through = |d: &'static str| {
        move |t, s, points| Hole {
            points,
            diameter: d.into(),
            ..Hole::new(t, s)
        }
    };
    let mut doc = plate_with_hole(&[[15.0, 10.0]], through("22 mm"), false);
    let w = warnings(&mut doc);
    assert!(w.iter().any(|w| w.contains("分かれ")), "{w:?}");
    let mut doc = plate_with_hole(&[[15.0, 10.0]], through("5 mm"), false);
    let w = warnings(&mut doc);
    assert!(!w.iter().any(|w| w.contains("塊")), "{w:?}");
    // 板から離して結合した小さな箱(x 40〜44)を、穴が丸ごと取り除く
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
    let bs = rect_sketch(&mut b, SketchPlane::Xy, 40.0, 8.0, 4.0, 4.0);
    b.feature(
        EXTRUDE,
        "離れた箱",
        Extrude {
            profile: Some(bs),
            distance: "10 mm".into(),
            operation: Operation::Join,
            target: Some(plate),
            ..Default::default()
        },
    );
    let mut s = SketchBuilder::new(SketchPlane::face(plate, format!("f{}:end", plate.0)));
    let o = s.fixed_point(0.0, 0.0);
    let c = s.point_from(o, "42 mm", "10 mm", [42.0, 10.0]);
    let hs = b.feature(kmb_sketch::SKETCH, "穴の位置", s.build());
    b.feature(
        HOLE,
        "穴",
        Hole {
            points: vec![kmb_core::PointId(c.0)],
            diameter: "8 mm".into(),
            ..Hole::new(plate, hs)
        },
    );
    let mut doc = b.finish("離れた箱と穴");
    let w = warnings(&mut doc);
    assert!(w.iter().any(|w| w.contains("丸ごと")), "{w:?}");
}

/// 板の上の面の同じ所 (15, 10) に、一致の拘束で重ねた単独の点を `n` 個描き、点を選ばずに穴をあける
/// 文書と、その点の番号。
fn stacked_points(n: usize, hole: &dyn Fn(Hole) -> Hole) -> (Document, Vec<u32>) {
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
    let mut s = SketchBuilder::new(SketchPlane::face(plate, format!("f{}:end", plate.0)));
    let o = s.fixed_point(0.0, 0.0);
    let first = s.point_from(o, "15 mm", "10 mm", [15.0, 10.0]);
    let mut ids = vec![first.0];
    for i in 1..n {
        let p = s.point(15.0 + i as f64, 10.5);
        s.constrain(kmb_sketch::ConstraintKind::Coincident { a: first, b: p });
        ids.push(p.0);
    }
    let points = b.feature(kmb_sketch::SKETCH, "穴の位置", s.build());
    b.feature(HOLE, "穴", hole(Hole::new(plate, points)));
    (b.finish("重なった点の穴"), ids)
}

/// 確かめること: 一致の拘束で重なった点に置いた穴は、体積・穴の数・ねじの印の数・壁の面が 1 つの点の
/// 時と同じになり、壁の名前は並びの先の点から付き、重なった点の数を注意で知らせる。
#[test]
fn a_hole_on_stacked_points_is_one_hole() {
    use kmb_core::Payload;
    let k = TestKernel::new();
    let through = |h: Hole| Hole {
        diameter: "5 mm".into(),
        ..h
    };
    let blind = |h: Hole| Hole {
        depth: Some("6 mm".into()),
        ..through(h)
    };
    let counterbore = |h: Hole| Hole {
        kind: HoleKind::Counterbore,
        counterbore_diameter: Some("9 mm".into()),
        counterbore_depth: Some("3 mm".into()),
        ..through(h)
    };
    let countersink = |h: Hole| Hole {
        kind: HoleKind::Countersink,
        countersink_diameter: Some("9 mm".into()),
        ..through(h)
    };
    let tapped = |h: Hole| Hole {
        tap: Tap::Tapped,
        size: Some("M6".into()),
        ..h
    };
    let modeled = |h: Hole| Hole {
        form: kmb_cad_hole::thread::Form::Modeled,
        ..tapped(h)
    };
    let result = |n: usize, hole: &dyn Fn(Hole) -> Hole| {
        let (mut doc, ids) = stacked_points(n, hole);
        let report = doc.recompute(&registry(), &*k);
        let outputs = match &report.features.last().unwrap().status {
            FeatureStatus::Ok { outputs, .. } => outputs.clone(),
            s => panic!("{n} 点: {s:?}"),
        };
        let kmb_core::Value::Shape(body) = outputs["body"] else {
            panic!("ボディ");
        };
        let count = kmb_interchange::HoleInfo::from_value(&outputs[kmb_interchange::HOLE_OUTPUT])
            .unwrap()
            .count;
        let marks = outputs
            .get(kmb_interchange::THREAD_MARKS_OUTPUT)
            .and_then(kmb_interchange::ThreadMarks::from_value)
            .map_or(0, |m| m.marks.len());
        let mut faces = k.face_names(body).unwrap();
        faces.sort();
        let warnings = kmb_core::warnings_of(&outputs);
        (k.volume(body).unwrap(), count, marks, faces, warnings, ids)
    };
    let kinds: [(&str, &dyn Fn(Hole) -> Hole); 6] = [
        ("貫通", &through),
        ("止まり", &blind),
        ("ザグリ", &counterbore),
        ("皿", &countersink),
        ("ねじ穴", &tapped),
        ("山を作るねじ穴", &modeled),
    ];
    for (name, hole) in kinds {
        // truck は円すい・ねじ山とのブーリアンが安定しないので、SMLib だけで見る
        if k.is_truck() && ["皿", "山を作るねじ穴"].contains(&name) {
            continue;
        }
        let one = result(1, hole);
        let three = result(3, hole);
        assert!((one.0 - three.0).abs() < 1e-6, "{name}: {one:?} {three:?}");
        assert_eq!((one.1, one.2), (three.1, three.2), "{name}: {three:?}");
        assert_eq!(one.1, 1, "{name}");
        // 番号の並びは 1 点の時と同じなので、面の名前がそのまま比べられる
        assert_eq!(one.5[0], three.5[0]);
        assert_eq!(one.3, three.3, "{name}");
        let told = |w: &[String]| w.iter().any(|w| w.contains("重なった点"));
        assert!(told(&three.4) && !told(&one.4), "{name}: {three:?}");
    }
}

/// 確かめること: 少しでも離れた点は別の穴のまま。選んだ点に同じ番号が 2 度あっても 1 つの穴になる。
#[test]
fn only_points_at_the_same_place_are_joined_into_one_hole() {
    let k = TestKernel::new();
    let hole = |t, s, points: Vec<kmb_core::PointId>| Hole {
        points,
        diameter: "2 mm".into(),
        ..Hole::new(t, s)
    };
    let count = |doc: &mut Document| {
        let report = doc.recompute(&registry(), &*k);
        let FeatureStatus::Ok { outputs, .. } = &report.features.last().unwrap().status else {
            return None;
        };
        <kmb_interchange::HoleInfo as kmb_core::Payload>::from_value(
            &outputs[kmb_interchange::HOLE_OUTPUT],
        )
        .map(|i| i.count)
    };
    let mut apart = plate_with_hole(&[[10.0, 10.0], [13.0, 10.0]], hole, false);
    assert_eq!(count(&mut apart), Some(2));
    // 0.01 mm だけ離れた 2 点は、黙って 1 つにはしない
    let mut near = plate_with_hole(&[[10.0, 10.0], [10.01, 10.0]], hole, false);
    if k.is_truck() {
        assert_ne!(count(&mut near), Some(1));
    } else {
        assert_eq!(count(&mut near), Some(2));
    }
    let mut twice = plate_with_hole(
        &[[10.0, 10.0]],
        |t, s, p| hole(t, s, vec![p[0], p[0]]),
        false,
    );
    assert_eq!(count(&mut twice), Some(1));
    assert!(close(removed(&mut twice, &k), cyl(1.0, 10.0), 1e-2));
}

/// 半径 `r` の円 `n` 個を、間隔 `d` で 1 列に並べて重ねた面積。離れていれば `n` 個分。
fn row_area(n: usize, r: f64, d: f64) -> f64 {
    let circle = std::f64::consts::PI * r * r;
    let lens = if d >= 2.0 * r {
        0.0
    } else {
        2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt()
    };
    n as f64 * circle - (n - 1) as f64 * lens
}

/// 深さ z(0〜10 mm)での半径が `radius(z)` の穴 `n` 個を、間隔 `d` で並べて重ねた体積。`breaks` は
/// 半径の式が変わる深さ。
fn row_volume(n: usize, d: f64, breaks: &[f64], radius: impl Fn(f64) -> f64) -> f64 {
    const STEPS: usize = 2000;
    breaks
        .windows(2)
        .map(|w| {
            let h = (w[1] - w[0]) / STEPS as f64;
            (0..STEPS)
                .map(|i| row_area(n, radius(w[0] + (i as f64 + 0.5) * h), d) * h)
                .sum::<f64>()
        })
        .sum()
}

/// 確かめること: 重なり合う穴と触れ合う穴は、離れ方によらず点ごとに開く。体積は重なりを 1 度だけ
/// 数えた値、穴の数は点の数で、どの点の壁の面も点の番号の名前で残る。
#[test]
fn overlapping_holes_open_at_any_spacing() {
    use kmb_core::Payload;
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は、重なる円弧の壁と円すいのブーリアンが安定しない");
    }
    // 径 5 の穴を、厚さ 10 の板に開ける
    let through = |h: Hole| Hole {
        diameter: "5 mm".into(),
        ..h
    };
    let blind = |h: Hole| Hole {
        depth: Some("6 mm".into()),
        ..through(h)
    };
    let pointed = |h: Hole| Hole {
        tip: kmb_cad_hole::Tip::Angled,
        tip_angle: Some("90 deg".into()),
        ..blind(h)
    };
    let counterbore = |h: Hole| Hole {
        kind: HoleKind::Counterbore,
        counterbore_diameter: Some("9 mm".into()),
        counterbore_depth: Some("3 mm".into()),
        ..through(h)
    };
    let countersink = |h: Hole| Hole {
        kind: HoleKind::Countersink,
        countersink_diameter: Some("9 mm".into()),
        ..through(h)
    };
    type Kind<'a> = (&'a str, &'a dyn Fn(Hole) -> Hole, &'a [(usize, f64)]);
    // 種類と、確かめる(穴の数, 間隔)。5 は触れ合う間隔、7 と 9 は口だけが重なる・触れ合う間隔
    let kinds: [Kind; 5] = [
        (
            "貫通",
            &through,
            &[
                (2, 0.01),
                (2, 0.1),
                (2, 0.5),
                (2, 2.5),
                (2, 4.99),
                (2, 5.0),
                (3, 0.01),
                (3, 0.5),
                (3, 4.99),
                (3, 5.0),
            ],
        ),
        (
            "止まり",
            &blind,
            &[(2, 0.01), (2, 4.99), (2, 5.0), (3, 0.5)],
        ),
        ("ドリルの先", &pointed, &[(2, 0.5)]),
        (
            "ザグリ",
            &counterbore,
            &[(2, 0.01), (2, 0.5), (2, 7.0), (2, 9.0), (3, 0.5)],
        ),
        ("皿", &countersink, &[(2, 0.01), (2, 0.5), (2, 7.0)]),
    ];
    for (name, hole, cases) in kinds {
        for &(n, d) in cases {
            let at = format!("{name} {n} 個 {d} mm");
            let points: Vec<[f64; 2]> = (0..n).map(|i| [8.0 + d * i as f64, 10.0]).collect();
            let mut doc = plate_with_hole(
                &points,
                |t, s, points| {
                    hole(Hole {
                        points,
                        ..Hole::new(t, s)
                    })
                },
                false,
            );
            let want = match name {
                "貫通" => row_volume(n, d, &[0.0, 10.0], |_| 2.5),
                "止まり" => row_volume(n, d, &[0.0, 6.0], |_| 2.5),
                "ドリルの先" => row_volume(n, d, &[0.0, 6.0, 8.5], |z| (8.5 - z).min(2.5)),
                "ザグリ" => {
                    row_volume(n, d, &[0.0, 3.0, 10.0], |z| if z < 3.0 { 4.5 } else { 2.5 })
                }
                _ => row_volume(n, d, &[0.0, 2.0, 10.0], |z| (4.5 - z).max(2.5)),
            };
            let got = removed(&mut doc, &k);
            assert!((got - want).abs() < 2e-3, "{at}: {got} と {want}");
            let report = doc.recompute(&registry(), &*k);
            let FeatureStatus::Ok { outputs, .. } = &report.features.last().unwrap().status else {
                panic!("{at}");
            };
            let info =
                kmb_interchange::HoleInfo::from_value(&outputs[kmb_interchange::HOLE_OUTPUT]);
            assert_eq!(info.map(|i| (i.count, i.diameter)), Some((n, 5.0)), "{at}");
            let kmb_core::Value::Shape(body) = outputs["body"] else {
                panic!("{at}");
            };
            let feature = report.features.last().unwrap().id;
            let walls: std::collections::BTreeSet<u32> = k
                .face_names(body)
                .unwrap()
                .iter()
                .filter_map(|f| kmb_interchange::hole::hole_face(f, feature))
                .filter(|(_, part)| *part == kmb_interchange::HolePart::Wall)
                .map(|(point, _)| point)
                .collect();
            assert_eq!(walls.len(), n, "{at}: {walls:?}");
        }
    }
}
