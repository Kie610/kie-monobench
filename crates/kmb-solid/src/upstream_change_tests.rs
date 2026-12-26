//! 確かめること: 上流の寸法・文字・分割を直しても、後から付けた形が、選んでいた領域・辺・ボディに
//! 付いたままでいる。追えない時は別の物に付け替えずに止まる。

use crate::tests::{TestKernel, close, registry};
use crate::*;
use kmb_core::{
    Document, FeatureId, FeatureStatus, Op, ProfileFaces, RecomputeReport, ShapeHandle,
    Transaction, Value,
};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use serde_json::json;

fn insert(doc: &mut Document, kind: &str, data: impl serde::Serialize) -> FeatureId {
    doc.apply_edits(
        "機能",
        vec![kmb_core::Edit::Insert {
            type_id: kind.into(),
            name: "試験".into(),
            data: serde_json::to_value(data).unwrap(),
        }],
    )
    .unwrap()[0]
}

fn body(report: &RecomputeReport, id: FeatureId) -> ShapeHandle {
    match report.feature(id) {
        Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
            Value::Shape(h) => h,
            ref v => panic!("{id}: ボディでない {v:?}"),
        },
        other => panic!("{id}: {other:?}"),
    }
}

fn set_param(doc: &mut Document, name: &str, expr: &str) {
    let id = doc.data().param_by_name(name).unwrap().id;
    let expr = expr.into();
    doc.apply(Transaction::new(
        "寸法",
        vec![Op::SetParamExpr { id, expr }],
    ))
    .unwrap();
}

fn mm(expr: &str) -> f64 {
    expr.trim_end_matches(" mm").parse().unwrap()
}

/// スケッチ `id` の領域のうち、点 `at` を外形の中に持つ物の名前(穴の中は含めない)。
fn region_at(report: &RecomputeReport, id: FeatureId, at: [f64; 2]) -> String {
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
        panic!("スケッチを解けない: {:?}", report.feature(id))
    };
    use kmb_core::kernel::point_in_polygon as inside;
    let faces = ProfileFaces::from_value(&outputs["faces"]).unwrap();
    let mut hit = faces.faces.iter().filter(|f| {
        inside(at, &f.region.outer.polyline())
            && !f.region.holes.iter().any(|h| inside(at, &h.polyline()))
    });
    let key = hit.next().expect("点を含む領域").key.clone();
    assert!(hit.next().is_none());
    key
}

fn extrude_region(doc: &mut Document, sketch: FeatureId, key: String) -> FeatureId {
    insert(
        doc,
        EXTRUDE,
        Extrude {
            profile: Some(sketch),
            regions: vec![key],
            distance: "5 mm".into(),
            ..Default::default()
        },
    )
}

/// 直径 20 の円(か、内側に直径 10 の円もある輪)を、高さ `h` の横線で上下に分けたスケッチ。
fn halved(ring: bool) -> (Document, FeatureId) {
    let mut b = DocBuilder::new();
    b.param("h", "2 mm");
    let mut s = SketchBuilder::xy();
    let o = s.fixed_point(0.0, 0.0);
    s.circle(o, "20 mm", 10.0);
    if ring {
        s.circle(o, "10 mm", 5.0);
    }
    let low = s.fixed_point(-15.0, -20.0);
    let left = s.point_from(low, "0 mm", "20 mm + h", [-15.0, 2.0]);
    let right = s.point_from(low, "30 mm", "20 mm + h", [15.0, 2.0]);
    s.line(left, right);
    let sketch = b.sketch("分けた円", s);
    (b.finish("分けた円"), sketch)
}

#[test]
fn the_chosen_half_of_a_circle_stays_when_the_dividing_line_crosses_the_centre() {
    let k = TestKernel::new();
    let reg = registry();
    for ring in [false, true] {
        for top in [true, false] {
            let (mut doc, sketch) = halved(ring);
            let report = doc.recompute(&reg, &*k);
            let at = [0.0, if top { 8.0 } else { -8.0 }];
            let key = region_at(&report, sketch, at);
            let e = extrude_region(&mut doc, sketch, key);
            let mut names_at_first = None;
            for h in ["2 mm", "-2 mm", "3 mm"] {
                set_param(&mut doc, "h", h);
                let report = doc.recompute(&reg, &*k);
                let y = mm(h);
                // 横線の上の側の、円の切れ端の面積(下の側は横線を裏返した上の側と同じ)
                let above = |r: f64, y: f64| r * r * (y / r).acos() - y * (r * r - y * y).sqrt();
                let side = if top { y } else { -y };
                let hole = if ring { above(5.0, side) } else { 0.0 };
                let want = (above(10.0, side) - hole) * 5.0;
                let volume = k.volume(body(&report, e)).unwrap();
                // truck は曲面の体積を細かい三角で近づけて測る
                let rel = if k.is_truck() { 1e-2 } else { 1e-4 };
                assert!(
                    close(volume, want, rel),
                    "輪 {ring} 上 {top} 高さ {h}: 体積 {volume}。選んだ側なら {want}"
                );
                // 面の名前も変わらないので、面や辺を選んだ後の機能が付いて来る
                let mut names = k.face_names(body(&report, e)).unwrap();
                names.sort();
                let first = names_at_first.get_or_insert_with(|| names.clone());
                assert_eq!(*first, names, "輪 {ring} 上 {top} 高さ {h}");
            }
        }
    }
}

/// 左右対称の輪郭(横長の長方形に、上下へはみ出す円を重ねた形)の、円の外の同じ形の 2 つ。
#[test]
fn one_of_two_mirror_image_regions_stays_when_the_outline_is_resized() {
    let k = TestKernel::new();
    let reg = registry();
    for side in [-1.0, 1.0] {
        let mut b = DocBuilder::new();
        b.param("w", "40 mm");
        b.param("d", "24 mm");
        let mut s = SketchBuilder::xy();
        let o = s.fixed_point(0.0, 0.0);
        let far = s.fixed_point(-50.0, -20.0);
        let corner = s.point_from(far, "50 mm - w / 2", "10 mm", [-20.0, -10.0]);
        s.rectangle(corner, "w", "20 mm", [-20.0, -10.0, 40.0, 20.0]);
        s.circle(o, "d", 12.0);
        let sketch = b.sketch("左右対称", s);
        let mut doc = b.finish("左右対称");
        let report = doc.recompute(&reg, &*k);
        let key = region_at(&report, sketch, [side * 17.0, 0.0]);
        let e = extrude_region(&mut doc, sketch, key);
        for (w, d) in [(40.0, 24.0), (60.0, 24.0), (40.0, 30.0), (40.0, 22.0)] {
            set_param(&mut doc, "w", &format!("{w} mm"));
            set_param(&mut doc, "d", &format!("{d} mm"));
            let report = doc.recompute(&reg, &*k);
            let (lo, hi) = k.bounds(body(&report, e)).unwrap();
            let (near, far) = if side > 0.0 {
                (lo[0], hi[0])
            } else {
                (-hi[0], -lo[0])
            };
            assert!(
                near > 0.0 && (far - w / 2.0).abs() < 0.06,
                "{side} 幅 {w} 円 {d}: {lo:?} {hi:?}"
            );
        }
    }
}

fn jp_font(text: &str) -> kmb_text::OutlineFont {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../kmb-text/tests/fonts/kmb-test-jp.ttf"
    ))
    .unwrap();
    let mut f = kmb_text::OutlineFont::open(&bytes, 0).unwrap();
    assert!(f.add_glyphs(&bytes, 0, text).unwrap().is_empty());
    f
}

/// 高さ 20 mm の文字を 2 mm 浮かせた文書(文字の機能と押し出し)。
fn letters(text: &str) -> kmb_text::Text {
    kmb_text::Text {
        text: text.into(),
        height: "20 mm".into(),
        basis: kmb_text::HeightBasis::Em,
        outline: Some(jp_font("自回口")),
        ..Default::default()
    }
}

/// `corner` の縦の辺を持つ、字の外の輪郭の右上の角(字は 1 つ 20 mm の幅)。
fn right_top_edge(k: &TestKernel, h: ShapeHandle, letter: usize) -> kmb_core::EdgeInfo {
    let x = 20.0 * letter as f64;
    k.edges(h)
        .unwrap()
        .into_iter()
        .filter(|e| (e.a[2] - e.b[2]).abs() > 1.9 && e.a[0] > x && e.a[0] < x + 20.0)
        .max_by(|p, q| (p.a[0] + p.a[1]).total_cmp(&(q.a[0] + q.a[1])))
        .unwrap()
}

/// 中に島のある字「回」の外の角を落とし、前後の字を打ち替える。角は「回」に付いたまま動き、「回」を
/// 消すとほかの字に移らずに止まる。
#[test]
fn a_cut_letter_corner_stays_on_its_letter_when_the_text_is_retyped() {
    let k = TestKernel::new();
    let reg = registry();
    // 輪郭のフォントの字と、線を太らせた 1 本線の字
    for stroke in [false, true] {
        let text = |t: &str| {
            let t = if stroke {
                t.replace('自', "8").replace('回', "A").replace('口', "I")
            } else {
                t.to_string()
            };
            kmb_text::Text {
                outline: (!stroke).then(|| jp_font("自回口")),
                ..letters(&t)
            }
        };
        for (first, at) in [("自回", 1), ("口回", 1), ("回口", 0)] {
            let mut b = DocBuilder::new();
            let t = b.feature(kmb_text::TEXT, "名入れ", text(first));
            let raised = b.feature(
                EXTRUDE,
                "浮かせる",
                Extrude {
                    profile: Some(t),
                    distance: "2 mm".into(),
                    ..Default::default()
                },
            );
            let mut doc = b.finish("名入れ");
            let report = doc.recompute(&reg, &*k);
            let body_now = body(&report, raised);
            let edge = if stroke {
                let bounds = letter_edges(&k, body_now, "u41_0");
                bounds.into_iter().next().unwrap()
            } else {
                right_top_edge(&k, body_now, at)
            };
            let cut = insert(
                &mut doc,
                CHAMFER,
                json!({"target": raised.0, "rows": [{"edges": [
                    {"kind": "edge", "feature": raised.0, "faces": edge.faces}
                ], "distance": if stroke { "0.01 mm" } else { "0.2 mm" }}]}),
            );
            for now in ["自回", "口回", "回", "回口", "口回自"] {
                retype(&mut doc, t, &text(now));
                let report = doc.recompute(&reg, &*k);
                let before = k.edges(body(&report, raised)).unwrap();
                let after = k.edges(body(&report, cut)).unwrap();
                let gone: Vec<_> = before
                    .iter()
                    .filter(|e| (e.a[2] - e.b[2]).abs() > 1.9)
                    .filter(|e| {
                        !after
                            .iter()
                            .any(|a| (a.a[0] - e.a[0]).hypot(a.a[1] - e.a[1]) < 1e-6)
                    })
                    .collect();
                assert_eq!(gone.len(), 1, "{first} → {now}: 落ちた角が 1 つでない");
                assert_eq!(gone[0].faces, edge.faces);
                if !stroke {
                    let at = now.chars().position(|c| c == '回').unwrap();
                    let want = right_top_edge(&k, body(&report, raised), at);
                    assert_eq!(gone[0].a, want.a, "{first} → {now}: 「回」の角でない");
                }
            }
            retype(&mut doc, t, &text("自口"));
            let report = doc.recompute(&reg, &*k);
            assert!(
                matches!(report.feature(cut), Some(FeatureStatus::Error { .. })),
                "字が無いのに止まらない: {:?}",
                report.feature(cut)
            );
        }
    }
}

/// 字 `letter` の縁の縦の辺。
fn letter_edges(k: &TestKernel, h: ShapeHandle, letter: &str) -> Vec<kmb_core::EdgeInfo> {
    let mut v = k.edges(h).unwrap();
    v.retain(|e| (e.a[2] - e.b[2]).abs() > 1.9 && e.faces.iter().all(|f| f.contains(letter)));
    v
}

fn retype(doc: &mut Document, id: FeatureId, text: &kmb_text::Text) {
    let data = serde_json::to_value(text).unwrap();
    doc.apply(Transaction::new(
        "打ち替え",
        vec![Op::SetFeatureData { id, data }],
    ))
    .unwrap();
}

/// 字ごとの名前の印が無い前の文書は、輪の並びの順の番号のまま読む(付けた参照が切れない)。
#[test]
fn a_text_saved_without_the_letter_names_keeps_its_face_names() {
    let k = TestKernel::new();
    let mut data = serde_json::to_value(letters("口回")).unwrap();
    data.as_object_mut().unwrap().remove("letter_names");
    let mut b = DocBuilder::new();
    let t = b.feature(kmb_text::TEXT, "名入れ", data);
    let extrude = Extrude {
        profile: Some(t),
        distance: "2 mm".into(),
        ..Default::default()
    };
    let e = b.feature(EXTRUDE, "浮かせる", extrude);
    let report = b.finish("前の文書").recompute(&registry(), &*k);
    let edge = right_top_edge(&k, body(&report, e), 1);
    assert_eq!(edge.faces, ["f2:side:g4.6", "f2:side:g4.7"]);
}

/// ボディを 2 回分割した後に先の分割の平面を動かしても、切れ端ごとに落とした縁が元の切れ端に残る。
/// 先の平面が後の平面を越えた時と、後の分割を先に移した時は、別の切れ端に付け替えずに止まる。
#[test]
fn pieces_of_a_body_split_twice_keep_their_place() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は平面での分割を作れない");
    }
    let reg = registry();
    let mut b = DocBuilder::new();
    let mut s = SketchBuilder::xy();
    let o = s.fixed_point(0.0, 0.0);
    s.rectangle(o, "60 mm", "20 mm", [0.0, 0.0, 60.0, 20.0]);
    let sketch = b.sketch("板", s);
    let extrude = Extrude {
        profile: Some(sketch),
        distance: "10 mm".into(),
        ..Default::default()
    };
    let plate = b.feature(EXTRUDE, "板", extrude);
    let split =
        |body: FeatureId, x: f64| json!({"body": body.0, "origin": [x, 0, 0], "normal": [1, 0, 0]});
    let one = b.feature(kmb_cad_modify::SPLIT, "分割1", split(plate, 20.0));
    let left = b.feature(kmb_cad_modify::SPLIT_PART, "残り1", json!({"of": one.0}));
    let two = b.feature(kmb_cad_modify::SPLIT, "分割2", split(one, 40.0));
    let middle = b.feature(kmb_cad_modify::SPLIT_PART, "残り2", json!({"of": two.0}));
    let mut doc = b.finish("2 回の分割");
    let report = doc.recompute(&reg, &*k);
    // 切れ端それぞれの、手前の下の縁を 1 mm 落とす
    let cuts = [left, middle, two].map(|id| {
        let mut edges = k.edges(body(&report, id)).unwrap();
        edges.retain(|e| {
            [e.a, e.b]
                .iter()
                .all(|p| p[1].abs() < 1e-6 && p[2].abs() < 1e-6)
        });
        let edge = json!({"kind": "edge", "feature": id.0, "faces": edges[0].faces});
        json!({"target": id.0, "rows": [{"edges": [edge], "distance": "1 mm"}]})
    });
    let cuts = cuts.map(|data| insert(&mut doc, CHAMFER, data));
    let labels = |doc: &Document, report: &RecomputeReport| {
        kmb_core::body_labels(doc.data(), &registry(), &{
            let v = kmb_core::visible_bodies(doc.data(), &registry(), report);
            v.iter().map(|b| b.0).collect::<Vec<_>>()
        })
    };
    let mut first = None;
    // 1 枚目の置き場所。後の分割の平面は x = 40 のまま
    for x in [20.0, 30.0, 10.0] {
        let data = split(plate, x);
        doc.apply(Transaction::new(
            "動かす",
            vec![Op::SetFeatureData { id: one, data }],
        ))
        .unwrap();
        let report = doc.recompute(&reg, &*k);
        for (id, (from, to)) in cuts.into_iter().zip([(0.0, x), (x, 40.0), (40.0, 60.0)]) {
            let h = body(&report, id);
            let (lo, hi) = k.bounds(h).unwrap();
            assert!((lo[0] - from).abs() < 1e-3 && (hi[0] - to).abs() < 1e-3);
            let volume = k.volume(h).unwrap();
            assert!(close(volume, (to - from) * (200.0 - 0.5), 1e-6), "{volume}");
        }
        let names = labels(&doc, &report);
        assert_eq!(*first.get_or_insert_with(|| names.clone()), names);
    }
    let failed = |report: &RecomputeReport, id| {
        !matches!(report.feature(id), Some(FeatureStatus::Ok { .. }))
    };
    let data = split(plate, 45.0);
    doc.apply(Transaction::new(
        "越える",
        vec![Op::SetFeatureData { id: one, data }],
    ))
    .unwrap();
    let report = doc.recompute(&reg, &*k);
    assert!(failed(&report, two) && failed(&report, cuts[1]) && failed(&report, cuts[2]));
    assert!(doc.undo());
    let to = doc.data().index_of(one).unwrap();
    doc.apply(Transaction::new(
        "入れ替え",
        vec![Op::MoveFeature { id: two, to }],
    ))
    .unwrap();
    let report = doc.recompute(&reg, &*k);
    assert!(failed(&report, two) && failed(&report, cuts[1]) && failed(&report, cuts[2]));
}
