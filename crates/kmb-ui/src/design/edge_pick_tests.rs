//! 辺と面の拾い方の試験: 選んだ辺にマウスを載せた時の見え方、継ぎ目で分かれた円弧の辺、
//! 同じ円の縁を 2 つの面の組が分け合う辺、合わせるジョイントの面と原点のクリック。

use crate::select_ui::Hit;
use crate::tests::{on_truck, reg};
use crate::{PickFilter, Workspace, view3d};
use egui::{Pos2, Rect};
use egui_kittest::Harness;
use kmb_cad::{Direction, Operation};
use kmb_cad_extrude::{EXTRUDE, Extrude};
use kmb_core::{EdgeInfo, EdgePick, FeatureId};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;

fn rect() -> Rect {
    Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 700.0))
}

fn at(ws: &Workspace, p: [f64; 3]) -> Pos2 {
    ws.cur.camera.project(p.map(|v| v as f32), rect()).0
}

/// XY 平面の長方形 `[x, y, 幅, 高さ]` を押し出す。
fn block(
    b: &mut DocBuilder,
    name: &str,
    [x, y, w, h]: [f64; 4],
    distance: &str,
    direction: Direction,
    target: Option<(Operation, FeatureId)>,
) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(x, y);
    s.rectangle(o, &format!("{w} mm"), &format!("{h} mm"), [x, y, w, h]);
    let sketch = b.feature(kmb_sketch::SKETCH, &format!("{name}の輪郭"), s.build());
    b.feature(
        EXTRUDE,
        name,
        Extrude {
            profile: Some(sketch),
            distance: distance.into(),
            direction,
            operation: target.map_or(Operation::New, |t| t.0),
            target: target.map(|t| t.1),
            ..Default::default()
        },
    )
}

/// 原点の右か左の半円を押し出し、`target` に結合する(半径 8)。
fn half_disc(b: &mut DocBuilder, name: &str, right: bool, distance: &str, target: FeatureId) {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let c = s.fixed_point(0.0, 0.0);
    let low = s.fixed_point(0.0, -8.0);
    let high = s.fixed_point(0.0, 8.0);
    let (from, to) = if right { (low, high) } else { (high, low) };
    s.arc(c, from, to);
    s.line(to, from);
    let sketch = b.feature(kmb_sketch::SKETCH, &format!("{name}の輪郭"), s.build());
    b.feature(
        EXTRUDE,
        name,
        Extrude {
            profile: Some(sketch),
            distance: distance.into(),
            operation: Operation::Join,
            target: Some(target),
            ..Default::default()
        },
    );
}

fn open(b: DocBuilder, label: &str) -> Workspace {
    let mut ws = Workspace::new(b.finish(label), None, reg());
    ws.wait();
    for f in &ws.document().data().features {
        let status = ws.report().feature(f.id);
        assert!(
            matches!(status, Some(kmb_core::FeatureStatus::Ok { .. })),
            "{}: {status:?}",
            f.name
        );
    }
    ws
}

fn pick_of(feature: FeatureId, e: &EdgeInfo) -> EdgePick {
    EdgePick {
        feature,
        faces: e.faces.clone(),
    }
}

/// 辺の折れ線の点の上を押した時に拾う辺(手前の面に隠れた点は除く)。
fn picks_along(ws: &mut Workspace, e: &EdgeInfo) -> Vec<([f64; 3], EdgePick)> {
    view3d::edge_polyline(e)
        .windows(2)
        .map(|w| [0, 1, 2].map(|i| (w[0][i] + w[1][i]) / 2.0))
        .filter_map(|q| {
            let p = at(ws, q);
            ws.edge_hit(rect(), p).map(|e| (q, e))
        })
        .collect()
}

/// 画面に描いた、辺の太さ(2 より太い)の線分(太さと色)。
fn thick_lines(h: &Harness<'_, Workspace>) -> Vec<(f32, egui::Color32)> {
    h.output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::LineSegment { stroke, .. } if stroke.width > 2.0 => {
                Some((stroke.width, stroke.color))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn hovering_a_picked_edge_keeps_its_color_and_makes_it_thicker() {
    let mut b = DocBuilder::new();
    let id = block(
        &mut b,
        "箱",
        [0.0, 0.0, 30.0, 20.0],
        "10 mm",
        Direction::Normal,
        None,
    );
    let ws = open(b, "箱");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    // 手前の上の辺の真ん中
    let edge = h
        .state_mut()
        .scene_edges()
        .iter()
        .flat_map(|(_, l)| l)
        .find(|e| {
            [e.a, e.b]
                .iter()
                .all(|p| p[1].abs() < 1e-6 && (p[2] - 10.0).abs() < 1e-6)
        })
        .expect("手前の上の辺")
        .clone();
    let pick = pick_of(id, &edge);
    let view = h.state().win.view_rect;
    let mid = [0, 1, 2].map(|i| ((edge.a[i] + edge.b[i]) / 2.0) as f32);
    let pos = h.state().cur.camera.project(mid, view).0;
    let color = h.state().win.look.ws();

    h.hover_at(pos);
    h.run();
    let hovered = thick_lines(&h);
    assert!(
        !hovered.is_empty() && hovered.iter().all(|l| l.1 != color),
        "選んでいない辺は薄い色で示す: {hovered:?}"
    );

    h.state_mut().set_picked_edges(vec![pick]);
    h.hover_at(egui::pos2(view.right() - 40.0, view.bottom() - 40.0));
    h.run();
    let picked = thick_lines(&h);
    assert_eq!(picked.len(), 1, "{picked:?}");
    assert_eq!(picked[0].1, color);

    h.hover_at(pos);
    h.run();
    let both = thick_lines(&h);
    assert!(
        both.iter().all(|l| l.1 == color),
        "選んだ色のまま、薄い色を重ねない: {both:?}"
    );
    assert!(
        both.iter().any(|l| l.0 > picked[0].0),
        "マウスが載っていると分かるように太くする: {both:?}"
    );
}

#[test]
fn an_arc_cut_from_a_sphere_is_picked_whole_across_the_seam() {
    if on_truck() {
        kmb_contract::skip!("truck は曲がった辺を返さない");
    }
    // 球(半径 10)を軸 X の一回転で作る。継ぎ目は輪郭のある平面(z = 0)に来る。
    // x = 4 と y = 3 で切ると、y = 3 の切り口の円弧が継ぎ目を横切る
    let mut b = DocBuilder::new();
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let c = s.fixed_point(0.0, 0.0);
    let right = s.fixed_point(10.0, 0.0);
    let left = s.fixed_point(-10.0, 0.0);
    s.arc(c, right, left);
    s.line(left, right);
    let sketch = b.feature(kmb_sketch::SKETCH, "半円", s.build());
    let ball = b.feature(
        kmb_cad_revolve::REVOLVE,
        "球",
        serde_json::json!({"profile": sketch.0, "axis": {"kind": "origin_x"}}),
    );
    let cut = |b: &mut DocBuilder, name: &str, at: [f64; 4], target| {
        block(
            b,
            name,
            at,
            "40 mm",
            Direction::Symmetric,
            Some((Operation::Cut, target)),
        )
    };
    let first = cut(&mut b, "横の切り取り", [4.0, -20.0, 20.0, 40.0], ball);
    cut(&mut b, "奥の切り取り", [-20.0, 3.0, 40.0, 20.0], first);
    let mut ws = open(b, "切った球");
    // y の正の側から見る
    ws.cur.camera.set_view(120.0, 20.0);
    ws.cur.camera.fit(&ws.cur.scene, rect());
    let on_cut = |p: &[f64; 3]| (p[1] - 3.0).abs() < 1e-3;
    let arcs: Vec<EdgeInfo> = ws
        .scene_edges()
        .iter()
        .flat_map(|(_, l)| l.iter().cloned())
        .filter(|e| {
            let line = view3d::edge_polyline(e);
            line.iter().all(on_cut) && line.iter().any(|p| p[0] < 3.9)
        })
        .collect();
    assert!(
        arcs.len() >= 2,
        "形の辺は継ぎ目で分かれている: {}",
        arcs.len()
    );
    let crossed = arcs
        .iter()
        .flat_map(view3d::edge_polyline)
        .fold([f64::MAX, f64::MIN], |r, p| {
            [r[0].min(p[2]), r[1].max(p[2])]
        });
    assert!(
        crossed[0] < -8.0 && crossed[1] > 8.0,
        "継ぎ目(z = 0)の両側に続く: {crossed:?}"
    );
    let mut sides = [0, 0];
    for e in &arcs {
        for (q, pick) in picks_along(&mut ws, e) {
            sides[usize::from(q[2] > 0.0)] += 1;
            let z = view3d::edge_ends(&ws.cur.edge_cache.1, &pick)
                .into_iter()
                .flat_map(|(a, b)| [a[2], b[2]])
                .fold([f64::MAX, f64::MIN], |r, z| [r[0].min(z), r[1].max(z)]);
            assert!(
                z[0] < -8.0 && z[1] > 8.0,
                "{q:?} を押すと円弧の全体を選ぶ: {z:?}"
            );
        }
    }
    assert!(
        sides[0] > 4 && sides[1] > 4,
        "継ぎ目の両側を押せた: {sides:?}"
    );
}

#[test]
fn a_circle_shared_by_two_pairs_of_faces_is_picked_on_the_clicked_side_only() {
    if on_truck() {
        kmb_contract::skip!("truck は円の辺を返さない");
    }
    // 板の上に、同じ円(半径 8)を半分ずつ分け合う、高さの違う半円の柱を 2 本立てる
    let mut b = DocBuilder::new();
    let plate = block(
        &mut b,
        "板",
        [-20.0, -20.0, 40.0, 40.0],
        "5 mm",
        Direction::Normal,
        None,
    );
    half_disc(&mut b, "低い柱", true, "9 mm", plate);
    half_disc(&mut b, "高い柱", false, "14 mm", plate);
    let mut ws = open(b, "半円の柱");
    ws.cur.camera.set_view(-90.0, 89.0);
    ws.cur.camera.fit(&ws.cur.scene, rect());
    let rims: Vec<EdgeInfo> = ws
        .scene_edges()
        .iter()
        .flat_map(|(_, l)| l.iter().cloned())
        .filter(|e| {
            view3d::edge_polyline(e)
                .iter()
                .all(|p| (p[2] - 5.0).abs() < 1e-3 && (p[0].hypot(p[1]) - 8.0).abs() < 1e-2)
        })
        .collect();
    let mut sides = [0, 0];
    for e in &rims {
        // 低い柱の側は柱の上の縁が画面で重なるので、板の縁だけから拾う
        let only = [(ws.cur.edge_cache.1[0].0, rims.clone())];
        for (a, b) in view3d::edge_ends(&only, &pick_of(only[0].0, e)) {
            let q = [0, 1, 2].map(|i| (a[i] + b[i]) / 2.0);
            // 2 つの半円の継ぎ目の近くは、どちらを拾ってもよい
            if q[0].abs() < 1.0 {
                continue;
            }
            let p = at(&ws, q);
            let pick = view3d::edge_at(&ws.cur.scene, &ws.cur.camera, rect(), p, &only, true)
                .expect("縁の上は辺を拾う");
            let right = q[0] > 0.0;
            sides[usize::from(right)] += 1;
            let ends = view3d::edge_ends(&ws.cur.edge_cache.1, &pick);
            assert!(!ends.is_empty());
            assert!(
                ends.iter().all(|(a, b)| (a[0] + b[0] > 0.0) == right),
                "{q:?} を押すと、押した側の半円だけを選ぶ"
            );
        }
    }
    assert!(sides[0] > 4 && sides[1] > 4, "両側を押せた: {sides:?}");
}

/// 離れた 2 つの箱。
fn two_boxes() -> (Workspace, [FeatureId; 2]) {
    let mut b = DocBuilder::new();
    let ids = [("部品1", 0.0), ("部品2", 40.0)].map(|(name, x)| {
        block(
            &mut b,
            name,
            [x, 0.0, 30.0, 20.0],
            "10 mm",
            Direction::Normal,
            None,
        )
    });
    let mut ws = open(b, "2 つの箱");
    ws.cur.camera.set_view(-90.0, 89.0);
    ws.cur.camera.fit(&ws.cur.scene, rect());
    (ws, ids)
}

fn click(ws: &mut Workspace, p: Pos2) {
    let ev = view3d::ViewEvents {
        click: Some(p),
        hover: Some(p),
        ..Default::default()
    };
    ws.gesture_events(&ev, rect());
}

#[test]
fn the_joint_origin_steps_take_the_clicked_face_even_right_next_to_an_edge() {
    // 選ぶ種類がどれでも、面のクリックは辺・頂点に吸い付かない
    for filter in [
        PickFilter::default(),
        PickFilter::FACE,
        PickFilter::EDGE,
        PickFilter::VERTEX,
        PickFilter::BODY,
    ] {
        let (mut ws, [one, _]) = two_boxes();
        ws.set_pick_filter(filter);
        ws.start_action("asm.snap_joint");
        // 辺から 3 画素だけ内側
        let p = at(&ws, [15.0, 0.0, 10.0]) - egui::vec2(0.0, 3.0);
        assert!(
            matches!(
                ws.hit_at(rect(), p, PickFilter::default()),
                Some(Hit::Edge(_))
            ),
            "普段の選択なら辺を拾う近さ"
        );
        assert_eq!(ws.hover_hit(rect(), p), None, "辺を光らせない");
        assert!(!ws.no_face_hover(), "面を光らせる");
        click(&mut ws, p);
        let g = ws.cur.gesture.as_ref().expect("原点の手順へ進む");
        assert_eq!(g.step, 1, "{filter:?}");
        let face = ws.picked().expect("面を選ぶ").clone();
        assert_eq!(
            (face.feature, face.face),
            (one, format!("f{}:end", one.0)),
            "{filter:?}"
        );
        assert!(ws.picked_edges().is_empty() && ws.picked_vertices().is_empty());

        // 面の真ん中を押すと面の中心、候補の無い所を押しても近くの辺の候補に吸い付かない
        let empty = at(&ws, [8.0, 14.0, 10.0]);
        click(&mut ws, empty);
        assert_eq!(
            ws.cur.gesture.as_ref().unwrap().step,
            1,
            "候補の外は決めない"
        );
        let center = at(&ws, [15.0, 10.0, 10.0]);
        click(&mut ws, center);
        let g = ws.cur.gesture.as_ref().expect("部品 2 の面の手順へ進む");
        assert_eq!(g.step, 2, "{filter:?}");
        let from = &g.args["from"];
        assert_eq!(from["label"], "面の中心", "{from}");
    }
}
