//! 確かめること: ほぼ同じ線を 2 度描いた輪郭・触れ合う穴のある板・線が行き過ぎた字の輪郭を押し出すと、
//! 体積が寸法から求めた値になる。

use crate::tests::{TestKernel, close, registry};
use crate::*;
use kmb_core::{FeatureId, FeatureStatus, ProfileFaces, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use std::f64::consts::PI;

const HEIGHT: f64 = 5.0;

fn rect(s: &mut SketchBuilder, [x0, y0, x1, y1]: [f64; 4]) {
    let p = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|q| s.fixed_point(q[0], q[1]));
    for i in 0..4 {
        s.line(p[i], p[(i + 1) % 4]);
    }
}

fn circle(s: &mut SketchBuilder, x: f64, y: f64, r: f64) {
    let c = s.fixed_point(x, y);
    s.circle(c, &format!("{} mm", 2.0 * r), r);
}

/// 機能 `source` の `regions`(空なら既定の輪郭)を押し出した体積。
fn volume(k: &TestKernel, mut b: DocBuilder, source: FeatureId, regions: Vec<String>) -> f64 {
    let e = b.feature(
        EXTRUDE,
        "押し出し",
        Extrude {
            profile: Some(source),
            regions,
            distance: format!("{HEIGHT} mm"),
            operation: Operation::New,
            ..Default::default()
        },
    );
    let report = b.finish("試験").recompute(&registry(), &**k);
    match report.feature(e) {
        Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
            Value::Shape(h) => k.volume(h).unwrap(),
            ref v => panic!("ボディでない {v:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn sketched(make: &dyn Fn(&mut SketchBuilder)) -> (DocBuilder, FeatureId) {
    let mut b = DocBuilder::new();
    let mut s = SketchBuilder::xy();
    make(&mut s);
    let id = b.sketch("輪郭", s);
    (b, id)
}

/// スケッチの既定の輪郭を押し出した体積が、面積 `area` × 高さになること。
fn extrudes(k: &TestKernel, make: &dyn Fn(&mut SketchBuilder), area: f64, rel: f64, what: &str) {
    let (b, id) = sketched(make);
    let v = volume(k, b, id, vec![]);
    assert!(
        close(v, area * HEIGHT, rel),
        "{what}: {v} ≠ {}",
        area * HEIGHT
    );
}

#[test]
fn a_plate_with_holes_touching_in_a_ring_keeps_the_part_between_them() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は 1 点で触れる穴の面を作れない");
    }
    for n in [2, 3, 4, 5, 6] {
        let far = 5.0 / (PI / n as f64).sin();
        extrudes(
            &k,
            &|s| {
                rect(s, [-30.0, -30.0, 30.0, 30.0]);
                for i in 0..n {
                    let a = 2.0 * PI * (i as f64 + 0.5) / n as f64;
                    circle(s, far * a.cos(), far * a.sin(), 5.0);
                }
            },
            3600.0 - n as f64 * PI * 25.0,
            1e-6,
            &format!("触れ合う {n} 個の丸い穴"),
        );
    }
    extrudes(
        &k,
        &|s| {
            rect(s, [-30.0, -30.0, 30.0, 30.0]);
            rect(s, [-15.0, -5.0, -5.0, 5.0]);
            rect(s, [5.0, -5.0, 15.0, 5.0]);
            rect(s, [-5.0, -15.0, 5.0, -5.0]);
            rect(s, [-5.0, 5.0, 5.0, 15.0]);
        },
        3200.0,
        1e-6,
        "角で触れ合う 4 つの四角い穴",
    );
}

#[test]
fn an_outline_drawn_nearly_twice_extrudes_as_one() {
    let k = TestKernel::new();
    for g in [2e-6, 5e-6, 5e-5, 1e-3] {
        // 隙間の面積(周の長さ 120 mm × 隙間)まで
        let rel = 120.0 * g / 800.0 + 1e-6;
        let twice = |d: [f64; 4]| {
            move |s: &mut SketchBuilder| {
                rect(s, [0.0, 0.0, 40.0, 20.0]);
                rect(s, d);
            }
        };
        let shifted = twice([g, g, 40.0 + g, 20.0 + g]);
        extrudes(&k, &shifted, 800.0, rel, &format!("ずれた四角 {g:e}"));
        let inner = twice([g, g, 40.0 - g, 20.0 - g]);
        extrudes(&k, &inner, 800.0, rel, &format!("少し小さい四角 {g:e}"));
    }
}

/// 2 度描いた四角の、いちばん大きい領域を選んで押し出せる。
#[test]
fn the_large_region_of_an_outline_drawn_nearly_twice_can_be_picked() {
    let k = TestKernel::new();
    for g in [5e-6, 9e-6, 1.2e-5, 1e-3] {
        let make = |s: &mut SketchBuilder| {
            rect(s, [0.0, 0.0, 40.0, 20.0]);
            rect(s, [g, g, 40.0 + g, 20.0 + g]);
        };
        let (b, id) = sketched(&make);
        let report = b.finish("領域").recompute(&registry(), &*k);
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
            panic!("{:?}", report.feature(id))
        };
        let faces = ProfileFaces::from_value(&outputs["faces"]).unwrap().faces;
        let area = |f: &kmb_core::ProfileFace| f.region.outer.signed_area();
        let large = faces.iter().max_by(|a, b| area(a).total_cmp(&area(b)));
        let key = large.expect("領域").key.clone();
        let (b, id) = sketched(&make);
        let v = volume(&k, b, id, vec![key]);
        assert!(
            close(v, 800.0 * HEIGHT, 120.0 * g / 800.0 + 1e-6),
            "{g:e}: {v}"
        );
    }
}

#[test]
fn a_letter_whose_lines_run_a_little_too_far_is_extruded() {
    let k = TestKernel::new();
    // 1 em = 1000 の書体の、幅 600・高さ 700 の四角い字。線の終わりが 1〜5 行き過ぎる
    for (what, path) in [
        ("線の上を戻る", "M 0 0 L 600 0 L 600 700 L 0 700 L 0 -2 Z"),
        (
            "行き過ぎて角の外で交わる",
            "M 0 0 L 601 0 L 600 -1 L 600 700 L 0 700 Z",
        ),
        (
            "始めと終わりが交わる",
            "M -5 0 L 600 0 L 600 700 L 0 700 L 0 -5 Z",
        ),
        (
            "上の縁を突き抜ける",
            "M 0 0 L 600 0 L 600 702 L 602 700 L 0 700 Z",
        ),
    ] {
        for height in [1.0, 10.0, 100.0] {
            let mut font: kmb_text::OutlineFont = serde_json::from_value(serde_json::json!({
                "family": "試験", "units_per_em": 1000.0, "cap_height": 700.0,
                "ascent": 800.0, "descent": -200.0,
            }))
            .unwrap();
            let glyph = serde_json::json!({ "advance": 700.0, "path": path });
            let glyph = serde_json::from_value(glyph).unwrap();
            font.glyphs.insert("口".into(), glyph);
            let mut b = DocBuilder::new();
            let t = b.feature(
                kmb_text::TEXT,
                "字",
                kmb_text::Text {
                    text: "口".into(),
                    height: format!("{height} mm"),
                    basis: kmb_text::HeightBasis::Em,
                    outline: Some(font),
                    ..Default::default()
                },
            );
            let want = 0.42 * height * height * HEIGHT;
            let v = volume(&k, b, t, vec![]);
            assert!(close(v, want, 1e-4), "{what} 高さ {height}: {v} ≠ {want}");
        }
    }
}
