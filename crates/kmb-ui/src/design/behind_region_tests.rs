//! ボディの面と重なったスケッチの領域を、輪郭としてクリックで選ぶ試験。
//! 確かめること: 面の裏・面と同じ平面・面の手前のどの領域も 1 回のクリックで選べ、マウスを載せて光る物と
//! 選ばれる物が同じ。領域の無い所では、手前の面を選べる。

use crate::tests::reg;
use crate::*;
use egui_kittest::Harness;
use kmb_samples::sample::{DocBuilder, SketchBuilder};

/// 20 × 20 × 10 の台と、高さ `z` の平面に描いた 2 つの四角(台の真ん中の 4 × 4 と、離れた 4 × 4)。
fn block_and_sketch(z: f64) -> (Workspace, FeatureId, FeatureId) {
    let mut b = DocBuilder::new();
    let mut s = SketchBuilder::new(Default::default());
    let c = s.fixed_point(0.0, 0.0);
    s.rectangle(c, "20 mm", "20 mm", [0.0, 0.0, 20.0, 20.0]);
    let base = b.feature(kmb_sketch::SKETCH, "台のスケッチ", s.build());
    let block = b.feature(
        kmb_cad_extrude::EXTRUDE,
        "台",
        kmb_cad_extrude::Extrude {
            profile: Some(base),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    let mut s = SketchBuilder::new(Default::default());
    for x in [8.0, 40.0] {
        let c = s.fixed_point(x, 8.0);
        s.rectangle(c, "4 mm", "4 mm", [x, 8.0, 4.0, 4.0]);
    }
    let mut s = s.build();
    s.offset = Some(format!("{z} mm"));
    let sketch = b.feature(kmb_sketch::SKETCH, "輪郭", s);
    let mut ws = Workspace::new(b.finish("重なる領域"), None, reg());
    ws.wait();
    assert_eq!(ws.report().error_count(), 0, "{:?}", ws.report());
    ws.set_hidden(base, true);
    ws.clear_selection();
    (ws, block, sketch)
}

fn harness(ws: Workspace) -> Harness<'static, Workspace> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    settle(&mut h);
    h
}

/// 裏の再計算を待ってから、画面が落ち着くまで描く。
fn settle(h: &mut Harness<'_, Workspace>) {
    h.step();
    h.state_mut().wait();
    // 並んで走る試験がカーネルを使っていると描き直しが続くので、コマの数を決めて描く
    h.run_steps(4);
}

fn hover(h: &mut Harness<'_, Workspace>, at: [f32; 3]) -> egui::Pos2 {
    let ws = h.state();
    let p = ws.cur.camera.project(at, ws.win.view_rect).0;
    h.event(egui::Event::PointerMoved(p));
    settle(h);
    p
}

fn click(h: &mut Harness<'_, Workspace>, at: [f32; 3]) {
    let pos = hover(h, at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

fn face_under(h: &Harness<'_, Workspace>, at: [f32; 3]) -> Option<view3d::Pick> {
    let ws = h.state();
    let p = ws.cur.camera.project(at, ws.win.view_rect).0;
    view3d::pick_at(&ws.cur.scene, &ws.cur.camera, ws.win.view_rect, p)
}

fn dimmed(h: &mut Harness<'_, Workspace>, at: [f32; 3]) -> bool {
    let ws = h.state_mut();
    let rect = ws.win.view_rect;
    let p = ws.cur.camera.project(at, rect).0;
    ws.dims_face_for_region(rect, p)
}

#[test]
fn a_region_behind_on_or_before_a_face_is_picked_with_one_click() {
    for (action, name) in [
        (kmb_cad_extrude::EXTRUDE_SKETCH, "押し出し"),
        (kmb_cad_revolve::REVOLVE_SKETCH, "回転"),
    ] {
        for (z, place) in [(-5.0, "裏"), (10.0, "同じ平面"), (15.0, "手前")] {
            let (mut ws, _, sketch) = block_and_sketch(z);
            ws.start_action(action);
            let mut h = harness(ws);
            let at = [10.0, 10.0, z as f32];
            assert!(face_under(&h, at).is_some(), "{name} {place}: 面と重なる");
            hover(&mut h, at);
            assert!(dimmed(&mut h, at), "{name} {place}: 選ばれない面が光る");
            click(&mut h, at);
            let g = h.state().cur.gesture.as_ref().expect("次の手順へ進む");
            let r = &g.args["regions"];
            assert_eq!(r.as_array().map(Vec::len), Some(1), "{name} {place}: {r}");
            assert_eq!(r[0]["profile"], sketch.0, "{name} {place}: {r}");
        }
    }
}

#[test]
fn the_front_face_is_still_picked_beside_the_region_or_before_the_command() {
    let (mut ws, block, _) = block_and_sketch(-5.0);
    ws.start_action(kmb_cad_extrude::EXTRUDE_SKETCH);
    let mut h = harness(ws);
    let corner = [18.0, 18.0, 10.0];
    let top = face_under(&h, corner).expect("台の上の面");
    assert_eq!(top.feature, block);
    hover(&mut h, corner);
    assert!(!dimmed(&mut h, corner), "選べる面は光る");
    click(&mut h, corner);
    assert_eq!(h.state().picked(), Some(&top), "領域の横の面を選ぶ");
    // 先に面を選んでから始めれば、裏の領域と重なる所を押した面でも押し出せる
    let (ws, ..) = block_and_sketch(-5.0);
    let mut h = harness(ws);
    let over = [10.0, 10.0, -5.0];
    let front = face_under(&h, over).expect("手前の面");
    click(&mut h, over);
    assert_eq!(h.state().picked(), Some(&front));
    h.state_mut().start_action(kmb_cad_extrude::EXTRUDE_SKETCH);
    settle(&mut h);
    let g = h.state().cur.gesture.as_ref().expect("高さの手順");
    assert!(matches!(
        g.current().unwrap().gesture,
        kmb_core::Gesture::Distance { .. }
    ));
}
