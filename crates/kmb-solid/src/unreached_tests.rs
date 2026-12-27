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

/// 0〜10 の箱に、x と幅の組ごとの箱(奥行きと高さは 4、箱の側面の途中)を道具にまとめて効かせ、
/// 出た注意を全部返す。道具のボディの名前は「ボディ2」から。
fn many(operation: Operation, tools: &[(f64, f64)]) -> Vec<kmb_core::WarningMessage> {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let s = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 10.0, 10.0);
    let block = |s, d: &str| Extrude {
        profile: Some(s),
        distance: d.into(),
        ..Default::default()
    };
    let target = b.feature(EXTRUDE, "箱", block(s, "10 mm"));
    let mut ids = Vec::new();
    for (i, (x, w)) in tools.iter().enumerate() {
        let mut s = kmb_samples::sample::SketchBuilder::new(SketchPlane::Xy);
        let o = s.fixed_point(0.0, 0.0);
        let c = s.point_from(o, &format!("{x} mm"), "3 mm", [*x, 3.0]);
        s.rectangle(c, &format!("{w} mm"), "4 mm", [*x, 3.0, *w, 4.0]);
        let mut s = s.build();
        s.offset = Some("3 mm".into());
        let s = b.feature(kmb_sketch::SKETCH, "輪郭", s);
        ids.push(b.feature(EXTRUDE, &format!("道具{}", i + 1), block(s, "4 mm")));
    }
    let f = b.feature(
        BOOLEAN,
        "まとめて",
        BooleanFeature {
            target,
            tool: ids,
            operation,
            keep_tools: false,
        },
    );
    let mut doc = b.finish("まとめた道具");
    let report = doc.recompute(&registry(), &*k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(f) else {
        panic!("{:?}", report.feature(f));
    };
    kmb_core::warning_messages_of(outputs)
}

/// 確かめること: 道具を幾つも選んだ時、対象に届いていない道具だけを名前で知らせる。全部届いていれば
/// 出さない。先の道具がもう取り除いた・足した所に重なるだけの道具は、届いているとみなす。
#[test]
fn tools_that_miss_the_body_are_named_when_others_reach_it() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(側面がそろう道具)");
    }
    // (演算, 道具の x と幅, 名前が出る道具)
    let (hit, hit2, miss, miss2) = ((8.0, 6.0), (0.0, 2.0), (30.0, 5.0), (50.0, 5.0));
    for (op, tools, want) in [
        (Operation::Cut, vec![hit, miss, hit2], vec!["ボディ3"]),
        (
            Operation::Cut,
            vec![miss, hit, miss2],
            vec!["ボディ2", "ボディ4"],
        ),
        (Operation::Cut, vec![hit, hit2], vec![]),
        // 2 つ目は 1 つ目が削った所(と箱の外)だけに重なる
        (Operation::Cut, vec![hit, (9.0, 3.0)], vec![]),
        (
            Operation::Join,
            vec![hit, miss, (9.0, 7.0)],
            vec!["ボディ3"],
        ),
        (Operation::Join, vec![hit, (9.0, 7.0)], vec![]),
        // 箱の中に収まる道具は、形を変えない
        (Operation::Join, vec![hit, (2.0, 3.0)], vec!["ボディ3"]),
        // 2 つ目は箱の外で 1 つ目の中に収まる
        (Operation::Join, vec![hit, (11.0, 2.0)], vec![]),
        // 1 つ目は離れているが、2 つ目を通してつながる
        (Operation::Join, vec![(13.0, 6.0), hit], vec![]),
        // 離れた道具どうしがつながっていても、どちらも箱には届いていない
        (
            Operation::Join,
            vec![miss, hit, (32.0, 6.0)],
            vec!["ボディ2", "ボディ4"],
        ),
    ] {
        let what = format!("{op:?} {tools:?}");
        let got = many(op, &tools);
        let names: Vec<&str> = got
            .iter()
            .filter(|m| m.id == "feature-boolean-tools-unreached-warning")
            .flat_map(|m| match &m.args["names"] {
                kmb_core::WarningArg::Text(t) => t.split('・'),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(names, want, "{what}: {got:?}");
        assert_eq!(got.len(), usize::from(!want.is_empty()), "{what}: {got:?}");
    }
    // 全部外れて形が変わらない時は、道具が 1 つの時と同じ注意だけ
    let got = many(Operation::Cut, &[miss, miss2]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].id, "feature-boolean-unreached-warning");
}
