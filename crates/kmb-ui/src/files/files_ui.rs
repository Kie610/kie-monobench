//! ファイルの扱い: ホーム(開始画面)の状態、新規・開く・保存・名前を付けて保存、未保存の確認、自動保存。
//!
//! OS のファイルダイアログは画面のアプリ(kmb-app)が [`Dialogs`] として渡す。
//! この crate はダイアログのライブラリに依存しない(テストでは決まった答えを返す)。

use crate::Workspace;
use kmb_core::Document;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 未保存の変更があるときの答え。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsaved {
    /// 保存してから続ける
    Save,
    /// 変更を捨てて続ける
    Discard,
    /// やめる
    Cancel,
}

/// ファイルの選択と確認のダイアログ(`Send` の訳は `FeatureEditor` と同じ)。
pub trait Dialogs: Send {
    /// 開く文書を選ぶ。
    fn open_document(&self) -> Option<PathBuf>;
    /// 保存先を選ぶ。`name` は勧めるファイル名。
    fn save_document(&self, name: &str) -> Option<PathBuf>;
    /// 読み込むファイルを選ぶ。`extensions` は点なしの拡張子(例: `step`)。
    fn open_file(&self, title: &str, filter: &str, extensions: &[&str]) -> Option<PathBuf>;
    /// 書き出す先を選ぶ。`name` は勧めるファイル名。
    fn save_file(
        &self,
        title: &str,
        filter: &str,
        extensions: &[&str],
        name: &str,
    ) -> Option<PathBuf>;
    /// 未保存の変更をどうするか。`name` は文書の名前。
    fn unsaved(&self, name: &str) -> Unsaved;
    /// フォルダを選ぶ(プロジェクトを足す時)。選べない画面では何も選ばない。
    fn pick_folder(&self, _title: &str) -> Option<PathBuf> {
        None
    }
    /// 窓を出せない理由(出せるなら `None`)。選ばずに閉じたのか、窓が出なかったのかを
    /// 分けて知らせるため(Z24: Linux で zenity が無くても「選ばれなかった」と出ていた)
    fn unavailable(&self) -> Option<String> {
        None
    }
}

/// ダイアログを出さない(何も選ばない、未保存の確認ではやめる)。
pub struct NoDialogs;

impl Dialogs for NoDialogs {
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
        Unsaved::Cancel
    }
}

/// 最近使ったファイルのうち見つからない物と、裏で調べている途中の結果の受け口。
#[derive(Default)]
pub(crate) struct RecentMissing {
    pub set: std::collections::HashSet<PathBuf>,
    pub pending: Option<std::sync::mpsc::Receiver<std::collections::HashSet<PathBuf>>>,
}

/// 開いている途中の文書(U8)。計算が終わるまで前の文書を持っておき、「キャンセル」で戻す。
pub(crate) struct Opening {
    /// 開いているファイルの名前
    pub name: String,
    pub since: std::time::Instant,
    pub back: Back,
}

/// 開くのをやめた時の戻し方。
pub(crate) enum Back {
    /// 前の文書に戻す(文書を開く時)
    Document {
        doc: Box<Document>,
        path: Option<PathBuf>,
        modified: bool,
        saved: Box<kmb_core::DocumentData>,
        report: Box<kmb_core::RecomputeReport>,
        view: kmb_session::doc_view::DocView,
    },
    /// 読み込んだ機能を取り消す(STEP を読み込む時)
    Undo,
}

/// 開く窓を出すまでの時間(すぐ終わる時はちらつかせない)。
const OPENING_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// 最近使ったファイルの手入れ(U15)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecentAction {
    /// ピン留め(真)・ピン留めを外す(偽)
    Pin(bool),
    /// 一覧から外す
    Remove,
    /// ピン留めしていないものを全部外す
    ClearUnpinned,
    /// ファイルのあるフォルダを開く
    ShowInFolder,
}

/// 見本の文書(開始画面に出す)。
pub type Sample = (String, fn() -> Document);

impl Workspace {
    /// ファイルのダイアログを渡す。
    pub fn with_dialogs(mut self, d: Box<dyn Dialogs>) -> Self {
        self.win.dialogs = d;
        self
    }

    /// 3D マウスの読み手を渡す(設定の「マウス」に状態を出す)。
    pub fn with_mouse3d(mut self, m: kmb_ui_mouse3d::Mouse3d) -> Self {
        self.win.mouse3d = Some(m);
        self
    }

    /// ユーザーのデータフォルダ(最近使ったファイル、自動保存の写し)を使う。
    pub fn with_data_dir(mut self, dir: PathBuf) -> Self {
        self.home.recent = kmb_session::Recent::load(&dir);
        self.check_recent();
        self.home.projects = kmb_session::projects::Projects::load(&dir);
        self.home.filters = kmb_session::filters::Saved::load(&dir);
        if !self.win.safe_mode {
            self.home.recoveries = kmb_session::recoveries(&dir);
        }
        self.cur.autosave = Some(kmb_session::Autosave::new(&dir));
        for e in &mut self.cur.editors {
            e.set_data_dir(Some(&dir));
            e.set_settings_dir((!self.win.safe_mode).then_some(dir.as_path()));
        }
        // 加工のテンプレートなど、モジュールが PC 全体のファイルを置く所
        self.win.extensions.set_data_dir(Some(&dir));
        if !self.win.safe_mode {
            let (problems, kept) = kmb_session::load_settings(&self.win.extensions, &dir);
            self.win.kept_settings = kept;
            if !problems.is_empty() {
                self.win.fail(problems.join("\n"));
            }
            self.win.layout = crate::Layout::load(&dir);
            // 利用者のテーマも利用者の設定なので、安全モードでは読まない(同梱のテーマだけ)
            self.win.themes = crate::themes::Themes::load(Some(&dir));
        }
        self.win.layout_saved = self.win.layout.clone();
        self.win.data_dir = Some(dir);
        self.restore_doc_view();
        self
    }

    /// 安全モードにする([`Self::with_data_dir`] より前に呼ぶ)。利用者の設定と画面の配置を読まず、
    /// 変えても書かない(次の普通の起動で元に戻る)。自動保存の復旧も出さない(写しは残る)。
    pub fn with_safe_mode(mut self) -> Self {
        self.win.safe_mode = true;
        self
    }

    /// 今使っている描画の API と装置を、設定の窓の「描画」に出す。
    pub fn set_renderer_note(&mut self, note: String) {
        self.win.renderer_note = Some(note);
    }

    /// 表示の言語の「自動」を OS の言語に合わせる(画面のアプリが起動の時に呼ぶ。呼ばなければ日本語)。
    pub fn use_os_language(&mut self) {
        self.win.texts = std::sync::Arc::new(kmb_i18n::Catalog::new());
    }

    pub fn is_safe_mode(&self) -> bool {
        self.win.safe_mode
    }

    /// 起動の時に知らせること(壊れた設定を退けた、安全モードで始めた、など)を出す。
    pub fn with_notice(mut self, notes: &[String]) -> Self {
        if !notes.is_empty() {
            let mut all: Vec<String> = notes.to_vec();
            all.extend(self.win.message.take());
            self.win.message = Some(all.join("\n"));
        }
        self
    }

    /// 開始画面に出す見本。
    pub fn with_samples(mut self, s: Vec<Sample>) -> Self {
        self.home.samples = s;
        self
    }

    /// 開始画面を出す。
    pub fn show_start(mut self) -> Self {
        self.home.start = true;
        // 起動の時の無題の文書にも、新しい文書の既定の値を入れる(候補 19)
        if self.is_blank() && self.win.layout.new_doc != crate::layout::NewDoc::default() {
            self.replace_document(self.blank_document(), None);
        }
        self
    }

    /// 新しい文書(設定の「新しい文書」の既定の値が入る。候補 19)。
    pub(crate) fn blank_document(&self) -> Document {
        Document::with_properties(self.win.layout.new_doc.properties())
    }

    pub fn is_start_screen(&self) -> bool {
        self.home.start
    }

    pub fn path(&self) -> Option<&Path> {
        self.cur.work.path()
    }

    pub fn recent_files(&self) -> Vec<PathBuf> {
        self.home.recent.existing()
    }

    /// 最近使ったファイルの一覧(留めたものが先)と、見つからないかどうか。
    pub fn recent_entries(&self) -> Vec<(PathBuf, bool)> {
        self.home
            .recent
            .list()
            .into_iter()
            .map(|p| {
                let missing = self.home.recent_missing.set.contains(&p);
                (p, missing)
            })
            .collect()
    }

    /// 最近使ったファイルがあるかを、裏のスレッドで調べ直す(つながっていないネットワークの
    /// ドライブで開始画面を止めない)。結果は [`Self::poll_recent`] で受ける。
    pub(crate) fn check_recent(&mut self) {
        let list = self.home.recent.list();
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = self.win.repaint.clone();
        let spawned = std::thread::Builder::new()
            .name("最近のファイル".into())
            .spawn(move || {
                let missing = list.into_iter().filter(|p| !p.exists()).collect();
                if tx.send(missing).is_ok()
                    && let Some(c) = wake
                {
                    c.request_repaint();
                }
            });
        match spawned {
            Ok(_) => self.home.recent_missing.pending = Some(rx),
            Err(e) => log::warn!("最近のファイルを調べるスレッドを作れません: {e}"),
        }
    }

    /// 裏で調べた最近のファイルの有無を受ける(調べ終えていなければ前の結果のまま)。
    pub(crate) fn poll_recent(&mut self) {
        let m = &mut self.home.recent_missing;
        if let Some(rx) = &m.pending {
            match rx.try_recv() {
                Ok(missing) => {
                    m.set = missing;
                    m.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => m.pending = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    /// 最近使ったファイルの一覧を手入れする(U15)。変えたら保存する。
    pub fn recent_action(&mut self, path: &Path, act: RecentAction) {
        match act {
            RecentAction::Pin(pin) => self.home.recent.set_pinned(path, pin),
            RecentAction::Remove => self.home.recent.remove(path),
            RecentAction::ClearUnpinned => self.home.recent.clear_unpinned(),
            RecentAction::ShowInFolder => {
                if let Err(e) = kmb_session::show_in_folder(path) {
                    self.win.fail(e);
                }
                return;
            }
        }
        self.check_recent();
        if let Some(d) = &self.win.data_dir
            && let Err(e) = self.home.recent.save(d)
        {
            self.win.fail(e);
        }
    }

    /// 最近使ったファイルを開く。見つからなければ理由を出す(一覧からは外さない。外すのは利用者)。
    pub(crate) fn open_recent(&mut self, p: &Path) {
        if !p.exists() {
            self.home.recent_missing.set.insert(p.to_path_buf());
            self.win.message = Some(format!(
                "{} が見つかりません(動かしたか消した)。右クリックで一覧から外せます",
                p.display()
            ));
            return;
        }
        self.open_in_tab(p);
    }

    /// 保存先の無い文書の表示名(書庫から開いた文書など)。
    pub fn with_document_label(mut self, label: Option<String>) -> Self {
        self.cur.doc_label = label;
        self
    }

    /// 文書と、選んだ加工のファイルをまとめて書く。
    pub(crate) fn pack_design(&mut self) {
        self.wait();
        let name = std::path::PathBuf::from(self.document_name()).with_extension("zip");
        let Some(mut path) = self.win.dialogs.save_file(
            &self.win.t("menu-file-pack"),
            "zip",
            &["zip"],
            &name.to_string_lossy(),
        ) else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("zip");
        }
        let result = self
            .cur
            .work
            .pack(self.home.pack_options, None)
            .and_then(|packed| {
                kmb_session::write_output(&path, &packed.contents)?;
                let omitted = packed
                    .skipped
                    .iter()
                    .map(|i| format!("{}: {}", i.name, i.reason))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(format!(
                    "{} ({}): {}\n{}",
                    self.win.t("menu-file-pack"),
                    packed.included.len(),
                    path.display(),
                    omitted
                ))
            });
        match result {
            Ok(text) => self.win.message = Some(text),
            Err(e) => self.win.fail(e.to_string()),
        }
    }

    /// 文書の名前(画面と確認に出す)。
    pub fn document_name(&self) -> String {
        match (
            self.cur.work.path().and_then(|p| p.file_name()),
            &self.cur.doc_label,
        ) {
            (Some(n), _) => n.to_string_lossy().to_string(),
            (None, Some(l)) => l.clone(),
            (None, None) => "無題".to_string(),
        }
    }

    /// 文書を入れ替える(画面の状態は初めに戻す)。
    /// 前の文書を返す。
    pub(crate) fn replace_document(&mut self, doc: Document, path: Option<PathBuf>) -> Document {
        // 開いている途中だった文書には戻らない(開くのは load_path が見張り直す)
        self.cur.opening = None;
        let old = self.cur.work.replace(doc, path);
        self.cur.doc_label = None;
        self.cur.selected = None;
        // 写した加工は前の文書の機能を指すので、別の文書には貼らない(テンプレートを使う)
        self.cur.op_clip = None;
        self.cur.feature_clip = None;
        self.clear_edits();
        for e in &mut self.cur.editors {
            e.reset();
        }
        self.cur.task = None;
        // 別の文書に替えた: 走っている仕事は止める(結果を受け取る所が無い)
        if let Some(c) = self.cur.task_ctl.take() {
            c.cancel();
        }
        self.cur.picked = None;
        self.refresh_hidden();
        self.cur.data_edit = None;
        self.cur.modified = false;
        // 寸法の名前をそろえてから覚える(名前を付けただけでは変更にしない)
        self.cur.work.settle_names();
        self.cur.saved = self.cur.work.doc().data().clone();
        self.home.start = false;
        if let Some(a) = &mut self.cur.autosave {
            a.clear();
        }
        // 前の文書の計算はもう要らない。次の結果は失敗していても出す(M27 の前の形は前の文書のもの)
        self.supersede_job();
        self.cur.scene_fresh = true;
        self.cur.held.clear();
        self.recompute();
        self.restore_doc_view();
        self.cur.selected = self.last_of_space();
        old
    }

    /// 未保存の変更があれば確かめる。続けてよければ真。
    pub fn confirm_discard(&mut self) -> bool {
        // 裏で書いている保存は書き終えてから変更の有無を見る(書きかけのまま閉じない)
        self.wait_saving();
        if !self.cur.modified {
            return true;
        }
        match self.win.dialogs.unsaved(&self.document_name()) {
            Unsaved::Save => {
                self.save();
                // 閉じる前なので、書き終えるまで待つ
                self.wait_saving();
                !self.cur.modified
            }
            Unsaved::Discard => {
                if let Some(a) = &mut self.cur.autosave {
                    a.clear();
                }
                true
            }
            Unsaved::Cancel => false,
        }
    }

    /// 新しい文書を別のタブで開く(今のタブが空ならそこを使う。候補 20)。
    pub fn new_document(&mut self) {
        if !self.make_room() {
            self.replace_document(self.blank_document(), None);
        }
        self.win.message = Some("新しい文書を作りました".into());
    }

    /// ダイアログで選んで開く(別のタブに開き、前の文書は残る)。
    pub fn open_document(&mut self) {
        if let Some(p) = self.win.dialogs.open_document() {
            self.open_in_tab(&p);
        }
    }

    /// ファイルを開く(未保存の確認はしない)。形の計算は裏で行い、終わるまで前の文書を持っておく
    /// (計算の間は進み具合と「キャンセル」を出す。U8)。
    pub fn load_path(&mut self, path: &Path) -> bool {
        let Some(opened) = self.prepare_path(path) else {
            return false;
        };
        self.load_prepared(path, opened);
        true
    }

    /// 読み取ってからタブを作る。失敗したファイルのために、今の文書や形を変えない。
    pub(crate) fn prepare_path(&mut self, path: &Path) -> Option<kmb_session::OpenedDocument> {
        match kmb_session::Headless::prepare_open(
            self.cur.work.modules().clone(),
            path,
            self.blank_document(),
        ) {
            Ok(opened) => Some(opened),
            Err(e) => {
                self.win.fail(e.to_string());
                None
            }
        }
    }

    /// 読み取れた文書を開く(文書の形式は保存済み、外の図面は未保存の設計)。
    pub(crate) fn load_prepared(&mut self, path: &Path, opened: kmb_session::OpenedDocument) {
        let kmb_session::OpenedDocument {
            document,
            path: save_path,
            label,
            saved: baseline,
        } = opened;
        let before = self.cur.work.path().map(std::path::Path::to_path_buf);
        let (modified, saved) = (self.cur.modified, Box::new(self.cur.saved.clone()));
        let report = Box::new(self.cur.work.report().clone());
        let view = self.doc_view();
        let old = self.replace_document(document, save_path);
        self.cur.doc_label = label;
        if let Some(saved) = baseline {
            self.cur.saved = saved;
            self.cur.modified = self.cur.work.doc().data() != &self.cur.saved;
        }
        let back = Back::Document {
            doc: Box::new(old),
            path: before,
            modified,
            saved,
            report,
            view,
        };
        self.watch_opening(path, back);
        self.remember(path);
        self.win.message = Some(format!("{} を開きました", path.display()));
    }

    /// 計算が裏で走っていれば、開いている途中として前の状態を持っておく。
    pub(crate) fn watch_opening(&mut self, path: &Path, back: Back) {
        self.cur.opening = self.is_busy().then(|| Opening {
            name: path.file_name().map_or(path.display().to_string(), |n| {
                n.to_string_lossy().to_string()
            }),
            since: std::time::Instant::now(),
            back,
        });
    }

    /// 開いている途中か(計算が終わるまで)。
    pub fn is_opening(&self) -> bool {
        self.cur.opening.is_some()
    }

    /// 開くのをやめて、前の文書(読み込みなら読み込む前)に戻す(U8)。
    /// 1 つの機能の計算の途中ではやめられないので、その機能が終わってから前の形に戻る。
    pub fn cancel_opening(&mut self) -> bool {
        let Some(o) = self.cur.opening.take() else {
            return false;
        };
        log::info!("{} を開くのをやめる", o.name);
        match o.back {
            Back::Document {
                doc,
                path,
                modified,
                saved,
                report,
                view,
            } => {
                // 走っている計算は開いた文書のもの。結果もキャッシュも前の文書には使わない
                self.cur.work.put_back(*doc, path, *report);
                self.cur.modified = modified;
                self.cur.saved = *saved;
                self.table_stale();
                self.cur.selected = None;
                self.cur.also.clear();
                self.clear_edits();
                for e in &mut self.cur.editors {
                    e.reset();
                }
                self.cur.data_edit = None;
                // 出している形は前の文書のもの(開いた文書の形はまだ出していない)
                self.cur.scene_fresh = false;
                self.cur.held.clear();
                self.recompute();
                self.apply_doc_view(view);
                self.win.message = Some(format!("{} を開くのをやめ、前の文書に戻しました", o.name));
                // 新しいタブに開いていたなら、空のタブは閉じて前のタブへ戻る(候補 20)
                if self.tab_count() > 1 && self.is_blank() {
                    let m = self.win.message.take();
                    self.drop_tab();
                    self.win.message = m;
                }
            }
            Back::Undo => {
                self.undo();
                self.win.message = Some(format!("{} の読み込みをやめました", o.name));
            }
        }
        true
    }

    /// 開いている間の窓(進み具合・経った秒数・やめる)。計算が終わったら閉じる。
    pub(crate) fn opening_window(&mut self, ctx: &egui::Context) {
        let Some(o) = &self.cur.opening else {
            return;
        };
        if !self.is_busy() {
            log::info!(
                "{} を開き終えた({:.1} 秒)",
                o.name,
                o.since.elapsed().as_secs_f64()
            );
            self.cur.opening = None;
            return;
        }
        if o.since.elapsed() < OPENING_DELAY {
            ctx.request_repaint_after(OPENING_DELAY);
            return;
        }
        let (done, total) = self.progress().unwrap_or((0, 0));
        let title = match o.back {
            Back::Document { .. } => format!("{} を開いています", o.name),
            Back::Undo => format!("{} を読み込んでいます", o.name),
        };
        let secs = o.since.elapsed().as_secs();
        let mut cancel = false;
        egui::Window::new("開いています")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(320.0);
                ui.label(egui::RichText::new(title).strong());
                let frac = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                ui.add(
                    egui::ProgressBar::new(frac)
                        .text(format!("機能 {done} / {total} 個 ・ {secs} 秒")),
                );
                ui.weak("終わるまで、前の形を出しています。やめると前の文書に戻ります");
                if ui.button("キャンセル").clicked() {
                    cancel = true;
                }
            });
        if cancel {
            self.cancel_opening();
        }
    }

    /// 見本を開く(無題の文書として)。
    pub fn open_sample(&mut self, i: usize) {
        if let Some((name, f)) = self.home.samples.get(i).cloned() {
            self.make_room();
            self.replace_document(f(), None);
            self.cur.doc_label = Some(name.to_string());
            self.win.message = Some(format!(
                "見本「{name}」を開きました(保存するには名前を付けてください)"
            ));
        }
    }

    /// 自動保存の写しから戻す。元のパスがあればそこに保存する文書として開き、未保存の印を付ける。
    /// 元のファイルの控えは写しを取った時の物にする(写しの後でほかが保存していれば、保存の前に
    /// 知らせて上書きを選ばせる。`kmb_session::Headless::recovered_from`)。
    pub fn recover(&mut self, i: usize) {
        let Some(r) = self.home.recoveries.get(i).cloned() else {
            return;
        };
        match kmb_session::restore(&r) {
            Ok(doc) => {
                self.make_room();
                self.replace_document(doc, r.original.clone());
                self.cur.work.recovered_from(&r);
                self.cur.modified = true;
                kmb_session::discard(&r);
                self.home.recoveries.remove(i);
                self.win.message =
                    Some("自動保存の写しから戻しました。確かめてから保存してください".into());
            }
            Err(e) => self.win.fail(format!("写しを読めません: {e}")),
        }
    }

    pub fn discard_recovery(&mut self, i: usize) {
        if let Err(problem) = self.discard_recovery_at(i) {
            self.win.fail(problem);
        }
    }

    /// 一つずつ捨てる共通の口。削除の結果を確認してから一覧から外す。
    pub(crate) fn discard_recovery_at(&mut self, i: usize) -> Result<(), kmb_core::Problem> {
        let Some(recovery) = self.home.recoveries.get(i).cloned() else {
            return Ok(());
        };
        kmb_session::discard(&recovery);
        // 削除の口は戻り値を持たないため、ファイルが残っている時も成功としない。
        let detail = match recovery.file.try_exists() {
            Ok(false) => {
                self.home.recoveries.remove(i);
                log::info!("自動保存の写しを捨てた: {}", recovery.file.display());
                return Ok(());
            }
            Ok(true) => self.win.t("common-recovery-remains"),
            Err(error) => error.to_string(),
        };
        let name = recovery
            .original
            .as_ref()
            .unwrap_or(&recovery.file)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let problem = kmb_core::Problem::new(
            kmb_core::ProblemKind::File,
            self.win.t_with(
                "common-recovery-discard-error",
                &[("name", name.into()), ("reason", detail.into())],
            ),
        );
        log::error!("{}: {}", recovery.file.display(), problem);
        Err(problem)
    }

    fn remember(&mut self, path: &Path) {
        self.home.recent.push(path);
        self.check_recent();
        if let Some(d) = &self.win.data_dir
            && let Err(e) = self.home.recent.save(d)
        {
            self.win.fail(e);
        }
    }

    /// 保存する。保存先がなければ名前を付けて保存する。版の履歴に縮小図つきで残る。
    pub fn save(&mut self) {
        self.save_noted("");
    }

    /// 説明 `note` を付けて保存する(版の履歴の説明。空なら「保存」)。開いた後にファイルがほかで
    /// 書き換えられていたら保存せず、読み直すか上書きするかの札を出す(files::elsewhere_ui)。
    pub(crate) fn save_noted(&mut self, note: &str) {
        self.save_checked(note, false);
    }

    /// 保存する。`over` が偽なら、ほかで書き換えられたファイルには書かない。
    pub(crate) fn save_checked(&mut self, note: &str, over: bool) {
        self.save_checked_as(note, over, None);
    }

    /// 保存する。`asked` は名前を付けて保存で打った名前(文書の拡張子を足す前)。足して保存した時は
    /// そう知らせる。書く中身はこの手番で作り、ファイルへは裏の糸で書く(大きな文書でも画面を
    /// 止めない)。書き終えたら [`Self::saving_tick`] が受け取る。前の保存を書いている間に保存を
    /// 頼まれたら、前の保存を書き終えるのを待ってから始める(書く順を入れ替えない)。
    fn save_checked_as(&mut self, note: &str, over: bool, asked: Option<PathBuf>) {
        self.wait_saving();
        let Some(path) = self.cur.work.path().map(std::path::Path::to_path_buf) else {
            self.save_as();
            return;
        };
        let snap = self.snapshot();
        match self.cur.work.begin_save(None, Some(&snap), note, over) {
            Ok(job) => {
                let (tx, rx) = std::sync::mpsc::channel();
                let target = job.path().to_path_buf();
                let spawned = std::thread::Builder::new()
                    .name("保存".into())
                    .spawn(move || {
                        // 受け手が先に無くなっても(画面を閉じた)、書くことは終える
                        let _ = tx.send(job.write());
                    });
                if let Err(e) = spawned {
                    self.win.fail(format!("保存できません: {e}"));
                    return;
                }
                log::debug!("裏で保存を始めた: {}", target.display());
                self.cur.saving = Some(crate::doc_state::Saving {
                    done: rx,
                    data: self.cur.work.doc().data().clone(),
                    asked: asked.unwrap_or(path),
                });
                self.win.message = Some(format!("{} に保存しています…", target.display()));
            }
            // 開いた後にほかで書き換えられていた: 書かずに、読み直すか上書きするかの札を出す
            Err(_) if !over && self.cur.work.changed_elsewhere() => self.ask_elsewhere(&path),
            Err(e) => self.win.fail(format!("保存できません: {e}")),
        }
    }

    /// 裏で書いている今の文書の保存が終わっていれば受け取る(毎フレーム)。書いている間は、
    /// 終わりに気付けるよう少し後にまた描く。
    pub(crate) fn saving_tick(&mut self, ctx: &egui::Context) {
        let Some(s) = &self.cur.saving else {
            return;
        };
        match s.done.try_recv() {
            Ok(done) => self.saved(done),
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.cur.saving = None;
                self.win
                    .fail("保存できません: 書き込みが途中で止まりました".to_string());
            }
        }
    }

    /// 裏で書いている今の文書の保存を書き終えるまで待って受け取る(続けて保存する時・閉じる前)。
    pub fn wait_saving(&mut self) {
        let Some(s) = &self.cur.saving else {
            return;
        };
        match s.done.recv() {
            Ok(done) => self.saved(done),
            Err(_) => {
                self.cur.saving = None;
                self.win
                    .fail("保存できません: 書き込みが途中で止まりました".to_string());
            }
        }
    }

    /// 書き終えた保存を文書に戻す。変更の印は、保存を始めた時の中身と今の中身で決める(書いて
    /// いる間に直した分は未保存のまま残す)。
    fn saved(&mut self, done: kmb_session::SaveDone) {
        let Some(s) = self.cur.saving.take() else {
            return;
        };
        let changed = done.changed_elsewhere();
        let kept_backup = done.kept_backup();
        let path = done.path.clone();
        match self.cur.work.finish_save(done) {
            Ok(saved) => {
                self.cur.elsewhere = false;
                self.cur.saved = s.data;
                self.cur.modified = self.differs_from_saved();
                if !self.cur.modified
                    && let Some(a) = &mut self.cur.autosave
                {
                    a.clear();
                }
                self.remember(&saved);
                self.cur.versions.list = None;
                // 別の形式の拡張子の名前だった時は、文書の拡張子を足して保存した(次に開けるように)
                let other = (saved != s.asked)
                    .then(|| s.asked.extension().and_then(|e| e.to_str()))
                    .flatten();
                self.win.message = Some(match other {
                    Some(e) => format!(
                        "{} に設計の文書として保存しました(.{e} の形式が欲しい時は書き出しを\
                         使ってください)",
                        saved.display()
                    ),
                    None => format!("{} に保存しました", saved.display()),
                });
                if kept_backup {
                    let path = saved.display().to_string();
                    let backup = kmb_session::backup_path(&saved);
                    let backup = backup.file_name().unwrap_or_default().to_string_lossy();
                    let args = [
                        ("path", path.into()),
                        ("backup", backup.into_owned().into()),
                    ];
                    let text = self.win.t_with("common-save-kept-backup", &args);
                    self.win.warn(text);
                }
            }
            // 書き終える前にほかで書き換えられた: 置き換えずに、同じ札を出す
            Err(_) if changed => self.ask_elsewhere(&path),
            Err(e) => self.win.fail(format!("保存できません: {e}")),
        }
    }

    /// 保存先を選んで保存する。
    pub fn save_as(&mut self) {
        let ext = kmb_core::DOCUMENT_EXTENSION;
        let name = self.document_name();
        // 古い拡張子の文書も、今の拡張子で保存する
        let stem = kmb_core::DOCUMENT_EXTENSIONS
            .iter()
            .find_map(|e| name.strip_suffix(e).and_then(|s| s.strip_suffix('.')))
            .unwrap_or(&name);
        let name = format!("{stem}.{ext}");
        let Some(p) = self.win.dialogs.save_document(&name) else {
            return;
        };
        // 拡張子の無い名前と別の形式の拡張子の名前は、文書の拡張子を足して保存する(次に開けるように)
        self.cur.work.set_path(Some(kmb_session::document_path(&p)));
        self.save_checked_as("", false, Some(p));
    }

    /// 今すぐ、変更のある文書(手前と裏のタブ)の写しを書き、書いた数を返す。描画の装置を失って
    /// 開き直す前など、次の自動保存を待てない時に使う。設定で自動保存を切っていても書く
    /// (写しは次の起動の開始画面から戻せる)。データフォルダが無ければ書けない文書は数えない。
    /// 書けない文書があっても残りは書き、最初の誤りを返す。
    pub fn write_recovery_now(&mut self) -> Result<usize, String> {
        let now = SystemTime::now();
        let mut written = 0;
        let mut failed = None;
        let parked = self
            .win
            .doc_tabs
            .iter_mut()
            .filter_map(|t| t.parked.as_deref_mut());
        for doc in std::iter::once(&mut self.cur).chain(parked) {
            match doc.write_recovery_now(now) {
                Ok(true) => written += 1,
                Ok(false) => {}
                Err(e) => {
                    failed.get_or_insert(e);
                }
            }
        }
        failed.map_or(Ok(written), Err)
    }

    /// 自動保存の時なら写しを書く。毎フレーム呼ぶ。
    /// 間隔は設定の「自動保存」(0 分ならしない)。裏のタブも書く(手前のタブ
    /// だけを書くと、変更してから別のタブへ移った後に落ちた時、その変更が消える)。
    /// 次の自動保存までの長さ(どの文書も書く物が無ければ `None`)を返す。画面は何もしない間は
    /// 描き直さないので、呼ぶ側はこの時に描き直しを予約する(予約しないと、窓を触らない間は
    /// 自動保存も止まる)。
    pub(crate) fn autosave_tick(&mut self, now: SystemTime) -> Option<std::time::Duration> {
        let minutes = self.win.layout.autosave_minutes;
        if minutes == 0 {
            return None;
        }
        let interval = std::time::Duration::from_secs(u64::from(minutes) * 60);
        let mut failed = self.cur.autosave_own(now, interval).err();
        for tab in &mut self.win.doc_tabs {
            if let Some(w) = &mut tab.parked
                && let Err(e) = w.autosave_own(now, interval)
            {
                failed.get_or_insert(e);
            }
        }
        if let Some(e) = failed {
            self.win.fail(format!("自動保存できません: {e}"));
        }
        let parked = self.win.doc_tabs.iter().filter_map(|t| t.parked.as_deref());
        std::iter::once(&self.cur)
            .chain(parked)
            .filter_map(|d| d.autosave_wait(now))
            .min()
    }

    /// 開始画面の下の帯。
    pub(crate) fn start_status(&mut self, ui: &mut egui::Ui) {
        let l = crate::theme::look(ui.ctx());
        ui.horizontal_centered(|ui| {
            let t = self
                .win
                .message
                .clone()
                .unwrap_or_else(|| self.win.t("frame-status-files-local"));
            let c = if self.win.message.is_some() {
                l.pal.warn
            } else {
                l.pal.ink2
            };
            ui.label(egui::RichText::new(t).size(crate::theme::fs(11.5)).color(c));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(concat!("kieMonoBench ", env!("CARGO_PKG_VERSION")))
                        .size(crate::theme::fs(11.5))
                        .color(l.pal.ink2),
                );
            });
        });
    }

    /// 「ファイル」のメニュー。
    pub(crate) fn file_menu(&mut self, ui: &mut egui::Ui) {
        let r = crate::theme::menu_trigger(ui, "file", &self.win.t("menu-file"));
        egui::Popup::menu(&r).show(|ui| {
            // 名前とキーの間は字 3 つぶん空ける(キーの名前は訳さない)
            let with_key = |name: String, key: &str| format!("{name}   {key}");
            if ui
                .button(with_key(self.win.t("menu-file-new"), "Ctrl+N"))
                .clicked()
            {
                self.new_document();
                ui.close();
            }
            if ui
                .button(with_key(self.win.t("menu-file-open"), "Ctrl+O"))
                .clicked()
            {
                self.open_document();
                ui.close();
            }
            let recent = self.recent_entries();
            ui.add_enabled_ui(!recent.is_empty(), |ui| {
                ui.menu_button(self.win.t("menu-file-recent"), |ui| {
                    let mut act = None;
                    for (p, missing) in recent {
                        let id = match (self.home.recent.is_pinned(&p), missing) {
                            (false, false) => None,
                            (true, false) => Some("menu-file-recent-pinned"),
                            (false, true) => Some("menu-file-recent-missing"),
                            (true, true) => Some("menu-file-recent-pinned-missing"),
                        };
                        let path = p.display().to_string();
                        let text = match id {
                            Some(id) => self.win.t_with(id, &[("path", path.as_str().into())]),
                            None => path,
                        };
                        let r = ui.add_enabled(!missing, egui::Button::new(text));
                        if r.clicked() {
                            self.open_recent(&p);
                            ui.close();
                        }
                        if missing {
                            // 見つからないものは押せないので、横に外すボタンを出す
                            r.on_disabled_hover_text(self.win.t("menu-file-recent-missing-tip"));
                        }
                    }
                    ui.separator();
                    if ui
                        .button(self.win.t("menu-file-recent-clear"))
                        .on_hover_text(self.win.t("menu-file-recent-clear-tip"))
                        .clicked()
                    {
                        act = Some(RecentAction::ClearUnpinned);
                        ui.close();
                    }
                    if let Some(a) = act {
                        self.recent_action(Path::new(""), a);
                    }
                });
            });
            ui.separator();
            if ui
                .button(with_key(self.win.t("menu-file-save"), "Ctrl+S"))
                .clicked()
            {
                self.save();
                ui.close();
            }
            if ui
                .button(with_key(self.win.t("menu-file-save-as"), "Ctrl+Shift+S"))
                .clicked()
            {
                self.save_as();
                ui.close();
            }
            if ui
                .add_enabled(
                    self.cur.work.path().is_some(),
                    egui::Button::new(self.win.t("menu-file-versions")),
                )
                .on_hover_text(self.win.t("menu-file-versions-tip"))
                .on_disabled_hover_text(self.win.t("menu-file-versions-disabled-tip"))
                .clicked()
            {
                self.cur.versions.open = true;
                self.cur.versions.list = None;
                ui.close();
            }
            if ui
                .button(self.win.t("menu-file-properties"))
                .on_hover_text(self.win.t("menu-file-properties-tip"))
                .clicked()
            {
                self.open_properties();
                ui.close();
            }
            ui.separator();
            egui::containers::menu::SubMenuButton::new(self.win.t("menu-file-pack"))
                .config(
                    egui::containers::menu::MenuConfig::new()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                )
                .ui(ui, |ui| {
                    ui.label(self.win.t("menu-file-pack-tip"));
                    ui.checkbox(
                        &mut self.home.pack_options.gcode,
                        self.win.t("menu-file-pack-gcode"),
                    );
                    ui.checkbox(
                        &mut self.home.pack_options.sheet,
                        self.win.t("menu-file-pack-sheet"),
                    );
                    ui.checkbox(
                        &mut self.home.pack_options.models,
                        self.win.t("menu-file-pack-models"),
                    );
                    if ui.button(self.win.t("menu-file-pack-write")).clicked() {
                        self.pack_design();
                        ui.close();
                    }
                });
            // ファイルを読み書きする操作(STEP の読み込み、STL・STEP の書き出しなど)
            let imports: Vec<_> = self
                .actions()
                .into_iter()
                .filter(|a| {
                    a.is_at(kmb_core::Place::FileMenu) || !matches!(a.input, kmb_core::Input::None)
                })
                .collect();
            for a in &imports {
                if crate::action_button(ui, a).clicked() {
                    self.run_action(&a.id);
                    ui.close();
                }
            }
            if !imports.is_empty() {
                ui.separator();
            }
            if ui.button(self.win.t("menu-file-home")).clicked() {
                self.show_home();
                ui.close();
            }
        });
    }
}
