//! 確かめること: ミラー・パターンで、穴に付けたねじ・ねじ穴の印・面のオフセットも写る。写した位置に
//! 面が無ければ、別の面を選ばずに写せない理由を注意に出す。

use super::*;
use crate::tests::*;
use kmb_core::{Document, FeatureId, FeatureStatus, Outputs, ShapeHandle, Value};
use serde_json::json;

/// 機能を足して番号を返す。
fn insert(doc: &mut Document, type_id: &str, data: serde_json::Value) -> FeatureId {
    doc.apply_edits(
        "足す",
        vec![kmb_core::Edit::Insert {
            type_id: type_id.into(),
            name: type_id.into(),
            data,
        }],
    )
    .unwrap()[0]
}

/// 全体を計算し、機能 `id` の出力。
fn outputs(doc: &mut Document, k: &TestKernel, id: FeatureId) -> Outputs {
    let report = doc.recompute(&registry(), &**k);
    match report.feature(id).cloned() {
        Some(FeatureStatus::Ok { outputs, .. }) => outputs,
        s => panic!("{id}: {s:?}"),
    }
}

fn body(out: &Outputs) -> ShapeHandle {
    match out["body"] {
        Value::Shape(h) => h,
        _ => panic!("ボディ"),
    }
}

fn marks(out: &Outputs) -> Vec<kmb_interchange::ThreadMark> {
    out.get(kmb_interchange::THREAD_MARKS_OUTPUT)
        .and_then(<kmb_interchange::ThreadMarks as kmb_core::Payload>::from_value)
        .map(|m| m.marks)
        .unwrap_or_default()
}

/// 30×20×10 の板に、(x, y) の径 5 mm の通し穴。板と穴の番号。
fn plate(x: f64, y: f64) -> (Document, FeatureId) {
    let doc = plate_with_hole(
        &[[x, y]],
        |t, s, points| Hole {
            points,
            diameter: "5 mm".into(),
            ..Hole::new(t, s)
        },
        false,
    );
    let hole = doc.data().features.last().unwrap().id;
    (doc, hole)
}

/// 穴の壁(中心 (x, y) の円筒の面)の名前。
fn wall(doc: &mut Document, k: &TestKernel, hole: FeatureId, x: f64, y: f64) -> String {
    let h = body(&outputs(doc, k, hole));
    k.arc_edges(h)
        .unwrap()
        .into_iter()
        .find(|e| {
            e.arc
                .is_some_and(|a| (a.center[0] - x).abs() < 1e-6 && (a.center[1] - y).abs() < 1e-6)
        })
        .map(|e| e.faces[1].clone())
        .expect("穴の壁")
}

/// 穴の壁にねじ(属性のみか形を作る)を付ける。
fn thread(doc: &mut Document, k: &TestKernel, hole: FeatureId, form: &str) -> FeatureId {
    let face = wall(doc, k, hole, 5.0, 10.0);
    insert(
        doc,
        THREAD,
        json!({"target": hole.0, "face": face, "size": "M6", "form": form}),
    )
}

/// 板の中ほど(x = 15)の YZ 平面でミラー。
fn mirror(doc: &mut Document, features: &[FeatureId]) -> FeatureId {
    let f: Vec<u64> = features.iter().map(|f| f.0).collect();
    insert(
        doc,
        MIRROR,
        json!({"feature": f, "origin": [15.0, 0.0, 0.0], "normal": [1.0, 0.0, 0.0]}),
    )
}

#[test]
fn a_hole_and_its_thread_are_mirrored_together() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない(穴の壁の円筒を見分けられない)");
    }
    let (mut doc, hole) = plate(5.0, 10.0);
    let t = thread(&mut doc, &k, hole, "cosmetic");
    let m = mirror(&mut doc, &[hole, t]);
    let out = outputs(&mut doc, &k, m);
    let text = format!("{out:?}");
    assert!(!text.contains("写せません"), "{text}");
    // 写した穴(x = 25)の壁にも同じねじの印
    let [mark] = marks(&out)[..] else {
        panic!("{:?}", marks(&out));
    };
    assert!((mark.start[0] - 25.0).abs() < 1e-6, "{mark:?}");
    assert!((mark.start[1] - 10.0).abs() < 1e-6, "{mark:?}");
    assert!(mark.internal && (mark.pitch - 1.0).abs() < 1e-9, "{mark:?}");
    // ねじだけを選ぶと、写した位置に穴が無いので写せない理由を出す(印は付けない)
    let (mut doc, hole) = plate(5.0, 10.0);
    let t = thread(&mut doc, &k, hole, "cosmetic");
    let m = mirror(&mut doc, &[t]);
    let out = outputs(&mut doc, &k, m);
    let text = format!("{out:?}");
    assert!(
        text.contains("ねじを写せません(写した位置に同じ形の円筒の面がありません"),
        "{text}"
    );
    assert!(marks(&out).is_empty());
}

#[test]
fn a_hole_and_its_thread_are_patterned_around_an_axis() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない(穴の壁の円筒を見分けられない)");
    }
    // 板の中心 (15, 10) を通る Z の軸のまわりに 3 つ(穴は中心から 10 mm)
    let (mut doc, hole) = plate(5.0, 10.0);
    let t = thread(&mut doc, &k, hole, "cosmetic");
    let p = insert(
        &mut doc,
        CIRCULAR_PATTERN,
        json!({"feature": [hole.0, t.0], "origin": [15.0, 10.0, 0.0], "axis": [0.0, 0.0, 1.0], "count": "2"}),
    );
    let out = outputs(&mut doc, &k, p);
    let text = format!("{out:?}");
    assert!(!text.contains("写せません"), "{text}");
    let [mark] = marks(&out)[..] else {
        panic!("{:?}", marks(&out));
    };
    assert!((mark.start[0] - 25.0).abs() < 1e-6, "{mark:?}");
}

#[test]
fn a_modeled_thread_is_cut_again_in_the_mirrored_hole() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    let (mut doc, hole) = plate(5.0, 10.0);
    let plate_volume = 30.0 * 20.0 * 10.0;
    let t = thread(&mut doc, &k, hole, "modeled");
    let threaded = k.volume(body(&outputs(&mut doc, &k, t))).unwrap();
    let m = mirror(&mut doc, &[hole, t]);
    let out = outputs(&mut doc, &k, m);
    let mirrored = k.volume(body(&out)).unwrap();
    let one = plate_volume - threaded;
    assert!(
        close(plate_volume - mirrored, 2.0 * one, 1e-4),
        "{mirrored} {threaded}"
    );
}

#[test]
fn a_tapped_hole_pattern_marks_the_copies() {
    // ねじ穴(穴の機能のねじ)を並べると、写した穴にもねじ山の陰影の印が付く
    let k = TestKernel::new();
    let mut doc = plate_with_hole(
        &[[5.0, 10.0]],
        |t, s, points| Hole {
            points,
            depth: Some("6 mm".into()),
            tap: Tap::Tapped,
            size: Some("M6".into()),
            ..Hole::new(t, s)
        },
        true,
    );
    let p = doc.data().features.last().unwrap().id;
    let out = outputs(&mut doc, &k, p);
    let [mark] = marks(&out)[..] else {
        panic!("{:?}", marks(&out));
    };
    assert!((mark.start[0] - 15.0).abs() < 1e-6, "{mark:?}");
    assert!((mark.length - 6.0).abs() < 1e-9, "{mark:?}");
}

/// 30×20×10 の板の上に 4×4×5 の出っ張りを足し、その上の面を 2 mm 上げる。出っ張りとオフセットの番号。
fn raised_boss(k: &TestKernel) -> (Document, FeatureId, FeatureId) {
    let mut b = kmb_samples::sample::DocBuilder::new();
    let s = rect_sketch(&mut b, kmb_sketch::SketchPlane::Xy, 0.0, 0.0, 30.0, 20.0);
    let plate = b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(s),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    let s = rect_sketch(&mut b, kmb_sketch::SketchPlane::Xy, 2.0, 2.0, 4.0, 4.0);
    let boss = b.feature(
        EXTRUDE,
        "出っ張り",
        Extrude {
            profile: Some(s),
            distance: "15 mm".into(),
            operation: Operation::Join,
            target: Some(plate),
            ..Default::default()
        },
    );
    let mut doc = b.finish("面のオフセット");
    let h = body(&outputs(&mut doc, k, boss));
    let top = k
        .faces(h)
        .unwrap()
        .into_iter()
        .find(|f| {
            f.planar
                .is_some_and(|p| p.normal[2] > 0.99 && (p.point[2] - 15.0).abs() < 1e-6)
        })
        .expect("出っ張りの上の面")
        .name;
    let offset = insert(
        &mut doc,
        kmb_cad_modify::OFFSET_FACES,
        json!({"faces": [{"kind": "face", "feature": boss.0, "face": top}], "distance": "2 mm"}),
    );
    (doc, boss, offset)
}

#[test]
fn a_face_offset_is_mirrored_onto_the_same_face_or_reported() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は面のオフセットに対応していない");
    }
    // 板 6000 + 出っ張り 4×4×5 = 80 + 上げた 4×4×2 = 32
    let (mut doc, boss, offset) = raised_boss(&k);
    let m = mirror(&mut doc, &[boss, offset]);
    let out = outputs(&mut doc, &k, m);
    let text = format!("{out:?}");
    assert!(!text.contains("写せません"), "{text}");
    let v = k.volume(body(&out)).unwrap();
    assert!(close(v, 6000.0 + 2.0 * (80.0 + 32.0), 1e-6), "{v}");
    // 面のオフセットだけを写すと、写した位置に出っ張りが無いので、別の面を動かさずに知らせる
    let (mut doc, _, offset) = raised_boss(&k);
    let m = mirror(&mut doc, &[offset]);
    let out = outputs(&mut doc, &k, m);
    let text = format!("{out:?}");
    assert!(
        text.contains("面のオフセットを写せません(写した位置に同じ形の平らな面がありません"),
        "{text}"
    );
    let v = k.volume(body(&out)).unwrap();
    assert!(close(v, 6000.0 + 80.0 + 32.0, 1e-6), "{v}");
}
