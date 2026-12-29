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

/// 押し出し・回転の一部だけが届かない時の注意(訳の鍵 `id`)の、(全部の数, 届いていない数)。注意が
/// 無ければ `None`。ほかの注意があれば、その訳の鍵で落とす。
fn missed_lumps(b: DocBuilder, f: FeatureId, id: &str, what: &str) -> Option<(f64, f64)> {
    let k = TestKernel::new();
    let mut doc = b.finish("まとめた押し出し");
    let report = doc.recompute(&registry(), &*k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(f) else {
        panic!("{what}: {:?}", report.feature(f));
    };
    let got = kmb_core::warning_messages_of(outputs);
    let [m] = &got[..] else {
        assert!(got.is_empty(), "{what}: {got:?}");
        return None;
    };
    // 全部外れた時は、1 つの時と同じ注意
    if m.id == "feature-boolean-unreached-warning" {
        return Some((0.0, 0.0));
    }
    assert_eq!(m.id, id, "{what}");
    let n = |key: &str| match &m.args[key] {
        kmb_core::WarningArg::Number(n) => *n,
        other => panic!("{other:?}"),
    };
    Some((n("total"), n("missed")))
}

/// 幅 100・奥行き 10・高さ 10 の箱。
fn long_box(b: &mut DocBuilder) -> FeatureId {
    let s = rect_sketch(b, SketchPlane::Xy, 0.0, 0.0, 100.0, 10.0);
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

/// 高さ `z` の平面に、x と幅の組ごとの物を描いたスケッチ。奥行き 3〜7 の四角か、`wall` ならその線。
fn row(b: &mut DocBuilder, z: f64, xs: &[(f64, f64)], wall: bool) -> FeatureId {
    let mut s = kmb_samples::sample::SketchBuilder::new(SketchPlane::Xy);
    for (x, w) in xs {
        let ps =
            [[*x, 3.0], [x + w, 3.0], [x + w, 7.0], [*x, 7.0]].map(|p| s.fixed_point(p[0], p[1]));
        if wall {
            s.line(ps[0], ps[1]);
        } else {
            for i in 0..4 {
                s.line(ps[i], ps[(i + 1) % 4]);
            }
        }
    }
    let mut s = s.build();
    s.offset = Some(format!("{z} mm"));
    b.feature(kmb_sketch::SKETCH, "並び", s)
}

/// 機能 `id` の形の、上を向いた平らな面。
fn top_faces(b: DocBuilder, id: FeatureId) -> Vec<kmb_core::Ref> {
    crate::shell_wall_tests::faces_of(&mut b.finish("柱"), id, &TestKernel::new())
        .into_iter()
        .filter(|f| f.planar.is_some_and(|p| p.normal[2] > 0.9))
        .map(|f| kmb_core::Ref::Face {
            feature: id,
            face: f.name,
        })
        .collect()
}

const SOME_EXTRUDED: &str = "feature-extrude-some-unreached-warning";
const SOME_REVOLVED: &str = "feature-revolve-some-unreached-warning";

const HIT: (f64, f64) = (10.0, 5.0);
const HIT2: (f64, f64) = (40.0, 5.0);
const EDGE: (f64, f64) = (97.0, 40.0);
const MISS: (f64, f64) = (150.0, 5.0);
const MISS2: (f64, f64) = (170.0, 5.0);
/// 全部外れた時([`missed_lumps`])
const ALL: Option<(f64, f64)> = Some((0.0, 0.0));

/// 確かめること: 1 つの押し出しが幾つもの塊に分かれる時、対象に届いていない塊の数を知らせる。
/// 全部届いていれば出さず、全部外れれば塊が 1 つの時と同じ注意だけを出す。スケッチの領域・薄い壁・
/// ほかのボディの平らな面のどれでも同じ。
#[test]
fn an_extrusion_tells_how_many_of_its_lumps_miss_the_body() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は離れた塊をまとめた道具のブーリアンに失敗する");
    }
    for (op, xs, want) in [
        (Operation::Cut, vec![HIT, MISS, HIT2], Some((3.0, 1.0))),
        (Operation::Cut, vec![MISS, EDGE, MISS2], Some((3.0, 2.0))),
        (Operation::Cut, vec![HIT, EDGE, HIT2], None),
        (Operation::Cut, vec![MISS, MISS2], ALL),
        (Operation::Join, vec![HIT, HIT2, EDGE], None),
        (Operation::Join, vec![HIT, MISS, HIT2], Some((3.0, 1.0))),
    ] {
        for wall in [false, true] {
            let what = format!("{op:?} {xs:?} 壁 {wall}");
            let mut b = DocBuilder::new();
            let target = long_box(&mut b);
            let s = row(&mut b, 5.0, &xs, wall);
            let f = b.feature(
                EXTRUDE,
                "まとめて",
                Extrude {
                    profile: Some(s),
                    distance: "20 mm".into(),
                    thin: if wall { Thin::Center } else { Thin::None },
                    operation: op,
                    target: Some(target),
                    ..Default::default()
                },
            );
            assert_eq!(missed_lumps(b, f, SOME_EXTRUDED, &what), want, "{what}");
        }
        // 箱の下に並べた柱の上の面を、箱の中まで伸ばす
        let what = format!("{op:?} {xs:?} 面");
        let with_posts = || {
            let mut b = DocBuilder::new();
            let target = long_box(&mut b);
            let s = row(&mut b, -8.0, &xs, false);
            let posts = b.feature(
                EXTRUDE,
                "柱",
                Extrude {
                    profile: Some(s),
                    distance: "4 mm".into(),
                    ..Default::default()
                },
            );
            (b, target, posts)
        };
        let (b, _, posts) = with_posts();
        let faces = top_faces(b, posts);
        assert_eq!(faces.len(), xs.len(), "{what}");
        let (mut b, target, _) = with_posts();
        let f = b.feature(
            EXTRUDE,
            "面をまとめて",
            Extrude {
                source: Source::Faces,
                faces,
                distance: "9 mm".into(),
                operation: op,
                target: Some(target),
                ..Default::default()
            },
        );
        assert_eq!(missed_lumps(b, f, SOME_EXTRUDED, &what), want, "{what}");
    }
}

/// 確かめること: 縁が曲線の面(楕円)は、縁の曲線のまま押し出した面ごとに数える。
#[test]
fn faces_with_curved_rims_are_counted_one_by_one() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は縁が曲線の面を押し出した道具のブーリアンに失敗する");
    }
    for (xs, want) in [
        ([20.0, 150.0], Some((2.0, 1.0))),
        ([20.0, 98.0], None),
        ([150.0, 170.0], ALL),
    ] {
        let with_posts = || {
            let mut b = DocBuilder::new();
            let target = long_box(&mut b);
            let mut s = kmb_samples::sample::SketchBuilder::new(SketchPlane::Xy).build();
            for x in xs {
                s.add_ellipse((None, [x, 5.0]), (None, [x + 4.0, 5.0]), [x, 7.0])
                    .unwrap();
            }
            s.offset = Some("-8 mm".into());
            let s = b.feature(kmb_sketch::SKETCH, "楕円", s);
            let posts = b.feature(
                EXTRUDE,
                "柱",
                Extrude {
                    profile: Some(s),
                    distance: "4 mm".into(),
                    ..Default::default()
                },
            );
            (b, target, posts)
        };
        let (b, _, posts) = with_posts();
        let faces = top_faces(b, posts);
        assert_eq!(faces.len(), 2);
        let (mut b, target, _) = with_posts();
        let f = b.feature(
            EXTRUDE,
            "面をまとめて",
            Extrude {
                source: Source::Faces,
                faces,
                distance: "9 mm".into(),
                operation: Operation::Cut,
                target: Some(target),
                ..Default::default()
            },
        );
        assert_eq!(
            missed_lumps(b, f, SOME_EXTRUDED, &format!("{xs:?}")),
            want,
            "{xs:?}"
        );
    }
}

/// 確かめること: 1 つの回転が幾つもの塊に分かれる時も、対象に届いていない塊の数を知らせる。全部
/// 届いていれば出さず、全部外れれば塊が 1 つの時と同じ注意だけを出す。スケッチの領域と、ほかの
/// ボディの平らな面のどちらでも、一周でも途中まででも同じ。
#[test]
fn a_revolution_tells_how_many_of_its_lumps_miss_the_body() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は離れた塊をまとめた道具のブーリアンに失敗する");
    }
    for (op, xs, want) in [
        (Operation::Cut, vec![HIT, MISS, HIT2], Some((3.0, 1.0))),
        (Operation::Cut, vec![MISS, EDGE, MISS2], Some((3.0, 2.0))),
        (Operation::Cut, vec![HIT, EDGE, HIT2], None),
        (Operation::Cut, vec![MISS, MISS2], ALL),
        (Operation::Join, vec![HIT, HIT2, EDGE], None),
        (Operation::Join, vec![HIT, MISS, HIT2], Some((3.0, 1.0))),
        // 離れた塊のまま入った注意(文だけの注意)に、数の注意を重ねない
        (Operation::Join, vec![MISS, MISS2], None),
    ] {
        // 箱の下の面の高さに描いた四角(か、そこで終わる柱の上の面)を、箱の下の辺に沿う X 軸で回す
        for (faces, angle) in [(false, "360 deg"), (false, "200 deg"), (true, "360 deg")] {
            let what = format!("{op:?} {xs:?} 面 {faces} {angle}");
            let start = || {
                let mut b = DocBuilder::new();
                let target = long_box(&mut b);
                let s = row(&mut b, if faces { -4.0 } else { 0.0 }, &xs, false);
                let posts = faces.then(|| {
                    b.feature(
                        EXTRUDE,
                        "柱",
                        Extrude {
                            profile: Some(s),
                            distance: "4 mm".into(),
                            ..Default::default()
                        },
                    )
                });
                (b, target, s, posts)
            };
            let picked = match start() {
                (b, _, _, Some(posts)) => top_faces(b, posts),
                _ => vec![],
            };
            assert_eq!(picked.len(), if faces { xs.len() } else { 0 }, "{what}");
            let (mut b, target, s, _) = start();
            let f = b.feature(
                REVOLVE,
                "まとめて",
                Revolve {
                    profile: (!faces).then_some(s),
                    source: if faces {
                        kmb_cad_revolve::Source::Faces
                    } else {
                        kmb_cad_revolve::Source::Sketch
                    },
                    faces: picked,
                    axis: Axis::OriginX,
                    angle: angle.into(),
                    operation: op,
                    target: Some(target),
                    ..Default::default()
                },
            );
            assert_eq!(missed_lumps(b, f, SOME_REVOLVED, &what), want, "{what}");
        }
    }
}
