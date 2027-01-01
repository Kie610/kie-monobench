//! ファイルの扱いと、画面を持たない作業([`Headless`])。画面(kmb-ui)・CLI・MCP が共通で使う。
//! コアと、測る計算(kmb-measure)と、形を絵にする計算(kmb-render の picture)にだけ依存する。
//!
//! - 保存は同じフォルダの一時ファイルに書いてから置き換え、直前の版を `.bak` に残す
//!   (書いている途中で落ちても、元のファイルは壊れない)。
//! - 自動保存は、ユーザーのデータフォルダの `recovery` に復旧用の写しを書く。
//!   保存したら消す。起動時に残っていれば、開始画面で復旧できる。
//! - 最近使ったファイルは、データフォルダの `recent.json` に持つ。読めなければ空とみなす
//!   (設定ファイルのせいで起動できなくしない)。
//! - クラッシュ報告は、データフォルダの `crash` に残す(送信しない。[`crash`])。
//! - ログは、データフォルダの `logs` に残す(送信しない。[`logging`])。
//! - 保存のたびに、文書の横の `.jc/history` に版を残す([`history`]。書けなくても保存は成功のまま)。

pub mod canvas;
pub mod components;
pub mod crash;
pub mod disk;
pub mod doc_view;
pub mod edit;
pub mod filters;
pub mod gallery;
mod headless;
pub mod history;
mod inspect;
pub mod library;
pub mod live;
pub mod near;
pub use inspect::{MeasurePick, PictureSpec, body_material};
pub mod logging;
pub mod organize;
mod output_guard;
pub mod output_names;
pub mod param_batch;
mod param_guard;
pub mod param_io;
use disk::Baseline;
pub use param_guard::ConfigurationIssue;
pub use save_job::{SaveDone, SaveJob};
pub mod params;
pub mod projects;
mod retry;
pub mod roots;
pub mod run_args;
mod save_job;
pub mod startup;
pub mod tidy;
pub use headless::{
    After, BodyMass, Handled, Headless, OpenedDesign, OpenedDocument, PackOptions, PackSkipped,
    Packed, Picks, Polled, Ran, Recomputed, Settled, SheetFacts, Stopper, load_design,
};

use kmb_core::Document;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// 文書を管理する共通の操作。
pub fn module() -> kmb_core::Module {
    kmb_core::Module::commands("kmb-session")
        .with_extension(param_batch::Commands)
        .with_extension(kmb_measure::PointCommands)
}

/// 最近使ったファイルの数の上限。
pub const RECENT_MAX: usize = 10;
/// 自動保存の間隔。
pub const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// データフォルダの名前。
pub const DATA_DIR_NAME: &str = "kie-monobench";
/// 改名の前のデータフォルダの名前。中身は新しいフォルダへ写して引き継ぐ(`carry_over`)。
pub const OLD_DATA_DIR_NAME: &str = "jisaku-cadcam";

/// ユーザーのデータフォルダ。Windows は `%APPDATA%\kie-monobench`、
/// それ以外は `$XDG_DATA_HOME/kie-monobench` か `~/.local/share/kie-monobench`。
/// 新しいフォルダが無く、改名の前のフォルダがあれば、その中身を写してから返す。
pub fn default_data_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }?;
    let dir = base.join(DATA_DIR_NAME);
    // 写せなくても新しいフォルダで始める(設定は既定になるが、起動は止めない)
    if let Err(e) = carry_over(&base.join(OLD_DATA_DIR_NAME), &dir) {
        eprintln!("前のデータフォルダを引き継げません: {e}");
    }
    Some(dir)
}

/// 改名の前のデータフォルダ `old` の中身(設定・並び・窓の記憶など)を `new` へ写す。
/// `new` が既にあるか `old` が無ければ何もしない。ログ(`logs`)は写さない。
/// 前の版に戻した時のため、`old` は消さずに残す。途中で切れても半分だけの `new` を残さないよう、
/// 隣のフォルダへ写してから名前を替える。写したら true。
pub fn carry_over(old: &Path, new: &Path) -> std::io::Result<bool> {
    if new.exists() || !old.is_dir() {
        return Ok(false);
    }
    let moving = new.with_extension("moving");
    let _ = std::fs::remove_dir_all(&moving);
    copy_tree(old, &moving, &[logging::LOG_DIR_NAME])?;
    std::fs::rename(&moving, new)?;
    Ok(true)
}

/// `from` の下を `to` へ写す。`skip` は直下で写さない名前。
fn copy_tree(from: &Path, to: &Path, skip: &[&str]) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if skip.iter().any(|s| name == *s) {
            continue;
        }
        let kind = e.file_type()?;
        if kind.is_dir() {
            copy_tree(&e.path(), &to.join(&name), &[])?;
        } else if kind.is_file() {
            std::fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// 文書のファイルを読む。
pub fn load(path: &Path) -> Result<Document, kmb_core::Problem> {
    let r = std::fs::File::open(path)
        .map_err(|error| document_read_error(path, error))
        .and_then(|mut file| read_document(&mut file, path));
    match &r {
        Ok(d) => log::info!(
            "開いた: {} (機能 {} 個)",
            path.display(),
            d.data().features.len()
        ),
        Err(e) => log::error!("開けない: {e}"),
    }
    r
}

fn document_read_error(path: &Path, error: impl std::fmt::Display) -> kmb_core::Problem {
    kmb_core::Problem::new(
        kmb_core::ProblemKind::File,
        format!("{} を読めません: {error}", path.display()),
    )
}

fn read_document(
    reader: &mut impl std::io::Read,
    path: &Path,
) -> Result<Document, kmb_core::Problem> {
    let mut bytes = read_document_header(reader, path)?;
    reader
        .read_to_end(&mut bytes)
        .map_err(|error| document_read_error(path, error))?;
    let text = std::str::from_utf8(&bytes).map_err(|error| document_read_error(path, error))?;
    Document::from_json(text).map_err(|error| format!("{}: {error}", path.display()).into())
}

/// 文書と図面の読み手が共通で通す、先頭の印の検査。
fn read_document_header(
    reader: &mut impl std::io::Read,
    path: &Path,
) -> Result<Vec<u8>, kmb_core::Problem> {
    use std::io::Read;
    let mut bytes = Vec::with_capacity(6);
    reader
        .by_ref()
        .take(6)
        .read_to_end(&mut bytes)
        .map_err(|error| document_read_error(path, error))?;
    if let Some(problem) = dwg_problem(&bytes) {
        return Err(problem);
    }
    Ok(bytes)
}

/// ファイルの先頭の印を、文字コードや拡張子の解釈に先立って見分ける。
fn dwg_problem(bytes: &[u8]) -> Option<kmb_core::Problem> {
    let header = bytes.get(..6)?;
    if !header.starts_with(b"AC10") {
        return None;
    }
    let texts = kmb_i18n::Catalog::new();
    // 共通の読み込み口は表示の言語を受け取らず、ファイルの誤りを日本語の既定で返す。
    let lang = kmb_i18n::Lang::Ja;
    let mut message = texts.text(lang, "common-open-dwg");
    if let Ok(version) = std::str::from_utf8(header)
        && header.iter().all(u8::is_ascii_alphanumeric)
    {
        message.push_str(" (");
        message.push_str(&texts.text_with(
            lang,
            "common-open-dwg-version",
            &[("version", version.into())],
        ));
        message.push(')');
    }
    Some(kmb_core::Problem::new(
        kmb_core::ProblemKind::Unavailable,
        message,
    ))
}

/// `path` の直前の版の置き場所(`部品.json` なら `部品.json.bak`)。
pub fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

/// 壊れない書き込み。同じフォルダの一時ファイルに書いて置き換える。
/// `backup` が真で元のファイルがあれば、元を `.bak` に残す。元が JSON として壊れていて、今の `.bak` が
/// 壊れていない時は、`.bak` を替えない。
pub fn write_atomic(path: &Path, contents: impl AsRef<[u8]>, backup: bool) -> Result<(), String> {
    let steps = &mut retry::RealSteps;
    write_atomic_with(path, contents.as_ref(), backup, &Baseline::Any, steps)
        .map(|_| ())
        .map_err(WriteError::into_text)
}

/// 直前の版を `.bak` に残す壊れない書き込み。`path` が `base` から変わっていたら置き換えずに断る。
/// 元が壊れていたので `.bak` を替えなかった時は真を返す。
pub(crate) fn replace_unless_changed(
    path: &Path,
    contents: &[u8],
    base: &Baseline,
) -> Result<bool, WriteError> {
    write_atomic_with(path, contents, true, base, &mut retry::RealSteps)
}

/// 壊れない書き込みができなかった理由。
#[derive(Debug)]
pub(crate) enum WriteError {
    /// ほかで書き換えられた(作られた)ので、置き換えなかった
    Changed(String),
    /// 書けない
    Failed(String),
}

impl WriteError {
    pub(crate) fn text(&self) -> &str {
        match self {
            WriteError::Changed(e) | WriteError::Failed(e) => e,
        }
    }

    pub(crate) fn into_text(self) -> String {
        match self {
            WriteError::Changed(e) | WriteError::Failed(e) => e,
        }
    }
}

/// ほかで書き換えられたファイルへ保存しない時の文。
pub(crate) fn changed_note(path: &Path) -> String {
    format!(
        "{} は開いた後にほかで書き換えられています。保存するとその変更が消えるので、\
         保存しませんでした(読み直すか、上書きしてよければ上書きを選んでください)",
        path.display()
    )
}

/// [`write_atomic`] と [`replace_unless_changed`] の中身。1 回の動きを `steps` から呼ぶ(試験は偽の
/// 動きに替える)。`base` とは、`.bak` に写す前と置き換える直前に比べる。掴まれて試し直す時は、待つ
/// 間に掴んでいたソフトが書き換えるので、置き換えを試すたびに比べ直す。元が壊れていたので `.bak` を
/// 替えなかった時は真を返す。
fn write_atomic_with(
    path: &Path,
    contents: &[u8],
    backup: bool,
    base: &Baseline,
    steps: &mut dyn retry::Steps,
) -> Result<bool, WriteError> {
    let changed = std::cell::Cell::new(false);
    let look = |s: &mut dyn retry::Steps| match base.changed_now(path) {
        Ok(false) => Ok(()),
        // 書いている最中のソフトが手放すのを待って読み直す
        Err(e) if retry::is_held(&e, s.windows()) => Err(e),
        // 変わったか、大きさか更新時刻が変わったのに中身を確かめられない
        Ok(true) | Err(_) => {
            changed.set(true);
            Err(std::io::ErrorKind::AlreadyExists.into())
        }
    };
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().ok_or_else(|| {
        WriteError::Failed(format!("{} はファイルのパスではありません", path.display()))
    })?;
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(name);
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = dir.join(tmp_name);
    retry::retry(
        steps,
        &format!("一時ファイルを書く {}", tmp.display()),
        |s| s.write(&tmp, contents),
    )
    .map_err(|g| {
        let _ = std::fs::remove_file(&tmp);
        WriteError::Failed(format!(
            "{} に書けません{}: {}",
            tmp.display(),
            held_note(&g),
            g.error
        ))
    })?;
    let refuse = || {
        let _ = std::fs::remove_file(&tmp);
        WriteError::Changed(changed_note(path))
    };
    let mut kept = false;
    if backup && path.exists() {
        let bak = backup_path(path);
        let copied = retry::retry(steps, &format!("元を写す {}", bak.display()), |s| {
            look(s)?;
            kept = only_backup_is_whole(path, &bak)?;
            if kept { Ok(()) } else { s.copy(path, &bak) }
        });
        if changed.get() {
            return Err(refuse());
        }
        if let Err(g) = copied {
            let _ = std::fs::remove_file(&tmp);
            return Err(WriteError::Failed(format!(
                "{} を残せません{}: {}",
                bak.display(),
                held_note(&g),
                g.error
            )));
        }
        if kept {
            log::warn!(
                "{} は壊れているので {} に写さず、前の控えを残した",
                path.display(),
                bak.display()
            );
        }
    }
    retry::retry(steps, &format!("置き換える {}", path.display()), |s| {
        look(s)?;
        s.rename(&tmp, path)
    })
    .map_err(|g| {
        if changed.get() {
            return refuse();
        }
        // 掴まれたままで諦めた時は、書いた中身を一時ファイルに残して場所を伝える(作業を失わない)。
        // ほかの誤りは置き換えても直らないので消す。
        WriteError::Failed(if g.tries > 1 {
            format!(
                "{} に置き換えられません{}。書いた中身は {} に残しました: {}",
                path.display(),
                held_note(&g),
                tmp.display(),
                g.error
            )
        } else {
            let _ = std::fs::remove_file(&tmp);
            format!("{} に置き換えられません: {}", path.display(), g.error)
        })
    })?;
    Ok(kept)
}

/// 元 `path` が壊れていて、控え `bak` は壊れていないか。壊れた元で `.bak` を置き換えると、戻せる
/// 中身が無くなる。控えを読むのは元が壊れている時だけ。
fn only_backup_is_whole(path: &Path, bak: &Path) -> std::io::Result<bool> {
    if is_whole_json(&std::fs::read(path)?) {
        return Ok(false);
    }
    match std::fs::read(bak) {
        Ok(b) => Ok(is_whole_json(&b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// 中身が JSON として最後まで読めるか。文書は組み立てない(大きな文書の保存を遅くしないため。この版で
/// 開けない新しい形式の文書も、壊れた物とは見ない)。
fn is_whole_json(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .is_ok_and(|t| serde_json::from_str::<serde::de::IgnoredAny>(t).is_ok())
}

/// 掴まれて諦めた時に誤りの文へ足す理由(試し直していなければ空)。
fn held_note(g: &retry::Gave) -> String {
    if g.tries > 1 {
        format!(
            "(ほかのソフトがファイルを使っている恐れ。{} 回、合わせて {:.1} 秒試しました)",
            g.tries,
            g.waited.as_secs_f64()
        )
    } else {
        String::new()
    }
}

/// 書き出したファイル(G-code・STL・画像・表など)を壊れない書き込みで置き、ログに残す。画面・CLI・
/// MCP・[`Headless`] の書き出しはみなここを通す(途中で落ちても半分のファイルを残さず、ログも必ず残す)。
/// 行き先が設計のファイルなら、書かずに入力の誤りで断る。文書の保存は [`save`] などを使う。
pub fn write_output(path: &Path, contents: &[u8]) -> Result<(), kmb_core::Problem> {
    let r = output_guard::check(path).and_then(|()| {
        write_atomic(path, contents, false)
            .map_err(|e| kmb_core::Problem::new(kmb_core::ProblemKind::File, e))
    });
    match &r {
        Ok(()) => log::info!("書き出した: {}({} バイト)", path.display(), contents.len()),
        Err(e) => log::warn!("書き出せない: {e}"),
    }
    r
}

/// 文書を保存する名前。拡張子が文書の物(`kmb_core::DOCUMENT_EXTENSIONS`、大文字も同じ)でなければ、
/// 後ろに文書の拡張子を足す(`部品.step` → `部品.step.kmb`、`部品` → `部品.kmb`)。別の形式の拡張子の
/// 名前に文書を書くと、次に開く時にその形式として読まれたり、開く窓やフォルダの一覧に出なかったり
/// して、保存した設計を開けなくなるため。別の形式に黙って書き出すこともしない(それは書き出し)。
pub fn document_path(path: &Path) -> PathBuf {
    let ours = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        kmb_core::DOCUMENT_EXTENSIONS
            .iter()
            .any(|d| e.eq_ignore_ascii_case(d))
    });
    if ours {
        return path.to_path_buf();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(kmb_core::DOCUMENT_EXTENSION);
    PathBuf::from(name)
}

/// 文書を保存する(壊れない書き込み、直前の版を `.bak` に残す)。版の履歴にも残す(縮小図なし)。
pub fn save(path: &Path, doc: &Document) -> Result<(), String> {
    save_with(path, doc, &history::Snapshot::default(), "")
}

/// 文書を保存し、版の履歴に `snap`(縮小図と形の数)と説明 `note` を付けて残す。
/// 履歴を書けなくても保存は成功のまま(ログに残す)。
pub fn save_with(
    path: &Path,
    doc: &Document,
    snap: &history::Snapshot,
    note: &str,
) -> Result<(), String> {
    SaveJob::new(path, doc, snap.clone(), note)
        .write()
        .result
        .map(|_| ())
        .map_err(WriteError::into_text)
}

/// 新しいファイル `path` に文書を保存する。もう在るか、書き終える前にほかが同じ名前で作ったら、
/// 上書きせずに断る。
pub fn save_new(path: &Path, doc: &Document) -> Result<(), String> {
    SaveJob::new(path, doc, history::Snapshot::default(), "")
        .unless_changed(Baseline::Absent)
        .write()
        .result
        .map(|_| ())
        .map_err(WriteError::into_text)
}

/// 最近使ったファイル(新しい順)。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub files: Vec<PathBuf>,
    /// 留めたファイル(一覧の先頭にいつも出し、数の上限と「一覧を消す」で消えない。U15)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<PathBuf>,
}

impl Recent {
    fn file(dir: &Path) -> PathBuf {
        dir.join("recent.json")
    }

    /// 読めなければ空(設定のせいで起動できなくしない)。
    pub fn load(dir: &Path) -> Recent {
        std::fs::read_to_string(Self::file(dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} を作れません: {e}", dir.display()))?;
        let s = serde_json::to_string_pretty(self).expect("JSON にできる");
        write_atomic(&Self::file(dir), &s, false)
    }

    /// 先頭に足す(同じものは前から消す)。
    pub fn push(&mut self, path: &Path) {
        let p = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.files.retain(|f| f != &p);
        self.files.insert(0, p);
        self.files.truncate(RECENT_MAX);
    }

    /// 出す順の一覧: 留めたもの、その後に留めていないもの(新しい順)。
    pub fn list(&self) -> Vec<PathBuf> {
        let mut v = self.pinned.clone();
        v.extend(
            self.files
                .iter()
                .filter(|f| !self.pinned.contains(f))
                .cloned(),
        );
        v
    }

    /// 今はないファイルを除いた一覧。
    pub fn existing(&self) -> Vec<PathBuf> {
        self.list().into_iter().filter(|p| p.exists()).collect()
    }

    pub fn is_pinned(&self, path: &Path) -> bool {
        self.pinned.iter().any(|p| p == path)
    }

    /// 留める・留めを外す。
    pub fn set_pinned(&mut self, path: &Path, pin: bool) {
        self.pinned.retain(|p| p != path);
        if pin {
            self.pinned.push(path.to_path_buf());
        }
    }

    /// ファイルを移した・名前を変えた時に、一覧のパスを付け替える(並びとピン留めはそのまま)。
    pub fn moved(&mut self, from: &Path, to: &Path) {
        for p in self.files.iter_mut().chain(self.pinned.iter_mut()) {
            if p == from {
                *p = to.to_path_buf();
            }
        }
    }

    /// フォルダ `from` を `to` へ移した後に、中のファイルのパスを付け替える。
    pub fn moved_folder(&mut self, from: &Path, to: &Path) {
        for p in self.files.iter_mut().chain(self.pinned.iter_mut()) {
            if let Ok(rest) = p.strip_prefix(from) {
                *p = to.join(rest);
            }
        }
    }

    /// 一覧から外す(留めていても外す。ファイルは消さない)。
    pub fn remove(&mut self, path: &Path) {
        self.files.retain(|p| p != path);
        self.pinned.retain(|p| p != path);
    }

    /// 留めていないものを一覧から外す。
    pub fn clear_unpinned(&mut self) {
        let pinned = self.pinned.clone();
        self.files.retain(|p| pinned.contains(p));
    }
}

/// ファイルのあるフォルダを OS のファイルの窓で開く(Windows と macOS はファイルを選んだ状態で)。
/// 窓を開くのは OS に任せ、待たない。パッケージは足さない(std の `Command`)。
pub fn show_in_folder(path: &Path) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|d| d.exists())
        .ok_or_else(|| format!("{} のフォルダが見つかりません", path.display()))?;
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("explorer");
        if path.exists() {
            // explorer は `/select,` とパスを 1 つの引数で受ける
            let mut arg = std::ffi::OsString::from("/select,");
            arg.push(path.as_os_str());
            c.arg(arg);
        } else {
            c.arg(dir);
        }
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        if path.exists() {
            c.arg("-R").arg(path);
        } else {
            c.arg(dir);
        }
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(dir);
        c
    };
    log::info!("フォルダを開く: {}", dir.display());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("フォルダを開けません({}): {e}", dir.display()))
}

/// フォルダそのものを OS のファイルの窓で開く(エクスプローラー・Finder など。待たない)。
pub fn open_folder(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} が見つかりません", dir.display()));
    }
    let prog = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    log::info!("フォルダを開く: {}", dir.display());
    std::process::Command::new(prog)
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("フォルダを開けません({}): {e}", dir.display()))
}

/// 自動保存の写し 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Recovery {
    /// 写しのファイル
    pub file: PathBuf,
    /// 元の文書のパス(無題なら `None`)
    pub original: Option<PathBuf>,
    pub saved_at: SystemTime,
    /// 写しを取った時に文書が基にしていた元のファイルの控え(開いた時か最後に保存した時の物)。
    /// 前の版の写しと、元のファイルが無かった時は `None`。
    pub base: Option<disk::DiskStamp>,
}

#[derive(Serialize, Deserialize)]
struct RecoveryFile {
    original: Option<PathBuf>,
    #[serde(default)]
    base: Option<disk::DiskStamp>,
    document: serde_json::Value,
}

/// 自動保存。変更があれば `AUTOSAVE_INTERVAL` ごとに写しを書く。
#[derive(Debug)]
pub struct Autosave {
    dir: PathBuf,
    /// この作業の写しの名前(起動ごとに変わる)
    name: String,
    last: Option<SystemTime>,
    pub interval: Duration,
}

impl Autosave {
    /// `data_dir` の下の `recovery` に書く。
    pub fn new(data_dir: &Path) -> Autosave {
        // 文書のタブごとに 1 つ作るので、同じ時刻でも名前が重ならないよう通し番号を足す
        static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = if seq == 0 {
            format!("{stamp}-{}.json", std::process::id())
        } else {
            format!("{stamp}-{}-{seq}.json", std::process::id())
        };
        Autosave {
            dir: data_dir.join("recovery"),
            name,
            last: None,
            interval: AUTOSAVE_INTERVAL,
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join(&self.name)
    }

    /// 書く時か。最初の変更からも `interval` 待つ。
    pub fn due(&mut self, now: SystemTime, modified: bool) -> bool {
        if !modified {
            self.last = None;
            return false;
        }
        match self.last {
            None => {
                self.last = Some(now);
                false
            }
            Some(t) => now.duration_since(t).unwrap_or_default() >= self.interval,
        }
    }

    /// 次に書く時までの長さ。変更が無い・まだ数え始めていない時は `None`。
    /// 画面は何もしない間は描き直さないので、この時に起きるよう描き直しを予約する。
    pub fn wait(&self, now: SystemTime, modified: bool) -> Option<Duration> {
        let since = self.last.filter(|_| modified)?;
        Some(
            self.interval
                .saturating_sub(now.duration_since(since).unwrap_or_default()),
        )
    }

    /// 写しを書く。書けなくても次の間隔までは試し直さない(毎こま試して誤りとログを重ねない)。
    /// `base` は元のファイルの控え([`Headless::disk_stamp`])。戻した時の比べる基準にする。
    pub fn write(
        &mut self,
        doc: &Document,
        original: Option<&Path>,
        base: Option<&disk::DiskStamp>,
        now: SystemTime,
    ) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| format!("{} を作れません: {e}", self.dir.display()))?;
        let f = RecoveryFile {
            original: original.map(Path::to_path_buf),
            base: base.cloned(),
            document: serde_json::from_str(&doc.to_json()).expect("文書は JSON"),
        };
        self.last = Some(now);
        write_atomic(
            &self.file(),
            serde_json::to_string(&f).expect("JSON にできる"),
            false,
        )
        .inspect_err(|e| log::error!("自動保存できない: {e}"))?;
        log::info!("自動保存した: {}", self.file().display());
        Ok(())
    }

    /// 保存した(または変更を捨てた)ので写しを消す。
    pub fn clear(&mut self) {
        let _ = std::fs::remove_file(self.file());
        self.last = None;
    }
}

/// PC 全体の設定のファイル(データフォルダの中。設定の名前ごとの値)。
pub const SETTINGS_FILE: &str = "settings.json";

/// 設定のファイルにあったが、モジュールが断った値(型の違い・範囲の外・新しい版の形など)。
/// 次に設定を書く時、その設定を読んだ後に変えていなければ、断った元の値をそのまま書き戻す
/// (既定の値で上書きすると、新しい版のアプリで決めた値や手で直した値が黙って消えるため)。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeptSettings(std::collections::BTreeMap<String, KeptSetting>);

#[derive(Debug, Clone, PartialEq)]
struct KeptSetting {
    /// ファイルにあった元の値
    original: serde_json::Value,
    /// 断った後にモジュールが持っていた値(これと違えば、読んだ後に変えた)
    loaded: serde_json::Value,
}

impl KeptSettings {
    /// 残している設定の名前。
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

/// データフォルダの設定を読み、モジュールに当てる。当てられない設定は飛ばし、理由と、断った値の
/// 控え([`KeptSettings`]。[`save_settings`] に渡す)を返す。ファイルがなければ何もしない。
pub fn load_settings(ext: &kmb_core::Extensions, data_dir: &Path) -> (Vec<String>, KeptSettings) {
    let path = data_dir.join(SETTINGS_FILE);
    let mut kept = KeptSettings::default();
    let Ok(s) = std::fs::read_to_string(&path) else {
        return (Vec::new(), kept);
    };
    let v: serde_json::Value = match serde_json::from_str(&s) {
        Ok(v) => v,
        Err(e) => return (vec![format!("{} を読めません: {e}", path.display())], kept),
    };
    let Some(map) = v.as_object() else {
        return (vec![format!("{} の形が違います", path.display())], kept);
    };
    let errors: Vec<String> = map
        .iter()
        .filter_map(|(id, value)| {
            let e = ext.set_settings(id, value).err()?;
            // モジュールが知っている設定なら、元の値を控えて書き戻す(知らない設定は書く時に
            // ファイルの値をそのまま残すので控えは要らない)
            let now = ext.settings().into_iter().find(|s| &s.id == id);
            Some(match now {
                Some(now) => {
                    kept.0.insert(
                        id.clone(),
                        KeptSetting {
                            original: value.clone(),
                            loaded: now.value,
                        },
                    );
                    format!(
                        "設定「{id}」を使えません: {e}(今回は初めの値で動きます。ファイルの値は\
                         変えずに残します)"
                    )
                }
                None => format!("設定「{id}」を使えません: {e}"),
            })
        })
        .collect();
    log::info!("設定を読んだ: {} (項目 {} 個)", path.display(), map.len());
    for e in &errors {
        log::warn!("{e}");
    }
    (errors, kept)
}

/// 今の設定をデータフォルダに書く。このアプリの知らない設定(外したモジュールのもの)は残し、
/// 直前の中身を `.bak` に残す。読めないファイル(壊れた JSON・表でない)は上書きせず、
/// `settings.json.broken-<時刻>` に移してから今の設定で作る(黙って既定で上書きすると、ほかの
/// モジュールの設定ごと消える)。読んだ時に断った設定(`kept`)は、その後に変えていなければ元の値を
/// 書き、変えていれば変えた値を書いて控えから外す。
pub fn save_settings(
    ext: &kmb_core::Extensions,
    data_dir: &Path,
    kept: &mut KeptSettings,
) -> Result<(), String> {
    let path = data_dir.join(SETTINGS_FILE);
    let mut map = match std::fs::read_to_string(&path) {
        Ok(s) => match serde_json::from_str::<serde_json::Value>(&s) {
            Ok(serde_json::Value::Object(m)) => m,
            _ => {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let aside = data_dir.join(format!("{SETTINGS_FILE}.broken-{stamp}"));
                std::fs::rename(&path, &aside).map_err(|e| {
                    format!(
                        "読めない {} を {} に移せません: {e}",
                        path.display(),
                        aside.display()
                    )
                })?;
                log::warn!("読めない設定のファイルを {} に移した", aside.display());
                serde_json::Map::new()
            }
        },
        Err(_) => serde_json::Map::new(),
    };
    for s in ext.settings() {
        match kept.0.get(&s.id) {
            Some(k) if k.loaded == s.value => {
                map.insert(s.id, k.original.clone());
            }
            _ => {
                kept.0.remove(&s.id);
                map.insert(s.id, s.value);
            }
        }
    }
    std::fs::create_dir_all(data_dir)
        .map_err(|e| format!("{} を作れません: {e}", data_dir.display()))?;
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .expect("JSON の値は文字にできる");
    write_atomic(&path, &text, true)
}

/// ユーザーのデータフォルダの設定をモジュールに当て、データフォルダを渡す(CLI・MCP の起動時)。
/// 当てられない設定は飛ばし、理由を標準エラーに出す。
pub fn apply_user_settings(m: &kmb_core::Modules) {
    if let Some(d) = default_data_dir() {
        m.extensions.set_data_dir(Some(&d));
        for p in load_settings(&m.extensions, &d).0 {
            eprintln!("{p}");
        }
    }
}

/// `data_dir` に残っている自動保存の写し(新しい順)。読めないものは飛ばす。
pub fn recoveries(data_dir: &Path) -> Vec<Recovery> {
    let Ok(rd) = std::fs::read_dir(data_dir.join("recovery")) else {
        return vec![];
    };
    let mut out: Vec<Recovery> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let s = std::fs::read_to_string(e.path()).ok()?;
            let f: RecoveryFile = serde_json::from_str(&s).ok()?;
            Some(Recovery {
                file: e.path(),
                original: f.original,
                saved_at: e.metadata().ok()?.modified().ok()?,
                base: f.base,
            })
        })
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.saved_at));
    out
}

/// 写しから文書を取り出す。
pub fn restore(r: &Recovery) -> Result<Document, String> {
    let s = std::fs::read_to_string(&r.file)
        .map_err(|e| format!("{} を読めません: {e}", r.file.display()))?;
    let f: RecoveryFile = serde_json::from_str(&s).map_err(|e| e.to_string())?;
    let d = Document::from_json(&f.document.to_string()).map_err(|e| e.to_string());
    match &d {
        Ok(_) => log::info!("自動保存の写しから復旧した: {}", r.file.display()),
        Err(e) => log::error!("自動保存の写しを読めない: {}: {e}", r.file.display()),
    }
    d
}

/// 写しを捨てる。
pub fn discard(r: &Recovery) {
    let _ = std::fs::remove_file(&r.file);
}

#[cfg(test)]
mod body_name_tests;
#[cfg(test)]
mod feature_name_tests;
#[cfg(test)]
mod large_document_tests;
#[cfg(test)]
mod tests;
