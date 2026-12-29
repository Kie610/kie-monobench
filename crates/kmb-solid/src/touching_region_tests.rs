//! 確かめること: ほぼ同じ線を 2 度描いた輪郭・触れ合う穴のある板・線が行き過ぎた字の輪郭を押し出すと、
//! 体積が寸法から求めた値になる。外形の縁に内側から接する穴と、ほぼ重なる円と円弧も同じ。

use crate::tests::{TestKernel, close, registry};
use crate::*;
use kmb_core::{FeatureId, FeatureStatus, ProfileFaces, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::EntityId;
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
    for g in [2e-6, 5e-6, 8e-6, 1e-5, 1.5e-5, 2e-5, 5e-5, 1e-3] {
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

fn arc(s: &mut SketchBuilder, [x, y]: [f64; 2], r: f64, a: f64, b: f64) -> [EntityId; 2] {
    let c = s.fixed_point(x, y);
    let ends = [a, b].map(|t| s.fixed_point(x + r * t.cos(), y + r * t.sin()));
    s.arc(c, ends[0], ends[1]);
    ends
}

const HOLE: f64 = 25.0 * PI;

/// 40 × 20 mm の板の上の縁から `gap` だけ中に、直径 10 mm の穴を開ける。
fn hole_near_a_line(gap: f64) -> impl Fn(&mut SketchBuilder) {
    move |s| {
        rect(s, [0.0, 0.0, 40.0, 20.0]);
        circle(s, 20.0, 15.0 - gap, 5.0);
    }
}

/// 直径 40 mm の円板の縁から `gap` だけ中の、向き `a` に、直径 10 mm の穴を開ける。
fn hole_near_a_circle(a: f64, gap: f64) -> impl Fn(&mut SketchBuilder) {
    move |s| {
        circle(s, 0.0, 0.0, 20.0);
        circle(s, (15.0 - gap) * a.cos(), (15.0 - gap) * a.sin(), 5.0);
    }
}

#[test]
fn a_hole_touching_the_rim_from_inside_is_cut() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は 1 点で触れる穴の面を作れない");
    }
    // 拘束を解いた値は、ちょうど接する所から丸めの分だけ内にも外にもずれる
    for gap in [0.0, 1e-10, -1e-10, 1e-7, -1e-7, 9e-7, -9e-7] {
        let what = format!("直線の縁 {gap:e}");
        extrudes(&k, &hole_near_a_line(gap), 800.0 - HOLE, 1e-6, &what);
        let what = format!("円の縁 {gap:e}");
        let disc = 400.0 * PI - HOLE;
        extrudes(&k, &hole_near_a_circle(0.0, gap), disc, 1e-6, &what);
    }
    for a in [0.3, 1.0, 2.0, 4.0, 5.5] {
        let what = format!("円の縁 向き {a}");
        let disc = 400.0 * PI - HOLE;
        extrudes(&k, &hole_near_a_circle(a, 0.0), disc, 1e-6, &what);
    }
    for (what, holes) in [
        ("別々に接する 2 つ", [[10.0, 15.0], [28.0, 15.0]]),
        ("触れ合って接する 2 つ", [[15.0, 15.0], [25.0, 15.0]]),
        ("上と下に接する 2 つ", [[10.0, 15.0], [28.0, 5.0]]),
        ("縦に触れ合う 2 つ", [[20.0, 15.0], [20.0, 5.0]]),
        ("隅で 2 辺に接する", [[5.0, 5.0], [28.0, 10.0]]),
    ] {
        let make = |s: &mut SketchBuilder| {
            rect(s, [0.0, 0.0, 40.0, 20.0]);
            for [x, y] in holes {
                circle(s, x, y, 5.0);
            }
        };
        extrudes(&k, &make, 800.0 - 2.0 * HOLE, 1e-6, what);
    }
    let across = |s: &mut SketchBuilder| {
        rect(s, [0.0, 0.0, 40.0, 20.0]);
        circle(s, 20.0, 10.0, 10.0);
    };
    let area = 800.0 - 100.0 * PI;
    extrudes(&k, &across, area, 1e-6, "上下の縁に接する 1 つ");
}

/// 縁に触れない穴は穴のまま。縁をはみ出した円は、重なる形として外形に合わせる。
#[test]
fn a_hole_just_off_the_rim_or_over_it_is_unchanged() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はごくわずかに離れた線の面を作れない");
    }
    for g in [1e-3, 1e-2, 0.1] {
        let inside = hole_near_a_line(g);
        extrudes(&k, &inside, 800.0 - HOLE, 1e-6, &format!("離す {g:e}"));
        let inside = hole_near_a_circle(0.0, g);
        let disc = 400.0 * PI - HOLE;
        extrudes(&k, &inside, disc, 1e-6, &format!("円板で離す {g:e}"));
        // はみ出した弓形の面積
        let t = 2.0 * (1.0 - g / 5.0).acos();
        let bump = 12.5 * (t - t.sin());
        let over = hole_near_a_line(-g);
        extrudes(&k, &over, 800.0 + bump, 1e-6, &format!("はみ出す {g:e}"));
    }
}

/// 描き方の名前と、スケッチに描く手順。
type Drawing = (&'static str, Box<dyn Fn(&mut SketchBuilder)>);

/// 直径 20 mm の円に、`g` だけずれた円弧を重ねる描き方。
fn nearly_the_same_circle(g: f64) -> Vec<Drawing> {
    let whole = |s: &mut SketchBuilder| circle(s, 0.0, 0.0, 10.0);
    let with_chord = move |s: &mut SketchBuilder, c: [f64; 2], r: f64| {
        let [p, q] = arc(s, c, r, 0.2, 2.5);
        s.line(q, p);
    };
    vec![
        (
            "大きい円弧",
            Box::new(move |s| {
                whole(s);
                arc(s, [0.0, 0.0], 10.0 + g, 0.2, 1.8);
            }),
        ),
        (
            "横にずれた円弧",
            Box::new(move |s| {
                whole(s);
                arc(s, [g, 0.0], 10.0, 0.7, 5.5);
            }),
        ),
        (
            "弦で閉じた小さい円弧",
            Box::new(move |s| {
                whole(s);
                with_chord(s, [0.0, 0.0], 10.0 - g);
            }),
        ),
        (
            "弦で閉じた大きい円弧",
            Box::new(move |s| {
                whole(s);
                with_chord(s, [0.0, 0.0], 10.0 + g);
            }),
        ),
        (
            "弦で閉じたずれた円弧",
            Box::new(move |s| {
                whole(s);
                with_chord(s, [0.0, -g], 10.0);
            }),
        ),
        (
            "4 本の円弧とずれた円",
            Box::new(move |s| {
                for i in 0..4 {
                    let a = f64::from(i) * PI / 2.0;
                    arc(s, [0.0, 0.0], 10.0, a, a + PI / 2.0);
                }
                circle(s, g, g / 2.0, 10.0);
            }),
        ),
        (
            "ずれた 2 本の円弧と円",
            Box::new(move |s| {
                arc(s, [0.0, 0.0], 10.0, 0.0, PI);
                arc(s, [0.0, -g], 10.0, PI, 2.0 * PI);
                whole(s);
            }),
        ),
    ]
}

#[test]
fn an_arc_nearly_on_a_circle_does_not_split_the_outline() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はごくわずかに離れた線の面を作れない");
    }
    let disc = 100.0 * PI;
    for g in [1e-6, 1e-5, 1.3e-5, 1e-3] {
        // 円のずれの分(周の長さ × ずれ)まで
        let rel = 20.0 * PI * g / disc + 1e-6;
        for (what, make) in nearly_the_same_circle(g) {
            extrudes(&k, &make, disc, rel, &format!("{what} {g:e}"));
            let plate = |s: &mut SketchBuilder| {
                rect(s, [-20.0, -20.0, 20.0, 20.0]);
                make(s);
            };
            let what = format!("板の穴 {what} {g:e}");
            extrudes(&k, &plate, 1600.0 - disc, rel, &what);
        }
    }
    // 0.01 mm の輪は、描いたとおりに残る(薄いので、体積の計算の誤差が 0.1 % ほどになる)
    let ring = |s: &mut SketchBuilder| {
        circle(s, 0.0, 0.0, 10.0);
        circle(s, 0.0, 0.0, 9.99);
    };
    let area = PI * (100.0 - 9.99 * 9.99);
    extrudes(&k, &ring, area, 5e-3, "0.01 mm の輪");
}
