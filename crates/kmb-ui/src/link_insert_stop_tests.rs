//! 確かめること: 大きな文書をリンクで挿入する間、下の帯に進み具合(組み込む文書の中の機能を何個まで
//! 計算したか)と「中止」が出て、中止すると何も挿入しない(文書も取り消しの履歴も変わらない)。
//! 止めずに待てば、取り消し 1 回分の変更として挿入する(人と同じ入力の台本で)。

use crate::*;
use egui_kittest::Harness;
use kmb_core::{EvalCtx, EvalError, Feature, InputRef, Outputs};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SLOW: &str = "test.slow_link_source@1";
const LIMIT: Duration = Duration::from_secs(20);

/// 立っていれば、次に計算する遅い機能が止める印を待つ(1 回だけ)。
static ARMED: AtomicBool = AtomicBool::new(false);
/// 遅い機能が止める印を待ち始めた。
static STARTED: AtomicBool = AtomicBool::new(false);

/// 止める印を見るまで計算を続ける機能(待つのは [`ARMED`] の時だけ)。組み込む文書に入れる。
struct Slow;
impl Feature for Slow {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        Ok(vec![])
    }
    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        if !ARMED.swap(false, Ordering::SeqCst) {
            return Ok(Outputs::new());
        }
        STARTED.store(true, Ordering::SeqCst);
        let began = Instant::now();
        while !ctx.stopping() {
            assert!(began.elapsed() < LIMIT, "中止の印が届かない");
            std::thread::yield_now();
        }
        Err(EvalError::Other("止めた".into()))
    }
}

/// 開く窓で利用者が選んだ文書を返す。他の窓は使わない。
struct Chosen(PathBuf);
impl crate::Dialogs for Chosen {
    fn open_document(&self) -> Option<PathBuf> {
        None
    }
    fn save_document(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn open_file(&self, _: &str, _: &str, _: &[&str]) -> Option<PathBuf> {
        Some(self.0.clone())
    }
    fn save_file(&self, _: &str, _: &str, _: &[&str], _: &str) -> Option<PathBuf> {
        None
    }
    fn unsaved(&self, _: &str) -> crate::Unsaved {
        crate::Unsaved::Cancel
    }
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 画面へ頼みを送り、答えが来るまで画面を回す。
fn ask(h: &mut Harness<'static, Workspace>, dir: &Path, tool: &str, args: Value) -> Value {
    let (d, t) = (dir.to_owned(), tool.to_owned());
    let worker = std::thread::spawn(move || kmb_session::live::call(&d, &t, args));
    let began = Instant::now();
    while !worker.is_finished() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(began.elapsed() < LIMIT, "画面の返事の時間切れ");
    }
    let reply = worker.join().unwrap().expect("画面が誤りを返した");
    h.run_steps(4);
    reply
}

/// `until` が成り立つまで画面を回す。
fn until(h: &mut Harness<'static, Workspace>, what: &str, f: impl Fn(&Workspace) -> bool) {
    let began = Instant::now();
    while !f(h.state()) {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(began.elapsed() < LIMIT, "{what}が来ない");
    }
    h.run_steps(4);
}

/// 組み込む文書: 基準の部品の後ろに、止める印を待つ機能を置いた物。
pub(crate) fn slow_source(path: &Path) {
    let mut doc = kmb_samples::reference_document();
    doc.apply_edits(
        "遅い機能",
        vec![kmb_core::Edit::Insert {
            type_id: SLOW.into(),
            name: "遅い計算".into(),
            data: json!({}),
        }],
    )
    .unwrap();
    std::fs::write(path, doc.to_json()).unwrap();
}

pub(crate) fn modules_with_slow() -> kmb_core::Modules {
    let mut modules = crate::tests::reg();
    let reg = Arc::get_mut(&mut modules.registry).expect("作った直後の表");
    reg.register(SLOW, |_| Ok(Box::new(Slow)));
    modules
}

#[test]
fn inserting_a_large_document_shows_progress_and_stopping_inserts_nothing() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Scratch(std::env::temp_dir().join(format!(
        "kmb-link-insert-stop-{}-{nonce}",
        std::process::id()
    )));
    std::fs::create_dir_all(&dir.0).unwrap();
    let src = dir.0.join("大きな部品.json");
    slow_source(&src);
    let mut ws = Workspace::open(kmb_core::Document::new(), None, true, modules_with_slow())
        .with_data_dir(dir.0.clone())
        .with_dialogs(Box::new(Chosen(src.clone())));
    ws.layout_mut().ai_live = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    until(&mut h, "開いた時の計算の終わり", |w| {
        !w.cur.work.is_recomputing()
    });
    let data = h.state().document().data().clone();
    let depth = h.state().document().undo_depth();

    // 「挿入 ▾」→「リンクで挿入…」→(開く窓で選んだ文書)→ 裏で読んで計算する
    ARMED.store(true, Ordering::SeqCst);
    ask(&mut h, &dir.0, "ui_click", json!({"target": "挿入 ▾"}));
    ask(
        &mut h,
        &dir.0,
        "ui_click",
        json!({"target": "リンクで挿入…"}),
    );
    until(&mut h, "遅い機能の計算", |_| {
        STARTED.swap(false, Ordering::SeqCst)
    });
    assert!(h.state().is_running(), "挿入は時間のかかる仕事として走る");
    until(&mut h, "中の機能の進み具合", |w| {
        w.task_progress()
            .is_some_and(|p| p.note.contains("中の機能"))
    });
    let p = h.state().task_progress().unwrap();
    assert!(p.fraction > 0.0 && p.fraction < 1.0, "{p:?}");
    ask(
        &mut h,
        &dir.0,
        "ui_expect",
        json!({"target": "button:中止", "state": "enabled"}),
    );
    assert_eq!(
        h.state().document().data(),
        &data,
        "終わるまで文書は変えない"
    );

    // 下の帯の「中止」(人と同じクリック)で止めると、何も挿入しない
    ask(&mut h, &dir.0, "ui_click", json!({"target": "button:中止"}));
    until(&mut h, "中止した挿入の終わり", |w| {
        !w.is_running()
    });
    assert_eq!(
        h.state().document().data(),
        &data,
        "中止したら何も挿入しない"
    );
    assert_eq!(
        h.state().document().undo_depth(),
        depth,
        "取り消しの履歴も変えない"
    );
    let message = h.state().message().unwrap_or_default().to_string();
    assert!(message.contains("中止しました"), "{message}");
    ask(
        &mut h,
        &dir.0,
        "ui_expect",
        json!({"target": "button:中止", "state": "missing"}),
    );

    // 止めずに待てば、取り消し 1 回分の変更として挿入する
    ask(&mut h, &dir.0, "ui_click", json!({"target": "挿入 ▾"}));
    ask(
        &mut h,
        &dir.0,
        "ui_click",
        json!({"target": "リンクで挿入…"}),
    );
    until(&mut h, "挿入の終わり", |w| {
        w.document().undo_depth() == depth + 1 && !w.is_running() && !w.cur.work.is_recomputing()
    });
    assert_eq!(h.state().document().undo_depth(), depth + 1);
    let kinds: Vec<&str> = h
        .state()
        .document()
        .data()
        .features
        .iter()
        .map(|f| f.type_id.as_str())
        .collect();
    assert!(kinds.contains(&"asm.link@1"), "{kinds:?}");
    assert!(!h.state().body_roots().is_empty(), "挿入したボディが見える");
    assert_eq!(h.state().report().error_count(), 0);
}

/// まとめて頼んだ挿入(いくつものデザインをビューへ離した時)は、1 つずつ続けて全部挿入する。
#[test]
fn inserting_several_designs_at_once_inserts_them_one_after_another() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Scratch(std::env::temp_dir().join(format!(
        "kmb-link-insert-many-{}-{nonce}",
        std::process::id()
    )));
    std::fs::create_dir_all(&dir.0).unwrap();
    let (a, b) = (dir.0.join("天板.json"), dir.0.join("台座.json"));
    for p in [&a, &b] {
        std::fs::write(p, kmb_samples::reference_document().to_json()).unwrap();
    }
    let ws = Workspace::open(kmb_core::Document::new(), None, true, crate::tests::reg())
        .with_data_dir(dir.0.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    until(&mut h, "開いた時の計算の終わり", |w| {
        !w.cur.work.is_recomputing()
    });
    let depth = h.state().document().undo_depth();
    h.state_mut().home_request(crate::HomeRequest::Insert(a));
    h.state_mut().home_request(crate::HomeRequest::Insert(b));
    until(&mut h, "2 つの挿入の終わり", |w| {
        w.document().undo_depth() == depth + 2 && !w.is_running() && !w.cur.work.is_recomputing()
    });
    let links = h
        .state()
        .document()
        .data()
        .features
        .iter()
        .filter(|f| f.type_id == "asm.link@1")
        .count();
    assert_eq!(links, 2);
}
