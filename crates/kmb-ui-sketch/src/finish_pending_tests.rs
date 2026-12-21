//! 確かめること: スケッチを終える・やめる時に、描いた物が黙って消えたり残ったりしないこと。
//! - 開き直したスケッチで、前に終えた分まで取り消してから描き、キャンセルすると、取り消した
//!   所へ戻って編集から抜ける(描いた物は残らない)。
//! - スプラインの点を置いている途中で「スケッチを終了」を押すと、2 点以上なら置いた点までの
//!   スプラインが残る。1 点なら作らず、理由を知らせる。

use crate::Tool;
use crate::tests::{click_at, count_of, current_sketch, editor, empty_sketch, is_line, reg, ws_of};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kmb_core::FeatureId;
use kmb_sketch::Entity;
use kmb_ui::Workspace;

const FINISH: &str = "✓  スケッチを終了";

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

fn press(h: &mut Harness<'static, Workspace>, label: &str) {
    h.get_all_by_label(label).last().unwrap().click();
    h.run();
}

/// 線の道具で 2 点を押して線分を 1 本足す(道具は続く)。
fn draw_line(h: &mut Harness<'static, Workspace>, a: [f64; 2], b: [f64; 2]) {
    editor(h.state_mut()).set_tool(Tool::Line);
    h.run();
    click_at(h, a);
    click_at(h, b);
    editor(h.state_mut()).editor.cancel();
    h.run();
}

#[test]
fn cancel_after_undoing_the_finished_sketch_goes_back_to_that_point_and_leaves() {
    let part = kmb_samples::reference_part();
    let id = part.top_sketch;
    let ws = ws_of(part.doc, None, reg());
    let original = sketch_json(&ws, id);
    let mut h = harness(ws);
    // 描いてスケッチを終える(1 回の取り消しにまとまる)
    h.state_mut().open_edit(id);
    h.run();
    h.run();
    let lines = count_of(&current_sketch(h.state()), is_line);
    draw_line(&mut h, [21.3, 27.7], [33.9, 27.7]);
    press(&mut h, FINISH);
    assert!(!h.state().is_editing(id));
    // 開き直し、前に終えた分を取り消す(描いた線が消えた、終える前の形に戻る)
    h.state_mut().open_edit(id);
    h.run();
    press(&mut h, "元に戻す");
    assert!(h.state().is_editing(id), "取り消しても直している途中のまま");
    assert_eq!(
        sketch_json(h.state(), id),
        original,
        "前に描いた線は取り消した"
    );
    // そこから 2 本描いてキャンセル
    draw_line(&mut h, [21.3, 30.7], [33.9, 30.7]);
    draw_line(&mut h, [21.3, 33.7], [33.9, 33.7]);
    assert_eq!(count_of(&current_sketch(h.state()), is_line), lines + 2);
    press(&mut h, "キャンセル");
    assert!(!h.state().is_editing(id), "キャンセルで編集から抜ける");
    assert_eq!(
        sketch_json(h.state(), id),
        original,
        "キャンセルで、取り消した所(描く前)へ戻る"
    );
    assert_eq!(h.state().report().error_count(), 0);
}

#[test]
fn finishing_in_the_middle_of_a_spline_keeps_the_placed_points() {
    let mut h = empty_sketch();
    editor(h.state_mut()).set_tool(Tool::FitSpline);
    h.run();
    for p in [[-4.03, 11.15], [0.15, 14.28], [4.32, 10.1]] {
        click_at(&mut h, p);
    }
    press(&mut h, FINISH);
    h.run();
    let id = h.state().selected().unwrap();
    assert!(!h.state().is_editing(id), "スケッチを終えた");
    let s = current_sketch(h.state());
    let splines: Vec<(usize, bool)> = s
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Spline { points, closed, .. } => Some((points.len(), *closed)),
            _ => None,
        })
        .collect();
    assert_eq!(splines, vec![(3, false)], "置いた 3 点のスプラインが残る");
    assert_eq!(h.state().report().error_count(), 0);
}

#[test]
fn finishing_with_one_spline_point_makes_nothing_and_says_why() {
    let mut h = empty_sketch();
    editor(h.state_mut()).set_tool(Tool::FitSpline);
    h.run();
    click_at(&mut h, [-4.03, 11.15]);
    press(&mut h, FINISH);
    h.run();
    let id = h.state().selected().unwrap();
    assert!(!h.state().is_editing(id), "スケッチを終えた");
    let s = current_sketch(h.state());
    assert_eq!(count_of(&s, |e| matches!(e, Entity::Spline { .. })), 0);
    let said = h.state().message().unwrap_or_default().to_string();
    assert!(said.contains("スプライン"), "理由を知らせる: {said:?}");
}
