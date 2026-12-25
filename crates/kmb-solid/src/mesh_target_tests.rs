//! 読み込んだ網のボディ(STL)が混じった設計での、結合・切り取りの相手。
//! 確かめること: 相手を自動で決める所(押し出しの操作・機能を足す時の欄)は網を外して立体を選び、
//! 網しか無ければ相手は無し。自分で網を選べば、網の名前を全部出して断る。

use super::mesh_import_tests::{dir, import, stl};
use super::tests::rect_sketch;
use super::*;
use kmb_core::{
    Context, Document, Edit, Extension, FeatureEntry, FeatureId, FeatureStatus, Kernel, Op,
    Outcome, Transaction,
};
use kmb_samples::sample::DocBuilder;
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::sync::Arc;

/// 高さ 5 の立体 `solids` 個(x を 40 ずつ離す)と、切り取る四角のスケッチと、最後に読み込んだ
/// 網のボディ 2 つの文書。(文書, 立体, スケッチ, 網)
fn design(
    k: &Arc<dyn Kernel>,
    solids: usize,
) -> (Document, Vec<FeatureId>, FeatureId, [FeatureId; 2]) {
    let mut b = DocBuilder::new();
    let mut made = Vec::new();
    for i in 0..solids {
        let s = rect_sketch(&mut b, SketchPlane::Xy, 40.0 * i as f64, 0.0, 30.0, 20.0);
        made.push(b.feature(
            EXTRUDE,
            "立体",
            Extrude {
                profile: Some(s),
                distance: "5 mm".into(),
                ..Default::default()
            },
        ));
    }
    let x = 40.0 * solids.saturating_sub(1) as f64;
    let sketch = rect_sketch(&mut b, SketchPlane::Xy, x + 5.0, 5.0, 10.0, 10.0);
    let mut doc = b.finish("網が混じった設計");
    let folder = dir(&format!(
        "target-{solids}-{:?}",
        std::thread::current().id()
    ));
    let mut meshes = Vec::new();
    for name in ["参考", "台"] {
        let path = folder.join(format!("{name}.stl"));
        stl(&path, false);
        meshes.extend(import(&mut doc, k, &path, json!({})));
    }
    std::fs::remove_dir_all(folder).unwrap();
    (doc, made, sketch, meshes.try_into().unwrap())
}

/// 機能を最後に足して計算し直し、その機能の状態を返す。
fn add<T: serde::Serialize>(
    k: &Arc<dyn Kernel>,
    doc: &mut Document,
    type_id: &str,
    data: T,
) -> FeatureStatus {
    let id = doc.alloc_feature_id();
    doc.apply(Transaction::new(
        "足す",
        vec![Op::InsertFeature {
            index: None,
            entry: FeatureEntry {
                id,
                type_id: type_id.into(),
                name: "足した機能".into(),
                data: serde_json::to_value(data).unwrap(),
                suppressed: false,
                pin_bodies: false,
            },
        }],
    ))
    .unwrap();
    let report = doc.recompute(&kmb_bundle::registry(), k.as_ref());
    report.feature(id).unwrap().clone()
}

/// スケッチを逆向きに 3 mm 押し出す操作が作る押し出し。
fn cut_action(k: &Arc<dyn Kernel>, doc: &mut Document, sketch: FeatureId) -> Extrude {
    let reg = kmb_bundle::registry();
    let report = doc.recompute(&reg, k.as_ref());
    let args = json!({ "distance": -3.0 });
    let cx = Context {
        selected: Some(sketch),
        args: &args,
        ..Context::new(doc.data(), &report, &reg, k)
    };
    let Some(Ok(Outcome::Change { edits, .. })) = ExtrudeCommands.run(EXTRUDE_SKETCH, &cx) else {
        panic!("押し出しを作れない")
    };
    let Edit::Insert { data, .. } = &edits[0] else {
        panic!("{edits:?}")
    };
    serde_json::from_value(data.clone()).unwrap()
}

fn message(status: FeatureStatus) -> String {
    match status {
        FeatureStatus::Error { message } => message,
        other => panic!("断らない: {other:?}"),
    }
}

#[test]
fn a_cut_without_a_target_skips_mesh_bodies() {
    let k = kmb_bundle::kernel();
    let (mut doc, solids, sketch, _) = design(&k, 1);
    let mut cut = cut_action(&k, &mut doc, sketch);
    assert_eq!(
        (cut.operation, cut.target),
        (Operation::Cut, Some(solids[0]))
    );
    // 立体の側へ向ければ、網があっても切れる
    cut.direction = Direction::Normal;
    let status = add(&k, &mut doc, EXTRUDE, cut);
    assert!(matches!(status, FeatureStatus::Ok { .. }), "{status:?}");
    // 網しか無ければ、相手は無し(新しいボディ)
    let (mut doc, _, sketch, _) = design(&k, 0);
    let only = cut_action(&k, &mut doc, sketch);
    assert_eq!((only.operation, only.target), (Operation::New, None));
}

#[test]
fn fields_filled_automatically_skip_mesh_bodies() {
    let k = kmb_bundle::kernel();
    let reg = kmb_bundle::registry();
    let (mut doc, solids, _, _) = design(&k, 2);
    let report = doc.recompute(&reg, k.as_ref());
    let cx = Context::new(doc.data(), &report, &reg, &k);
    let (data, _, auto) = reg
        .descriptor(BOOLEAN)
        .unwrap()
        .instantiate_with(&|slot| cx.candidates(slot), &[], &|_| false)
        .unwrap();
    let made: BooleanFeature = serde_json::from_value(data).unwrap();
    assert_eq!((made.target, made.tool), (solids[0], vec![solids[1]]));
    assert_eq!(auto, ["target", "tool"]);
}

#[test]
fn a_chosen_mesh_body_is_refused_by_name() {
    let k = kmb_bundle::kernel();
    let (mut doc, solids, sketch, meshes) = design(&k, 2);
    let cut = message(add(
        &k,
        &mut doc,
        EXTRUDE,
        Extrude {
            profile: Some(sketch),
            distance: "3 mm".into(),
            operation: Operation::Cut,
            target: Some(meshes[0]),
            ..Default::default()
        },
    ));
    assert!(cut.contains("ボディ「参考」は網のボディ"), "{cut}");
    assert!(cut.contains("選び直す"), "{cut}");
    let (mut doc, solids, _, meshes) = design(&k, 2);
    let both = message(add(
        &k,
        &mut doc,
        BOOLEAN,
        BooleanFeature {
            target: solids[0],
            tool: vec![meshes[0], solids[1], meshes[1]],
            operation: Operation::Join,
            keep_tools: false,
        },
    ));
    assert!(
        both.contains("ボディ「参考」とボディ「台」は網のボディ"),
        "{both}"
    );
}
