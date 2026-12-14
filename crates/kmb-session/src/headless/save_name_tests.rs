//! 確かめること: 保存の名前に別の形式の拡張子(`.step`・`.stl`・`.dxf` など)が付いていても、
//! 文書の拡張子を後ろに足して保存し、次に開ける文書になる。文書の拡張子の名前はそのまま使う。

use super::*;

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("kmb-save-name-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_name_with_another_format_is_saved_as_a_document_that_opens() {
    let d = temp("other");
    let ext = kmb_core::DOCUMENT_EXTENSION;
    for (name, want) in [
        ("部品.step", format!("部品.step.{ext}")),
        ("部品.stl", format!("部品.stl.{ext}")),
        ("部品.dxf", format!("部品.dxf.{ext}")),
        ("部品.zip", format!("部品.zip.{ext}")),
        ("部品 v1.2", format!("部品 v1.2.{ext}")),
        ("部品", format!("部品.{ext}")),
        ("そのまま.kmb", "そのまま.kmb".to_string()),
        ("大文字.KMB", "大文字.KMB".to_string()),
        ("古い形.json", "古い形.json".to_string()),
    ] {
        let mut work = Headless::new(kmb_bundle::modules());
        work.add_param("w", "10 mm").unwrap();
        let saved = work.save(Some(&d.join(name))).unwrap();
        assert_eq!(saved, d.join(&want), "{name}");
        assert_eq!(work.path(), Some(saved.as_path()), "{name}");
        assert!(
            !d.join(name).exists() || name == want,
            "{name} に文書を書いた"
        );
        // 次に開ける(フォルダの一覧にも文書として出る)
        assert!(crate::projects::is_document(&saved), "{name}");
        let back = Headless::open(kmb_bundle::modules(), &saved).unwrap();
        assert_eq!(back.doc().data().params[0].name, "w", "{name}");
    }
    std::fs::remove_dir_all(&d).ok();
}
