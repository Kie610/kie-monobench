//! フィレット・面取りの辺が、別のボディの辺と一緒に選んだ時と、前の段でほかのボディをミラー・
//! パターンした時に、黙って外れたり別の辺に付いたりしない。

use crate::tests::{TestKernel, assert_ok, close, rect_sketch, registry};
use crate::*;
use kmb_core::{Document, Edit, FeatureId, FeatureStatus, ShapeHandle, Value};
use kmb_samples::sample::DocBuilder;
use kmb_sketch::SketchPlane;
use serde_json::json;

/// (x, y) から 10 × 10 × 10 の箱。
fn block(b: &mut DocBuilder, x: f64, y: f64) -> FeatureId {
    let s = rect_sketch(b, SketchPlane::Xy, x, y, 10.0, 10.0);
    b.feature(
        EXTRUDE,
        "箱",
        Extrude {
            profile: Some(s),
            distance: "10 mm".into(),
            ..Default::default()
        },
    )
}

/// 機能を、タイムラインの `at` 番目の前(`None` なら最後)に足す。
fn insert(doc: &mut Document, at: Option<usize>, kind: &str, data: serde_json::Value) -> FeatureId {
    let mut edits = vec![];
    if at.is_some() {
        edits.push(Edit::SetRollback { rollback: at });
    }
    edits.push(Edit::Insert {
        type_id: kind.into(),
        name: "試験".into(),
        data,
    });
    if at.is_some() {
        edits.push(Edit::SetRollback { rollback: None });
    }
    let ids = doc.apply_edits("機能", edits).unwrap();
    ids[0]
}

fn status(report: &kmb_core::RecomputeReport, id: FeatureId) -> &FeatureStatus {
    report.feature(id).expect("機能の結果")
}

fn shape(report: &kmb_core::RecomputeReport, id: FeatureId) -> ShapeHandle {
    match status(report, id) {
        FeatureStatus::Ok { outputs, .. } => match outputs["body"] {
            Value::Shape(h) => h,
            ref v => panic!("{id}: ボディでない {v:?}"),
        },
        other => panic!("{id}: {other:?}"),
    }
}

/// ボディの縦の辺(両側が側面)の面の名前の組。並びは名前の順。
fn vertical(k: &dyn kmb_core::Kernel, h: ShapeHandle) -> Vec<[String; 2]> {
    let mut v: Vec<[String; 2]> = k
        .edges(h)
        .unwrap()
        .into_iter()
        .filter(|e| e.faces.iter().all(|f| f.contains(":side:")))
        .map(|e| e.faces)
        .collect();
    v.sort();
    v
}

fn edge(feature: FeatureId, faces: &[String; 2]) -> serde_json::Value {
    json!({"kind": "edge", "feature": feature.0, "faces": faces})
}

fn rows(target: FeatureId, key: &str, edges: Vec<serde_json::Value>) -> serde_json::Value {
    json!({"target": target.0, "rows": [{"edges": edges, key: "2 mm"}]})
}

/// 外形の箱が同じか(カーネルの計算の誤差の分だけ許す)。
fn near(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|i| (a.0[i] - b.0[i]).abs() < 1e-6 && (a.1[i] - b.1[i]).abs() < 1e-6)
}

fn volume(k: &dyn kmb_core::Kernel, report: &kmb_core::RecomputeReport, id: FeatureId) -> f64 {
    k.mass(shape(report, id)).unwrap().volume
}

/// 2 つの箱 A・B の辺を、A を対象にしたフィレット・面取りで一緒に選ぶ。B の辺は A に無いので、
/// 「参照が切れた」でなく、別のボディの辺だと B の辺の面の名前を挙げて断る。
#[test]
fn edges_of_another_body_are_refused_by_name() {
    let k = TestKernel::new();
    let reg = registry();
    for (kind, key) in [(FILLET, "radius"), (CHAMFER, "distance")] {
        let mut b = DocBuilder::new();
        let a = block(&mut b, 0.0, 0.0);
        let other = block(&mut b, 50.0, 0.0);
        let mut doc = b.finish("2 つの箱");
        let report = doc.recompute(&reg, &*k);
        assert_ok(&report);
        let ea = vertical(&*k, shape(&report, a));
        let eb = vertical(&*k, shape(&report, other));
        let f = insert(
            &mut doc,
            None,
            kind,
            rows(a, key, vec![edge(a, &ea[0]), edge(other, &eb[0])]),
        );
        let report = doc.recompute(&reg, &*k);
        let FeatureStatus::Error { message, .. } = status(&report, f) else {
            panic!("{kind}: 別のボディの辺を断らない {:?}", status(&report, f));
        };
        assert!(
            message.contains("別のボディ") && message.contains(&eb[0][0]),
            "{kind}: {message}"
        );
    }
}

/// 箱を写して動かすと、写しは元と同じ面の名前を持つ。元を対象にしたフィレットで写しの辺も選ぶと、
/// 前は写しの辺の名前で元の同じ名前の辺を丸め、写しは丸めないまま黙って通っていた。別のボディの
/// 辺だと断る(元の辺だけなら丸める)。
#[test]
fn an_edge_of_a_moved_copy_is_not_rounded_on_the_original() {
    let k = TestKernel::new();
    let reg = registry();
    let mut b = DocBuilder::new();
    let a = block(&mut b, 0.0, 0.0);
    let copy = b.feature(
        kmb_cad_modify::MOVE,
        "写して動かす",
        json!({"body": a.0, "x": "50 mm", "copy": true}),
    );
    let mut doc = b.finish("写した箱");
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let ea = vertical(&*k, shape(&report, a));
    let ec = vertical(&*k, shape(&report, copy));
    assert_eq!(ea, ec, "写しは元と同じ面の名前");
    let f = insert(
        &mut doc,
        None,
        FILLET,
        rows(a, "radius", vec![edge(a, &ea[0]), edge(copy, &ec[2])]),
    );
    let report = doc.recompute(&reg, &*k);
    let FeatureStatus::Error { message, .. } = status(&report, f) else {
        panic!("写しの辺を元で丸めた: 体積 {}", volume(&*k, &report, f));
    };
    assert!(message.contains("別のボディ"), "{message}");

    // 元の辺だけなら丸める(辺 1 本の分だけ減る)
    let mut data = doc.data().feature(f).unwrap().data.clone();
    data["rows"][0]["edges"] = json!([edge(a, &ea[0])]);
    doc.apply(crate::modify_tests::set(f, data)).unwrap();
    let report = doc.recompute(&reg, &*k);
    let cut = 1000.0 - volume(&*k, &report, f);
    let want = 4.0 * (1.0 - std::f64::consts::PI / 4.0) * 10.0;
    assert!(close(cut, want, 5e-2), "{cut} は {want} のはず");
}

/// 箱 A の縦の辺 4 本を丸めた後、その前の段で関係ない箱 C をパターン・ミラーする(足す・個数を変える・
/// 写しを別のボディにする)。A のフィレットは同じ辺を丸めたまま(体積と外形が変わらない)。
#[test]
fn a_pattern_or_mirror_of_another_body_before_the_fillet_leaves_its_edges() {
    let k = TestKernel::new();
    let reg = registry();
    let mut b = DocBuilder::new();
    let a = block(&mut b, 0.0, 0.0);
    let c = block(&mut b, 20.0, 50.0);
    let mut doc = b.finish("箱と関係ない箱");
    let report = doc.recompute(&reg, &*k);
    let ea = vertical(&*k, shape(&report, a));
    let f = insert(
        &mut doc,
        None,
        FILLET,
        rows(a, "radius", ea.iter().map(|e| edge(a, e)).collect()),
    );
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let want = volume(&*k, &report, f);
    let bounds = k.bounds(shape(&report, f)).unwrap();
    let at = doc.data().features.iter().position(|e| e.id == f);
    let same = |doc: &mut Document, case: &str| {
        let report = doc.recompute(&reg, &*k);
        assert_ok(&report);
        let v = volume(&*k, &report, f);
        assert!(close(v, want, 1e-6), "{case}: 体積 {v} は {want} のはず");
        assert!(near(k.bounds(shape(&report, f)).unwrap(), bounds), "{case}");
    };
    // フィレットの前にパターンを足し、個数を変え、写しを別のボディにする
    let p = insert(
        &mut doc,
        at,
        LINEAR_PATTERN,
        json!({"kind": "bodies", "bodies": [c.0], "spacing": "15 mm", "count": "2"}),
    );
    same(&mut doc, "パターンを足した");
    for (count, separate) in [("4", false), ("3", true), ("5", true)] {
        let mut data = doc.data().feature(p).unwrap().data.clone();
        data["count"] = json!(count);
        data["separate"] = json!(separate);
        doc.apply(crate::modify_tests::set(p, data)).unwrap();
        same(&mut doc, &format!("個数 {count} 別のボディ {separate}"));
    }
    // フィレットの前にミラーも足す
    let at = doc.data().features.iter().position(|e| e.id == f);
    insert(
        &mut doc,
        at,
        MIRROR,
        json!({"kind": "bodies", "bodies": [c.0], "plane_ref": {"kind": "origin_zx"}, "separate": true}),
    );
    same(&mut doc, "ミラーを足した");
}

/// 2 つの箱 B・C を一緒にパターンし、写しを別のボディに分けて、C の写しのボディを丸める。後から
/// 個数を変えたり、別の箱 D をパターンに足したりしても、フィレットは C の写しの同じ辺を丸めたまま
/// (写しの通しの番号はボディをまたいで数えるのでずれるが、写しのボディは元のボディと位置で指す)。
#[test]
fn a_fillet_on_a_pattern_copy_stays_when_another_body_of_the_pattern_changes() {
    use kmb_cad_pattern::{MirrorCommands, PATTERN_COPY, SPLIT_COPIES};
    use kmb_core::{Context, Extension, Outcome};
    let k = TestKernel::new();
    let arc: std::sync::Arc<dyn kmb_core::Kernel> = match &k {
        TestKernel::Smlib(_) => std::sync::Arc::new(kmb_kernel_smlib::SmlibKernel::new()),
        TestKernel::Truck(_) => std::sync::Arc::new(kmb_kernel_truck::TruckKernel::new()),
    };
    let reg = registry();
    let mut b = DocBuilder::new();
    let bb = block(&mut b, 0.0, 0.0);
    let c = block(&mut b, 0.0, 50.0);
    let d = block(&mut b, 0.0, 100.0);
    let p = b.feature(
        LINEAR_PATTERN,
        "並び",
        json!({"kind": "bodies", "bodies": [bb.0, c.0], "spacing": "15 mm", "count": "2", "separate": true}),
    );
    let mut doc = b.finish("2 つの箱の並び");
    let report = doc.recompute(&reg, &*arc);
    assert_ok(&report);
    // 写し 2(C の写し)を、写しを分ける操作で別のボディにする
    let cx = Context {
        selected: Some(p),
        ..Context::new(doc.data(), &report, &reg, &arc)
    };
    let Some(Ok(Outcome::Change { label, edits })) = MirrorCommands.run(SPLIT_COPIES, &cx) else {
        panic!("写しを分けられない");
    };
    let cp = doc.apply_edits(&label, edits).unwrap()[0];
    assert_eq!(doc.data().feature(cp).unwrap().type_id, PATTERN_COPY);
    let report = doc.recompute(&reg, &*arc);
    assert_ok(&report);
    let ec = vertical(&*arc, shape(&report, cp));
    assert!(ec[0][0].starts_with(&format!("f{}:", c.0)), "{ec:?}");
    let f = insert(
        &mut doc,
        None,
        FILLET,
        rows(cp, "radius", ec.iter().map(|e| edge(cp, e)).collect()),
    );
    let report = doc.recompute(&reg, &*arc);
    assert_ok(&report);
    let want = volume(&*arc, &report, f);
    let bounds = arc.bounds(shape(&report, f)).unwrap();
    for (bodies, count) in [
        (vec![bb.0, c.0], "3"),
        (vec![bb.0, c.0, d.0], "3"),
        (vec![bb.0, c.0, d.0], "2"),
    ] {
        let mut data = doc.data().feature(p).unwrap().data.clone();
        data["bodies"] = json!(bodies);
        data["count"] = json!(count);
        doc.apply(crate::modify_tests::set(p, data)).unwrap();
        let report = doc.recompute(&reg, &*arc);
        let case = format!("{bodies:?} 個数 {count}");
        assert!(
            matches!(status(&report, f), FeatureStatus::Ok { .. }),
            "{case}: {:?}",
            status(&report, f)
        );
        let v = volume(&*arc, &report, f);
        assert!(close(v, want, 1e-6), "{case}: 体積 {v} は {want} のはず");
        assert!(
            near(arc.bounds(shape(&report, f)).unwrap(), bounds),
            "{case}"
        );
    }
    // 写しのボディは、元のボディと位置の番号で写しを指す
    let data = &doc.data().feature(cp).unwrap().data;
    assert_eq!(
        (&data["source"], &data["at"]),
        (&json!(c.0), &json!(1)),
        "{data}"
    );
}
