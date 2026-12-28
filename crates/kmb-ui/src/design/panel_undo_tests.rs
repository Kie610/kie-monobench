//! 編集パネルを開いたまま Ctrl+Z・Ctrl+Y を押した時の試験。
//! 確かめること: パネルの中の直前の直しだけが戻り、パネルを開く前の設計は変わらない。

use crate::tests::reg;
use crate::*;
use egui_kittest::Harness;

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

fn ctrl(h: &mut Harness<'_, Workspace>, key: egui::Key) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, key);
    settle(h);
}

/// 今キーボードのある欄の中身を全部選んで `text` に打ち替え、形が付いて来るまで待つ。
fn retype(h: &mut Harness<'_, Workspace>, text: &str) {
    type_only(h, text);
    // 打つ手を止めた時間は画面の時刻で進む
    for _ in 0..4 {
        h.step();
    }
    settle(h);
}

fn type_only(h: &mut Harness<'_, Workspace>, text: &str) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.step();
    h.event(egui::Event::Text(text.into()));
    h.step();
}

fn distance(h: &Harness<'_, Workspace>, id: FeatureId) -> Option<String> {
    let f = h.state().document().data().feature(id)?;
    Some(f.data["distance"].as_str().unwrap().to_string())
}

struct Ids {
    plate: FeatureId,
    boss: FeatureId,
}

/// 板の名前を変えておいた見本の部品(パネルを開く前の変更の見張り)。
fn part() -> (Workspace, Ids) {
    let part = kmb_samples::reference_part();
    let ids = Ids {
        plate: part.plate,
        boss: part.boss,
    };
    let mut ws = Workspace::new(part.doc, None, reg());
    ws.wait();
    assert!(ws.rename_feature(ids.plate, "前に変えた名前"));
    (ws, ids)
}

fn plate_name(h: &Harness<'_, Workspace>, plate: FeatureId) -> String {
    h.state()
        .document()
        .data()
        .feature(plate)
        .unwrap()
        .name
        .clone()
}

/// 後から編集する時。
#[test]
fn undo_in_an_open_panel_takes_back_only_the_edits_made_in_it() {
    let (mut ws, p) = part();
    // 開く前に取り消した変更は、パネルの中のやり直しで戻らない
    assert!(ws.rename_feature(p.plate, "取り消した名前"));
    ws.undo();
    ws.open_edit(p.boss);
    ws.cur.focus_new.set(Some(p.boss));
    let mut h = harness(ws);
    let start = h.state().document().undo_depth();
    let was = distance(&h, p.boss);
    ctrl(&mut h, egui::Key::Y);
    assert_eq!(
        plate_name(&h, p.plate),
        "前に変えた名前",
        "開く前の分をやり直した"
    );
    retype(&mut h, "7");
    retype(&mut h, "9");
    assert_eq!(distance(&h, p.boss).as_deref(), Some("9 mm"));
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(distance(&h, p.boss).as_deref(), Some("7 mm"), "1 回目");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(distance(&h, p.boss), was, "2 回目");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(distance(&h, p.boss), was, "3 回目");
    assert_eq!(
        plate_name(&h, p.plate),
        "前に変えた名前",
        "開く前の設計まで戻した"
    );
    assert_eq!(h.state().document().undo_depth(), start);
    assert!(h.state().is_editing(p.boss), "直している途中のまま");
    assert!(h.state().message().is_some(), "止めた理由を出す");
    // やり直しも 1 つずつ
    ctrl(&mut h, egui::Key::Y);
    assert_eq!(distance(&h, p.boss).as_deref(), Some("7 mm"));
    ctrl(&mut h, egui::Key::Y);
    assert_eq!(distance(&h, p.boss).as_deref(), Some("9 mm"));
    ctrl(&mut h, egui::Key::Y);
    assert_eq!(distance(&h, p.boss).as_deref(), Some("9 mm"));
    // OK の後は、直した分が 1 段で戻り、その次に開く前の変更が戻る
    h.state_mut().finish_edit();
    settle(&mut h);
    assert_eq!(h.state().document().undo_depth(), start + 1);
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(distance(&h, p.boss), was);
    ctrl(&mut h, egui::Key::Z);
    assert_ne!(plate_name(&h, p.plate), "前に変えた名前");
}

/// 新しく作る時。直しを戻し終えたら、作るのをやめる。
#[test]
fn undo_while_creating_ends_by_not_making_the_feature() {
    let (mut ws, p) = part();
    ws.clear_selection();
    ws.start_action(kmb_cad_extrude::EXTRUDE_SKETCH);
    let g = ws.cur.gesture.as_ref().unwrap().current().unwrap();
    let pick = g.choices[0].value.clone();
    let before = ws.document().undo_depth();
    let n = ws.document().data().features.len();
    ws.gesture_commit_step(serde_json::json!([pick]));
    ws.gesture_commit_step(serde_json::json!(5.0));
    let id = ws.creating().expect("作っている途中");
    ws.wait();
    let mut h = harness(ws);
    retype(&mut h, "7");
    retype(&mut h, "9");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(distance(&h, id).as_deref(), Some("7 mm"), "1 回目");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(distance(&h, id).as_deref(), Some("5 mm"), "2 回目");
    assert_eq!(h.state().creating(), Some(id), "作っている途中のまま");
    ctrl(&mut h, egui::Key::Z);
    let ws = h.state();
    assert_eq!(
        ws.document().data().features.len(),
        n,
        "3 回目で作るのをやめる"
    );
    assert_eq!((ws.creating(), ws.selected()), (None, None));
    assert_eq!(ws.document().undo_depth(), before);
    assert_eq!(plate_name(&h, p.plate), "前に変えた名前");
    // やめた物は、やり直しでも出てこない(キャンセルと同じ)
    ctrl(&mut h, egui::Key::Y);
    assert_eq!(h.state().document().data().features.len(), n);
}

/// 履歴の印より後の機能を開くと印が進む。Ctrl+Z でその印だけが戻って形が消えることはない。
#[test]
fn undo_does_not_take_back_the_marker_moved_to_open_the_panel() {
    let (mut ws, p) = part();
    assert!(ws.roll_back_after(Some(p.plate)));
    ws.open_edit(p.boss);
    ws.cur.focus_new.set(Some(p.boss));
    let mut h = harness(ws);
    let active = h.state().document().data().active_len();
    let was = distance(&h, p.boss);
    retype(&mut h, "7");
    ctrl(&mut h, egui::Key::Z);
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(distance(&h, p.boss), was);
    assert_eq!(h.state().document().data().active_len(), active);
    h.state_mut().cancel_edit();
    assert!(
        h.state().document().data().active_len() < active,
        "キャンセルで印も戻る"
    );
}

/// 欄に打っている途中(まだ形に入っていない字)の Ctrl+Z は、その字だけを戻す。
#[test]
fn undo_while_typing_takes_back_the_typed_text_first() {
    let (mut ws, p) = part();
    ws.open_edit(p.boss);
    ws.cur.focus_new.set(Some(p.boss));
    let mut h = harness(ws);
    retype(&mut h, "7");
    // 計算できない式は形に入らない
    retype(&mut h, "7+");
    let depth = h.state().document().undo_depth();
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(
        h.state().document().undo_depth(),
        depth,
        "字より先に直しを戻した"
    );
    assert_eq!(distance(&h, p.boss).as_deref(), Some("7 mm"));
    assert!(h.ctx.memory(|m| m.focused().is_some()), "欄から外れない");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(h.state().document().undo_depth(), depth - 1);
    // 戻した後に欄を離れても、打っていた字が入り直さない
    let was = distance(&h, p.boss);
    h.key_press(egui::Key::Tab);
    settle(&mut h);
    assert_eq!(distance(&h, p.boss), was);
}
