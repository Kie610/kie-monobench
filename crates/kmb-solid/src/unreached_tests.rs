//! 切り取り・結合が対象のボディに届かず形が変わらない時の注意(押し出し・回転・ブーリアン)。
//! 届いて形が変わる時は出さない。

use super::*;
use crate::tests::{TestKernel, assert_ok, rect_sketch, registry};
use kmb_core::{FeatureId, FeatureStatus};
use kmb_samples::sample::DocBuilder;
use kmb_sketch::SketchPlane;

/// 0〜10 の箱(高さ 10)を作り、`tool` で道具の機能を足して、その機能に注意が出たか。
fn warned(tool: impl FnOnce(&mut DocBuilder, FeatureId) -> FeatureId) -> bool {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let s = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 10.0, 10.0);
    let box_ = b.feature(
        EXTRUDE,
        "箱",
        Extrude {
            profile: Some(s),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    let f = tool(&mut b, box_);
    let mut doc = b.finish("届かない");
    let report = doc.recompute(&registry(), &*k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(f) else {
        panic!("{:?}", report.feature(f));
    };
    kmb_core::warnings_of(outputs)
        .iter()
        .any(|w| w.contains("届いていない"))
}

/// x から幅 `w`・奥行き `w` の四角を、高さ `h` で押し出して箱に効かせる。
fn extrude_on(
    x: f64,
    w: f64,
    h: f64,
    op: Operation,
) -> impl FnOnce(&mut DocBuilder, FeatureId) -> FeatureId {
    move |b, target| {
        let s = rect_sketch(b, SketchPlane::Xy, x, x.min(2.0), w, w);
        b.feature(
            EXTRUDE,
            "道具",
            Extrude {
                profile: Some(s),
                distance: format!("{h} mm"),
                operation: op,
                target: Some(target),
                ..Default::default()
            },
        )
    }
}

#[test]
fn an_extruded_cut_or_join_that_does_not_reach_the_body_warns() {
    assert!(
        warned(extrude_on(30.0, 5.0, 10.0, Operation::Cut)),
        "離れた切り取り"
    );
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(下の面がそろう道具)");
    }
    assert!(
        !warned(extrude_on(5.0, 10.0, 10.0, Operation::Cut)),
        "重なる切り取り"
    );
    // 箱の中に収まる結合は形を変えない
    assert!(
        warned(extrude_on(2.0, 5.0, 5.0, Operation::Join)),
        "中に収まる結合"
    );
    assert!(
        !warned(extrude_on(5.0, 10.0, 12.0, Operation::Join)),
        "はみ出す結合"
    );
}

#[test]
fn a_revolved_cut_that_does_not_reach_the_body_warns() {
    // 高さ 3 の四角をスケッチの X 軸で回す(x 30〜34 の円柱)
    let revolve_cut = |b: &mut DocBuilder, target| {
        let s = rect_sketch(b, SketchPlane::Xy, 30.0, 0.0, 4.0, 3.0);
        b.feature(
            REVOLVE,
            "回転",
            Revolve {
                profile: Some(s),
                axis: Axis::SketchX,
                angle: "360 deg".into(),
                operation: Operation::Cut,
                target: Some(target),
                ..Default::default()
            },
        )
    };
    assert!(warned(revolve_cut));
}

/// 箱に、x から幅 10 の箱をブーリアンで切り取る。
fn boolean_cut(x: f64) -> impl FnOnce(&mut DocBuilder, FeatureId) -> FeatureId {
    move |b, target| {
        let s = rect_sketch(b, SketchPlane::Xy, x, 0.0, 10.0, 10.0);
        let t = b.feature(
            EXTRUDE,
            "道具",
            Extrude {
                profile: Some(s),
                distance: "10 mm".into(),
                ..Default::default()
            },
        );
        b.feature(
            BOOLEAN,
            "切り取り",
            BooleanFeature {
                target,
                tool: vec![t],
                operation: Operation::Cut,
                keep_tools: false,
            },
        )
    }
}

#[test]
fn a_boolean_cut_that_does_not_reach_the_body_warns() {
    assert!(warned(boolean_cut(30.0)), "離れた切り取り");
    if TestKernel::new().is_truck() {
        kmb_contract::skip!(
            "truck は同じ平面で接する形のブーリアンに失敗する(上下の面がそろう道具)"
        );
    }
    assert!(!warned(boolean_cut(5.0)), "重なる切り取り");
    assert!(warned(boolean_cut(10.0)), "面で触れるだけの切り取り");
}
