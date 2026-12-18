//! 確かめること: ねじの溝だけを引き、大きな軸・細かいピッチ・長いねじと穴が閉じた形になる。
use crate::tests::{TestKernel, assert_ok, registry};
use crate::*;
use kmb_core::{Document, FeatureId, FeatureStatus, ShapeHandle, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use serde_json::json;
use std::f64::consts::PI;

fn shape(report: &kmb_core::RecomputeReport, id: FeatureId) -> ShapeHandle {
    match report.feature(id) {
        Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
            Value::Shape(h) => h,
            _ => panic!("ボディ"),
        },
        other => panic!("{other:?}"),
    }
}

fn cylinder(diameter: f64, height: f64) -> (Document, FeatureId) {
    let mut builder = DocBuilder::new();
    builder.param("diameter", &format!("{diameter} mm"));
    builder.param("height", &format!("{height} mm"));
    let mut sketch = SketchBuilder::xy();
    let center = sketch.fixed_point(0.0, 0.0);
    sketch.circle(center, "diameter", diameter / 2.0);
    let profile = builder.sketch("軸の輪郭", sketch);
    let body = builder.feature(
        EXTRUDE,
        "軸",
        Extrude {
            profile: Some(profile),
            distance: "height".into(),
            ..Default::default()
        },
    );
    (builder.finish("ねじの軸"), body)
}

fn insert_thread(
    doc: &mut Document,
    kernel: &TestKernel,
    target: FeatureId,
    size: &str,
    extra: serde_json::Value,
) -> FeatureId {
    let report = doc.recompute(&registry(), &**kernel);
    assert_ok(&report);
    let face = kernel
        .arc_edges(shape(&report, target))
        .unwrap()
        .into_iter()
        .find_map(|e| e.arc.map(|_| e.faces[1].clone()))
        .unwrap();
    let mut data = json!({"target":target.0,"face":face,"size":size,"form":"modeled"});
    data.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    doc.apply_edits(
        "ねじ",
        vec![kmb_core::Edit::Insert {
            type_id: THREAD.into(),
            name: "ねじ".into(),
            data,
        }],
    )
    .unwrap()[0]
}

fn closed(kernel: &TestKernel, shape: ShapeHandle) {
    if let TestKernel::Smlib(k) = kernel {
        assert_eq!(k.check(shape).unwrap(), (true, 1, 0));
    }
}

fn outer_removed(diameter: f64, major: f64, pitch: f64, height: f64, clearance: f64) -> f64 {
    let r = diameter / 2.0;
    let root = major / 2.0 - 5.0 * 3f64.sqrt() * pitch / 16.0 - clearance / 2.0;
    let integral = pitch / 8.0 * (r * r - root * root)
        + 2.0 / 3f64.sqrt()
            * ((r.powi(3) - root.powi(3)) / 3.0 - root * (r * r - root * root) / 2.0);
    2.0 * PI * height / pitch * integral
}

#[test]
fn modeled_threads_keep_large_fine_long_and_print_clearance_shafts_closed() {
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    for (diameter, major, pitch, height, clearance, size) in [
        (8.0, 8.0, 1.25, 20.0, 0.0, "M8"),
        (36.0, 36.0, 4.0, 40.0, 0.0, "M36"),
        (24.0, 24.0, 3.0, 9.0, 0.0, "M24"),
        (6.35, 6.35, 1.27, 3.81, 0.0, "1/4-20 UNC"),
        (8.0, 8.0, 0.75, 80.0, 0.0, "M8x0.75"),
        (7.8, 8.0, 1.25, 20.0, 0.2, "M8"),
    ] {
        eprintln!("modeled thread: {size}, diameter={diameter}, height={height}");
        let (mut doc, target) = cylinder(diameter, height);
        let id = insert_thread(
            &mut doc,
            &kernel,
            target,
            size,
            json!({"clearance":format!("{clearance} mm")}),
        );
        let report = doc.recompute(&registry(), &*kernel);
        assert_ok(&report);
        let h = shape(&report, id);
        closed(&kernel, h);
        let volume = kernel.volume(h).unwrap();
        let expected = PI * (diameter / 2.0).powi(2) * height
            - outer_removed(diameter, major, pitch, height, clearance);
        assert!(
            (volume - expected).abs() < expected * 0.0002,
            "{size}: {volume} / {expected}"
        );
        let mesh = kernel.mesh(h, 0.03).unwrap();
        assert!(
            mesh.positions
                .iter()
                .all(|p| (p[0] as f64).hypot(p[1] as f64) <= diameter / 2.0 + 0.005)
        );
        if height / pitch > 100.0 {
            assert!(format!("{:?}", report.feature(id)).contains("再計算に時間"));
        }
    }
}

#[test]
fn modeled_thread_run_out_and_recomputed_dimensions_keep_a_closed_body() {
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    let (mut doc, target) = cylinder(8.0, 10.0);
    let id = insert_thread(
        &mut doc,
        &kernel,
        target,
        "M8",
        json!({"length":"5 mm","hand":"left"}),
    );
    for (height, flip) in [(10.0, false), (12.0, true)] {
        let mut data = doc.data().feature(id).unwrap().data.clone();
        data["flip"] = json!(flip);
        data["end"] = json!(if flip { "abrupt" } else { "run_out" });
        doc.apply_edits("始まりの端", vec![kmb_core::Edit::SetData { id, data }])
            .unwrap();
        let p = doc.data().param_by_name("height").unwrap().id;
        doc.apply(kmb_core::Transaction::new(
            "長さ",
            vec![kmb_core::Op::SetParamExpr {
                id: p,
                expr: format!("{height} mm"),
            }],
        ))
        .unwrap();
        let report = doc.recompute(&registry(), &*kernel);
        assert_ok(&report);
        let result = shape(&report, id);
        closed(&kernel, result);
        let v = kernel.volume(result).unwrap();
        let original = PI * 16.0 * height;
        assert!(v < original && v > original - outer_removed(8.0, 8.0, 1.25, 7.0, 0.0));
        let mesh = kernel.mesh(result, 0.03).unwrap();
        let groove: Vec<_> = mesh
            .positions
            .iter()
            .filter(|p| {
                p[2] > 0.1 && (p[2] as f64) < height - 0.1 && (p[0] as f64).hypot(p[1] as f64) < 3.8
            })
            .collect();
        assert!(!groove.is_empty());
        assert!(groove.iter().all(|p| if flip {
            (p[2] as f64) < 7.0
        } else {
            p[2] as f64 > height - 7.0
        }));
        let status = report.feature(id).unwrap();
        if let FeatureStatus::Ok { outputs, .. } = status {
            assert!(!outputs.contains_key(kmb_interchange::THREAD_MARKS_OUTPUT));
        }
    }
}

#[test]
fn modeled_threads_cross_a_chamfered_tip_without_cutting_the_shaft_away() {
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    let (mut doc, target) = cylinder(8.0, 10.0);
    let chamfer = doc.apply_edits("先端の面取り", vec![kmb_core::Edit::Insert {
        type_id: CHAMFER.into(), name: "先端の面取り".into(),
        data: json!({"target":target.0,"faces":[format!("f{}:end", target.0)],"arcs":true,"distance":"0.4 mm"}),
    }]).unwrap()[0];
    let id = insert_thread(&mut doc, &kernel, chamfer, "M8", json!({}));
    let report = doc.recompute(&registry(), &*kernel);
    assert_ok(&report);
    let result = shape(&report, id);
    closed(&kernel, result);
    let v = kernel.volume(result).unwrap();
    let cylindrical_thread = PI * 16.0 * 10.0 - outer_removed(8.0, 8.0, 1.25, 10.0, 0.0);
    assert!(
        v <= cylindrical_thread + 0.1 && v > cylindrical_thread - 4.0,
        "{v}/{cylindrical_thread}"
    );
}

#[test]
fn modeled_threads_reject_oversize_shafts_and_excessive_lengths() {
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck は円筒を調べる円の辺を返さない");
    }
    for (diameter, extra, message) in [
        (10.0, json!({}), "太すぎ"),
        (6.0, json!({}), "細すぎ"),
        (8.0, json!({"length":"30 mm"}), "最大"),
    ] {
        let (mut doc, target) = cylinder(diameter, 10.0);
        let id = insert_thread(&mut doc, &kernel, target, "M8", extra);
        let report = doc.recompute(&registry(), &*kernel);
        let text = format!("{:?}", report.feature(id));
        assert!(text.contains(message), "{text}");
    }
}

#[test]
fn modeled_thread_reports_unsupported_on_truck_and_never_falls_back() {
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        let profile = kmb_core::kernel::Profile {
            plane: kmb_core::kernel::Plane::ZX,
            regions: vec![],
        };
        let helix = kmb_core::kernel::Helix {
            origin: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            left: false,
            spans: vec![kmb_core::kernel::HelixSpan {
                turns: 1.0,
                pitch: 1.0,
            }],
            blend: 0.0,
            run_out: None,
        };
        assert!(
            matches!(kernel.helical_sweep(&profile, &helix, "thread"), Err(kmb_core::KernelError::Unsupported(message)) if message == "らせんの掃引")
        );
    } else {
        let (mut doc, target) = cylinder(8.0, 4.0);
        let id = insert_thread(&mut doc, &kernel, target, "M8", json!({}));
        let report = doc.recompute(&registry(), &*kernel);
        assert_ok(&report);
        closed(&kernel, shape(&report, id));
    }
}

#[test]
fn modeled_tapped_holes_cut_internal_crests_and_explain_blind_depth_limits() {
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    for size in ["M6", "M36"] {
        let size = thread::parse_size(size).unwrap();
        let mut builder = DocBuilder::new();
        let mut sketch = SketchBuilder::xy();
        let center = sketch.fixed_point(0.0, 0.0);
        let radius = size.major / 2.0 + 10.0;
        sketch.circle(center, &format!("{} mm", radius * 2.0), radius);
        let profile = builder.sketch("円板", sketch);
        let target = builder.feature(
            EXTRUDE,
            "円板",
            Extrude {
                profile: Some(profile),
                distance: "10 mm".into(),
                ..Default::default()
            },
        );
        let mut sketch = SketchBuilder::new(kmb_sketch::SketchPlane::face(
            target,
            format!("f{}:end", target.0),
        ));
        let center = sketch.fixed_point(0.0, 0.0);
        let at = builder.sketch("穴の位置", sketch);
        let id = builder.feature(
            HOLE,
            "ねじ穴",
            Hole {
                points: vec![kmb_core::PointId(center.0)],
                tap: Tap::Tapped,
                size: Some(size.name()),
                form: thread::Form::Modeled,
                ..Hole::new(target, at)
            },
        );
        let mut doc = builder.finish("めねじ");
        let report = doc.recompute(&registry(), &*kernel);
        assert_ok(&report);
        let h = shape(&report, id);
        closed(&kernel, h);
        let root = size.major / 2.0;
        let bore = size.tap_drill() / 2.0;
        let integral = size.pitch / 16.0 * (root * root - bore * bore)
            + 2.0 / 3f64.sqrt()
                * (root * (root * root - bore * bore) / 2.0 - (root.powi(3) - bore.powi(3)) / 3.0);
        let expected =
            PI * (radius * radius - bore * bore) * 10.0 - 2.0 * PI * 10.0 / size.pitch * integral;
        let actual = kernel.volume(h).unwrap();
        assert!(
            (actual - expected).abs() < expected * 0.0002,
            "{}: {actual}/{expected}",
            size.label()
        );
    }
    let mut doc = crate::tests::plate_with_hole(
        &[[15.0, 10.0]],
        |target, sketch, points| Hole {
            points,
            depth: Some("6 mm".into()),
            tap: Tap::Tapped,
            size: Some("M6".into()),
            form: thread::Form::Modeled,
            ..Hole::new(target, sketch)
        },
        false,
    );
    let report = doc.recompute(&registry(), &*kernel);
    let text = format!("{:?}", report.features.last().unwrap().status);
    assert!(
        text.contains("ねじの長さは最大") && text.contains("ねじの機能を別に追加"),
        "{text}"
    );
    let hole = doc.data().features.last().unwrap().id;
    let mut data = doc.data().feature(hole).unwrap().data.clone();
    data["form"] = json!("cosmetic");
    doc.apply_edits("属性のみ", vec![kmb_core::Edit::SetData { id: hole, data }])
        .unwrap();
    let id = insert_thread(&mut doc, &kernel, hole, "M6", json!({"length":"4 mm"}));
    let report = doc.recompute(&registry(), &*kernel);
    assert_ok(&report);
    closed(&kernel, shape(&report, id));
}

/// 肩の付いた軸(頭 d12・厚み 4 を z ≤ 0、軸を z = 0 から `length`)と、肩に当てたナット(M6 のねじ穴、
/// 厚み 3、z = 0 から 3)。ナットのねじ山がボルトの溝に入る位相になるよう、軸の長さは 0.5 mm 刻みで決める。
fn shouldered_bolt_and_nut(shaft: f64, length: f64) -> (Document, FeatureId, FeatureId) {
    let mut builder = DocBuilder::new();
    let mut sketch = SketchBuilder::xy();
    let center = sketch.fixed_point(0.0, 0.0);
    sketch.circle(center, "12 mm", 6.0);
    let profile = builder.sketch("頭の輪郭", sketch);
    let head = builder.feature(
        EXTRUDE,
        "頭",
        Extrude {
            profile: Some(profile),
            distance: "4 mm".into(),
            direction: Direction::Reverse,
            ..Default::default()
        },
    );
    // 足す押し出しは頭の中へ少し延ばして足すので、肩の面は z = 0 のまま
    let mut sketch = SketchBuilder::xy();
    let center = sketch.fixed_point(0.0, 0.0);
    sketch.circle(center, &format!("{shaft} mm"), shaft / 2.0);
    let profile = builder.sketch("軸の輪郭", sketch);
    let bolt = builder.feature(
        EXTRUDE,
        "軸",
        Extrude {
            profile: Some(profile),
            distance: format!("{length} mm"),
            operation: Operation::Join,
            target: Some(head),
            op_manual: true,
            ..Default::default()
        },
    );
    let mut sketch = SketchBuilder::xy();
    let center = sketch.fixed_point(0.0, 0.0);
    sketch.circle(center, "10 mm", 5.0);
    let profile = builder.sketch("ナットの輪郭", sketch);
    let disc = builder.feature(
        EXTRUDE,
        "ナット",
        Extrude {
            profile: Some(profile),
            distance: "3 mm".into(),
            op_manual: true,
            ..Default::default()
        },
    );
    let mut sketch = SketchBuilder::new(kmb_sketch::SketchPlane::face(
        disc,
        format!("f{}:end", disc.0),
    ));
    let center = sketch.fixed_point(0.0, 0.0);
    let at = builder.sketch("ナットの穴の位置", sketch);
    let nut = builder.feature(
        HOLE,
        "ナットのねじ穴",
        Hole {
            points: vec![kmb_core::PointId(center.0)],
            tap: Tap::Tapped,
            size: Some("M6".into()),
            form: thread::Form::Modeled,
            ..Hole::new(disc, at)
        },
    );
    (builder.finish("肩付きのボルトとナット"), bolt, nut)
}

#[test]
fn modeled_threads_run_to_the_shoulder_so_a_nut_seats_against_it() {
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    let (shaft, length, clearance) = (5.8, 8.5, 0.2);
    let (mut doc, bolt, nut) = shouldered_bolt_and_nut(shaft, length);
    let report = doc.recompute(&registry(), &*kernel);
    assert_ok(&report);
    let face = kernel
        .arc_edges(shape(&report, bolt))
        .unwrap()
        .into_iter()
        .find(|e| {
            e.arc
                .as_ref()
                .is_some_and(|a| (a.radius - shaft / 2.0).abs() < 1e-6)
        })
        .map(|e| e.faces[1].clone())
        .unwrap();
    let id = doc
        .apply_edits(
            "ねじ",
            vec![kmb_core::Edit::Insert {
                type_id: THREAD.into(),
                name: "ねじ".into(),
                data: json!({"target":bolt.0,"face":face,"size":"M6","form":"modeled",
                    "clearance":format!("{clearance} mm")}),
            }],
        )
        .unwrap()[0];
    let report = doc.recompute(&registry(), &*kernel);
    assert_ok(&report);
    let bolt = shape(&report, id);
    closed(&kernel, bolt);
    // 溝が肩の面まで全周で同じ深さなら、削った量は軸の全長に山を切った量と同じ
    let expected = PI * 36.0 * 4.0 + PI * (shaft / 2.0).powi(2) * length
        - outer_removed(shaft, 6.0, 1.0, length, clearance);
    let volume = kernel.volume(bolt).unwrap();
    // 肩に当てたナットのねじ山がボルトに食い込まない
    let nut = shape(&report, nut);
    let nut_volume = kernel.volume(nut).unwrap();
    let rest = kernel
        .boolean(kmb_core::kernel::BooleanOp::Subtract, nut, bolt)
        .unwrap();
    let overlap = nut_volume - kernel.volume(rest).unwrap();
    assert!(
        (volume - expected).abs() < expected * 0.0002,
        "肩の手前に切れ残り: {volume} / {expected}(ナットとの重なり {overlap} mm³)"
    );
    assert!(overlap.abs() < 1e-3, "ナットとボルトの重なり {overlap} mm³");
}

#[test]
fn a_thread_stays_on_its_shaft_when_the_shaft_diameter_changes() {
    // 確かめること: 軸の太さを後で変えても、属性のみのねじは同じ円筒の面に付いたまま、
    // 新しい径の印と呼びの提案になる(外れたり、ほかの面へ付け替わったりしない)。
    let kernel = TestKernel::new();
    if kernel.is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない(軸の円筒を見分けられない)");
    }
    let (mut doc, target) = cylinder(8.0, 20.0);
    let id = insert_thread(&mut doc, &kernel, target, "", json!({"form":"cosmetic"}));
    let face = doc.data().feature(id).unwrap().data["face"].clone();
    for diameter in [8.0, 10.0, 6.0] {
        let p = doc.data().param_by_name("diameter").unwrap().id;
        doc.apply(kmb_core::Transaction::new(
            "軸の太さ",
            vec![kmb_core::Op::SetParamExpr {
                id: p,
                expr: format!("{diameter} mm"),
            }],
        ))
        .unwrap();
        let report = doc.recompute(&registry(), &*kernel);
        assert_ok(&report);
        assert_eq!(doc.data().feature(id).unwrap().data["face"], face);
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
            panic!("{diameter}: {:?}", report.feature(id));
        };
        let marks = <kmb_interchange::ThreadMarks as kmb_core::Payload>::from_value(
            &outputs[kmb_interchange::THREAD_MARKS_OUTPUT],
        )
        .expect("ねじの印");
        let [m] = marks.marks[..] else {
            panic!("{marks:?}");
        };
        assert!(
            (m.radius - diameter / 2.0).abs() < 1e-6,
            "{diameter}: {m:?}"
        );
        assert!((m.length - 20.0).abs() < 1e-6, "{m:?}");
        let sizes = format!("{:?}", outputs["sizes"]);
        assert!(sizes.contains(&format!("M{diameter}")), "{sizes}");
    }
}

#[test]
fn a_thread_on_a_flat_face_points_to_the_tapped_hole() {
    // 確かめること: 平らな面にねじを付けようとすると、穴の機能でねじ穴を作る道を案内する。
    let kernel = TestKernel::new();
    let (mut doc, target) = cylinder(8.0, 20.0);
    let report = doc.recompute(&registry(), &*kernel);
    let flat = kernel
        .faces(shape(&report, target))
        .unwrap()
        .into_iter()
        .find(|f| f.planar.is_some())
        .unwrap()
        .name;
    let id = doc
        .apply_edits(
            "ねじ",
            vec![kmb_core::Edit::Insert {
                type_id: THREAD.into(),
                name: "ねじ".into(),
                data: json!({"target": target.0, "face": flat, "size": "M8"}),
            }],
        )
        .unwrap()[0];
    let report = doc.recompute(&registry(), &*kernel);
    let text = format!("{:?}", report.feature(id));
    assert!(text.contains(kmb_cad_hole::thread::FLAT_FACE), "{text}");
}
