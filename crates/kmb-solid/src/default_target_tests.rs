//! 相手を指さずにスケッチを押し出した時の既定の相手(`kmb_cad::default_body`)。
//! 確かめること: 目で隠したボディは既定の相手にしない、全部隠せば新しいボディ、アクティブな部品の
//! ボディを先に選ぶ、面を共有する 2 つのボディの面のスケッチはアクティブな部品のボディに付ける。

use super::*;
use kmb_core::{
    Component, Context, Document, Edit, Extension, FeatureId, Kernel, Op, Outcome, Registry,
    Transaction,
};
use kmb_interchange::visibility::Visibility;
use kmb_kernel_smlib::SmlibKernel;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use std::sync::Arc;

fn registry() -> Registry {
    let mut r = Registry::new();
    kmb_sketch::register(&mut r);
    register(&mut r);
    r
}

/// x 0〜30・y 0〜20 の長方形を、高さ `z` から 5 mm 押し出した新しいボディ。
fn block(b: &mut DocBuilder, name: &str, z: f64) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(0.0, 0.0);
    s.rectangle(o, "30 mm", "20 mm", [0.0, 0.0, 30.0, 20.0]);
    let sk = b.feature(kmb_sketch::SKETCH, &format!("{name}の形"), s.build());
    b.feature(
        EXTRUDE,
        name,
        Extrude {
            profile: Some(sk),
            distance: "5 mm".into(),
            start: if z == 0.0 {
                Start::Profile
            } else {
                Start::Offset
            },
            start_offset: (z != 0.0).then(|| format!("{z} mm")),
            operation: Operation::New,
            ..Default::default()
        },
    )
}

/// 原点の平面(XY)の 10 × 10 の四角のスケッチ。
fn square(b: &mut DocBuilder, plane: SketchPlane) -> FeatureId {
    let mut s = SketchBuilder::new(plane);
    let o = s.fixed_point(5.0, 5.0);
    s.rectangle(o, "10 mm", "10 mm", [5.0, 5.0, 15.0, 15.0]);
    b.feature(kmb_sketch::SKETCH, "四角", s.build())
}

/// 目を閉じる。
fn hide(doc: &mut Document, ids: &[FeatureId]) {
    let v = Visibility {
        hidden: ids.iter().copied().collect(),
        ..Visibility::default()
    };
    let op = doc.data().section_op(&v).unwrap();
    doc.apply(Transaction::new("隠す", vec![op])).unwrap();
}

/// 部品 `bodies` を作り、その番号を返す。
fn part(doc: &mut Document, bodies: &[FeatureId]) -> u64 {
    let id = doc.alloc_group_id();
    doc.apply(Transaction::new(
        "部品",
        vec![Op::SetComponents {
            components: vec![Component {
                id,
                name: "部品".into(),
                parent: None,
                bodies: bodies.to_vec(),
            }],
        }],
    ))
    .unwrap();
    id
}

/// 文書は同じカーネル `k` で計算し直す(形の番号はカーネルごと)。
/// スケッチ `sketch` を距離 `distance` で押し出す操作を、相手を指さずに実行した時の (演算, 相手)。
/// あわせて、高さの手順の色(新規か、結合と切り取りか)が同じ決め方になっているかを確かめる。
fn run(
    k: &Arc<dyn Kernel>,
    doc: &mut Document,
    sketch: FeatureId,
    distance: f64,
    active: Option<u64>,
) -> (Operation, Option<FeatureId>) {
    let reg = registry();
    let report = doc.recompute(&reg, k.as_ref());
    let args = serde_json::json!({ "distance": distance });
    let cx = Context {
        selected: Some(sketch),
        args: &args,
        active_component: active,
        ..Context::new(doc.data(), &report, &reg, k)
    };
    let Some(Ok(Outcome::Change { edits, .. })) = ExtrudeCommands.run(EXTRUDE_SKETCH, &cx) else {
        panic!("押し出しを作れない")
    };
    let Edit::Insert { data, .. } = &edits[0] else {
        panic!("{edits:?}")
    };
    let e: Extrude = serde_json::from_value(data.clone()).unwrap();
    let ops = ExtrudeCommands
        .handles(EXTRUDE_SKETCH, &cx)
        .unwrap()
        .into_iter()
        .find(|h| h.key == "distance")
        .and_then(|h| h.ops)
        .unwrap();
    assert_eq!(
        ops[0] == kmb_core::ToolOp::New,
        e.target.is_none(),
        "手順の色と作る物が違う"
    );
    (e.operation, e.target)
}

#[test]
fn a_hidden_body_is_not_the_default_target() {
    let k: Arc<dyn Kernel> = Arc::new(SmlibKernel::new());
    let mut b = DocBuilder::new();
    let a = block(&mut b, "A", 0.0);
    let last = block(&mut b, "B", 10.0);
    let s = square(&mut b, SketchPlane::Xy);
    let mut doc = b.finish("隠したボディ");
    // 目を開けていれば最後のボディ
    assert_eq!(
        run(&k, &mut doc, s, -3.0, None),
        (Operation::Cut, Some(last))
    );
    // 最後のボディの目を閉じれば、見えている A を切り取る
    hide(&mut doc, &[last]);
    assert_eq!(run(&k, &mut doc, s, -3.0, None), (Operation::Cut, Some(a)));
    // 全部隠せば相手は無し(隠したボディを切り取りに替えない)
    hide(&mut doc, &[a, last]);
    assert_eq!(run(&k, &mut doc, s, -3.0, None), (Operation::New, None));
}

#[test]
fn the_sketched_face_body_is_used_even_when_hidden() {
    let k: Arc<dyn Kernel> = Arc::new(SmlibKernel::new());
    let mut b = DocBuilder::new();
    let a = block(&mut b, "A", 0.0);
    let _last = block(&mut b, "B", 10.0);
    let s = square(
        &mut b,
        SketchPlane::Face {
            feature: a,
            face: format!("f{}:end", a.0),
            origin: Default::default(),
        },
    );
    let mut doc = b.finish("面のスケッチ");
    hide(&mut doc, &[a]);
    assert_eq!(run(&k, &mut doc, s, 2.0, None), (Operation::Join, Some(a)));
}

#[test]
fn the_working_part_body_comes_first() {
    let k: Arc<dyn Kernel> = Arc::new(SmlibKernel::new());
    let mut b = DocBuilder::new();
    let a = block(&mut b, "A", 0.0);
    let last = block(&mut b, "B", 10.0);
    let s = square(&mut b, SketchPlane::Xy);
    let mut doc = b.finish("アクティブな部品");
    let p = part(&mut doc, &[a]);
    assert_eq!(
        run(&k, &mut doc, s, 2.0, None),
        (Operation::Join, Some(last))
    );
    assert_eq!(
        run(&k, &mut doc, s, 2.0, Some(p)),
        (Operation::Join, Some(a))
    );
    // アクティブな部品のボディを全部隠せば、ほかの見えているボディ
    hide(&mut doc, &[a]);
    assert_eq!(
        run(&k, &mut doc, s, 2.0, Some(p)),
        (Operation::Join, Some(last))
    );
}

#[test]
fn a_sketch_on_a_shared_face_goes_to_the_working_part_body() {
    // A の上面(z = 5)と B の下面が重なる。スケッチは A の上面に置く
    let k: Arc<dyn Kernel> = Arc::new(SmlibKernel::new());
    let mut b = DocBuilder::new();
    let a = block(&mut b, "A", 0.0);
    let top = block(&mut b, "B", 5.0);
    let s = square(
        &mut b,
        SketchPlane::Face {
            feature: a,
            face: format!("f{}:end", a.0),
            origin: Default::default(),
        },
    );
    let mut doc = b.finish("面を共有する");
    // アクティブな部品が無ければ、スケッチを置いた面のボディ
    assert_eq!(run(&k, &mut doc, s, 2.0, None), (Operation::Join, Some(a)));
    // B がアクティブな部品に入っていれば、B に付ける
    let p = part(&mut doc, &[top]);
    assert_eq!(
        run(&k, &mut doc, s, 2.0, Some(p)),
        (Operation::Join, Some(top))
    );
    // A がアクティブな部品なら A のまま
    let q = part(&mut doc, &[a]);
    assert_eq!(
        run(&k, &mut doc, s, 2.0, Some(q)),
        (Operation::Join, Some(a))
    );
}
