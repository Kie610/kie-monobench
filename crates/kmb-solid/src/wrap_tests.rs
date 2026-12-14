//! 確かめること: 文字を円柱の外側に浮き彫り・筒の内側の壁に彫り込みでき、増えた・減った体積が
//! 式に合う。筒の中から見て字が裏返らない。直径を変えると巻き付けも付いて来る。誤りは下流だけ。
use crate::tests::{TestKernel, assert_ok, registry};
use crate::*;
use kmb_cad_wrap::{WRAP, Wrap};
use kmb_core::kernel::{self as k, Profile, Region};
use kmb_core::{Document, FeatureId, FeatureStatus, Payload, ShapeHandle, Value};
use kmb_interchange::{WrapKind, WrapSpec};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;

fn outputs(report: &kmb_core::RecomputeReport, id: FeatureId) -> &kmb_core::Outputs {
    match report.feature(id) {
        Some(FeatureStatus::Ok { outputs, .. }) => outputs,
        other => panic!("{other:?}"),
    }
}

fn shape(report: &kmb_core::RecomputeReport, id: FeatureId) -> ShapeHandle {
    match outputs(report, id)["body"] {
        Value::Shape(h) => h,
        _ => panic!("ボディ"),
    }
}

/// 円柱(`diameter` は式)か、`hole` を引いた筒。軸は z、高さ 30。
fn body(b: &mut DocBuilder, diameter: &str, guess: f64, hole: Option<f64>) -> FeatureId {
    let mut s = SketchBuilder::xy();
    let c = s.fixed_point(0.0, 0.0);
    s.circle(c, diameter, guess / 2.0);
    let p = b.sketch("外形", s);
    let mut body = b.feature(
        EXTRUDE,
        "軸",
        Extrude {
            profile: Some(p),
            distance: "30 mm".into(),
            ..Default::default()
        },
    );
    if let Some(d) = hole {
        let mut s = SketchBuilder::xy();
        let c = s.fixed_point(0.0, 0.0);
        s.circle(c, &format!("{d} mm"), d / 2.0);
        let p = b.sketch("穴", s);
        body = b.feature(
            EXTRUDE,
            "穴",
            Extrude {
                profile: Some(p),
                distance: "30 mm".into(),
                operation: Operation::Cut,
                target: Some(body),
                ..Default::default()
            },
        );
    }
    body
}

/// 軸の外の面か穴の面(`internal`)の名前。
fn cylinder_face(k: &TestKernel, doc: &mut Document, body: FeatureId, internal: bool) -> String {
    let report = doc.recompute(&registry(), &**k);
    assert_ok(&report);
    let h = shape(&report, body);
    k.arc_edges(h)
        .unwrap()
        .into_iter()
        .map(|e| e.faces[1].clone())
        .find(|f| kmb_cad::cylinder::cylinder_of(&**k, h, f).is_ok_and(|c| c.internal == internal))
        .unwrap()
}

/// 横が y・縦が z の平面(法線は +x)の文字。
fn text(b: &mut DocBuilder, s: &str, outline: Option<kmb_text::OutlineFont>) -> FeatureId {
    b.feature(
        kmb_text::TEXT,
        "文字",
        kmb_text::Text {
            plane: SketchPlane::Yz,
            text: s.into(),
            height: "4 mm".into(),
            x: "0 mm".into(),
            y: "15 mm".into(),
            align: kmb_text::HAlign::Center,
            valign: kmb_text::VAlign::Middle,
            outline,
            ..Default::default()
        },
    )
}

fn insert_wrap(
    doc: &mut Document,
    profile: FeatureId,
    target: FeatureId,
    face: String,
    kind: WrapKind,
    height: &str,
) -> FeatureId {
    let data = Wrap {
        profile,
        regions: Vec::new(),
        target,
        face,
        kind,
        height: height.into(),
    };
    doc.apply_edits(
        "巻き付け",
        vec![kmb_core::Edit::Insert {
            type_id: WRAP.into(),
            name: "巻き付け".into(),
            data: serde_json::to_value(data).unwrap(),
        }],
    )
    .unwrap()[0]
}

fn area(regions: &[Region]) -> f64 {
    regions
        .iter()
        .map(|r| r.outer.signed_area() + r.holes.iter().map(|h| h.signed_area()).sum::<f64>())
        .sum()
}

/// 面の半径 `big_r` で測った面積 `a` の領域を、軸から r1〜r2 の厚みに巻いた体積。
fn wrapped_volume(a: f64, big_r: f64, r1: f64, r2: f64) -> f64 {
    a / big_r * (r2 * r2 - r1 * r1) / 2.0
}

fn closed(k: &TestKernel, h: ShapeHandle) {
    if let TestKernel::Smlib(s) = k {
        let (manifold, solids, _) = s.check(h).unwrap();
        assert!(manifold && solids >= 1);
    }
}

#[test]
fn letters_emboss_on_a_rod_and_follow_its_diameter() {
    let k = TestKernel::new();
    if k.is_truck() {
        // 新しい立体の操作は SMLib だけで作り、truck は対応していない誤りにする(truck は円筒の面の
        // 円の辺も出さないので、機能からは面を選べない。カーネルの口を直に確かめる)
        let w = kmb_core::kernel::CylinderWrap {
            origin: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            e1: [1.0, 0.0, 0.0],
            e2: [0.0, 1.0, 0.0],
            radius: 10.0,
        };
        let e = k.wrap_solid(&[], &w, 9.5, 10.5, "w").unwrap_err();
        assert!(matches!(e, kmb_core::KernelError::Unsupported(_)), "{e}");
        kmb_contract::skip!("truck は円筒の面を見分けられない(対応していない誤りだけ確かめた)");
    }
    let mut b = DocBuilder::new();
    b.param("diameter", "20 mm");
    let rod = body(&mut b, "diameter", 20.0, None);
    let t = text(&mut b, "JC", None);
    let mut doc = b.finish("名入れの棒");
    let face = cylinder_face(&k, &mut doc, rod, false);
    let id = insert_wrap(&mut doc, t, rod, face, WrapKind::Emboss, "0.5 mm");
    for d in [20.0, 30.0] {
        let p = doc.data().param_by_name("diameter").unwrap().id;
        doc.apply(kmb_core::Transaction::new(
            "直径",
            vec![kmb_core::Op::SetParamExpr {
                id: p,
                expr: format!("{d} mm"),
            }],
        ))
        .unwrap();
        let report = doc.recompute(&registry(), &*k);
        assert_ok(&report);
        let out = outputs(&report, id);
        let spec = WrapSpec::from_value(&out["wrap"]).unwrap();
        let r = d / 2.0;
        assert!((spec.wrap.radius - r).abs() < 1e-9);
        let h = shape(&report, id);
        closed(&k, h);
        let rod_v = std::f64::consts::PI * r * r * 30.0;
        let added = k.volume(h).unwrap() - rod_v;
        let want = wrapped_volume(area(&spec.regions), r, r, r + 0.5);
        assert!(
            (added - want).abs() < want * 2e-3,
            "直径 {d}: 増えた体積 {added} / 式 {want}"
        );
        // 文字は平面の手前(+x)の側
        let (lo, hi) = k.bounds(h).unwrap();
        assert!(hi[0] > r + 0.49 && lo[0] > -r - 1e-3, "{lo:?} {hi:?}");
    }
}

#[test]
fn letters_engrave_inside_a_tube_and_read_from_the_inside() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円筒への巻き付けに対応していない");
    }
    let font = {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../kmb-text/tests/fonts/kmb-test-jp.ttf"
        ))
        .unwrap();
        let mut f = kmb_text::OutlineFont::open(&bytes, 0).unwrap();
        assert!(f.add_glyphs(&bytes, 0, "口回").unwrap().is_empty());
        f
    };
    let mut b = DocBuilder::new();
    let tube = body(&mut b, "50 mm", 50.0, Some(40.0));
    let t = text(&mut b, "口回", Some(font));
    let mut doc = b.finish("筒の内側");
    let face = cylinder_face(&k, &mut doc, tube, true);
    let id = insert_wrap(&mut doc, t, tube, face, WrapKind::Engrave, "0.3 mm");
    let report = doc.recompute(&registry(), &*k);
    assert_ok(&report);
    let spec = WrapSpec::from_value(&outputs(&report, id)["wrap"]).unwrap();
    assert!(spec.internal);
    let h = shape(&report, id);
    closed(&k, h);
    let tube_v = std::f64::consts::PI * (25.0f64.powi(2) - 20.0f64.powi(2)) * 30.0;
    let removed = tube_v - k.volume(h).unwrap();
    let want = wrapped_volume(area(&spec.regions), 20.0, 20.0, 20.3);
    assert!(
        (removed - want).abs() < want * 2e-3,
        "減った体積 {removed} / 式 {want}"
    );
    // 奥の壁(-x の側)に彫り、平面の横の並び(+y が右)が見る人から見て同じ並び
    let profile = Profile::from_value(&outputs(&report, t)["profile"]).unwrap();
    let centre = |r: &Region| {
        let p = r.outer.polyline();
        let n = p.len() as f64;
        p.iter()
            .fold([0.0, 0.0], |c, q| [c[0] + q[0] / n, c[1] + q[1] / n])
    };
    let world: Vec<k::P3> = spec
        .regions
        .iter()
        .map(|r| {
            let c = centre(r);
            spec.wrap.point(c[0], c[1], 20.0)
        })
        .collect();
    assert!(world.iter().all(|p| p[0] < 0.0), "{world:?}");
    for i in 0..world.len() {
        for j in 0..world.len() {
            let dx = centre(&profile.regions[j])[0] - centre(&profile.regions[i])[0];
            if dx > 1.0 {
                assert!(world[j][1] > world[i][1], "{i} {j}: {world:?}");
            }
        }
    }
}

#[test]
fn wrong_planes_and_too_long_profiles_stop_only_the_wrap() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円筒の面の円の辺を出さず、巻き付ける面を選べない");
    }
    let mut b = DocBuilder::new();
    let rod = body(&mut b, "20 mm", 20.0, None);
    let flat = b.feature(
        kmb_text::TEXT,
        "上の文字",
        kmb_text::Text {
            text: "JC".into(),
            height: "4 mm".into(),
            ..Default::default()
        },
    );
    let long = text(&mut b, &"JC".repeat(16), None);
    let tall = b.feature(
        kmb_text::TEXT,
        "はみ出す文字",
        kmb_text::Text {
            plane: SketchPlane::Yz,
            text: "J".into(),
            height: "4 mm".into(),
            y: "29 mm".into(),
            ..Default::default()
        },
    );
    let mut doc = b.finish("誤り");
    let face = cylinder_face(&k, &mut doc, rod, false);
    // 1 つずつ足して確かめ、取り消す(同じボディに続けて足すと、後の物は前の誤りで止まる)
    for (profile, word) in [(flat, "平行"), (long, "一周"), (tall, "はみ出し")] {
        let id = insert_wrap(
            &mut doc,
            profile,
            rod,
            face.clone(),
            WrapKind::Emboss,
            "0.5 mm",
        );
        // 誤りの巻き付けのボディに頼る機能は止まり、軸は計算できる
        let below = insert_wrap(&mut doc, long, id, face.clone(), WrapKind::Emboss, "0.5 mm");
        let report = doc.recompute(&registry(), &*k);
        match report.feature(id) {
            Some(FeatureStatus::Error { message }) => {
                assert!(message.contains(word), "{word}: {message}")
            }
            other => panic!("{word}: {other:?}"),
        }
        assert!(matches!(
            report.feature(rod),
            Some(FeatureStatus::Ok { .. })
        ));
        assert!(matches!(
            report.feature(below),
            Some(FeatureStatus::Blocked { .. })
        ));
        assert!(doc.undo() && doc.undo());
    }
}
