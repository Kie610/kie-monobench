//! 保存を 2 つに分ける。書く中身(文書の JSON と版の縮小図)を作る所は文書を持つ側の手番で行い、
//! 読み戻しの確かめ・ファイルへの書き込み・版の履歴は [`SaveJob::write`] に任せる。`write` は文書に
//! 触らないので裏の糸で動かせ、大きな文書の保存の間も画面が止まらない。画面・CLI・MCP は
//! [`crate::Headless::begin_save`] → [`SaveJob::write`] → [`crate::Headless::finish_save`] の同じ道を
//! 通す(CLI・MCP は 3 つを続けて呼ぶ [`crate::Headless::save_to`])。

use crate::disk::{Baseline, DiskStamp};
use crate::{WriteError, history};
use kmb_core::{Document, DocumentData};
use std::path::{Path, PathBuf};

/// 書く中身を作り終えた保存。
#[derive(Debug)]
pub struct SaveJob {
    path: PathBuf,
    text: String,
    /// 機能の数(版の一覧に出す)
    features: usize,
    snap: history::Snapshot,
    note: String,
    /// 書く中身(書けたら持ち主の保存済みの基準にする。[`crate::Headless::unsaved`])
    saved: DocumentData,
    /// 書く先がこの基準から変わっていたら置き換えない
    base: Baseline,
}

/// 書き終えた保存。成功ならそのファイルの控え(書いた中身から作るので、読み直さない)。
#[derive(Debug)]
pub struct SaveDone {
    pub path: PathBuf,
    pub(crate) result: Result<DiskStamp, WriteError>,
    /// 書いた中身
    pub(crate) saved: DocumentData,
    kept_backup: bool,
}

impl SaveDone {
    /// 元のファイルが壊れていたので、正常な `.bak` を替えずに残したか。
    pub fn kept_backup(&self) -> bool {
        self.kept_backup
    }

    /// [`Self::kept_backup`] が真の時に、保存した人へ伝える文(CLI・MCP)。
    pub fn backup_note(&self) -> Option<String> {
        self.kept_backup.then(|| {
            format!(
                "元のファイルは壊れていたので、1 つ前の控え {} は替えずに残した",
                crate::backup_path(&self.path).display()
            )
        })
    }

    /// 書けなかった時の理由。
    pub fn error(&self) -> Option<&str> {
        self.result.as_ref().err().map(WriteError::text)
    }

    /// 書き終える前にほかで書き換えられた(作られた)ので、置き換えなかったか。
    pub fn changed_elsewhere(&self) -> bool {
        matches!(self.result, Err(WriteError::Changed(_)))
    }
}

impl SaveJob {
    /// `doc` を `path` へ書く中身を作る(文書を JSON にするだけで、ファイルには触らない)。
    pub fn new(path: &Path, doc: &Document, snap: history::Snapshot, note: &str) -> Self {
        Self {
            path: path.to_path_buf(),
            text: doc.to_json() + "\n",
            features: doc.data().features.len(),
            snap,
            note: note.to_string(),
            saved: doc.data().clone(),
            base: Baseline::Any,
        }
    }

    /// 書く先が `base` から変わっていたら置き換えずに断る保存にする。
    pub(crate) fn unless_changed(mut self, base: Baseline) -> Self {
        self.base = base;
        self
    }

    /// 書く先。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 書く(壊れない書き込み、直前の版を `.bak` に残す。版の履歴にも残す)。文書に触らないので
    /// 裏の糸で呼んでよい。書く前に、書く中身を開く時と同じ読み込みで読み戻す。読めない物で元の
    /// ファイルを置き換えると、保存できたように見えて次に開けず、.bak も 1 つ前に押し出される
    /// (形の再計算はしない。重いため)。履歴を書けなくても保存は成功のまま(ログに残す)。
    /// 元のファイルが壊れていて `.bak` が正常なら、`.bak` は替えない([`SaveDone::kept_backup`])。
    /// 上書きを選んでいない保存は、始めた後でほかが書き換えた(作った)ファイルを置き換えずに断る
    /// ([`SaveDone::changed_elsewhere`])。
    pub fn write(self) -> SaveDone {
        let SaveJob {
            path,
            text,
            features,
            snap,
            note,
            saved,
            base,
        } = self;
        let (result, kept_backup) = match write_text(&path, &text, features, &snap, &note, &base) {
            Ok((stamp, kept)) => (Ok(stamp), kept),
            Err(e) => (Err(e), false),
        };
        SaveDone {
            path,
            result,
            saved,
            kept_backup,
        }
    }
}

/// 書いたファイルの控えと、正常な `.bak` を替えずに残したか([`SaveDone::kept_backup`])を返す。
fn write_text(
    path: &Path,
    text: &str,
    features: usize,
    snap: &history::Snapshot,
    note: &str,
    base: &Baseline,
) -> Result<(DiskStamp, bool), WriteError> {
    let checked = std::time::Instant::now();
    if let Err(e) = Document::from_json(text) {
        let e = format!(
            "{} に保存しません。保存する中身を次に開けないためです({e})。元のファイルはそのままです",
            path.display()
        );
        log::error!("保存できない: {e}");
        return Err(WriteError::Failed(e));
    }
    log::debug!(
        "保存する中身を読み戻して確かめた: {} バイト、{:?}",
        text.len(),
        checked.elapsed()
    );
    let kept =
        crate::replace_unless_changed(path, text.as_bytes(), base).inspect_err(|e| match e {
            WriteError::Changed(e) => log::warn!("保存しない: {e}"),
            WriteError::Failed(e) => log::error!("保存できない: {e}"),
        })?;
    log::info!("保存した: {}", path.display());
    let stamp = DiskStamp::written(path, text.as_bytes());
    if let Err(e) = history::record_json(path, text.trim_end_matches('\n'), features, snap, note) {
        log::warn!("版の履歴を残せない: {e}");
    }
    Ok((stamp, kept))
}
