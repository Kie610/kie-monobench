//! 開いている文書のファイルが、ほかで書き換えられたかを見る。画面・CLI・MCP は同じ
//! [`crate::Headless`] を通すので、どこで開いた文書も同じ見方で確かめる。
//!
//! - 開いた時と保存した時に、ファイルの大きさ・更新時刻・中身の指紋を控える([`DiskStamp`])。
//! - 確かめる時は、大きさと更新時刻が控えと同じなら中身を読まない(毎回読むと大きな文書で重い)。
//!   違う時だけ中身を読み、指紋も違えば「ほかで変わった」とする。同期の道具などが時刻だけを
//!   変えても、中身が同じなら知らせない。
//! - ファイルが消えた時は変わったとしない(保存すれば書き戻すだけで、誰の変更も消えない)。

use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::SystemTime;

/// ある時のファイルの控え。
#[derive(Debug, Clone, PartialEq, Eq)]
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

/// 中身の指紋(同じプロセスの中で比べるだけなので、標準の hasher で足りる)。
fn print(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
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
