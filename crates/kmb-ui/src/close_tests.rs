//! 計算や書き出しの途中で閉じる時の確かめ(close_ask.rs)の試験。仕事は合図を送るまで終わらない。

use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kmb_samples::sample_document;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

/// 未保存の変更があれば、決めた答えを返す(ほかのダイアログは使わない)。
struct Answer(Unsaved);

impl Dialogs for Answer {
    fn open_document(&self) -> Option<PathBuf> {
        None
    }
    fn save_document(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn open_file(&self, _: &str, _: &str, _: &[&str]) -> Option<PathBuf> {
        None
    }
    fn save_file(&self, _: &str, _: &str, _: &[&str], _: &str) -> Option<PathBuf> {
        None
    }
    fn unsaved(&self, _: &str) -> Unsaved {
        self.0
    }
}

fn workspace(unsaved: Unsaved) -> Workspace {
    Workspace::new(sample_document(), None, kmb_bundle::modules())
        .with_dialogs(Box::new(Answer(unsaved)))
}

/// 合図を送るまで終わらない仕事を、今のタブで始める(送る口を捨てても終わる)。中止の口も返す。
fn start_long_task(ws: &mut Workspace) -> (Sender<()>, Arc<kmb_core::JobControl>) {
    let (go, wait) = channel::<()>();
    let before = std::mem::replace(&mut ws.win.background, true);
    ws.start_task(
        Box::new(move |_| {
            let _ = wait.recv();
            kmb_core::JobReport {
                change: None,
                table: None,
                ok: true,
                text: "描き終えた".into(),
                info: serde_json::Value::Null,
            }
        }),
        None,
    );
    ws.win.background = before;
    assert!(ws.is_running());
    let ctl = ws.cur.task_ctl.clone().expect("中止の口");
    (go, ctl)
}

/// 後ろのタブ 0「前の文書」と前のタブ 1「次の文書」。
fn two_tabs(unsaved: Unsaved) -> Workspace {
    let mut ws = workspace(unsaved);
    ws.cur.doc_label = Some("前の文書".into());
    ws.new_tab();
    ws.cur.doc_label = Some("次の文書".into());
    assert_eq!((ws.tab_count(), ws.active_tab()), (2, 1));
    ws
}

fn screen(ws: Workspace) -> Harness<'static, Workspace> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    // 仕事の間は一定の間隔で描き直すので、落ち着くのを待たずに決めた数だけ描く
    steps(&mut h);
    h
}

fn steps(h: &mut Harness<'static, Workspace>) {
    for _ in 0..4 {
        h.step();
    }
}

/// 確かめること: 仕事の途中では、タブも窓も黙って閉じない。
#[test]
fn a_running_task_is_not_dropped_without_asking() {
    let mut ws = workspace(Unsaved::Discard);
    let (_go, ctl) = start_long_task(&mut ws);
    assert!(!ws.confirm_close(), "窓を黙って閉じない");
    assert!(!ws.close_tab(0), "タブを黙って閉じない");
    assert!(ws.is_running() && !ctl.cancelled(), "仕事は続く");
}

/// 確かめること: 前のタブを閉じる時に画面の札で聞く。「閉じずに続ける」なら仕事が続き、「途中でやめて閉じる」なら
/// 仕事に中止を頼んで閉じる。
#[test]
fn the_banner_keeps_or_closes_the_front_tab() {
    let mut ws = workspace(Unsaved::Discard);
    ws.cur.doc_label = Some("羽根車".into());
    let (_go, ctl) = start_long_task(&mut ws);
    let mut h = screen(ws);
    assert!(!h.state_mut().close_tab(0));
    steps(&mut h);
    h.get_by_label("「羽根車」は計算や書き出しの途中です。閉じると途中の結果は残りません");
    h.get_by_label("閉じずに続ける").click();
    steps(&mut h);
    assert!(!h.state().asking_to_close());
    assert!(h.state().is_running() && !ctl.cancelled(), "仕事は続く");

    assert!(!h.state_mut().close_tab(0));
    steps(&mut h);
    h.get_by_label("途中でやめて閉じる").click();
    steps(&mut h);
    assert!(ctl.cancelled(), "途中の仕事をやめる");
    assert!(h.state().is_start_screen(), "最後のタブを閉じた");
    assert!(!h.state().is_running());
}

/// 確かめること: 後ろのタブの仕事も見る。仕事の無いタブは聞かずに閉じる。
#[test]
fn closing_a_back_tab_asks_only_when_that_tab_is_working() {
    let mut ws = two_tabs(Unsaved::Discard);
    ws.new_tab();
    ws.switch_tab(0);
    let (_go, ctl) = start_long_task(&mut ws);
    ws.switch_tab(1);
    assert!(ws.close_tab(2), "仕事の無いタブは聞かない");
    assert!(!ws.close_tab(0), "後ろのタブの仕事を見る");
    assert_eq!((ws.tab_count(), ws.active_tab()), (2, 1));
    assert!(ws.answer_close(true));
    assert_eq!(ws.tab_count(), 1);
    assert_eq!(ws.document_name(), "次の文書");
    assert!(ctl.cancelled());
}

/// 確かめること: 未保存も重なる時は、仕事 → 未保存の順に聞き、未保存の所でやめても仕事は続く。
#[test]
fn cancelling_at_the_unsaved_question_keeps_the_task() {
    let mut ws = workspace(Unsaved::Cancel);
    ws.add_param("extra", "1 mm");
    let (_go, ctl) = start_long_task(&mut ws);
    // タブ
    assert!(!ws.close_tab(0));
    assert!(ws.asking_to_close());
    assert!(!ws.answer_close(true), "未保存の確かめでやめた");
    assert!(ws.is_running() && !ctl.cancelled(), "仕事は続く");
    // 窓(答えの後、次のコマでもう一度確かめる)
    assert!(!ws.confirm_close());
    ws.answer_close(true);
    assert!(!ws.confirm_close(), "未保存の確かめでやめた");
    assert!(!ws.asking_to_close());
    assert!(ws.is_running() && !ctl.cancelled(), "仕事は続く");
    // 前の答えは持ち越さない
    assert!(!ws.confirm_close());
    assert!(ws.asking_to_close(), "次に閉じる時はまた聞く");
}

/// 確かめること: 窓を閉じる時は、前と後ろのタブの仕事をまとめて名前で言う。「閉じずに続ける」なら
/// どちらも続き、「途中でやめて閉じる」なら未保存も聞いてから、どちらにも中止を頼んで閉じる。
#[test]
fn closing_the_window_names_every_working_tab() {
    let mut ws = two_tabs(Unsaved::Discard);
    ws.add_param("extra", "1 mm");
    let (_go1, front) = start_long_task(&mut ws);
    ws.switch_tab(0);
    let (_go0, back) = start_long_task(&mut ws);
    ws.switch_tab(1);
    let mut h = screen(ws);
    let ask = "「前の文書」「次の文書」は計算や書き出しの途中です。ウィンドウを閉じると途中の結果は残りません";
    assert!(!h.state_mut().confirm_close());
    steps(&mut h);
    h.get_by_label(ask);
    h.get_by_label("閉じずに続ける").click();
    steps(&mut h);
    assert!(!front.cancelled() && !back.cancelled(), "仕事は続く");

    assert!(!h.state_mut().confirm_close());
    steps(&mut h);
    h.get_by_label("途中でやめて閉じる").click();
    h.step();
    let closes = h.output().viewport_output.values().any(|v| {
        v.commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Close))
    });
    assert!(closes, "窓を閉じるよう頼む");
    assert!(
        !front.cancelled() && !back.cancelled(),
        "未保存を聞くまでは続く"
    );
    assert!(h.state_mut().confirm_close(), "2 度は聞かない");
    assert!(front.cancelled() && back.cancelled());
}

/// 確かめること: 開始画面を出していても札が見える(後ろの文書の仕事が走っている時)。
#[test]
fn the_banner_also_shows_on_the_start_screen() {
    let mut ws = workspace(Unsaved::Discard);
    let (_go, _ctl) = start_long_task(&mut ws);
    ws.home.start = true;
    let mut h = screen(ws);
    assert!(!h.state_mut().confirm_close());
    steps(&mut h);
    h.get_by_label("閉じずに続ける").click();
    steps(&mut h);
    assert!(!h.state().asking_to_close());
}

/// 確かめること: 札を出している間に仕事が終わると、札を消して知らせ、勝手には閉じない。
#[test]
fn the_banner_goes_away_when_the_task_ends() {
    let mut ws = two_tabs(Unsaved::Discard);
    ws.switch_tab(0);
    let (go, _ctl) = start_long_task(&mut ws);
    ws.switch_tab(1);
    let mut h = screen(ws);
    assert!(!h.state_mut().close_tab(0));
    steps(&mut h);
    assert!(h.state().asking_to_close());
    go.send(()).unwrap();
    // 後ろのタブの結果は前に出すまで受け取らないので、終わった印を待つ
    let limit = Instant::now() + Duration::from_secs(60);
    let ended = |ws: &Workspace| {
        let back = ws.win.doc_tabs[0].parked.as_ref().expect("後ろのタブ");
        back.task.as_ref().is_some_and(|t| t.ended())
    };
    while !ended(h.state()) {
        assert!(Instant::now() < limit, "仕事が終わらない");
        std::thread::yield_now();
    }
    steps(&mut h);
    assert!(!h.state().asking_to_close());
    assert_eq!(h.state().tab_count(), 2, "勝手には閉じない");
    assert_eq!(
        h.state().message(),
        Some("「前の文書」の計算や書き出しが終わったので、閉じずに残しました")
    );
    // 終わった仕事では聞かない
    assert!(h.state_mut().close_tab(0));
}

/// 確かめること: 中止を頼んだ仕事は、止まるのを待つ間でも聞かずに閉じる。
#[test]
fn a_task_already_being_cancelled_does_not_ask() {
    let mut ws = workspace(Unsaved::Discard);
    let (_go, ctl) = start_long_task(&mut ws);
    ws.cancel_task();
    assert!(ctl.cancelled() && ws.is_running());
    assert!(ws.close_tab(0));
}
