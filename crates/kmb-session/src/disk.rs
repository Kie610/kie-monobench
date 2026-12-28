//! 開いている文書のファイルが、ほかで書き換えられたかを見る。画面・CLI・MCP は同じ
//! [`crate::Headless`] を通すので、どこで開いた文書も同じ見方で確かめる。
//!
//! - 開いた時と保存した時に、ファイルの大きさ・更新時刻・中身の指紋を控える([`DiskStamp`])。
//! - 確かめる時は、大きさと更新時刻が控えと同じなら中身を読まない(毎回読むと大きな文書で重い)。
//!   違う時だけ中身を読み、指紋も違えば「ほかで変わった」とする。同期の道具などが時刻だけを
//!   変えても、中身が同じなら知らせない。
//! - ファイルが消えた時は変わったとしない(保存すれば書き戻すだけで、誰の変更も消えない)。
//! - 保存先に無かったファイルが後から現れた時も、ほかで変わったとする([`Baseline::Absent`])。
//! - 保存は、始める時と、置き換える直前([`crate::SaveJob::write`])に同じ基準([`Baseline`])と比べる。
//! - 控えは自動保存の写しにも残す。落ちた後に写しから戻した文書は、写しを取った時の控えと比べる
//!   ので、写しの後でほかが保存した新しい中身に気付く(`crate::Headless::recovered_from`)。

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::SystemTime;

/// ある時のファイルの控え。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskStamp {
    len: u64,
    modified: Option<SystemTime>,
    print: u64,
}

impl DiskStamp {
    /// `path` の今の控え。ファイルが無いか読めなければ `None`。
    pub fn read(path: &Path) -> Option<DiskStamp> {
        let bytes = std::fs::read(path).ok()?;
        let modified = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        Some(DiskStamp {
            len: bytes.len() as u64,
            modified,
            print: print(&bytes),
        })
    }

    /// 今書いた中身 `bytes` から作る `path` の控え(書いた中身を読み直さない。読み直すと、書いた直後に
    /// ほかが書き換えた中身を自分の物と思い込む)。
    pub fn written(path: &Path, bytes: &[u8]) -> DiskStamp {
        DiskStamp {
            len: bytes.len() as u64,
            modified: std::fs::metadata(path).ok().and_then(|m| m.modified().ok()),
            print: print(bytes),
        }
    }

    /// 控えを取った後で、`path` の中身がほかで変わったか。
    pub fn changed(&self, path: &Path) -> bool {
        self.compare(path).unwrap_or(false)
    }

    /// [`Self::changed`] の中身。大きさか更新時刻が違うのに中身を読めない時は、その誤りを返す。
    fn compare(&self, path: &Path) -> std::io::Result<bool> {
        let Ok(meta) = std::fs::metadata(path) else {
            return Ok(false);
        };
        if meta.len() == self.len && meta.modified().ok() == self.modified {
            return Ok(false);
        }
        match std::fs::read(path) {
            Ok(bytes) => Ok(print(&bytes) != self.print),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
}

/// 保存先のファイルを上書きしてよいかを比べる基準。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Baseline {
    /// 比べない(上書きを選んだ・控えを取る時に読めなかった)
    #[default]
    Any,
    /// ファイルが無かった
    Absent,
    /// この控えの中身だった
    Was(DiskStamp),
}

impl Baseline {
    /// `path` の今の様子を基準にする。
    pub(crate) fn read(path: &Path) -> Baseline {
        match DiskStamp::read(path) {
            Some(s) => Baseline::Was(s),
            None if matches!(path.try_exists(), Ok(false)) => Baseline::Absent,
            None => Baseline::Any,
        }
    }

    /// 基準を取った後で、`path` がほかで書き換えられたか作られたか。
    pub(crate) fn changed(&self, path: &Path) -> bool {
        match self {
            Baseline::Any => false,
            Baseline::Absent => path.exists(),
            Baseline::Was(s) => s.changed(path),
        }
    }

    /// 置き換える直前の [`Self::changed`]。大きさか更新時刻が違うのに中身を読めない時は、変わって
    /// いないとせず、読めない誤りを返す(ほかのソフトが書いている最中の恐れ)。
    pub(crate) fn changed_now(&self, path: &Path) -> std::io::Result<bool> {
        match self {
            Baseline::Was(s) => s.compare(path),
            _ => Ok(self.changed(path)),
        }
    }
}

/// `a` と `b` が同じファイルを指すか。道筋の文字でなくファイルそのもので比べる(`..` を挟む・相対と
/// 絶対・Windows で大文字と小文字だけ違う書き方でも同じと見る)。保存先が今の文書と同じかを決める所
/// (ほかで書き換えられた中身を黙って上書きしないため)で使う。
///
/// - 両方が在れば、正規化した道筋(リンクと `..` を解き、Windows は実際の綴りにする)で比べる。
/// - どちらかが無ければ、親のフォルダを正規化して名前を足した物を、名前の大文字・小文字を OS の決まり
///   (Windows と macOS は区別しない)で比べる。
pub fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(x), Ok(y)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return x == y;
    }
    let (Some((da, na)), Some((db, nb))) = (spelled(a), spelled(b)) else {
        return false;
    };
    da == db && same_name(&na, &nb)
}

/// 親のフォルダを正規化した物(無ければ絶対の道筋)と名前。
fn spelled(p: &Path) -> Option<(std::path::PathBuf, std::ffi::OsString)> {
    let p = std::path::absolute(p).ok()?;
    let name = p.file_name()?.to_os_string();
    let dir = p.parent()?;
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    Some((dir, name))
}

/// 名前が同じか。大文字と小文字を区別しない OS では区別しない(文字にできない名前はそのまま比べる)。
fn same_name(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    if a == b {
        return true;
    }
    if !cfg!(any(windows, target_os = "macos")) {
        return false;
    }
    match (a.to_str(), b.to_str()) {
        (Some(x), Some(y)) => x
            .chars()
            .flat_map(char::to_uppercase)
            .eq(y.chars().flat_map(char::to_uppercase)),
        _ => false,
    }
}

/// 中身の指紋(FNV-1a)。写しに残して次の起動で比べるので、版やプロセスで変わらない計算にする
/// (標準の hasher は計算の仕方が版で変わってよいことになっている)。
fn print(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 確かめること: 書き換えると変わったと分かる。時刻だけ変えた・消えた時は変わったとしない。
    #[test]
    fn a_rewrite_is_seen_but_a_touch_or_a_removal_is_not() {
        let dir = std::env::temp_dir().join(format!("kmb-disk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.kmb");
        std::fs::write(&p, "{}").unwrap();
        let s = DiskStamp::read(&p).unwrap();
        assert!(!s.changed(&p));
        // 同じ中身を書き直す(時刻だけが変わる)
        std::fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
        assert!(!s.changed(&p));
        std::fs::write(&p, "{\"x\":1}").unwrap();
        assert!(s.changed(&p));
        std::fs::remove_file(&p).unwrap();
        assert!(!s.changed(&p));
        assert!(DiskStamp::read(&p).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 確かめること: 同じファイルを別の書き方で指しても同じと見る。無いファイルでも親と名前で比べ、
    /// 名前の大文字・小文字は OS の決まりに従う。違うファイルは違うと見る。
    #[test]
    fn the_same_file_is_seen_through_different_spellings() {
        let dir = std::env::temp_dir().join(format!("kmb-same-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let p = dir.join("Part.kmb");
        let dotted = dir.join("sub").join("..").join("Part.kmb");
        let other = dir.join("sub").join("Part.kmb");
        let folds = cfg!(any(windows, target_os = "macos"));
        // 無い時(親と名前で比べる)と在る時(正規化で比べる)の両方
        for exists in [false, true] {
            if exists {
                std::fs::write(&p, "{}").unwrap();
            }
            assert!(same_file(&p, &dotted), "exists={exists}");
            assert!(!same_file(&p, &other), "exists={exists}");
            assert_eq!(
                same_file(&p, &dir.join("PART.KMB")),
                folds,
                "exists={exists}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
