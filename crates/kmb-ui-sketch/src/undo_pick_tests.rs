//! 確かめること: 線や点を選んで使う道具の途中で、選んだ物を取り消しで消した時に、道具が
//! 消えた物を指したまま止まらず、1 段前へ戻ること。

use crate::tests::{
    click_at, count_of, current_sketch, editor, empty_sketch, is_line, move_to, press_key,
};
use crate::{SketchEditor, Tool};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kmb_sketch::{ConstraintKind, Entity, EntityId};
use kmb_ui::Workspace;

fn undo(h: &mut Harness<'static, Workspace>) {
    h.get_by_label("元に戻す").click();
    h.run();
}

fn draw_line(h: &mut Harness<'static, Workspace>, a: [f64; 2], b: [f64; 2]) {
    editor(h.state_mut()).set_tool(Tool::Line);
    h.run();
    click_at(h, a);
    click_at(h, b);
    press_key(h, egui::Key::Escape);
    press_key(h, egui::Key::Escape);
}

fn state<'a>(h: &'a Harness<'static, Workspace>) -> &'a crate::view::Editor {
    &h.state().editor::<SketchEditor>().unwrap().editor
}

/// 道具の途中の状態が指す要素が、どれも今のスケッチにある。
fn assert_live(h: &Harness<'static, Workspace>) {
    let sketch = current_sketch(h.state());
    let e = state(h);
    let points = [e.pending, e.pending2, e.pending3]
        .into_iter()
        .flatten()
        .chain(e.spline_pts.iter().copied())
        .filter_map(|p| p.point);
    for id in e.picked.iter().copied().chain(points) {
        assert!(
            sketch.entity(id).is_some(),
            "道具が消えた要素 {id:?} を指している"
        );
    }
    assert_eq!(h.state().report().error_count(), 0);
}

fn lines(h: &Harness<'static, Workspace>) -> Vec<EntityId> {
    current_sketch(h.state())
        .entities
        .iter()
        .filter(|e| is_line(e))
        .map(|e| e.id())
        .collect()
}

#[test]
fn undoing_a_picked_line_steps_the_two_tangent_circle_back() {
    let mut h = empty_sketch();
    draw_line(&mut h, [-4.03, 5.93], [11.62, 5.93]);
    draw_line(&mut h, [-4.03, 16.36], [11.62, 16.36]);
    let ids = lines(&h);
    assert_eq!(ids.len(), 2);
    editor(h.state_mut()).set_tool(Tool::TwoTangentCircle);
    h.run();
    click_at(&mut h, [3.8, 5.93]);
    click_at(&mut h, [3.8, 16.36]);
    assert_eq!(state(&h).picked, ids);
    // 2 本目の線を取り消すと、その選びだけを捨てて 2 本目を選ぶ段へ戻る
    undo(&mut h);
    assert_eq!(lines(&h), vec![ids[0]]);
    assert_eq!(state(&h).tool, Tool::TwoTangentCircle);
    assert_eq!(state(&h).picked, vec![ids[0]]);
    assert_live(&h);
    // もう 1 本も取り消すと、何も選んでいない最初の段
    undo(&mut h);
    assert!(lines(&h).is_empty());
    assert!(state(&h).picked.is_empty());
    assert_live(&h);
}

#[test]
fn undoing_the_snapped_point_steps_the_midpoint_line_back() {
    let mut h = empty_sketch();
    draw_line(&mut h, [1.19, 11.15], [9.01, 11.15]);
    editor(h.state_mut()).set_tool(Tool::MidpointLine);
    h.run();
    // 中点を線の端の点に吸着させる
    click_at(&mut h, [9.01, 11.15]);
    assert!(state(&h).pending.and_then(|p| p.point).is_some());
    undo(&mut h);
    assert!(lines(&h).is_empty());
    assert_eq!(state(&h).tool, Tool::MidpointLine);
    assert!(
        state(&h).pending.is_none(),
        "消えた点の中点を捨てて最初の段へ"
    );
    assert_live(&h);
    // 描き直せて、中点の拘束は今ある点を指す
    click_at(&mut h, [4.32, 13.23]);
    click_at(&mut h, [9.01, 15.32]);
    let s = current_sketch(h.state());
    assert_eq!(count_of(&s, is_line), 1);
    for c in &s.constraints {
        if let ConstraintKind::Midpoint { point, line } = c.kind {
            assert!(matches!(s.entity(point), Some(Entity::Point { .. })));
            assert!(s.entity(line).is_some());
        }
    }
    assert_live(&h);
}

#[test]
fn undoing_the_curve_steps_the_tangent_arc_back() {
    let mut h = empty_sketch();
    draw_line(&mut h, [1.19, 11.15], [9.01, 11.15]);
    editor(h.state_mut()).set_tool(Tool::TangentArc);
    h.run();
    click_at(&mut h, [9.01, 11.15]);
    assert!(state(&h).pending.is_some());
    undo(&mut h);
    assert!(lines(&h).is_empty());
    assert_eq!(state(&h).tool, Tool::TangentArc);
    assert!(
        state(&h).pending.is_none(),
        "消えた線の端を捨てて最初の段へ"
    );
    assert_live(&h);
}

fn redo(h: &mut Harness<'static, Workspace>) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    h.run();
}

fn dimensions(h: &Harness<'static, Workspace>) -> usize {
    current_sketch(h.state())
        .constraints
        .iter()
        .filter(|c| c.kind.value().is_some())
        .count()
}

#[test]
fn a_line_picked_for_a_dimension_stays_unpicked_after_undo_and_redo() {
    let mut h = empty_sketch();
    draw_line(&mut h, [1.19, 11.15], [9.01, 11.15]);
    let ids = lines(&h);
    editor(h.state_mut()).set_tool(Tool::Dimension);
    h.run();
    click_at(&mut h, [5.1, 11.15]);
    assert_eq!(
        crate::constraints_ui::selected(state(&h), &current_sketch(h.state())),
        ids
    );
    // 選んだ線を取り消しで消し、やり直しで戻す
    undo(&mut h);
    assert!(lines(&h).is_empty());
    redo(&mut h);
    assert_eq!(lines(&h), ids);
    assert_eq!(state(&h).tool, Tool::Dimension);
    // 何もない所を押しても、前の選びで寸法が付かない
    move_to(&mut h, [5.1, 15.0]);
    h.run();
    click_at(&mut h, [5.1, 15.0]);
    assert_eq!(dimensions(&h), 0, "前の選びで寸法が付いた");
    assert!(
        state(&h).selection.is_empty(),
        "消えた間に外れた選びがやり直しで戻らない"
    );
    assert_live(&h);
}
