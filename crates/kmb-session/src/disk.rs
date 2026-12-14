//! 開いている文書のファイルが、ほかで書き換えられたかを見る。画面・CLI・MCP は同じ
//! [`crate::Headless`] を通すので、どこで開いた文書も同じ見方で確かめる。
//!
//! - 開いた時と保存した時に、ファイルの大きさ・更新時刻・中身の指紋を控える([`DiskStamp`])。
//! - 確かめる時は、大きさと更新時刻が控えと同じなら中身を読まない(毎回読むと大きな文書で重い)。
//!   違う時だけ中身を読み、指紋も違えば「ほかで変わった」とする。同期の道具などが時刻だけを
//!   変えても、中身が同じなら知らせない。
//! - ファイルが消えた時は変わったとしない(保存すれば書き戻すだけで、誰の変更も消えない)。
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
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        if meta.len() == self.len && meta.modified().ok() == self.modified {
            return false;
        }
        match std::fs::read(path) {
            Ok(bytes) => print(&bytes) != self.print,
            Err(_) => false,
        }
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
}
