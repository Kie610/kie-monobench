//! 範囲「すべて」の結合が、押し出す先でボディの端ちょうどに止まる。

use super::tests::{TestKernel, close, extrude_with, final_mass, rect_sketch, registry};
use super::*;
use kmb_cad::Extent::{All, Distance};
use kmb_cad_extrude::BackExtent;
use kmb_core::{FeatureId, FeatureStatus};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;

/// 高さ `at` の XY 平面に、(x, 5) から 5×5 の輪郭を描く。
fn window(b: &mut DocBuilder, x: f64, at: f64) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(0.0, 0.0);
    let c = s.point_from(o, &format!("{x} mm"), "5 mm", [x, 5.0]);
    s.rectangle(c, "5 mm", "5 mm", [x, 5.0, 5.0, 5.0]);
    let mut s = s.build();
    s.offset = Some(format!("{at} mm"));
    b.feature(kmb_sketch::SKETCH, "輪郭", s)
}

/// 「すべて」で `target` に結合する押し出し。両方向の裏側は `extent2`(距離なら 2 mm)。
fn through(
    b: &mut DocBuilder,
    profile: FeatureId,
    direction: Direction,
    extent2: Option<BackExtent>,
    target: FeatureId,
) -> FeatureId {
    b.feature(
        EXTRUDE,
        "すべて",
        Extrude {
            profile: Some(profile),
            distance: "1 mm".into(),
            distance2: Some("2 mm".into()),
            direction,
            extent: All,
            extent2,
            operation: Operation::Join,
            target: Some(target),
            ..Default::default()
        },
    )
}

/// 20×20 で高さ `h` の台。
fn block(b: &mut DocBuilder, h: f64) -> FeatureId {
    let s = rect_sketch(b, SketchPlane::Xy, 0.0, 0.0, 20.0, 20.0);
    let d = format!("{h} mm");
    let new = Operation::New;
    extrude_with(b, "台", s, &d, Direction::Normal, None, Distance, new, None)
}

/// 平らな端: 台の縁をまたぐ輪郭(外へ 2 mm)を結合しても、先の面を越えない。高さは単精度の数に
/// 収まらない値も見る(網の頂点は単精度なので、網で止めると先の面とわずかにずれる)。
#[test]
fn joining_through_all_stops_at_the_flat_end() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する");
    }
    let two = Direction::TwoSides;
    let (by, all) = (Some(BackExtent::Distance), Some(BackExtent::All));
    for (h, at, direction, extent2, lo, hi) in [
        (10.0, 0.0, Direction::Normal, None, 0.0, 10.0),
        (37.3, 0.0, Direction::Normal, None, 0.0, 37.3),
        (37.3, 37.3, Direction::Reverse, None, 0.0, 37.3),
        (12.7, 4.0, Direction::Symmetric, None, 0.0, 12.7),
        (12.7, 4.0, two, all, 0.0, 12.7),
        (12.7, 4.0, two, by, 2.0, 12.7),
        // 先に伸びる所が無い表側は出さず、裏側の距離だけ
        (12.7, 12.7, two, by, 10.7, 12.7),
        (12.7, 12.7, two, all, 0.0, 12.7),
    ] {
        let what = format!("高さ {h} z {at} {direction:?} {extent2:?}");
        let mut b = DocBuilder::new();
        let t = block(&mut b, h);
        let s = window(&mut b, 17.0, at);
        through(&mut b, s, direction, extent2, t);
        let m = final_mass(&mut b.finish("平らな端"), &k);
        assert!(close(m.min[2], 0.0, 1e-9), "{what}: 下の端 {}", m.min[2]);
        assert!((m.max[2] - h).abs() < 1e-9, "{what}: 上の端 {}", m.max[2]);
        let v = 400.0 * h + 2.0 * 5.0 * (hi - lo);
        assert!(
            close(m.volume, v, 1e-6),
            "{what}: {} 正しくは {v}",
            m.volume
        );
    }
}

/// 段のある台: 低い段から押し出しても、ボディのいちばん先の面の高さで止まる。
#[test]
fn joining_through_all_from_a_lower_step_stops_at_the_highest_face() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する");
    }
    let mut b = DocBuilder::new();
    let t = block(&mut b, 5.0);
    let s = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 8.0, 20.0);
    let join = Operation::Join;
    let n = Direction::Normal;
    let t = extrude_with(&mut b, "段", s, "12.7 mm", n, None, Distance, join, Some(t));
    let s = window(&mut b, 12.0, 0.0);
    through(&mut b, s, n, None, t);
    let m = final_mass(&mut b.finish("段"), &k);
    assert!((m.max[2] - 12.7).abs() < 1e-9, "{}", m.max[2]);
    let v = 400.0 * 5.0 + (8.0 * 20.0 + 25.0) * 7.7;
    assert!(close(m.volume, v, 1e-6), "{} 正しくは {v}", m.volume);
}

/// 曲がった端: いちばん先の高さで平らに止まる。横に寝かせた半径 12.7 の円柱(軸は x 15 を通る Y の
/// 向き、上の端は z 12.7)と、同じ半径の球に、上の端を含む輪郭と含まない輪郭を結合する。
#[test]
fn joining_through_all_stops_flat_at_the_top_of_a_curved_end() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は曲がった面に接する形のブーリアンに失敗する");
    }
    let n = Direction::Normal;
    for ball in [false, true] {
        for x in [13.0, 24.0] {
            let what = format!("球 {ball} x {x}");
            let mut b = DocBuilder::new();
            let t = if ball {
                let mut s = SketchBuilder::new(SketchPlane::Xy);
                let [c, p, q] = [15.0, 27.7, 2.3].map(|x| s.fixed_point(x, 0.0));
                s.arc(c, p, q);
                s.line(q, p);
                let s = b.feature(kmb_sketch::SKETCH, "半円", s.build());
                b.feature(
                    REVOLVE,
                    "球",
                    Revolve {
                        profile: Some(s),
                        axis: Axis::SketchX,
                        angle: "360 deg".into(),
                        ..Default::default()
                    },
                )
            } else {
                let mut s = SketchBuilder::new(SketchPlane::Zx);
                let c = s.fixed_point(0.0, 15.0);
                s.circle(c, "25.4 mm", 12.7);
                let s = b.feature(kmb_sketch::SKETCH, "円", s.build());
                let new = Operation::New;
                extrude_with(&mut b, "円柱", s, "20 mm", n, None, Distance, new, None)
            };
            // 球の上の端(y 0)も輪郭に入るように、球では y -2 から
            let mut s = SketchBuilder::new(SketchPlane::Xy);
            let y = if ball { -2.0 } else { 5.0 };
            let c = [(x, y), (x + 5.0, y), (x + 5.0, y + 5.0), (x, y + 5.0)];
            let c = c.map(|(x, y)| s.fixed_point(x, y));
            for i in 0..4 {
                s.line(c[i], c[(i + 1) % 4]);
            }
            let s = b.feature(kmb_sketch::SKETCH, "輪郭", s.build());
            through(&mut b, s, n, None, t);
            let mut doc = b.finish("曲がった端");
            let m = final_mass(&mut doc, &k);
            let top = m.max[2];
            assert!((top - 12.7).abs() < 1e-9, "{what}: 上の端 {top}");
            // 道具の終わりも、いちばん先の高さちょうど(矢印の長さで見る)
            let report = doc.recompute(&registry(), &*k);
            let Some(FeatureStatus::Ok { outputs, .. }) = report.features.last().map(|f| &f.status)
            else {
                panic!("{what}");
            };
            let p: kmb_core::ToolPreview =
                kmb_core::Payload::from_value(&outputs[kmb_core::TOOL_PREVIEW]).unwrap();
            let [from, to] = p.arrows[0];
            assert!((to[2] - from[2] - 12.7).abs() < 1e-9, "{what}: {to:?}");
        }
    }
}

/// 先にも裏にも伸びる所が無ければ、薄い形を作らずに理由を出す。
#[test]
fn joining_through_all_with_nothing_ahead_says_so() {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let t = block(&mut b, 12.7);
    let s = window(&mut b, 5.0, 12.7);
    let f = b.feature(
        EXTRUDE,
        "先にない",
        Extrude {
            profile: Some(s),
            distance: "1 mm".into(),
            distance2: Some("0 mm".into()),
            direction: Direction::TwoSides,
            extent: All,
            extent2: Some(BackExtent::Distance),
            operation: Operation::Join,
            target: Some(t),
            ..Default::default()
        },
    );
    let mut doc = b.finish("先にない");
    match doc.recompute(&registry(), &*k).feature(f).unwrap() {
        FeatureStatus::Error { message } => assert!(message.contains("向きの先"), "{message}"),
        other => panic!("{other:?}"),
    }
}

/// 結合した形の終わりの面は、台の先の面と 1 枚になって無くなる。その面に描いたスケッチは、別の面へ
/// 移さずに理由を出して止まる。
#[test]
fn a_sketch_on_the_merged_end_face_stops_with_a_reason() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する");
    }
    let mut b = DocBuilder::new();
    let t = block(&mut b, 10.0);
    let s = window(&mut b, 17.0, 0.0);
    let f = through(&mut b, s, Direction::Normal, None, t);
    let face = format!("f{}:end", f.0);
    let plane = SketchPlane::Face {
        feature: f,
        face: face.clone(),
        origin: Default::default(),
    };
    let on_end = rect_sketch(&mut b, plane, 0.0, 0.0, 2.0, 2.0);
    let mut doc = b.finish("無くなった面");
    match doc.recompute(&registry(), &*k).feature(on_end).unwrap() {
        FeatureStatus::Error { message } => assert!(message.contains(&face), "{message}"),
        other => panic!("{other:?}"),
    }
}
