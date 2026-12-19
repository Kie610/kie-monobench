//! 確かめること: 前の方のスケッチを直し終えると、タイムラインの位置が直す前の所へ戻り、
//! 直した分は 1 回の取り消しにまとまる(取り消すと位置も直す前へ戻る)。

use crate::tests::{click_at, count_of, current_sketch, is_line, reg, ws_of};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kmb_core::FeatureId;
use kmb_ui::Workspace;

fn harness(ws: Workspace) -> Harness<'static, Workspace> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    h
}

fn sketch_json(ws: &Workspace, id: FeatureId) -> serde_json::Value {
    ws.document().data().feature(id).unwrap().data.clone()
}

/// スケッチ `id` を開いて線分を 2 本つなげて描き(取り消しは 2 段)、スケッチを終える。
fn draw_a_line_in(h: &mut Harness<'static, Workspace>, id: FeatureId) {
    h.state_mut().open_edit(id);
    h.run();
    h.run();
    let lines = count_of(&current_sketch(h.state()), is_line);
    h.get_by_label("線分").click();
    h.run();
    click_at(h, [21.3, 27.7]);
    click_at(h, [33.9, 27.7]);
    click_at(h, [33.9, 35.1]);
    assert_eq!(count_of(&current_sketch(h.state()), is_line), lines + 2);
    h.state_mut().finish_edit();
    h.run();
    assert!(!h.state().is_editing(id), "スケッチを終えた");
}

#[test]
fn finishing_a_sketch_past_the_marker_puts_the_marker_back_and_undo_is_one_step() {
    let part = kmb_samples::reference_part();
    let mut ws = ws_of(part.doc, None, reg());
    // 印を板の後ろ(上面のスケッチの手前)へ戻しておく
    assert!(ws.roll_back_after(Some(part.plate)));
    let marker = ws.document().data().active_len();
    let before = sketch_json(&ws, part.top_sketch);
    let depth = ws.document().undo_labels().len();
    let mut h = harness(ws);
    draw_a_line_in(&mut h, part.top_sketch);
    let ws = h.state_mut();
    assert_eq!(
        ws.document().data().active_len(),
        marker,
        "終えたら印が直す前の所へ戻る"
    );
    assert_ne!(sketch_json(ws, part.top_sketch), before, "描いた線は残る");
    assert_eq!(
        ws.document().undo_labels().len(),
        depth + 1,
        "直した分は 1 回の取り消し: {:?}",
        ws.document().undo_labels()
    );
    ws.undo();
    assert_eq!(sketch_json(ws, part.top_sketch), before, "取り消しで直す前");
    assert_eq!(ws.document().data().active_len(), marker, "印も直す前の所");
    assert_eq!(ws.report().error_count(), 0);
}

#[test]
fn finishing_an_earlier_sketch_keeps_the_marker_at_the_end_and_undo_is_one_step() {
    let part = kmb_samples::reference_part();
    let ws = ws_of(part.doc, None, reg());
    let n = ws.document().data().features.len();
    let before = sketch_json(&ws, part.top_sketch);
    let depth = ws.document().undo_labels().len();
    let mut h = harness(ws);
    draw_a_line_in(&mut h, part.top_sketch);
    let ws = h.state_mut();
    assert_eq!(ws.document().data().active_len(), n, "印は最後のまま");
    assert_eq!(
        ws.document().undo_labels().len(),
        depth + 1,
        "直した分は 1 回の取り消し: {:?}",
        ws.document().undo_labels()
    );
    ws.undo();
    assert_eq!(sketch_json(ws, part.top_sketch), before, "取り消しで直す前");
    assert_eq!(ws.document().data().active_len(), n);
}

#[test]
fn finishing_without_a_change_leaves_no_undo_step_and_puts_the_marker_back() {
    let part = kmb_samples::reference_part();
    let mut ws = ws_of(part.doc, None, reg());
    assert!(ws.roll_back_after(Some(part.plate)));
    let marker = ws.document().data().active_len();
    let depth = ws.document().undo_labels().len();
    let mut h = harness(ws);
    h.state_mut().open_edit(part.top_sketch);
    h.run();
    h.state_mut().finish_edit();
    h.run();
    let ws = h.state();
    assert_eq!(ws.document().data().active_len(), marker);
    assert_eq!(
        ws.document().undo_labels().len(),
        depth,
        "何も直さなければ段は増えない"
    );
}
