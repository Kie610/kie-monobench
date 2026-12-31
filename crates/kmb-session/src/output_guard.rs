//! 書き出しの行き先の確かめ。行き先が設計のファイルなら、書く前に理由を言って断る
//! (打ち間違い 1 つで、設計が G-code や画像に置き換わって消えないように)。

use kmb_core::{Problem, ProblemKind};
use std::fs::File;
use std::path::Path;

/// 書き出しの行き先 `path` を確かめる。断るのは次の時で、ほかは通す。
///
/// - 名前が文書の拡張子([`kmb_core::DOCUMENT_EXTENSION`]、大文字も同じ)。ファイルが無くても断る
///   (別の形式の中身を文書の名前で置くと、開けない設計に見えるため)。
/// - 名前がどうであれ、もう在るファイルが設計の中身を持つ。`json` は書き出しにも使う拡張子なので、
///   名前では決めない。
/// - もう在るファイルを読めず、設計かどうかを確かめられない。
pub(crate) fn check(path: &Path) -> Result<(), Problem> {
    // 名前付きパイプや端末は読むと止まるので、ふつうのファイルだけを確かめる
    let exists = std::fs::metadata(path).is_ok_and(|m| m.is_file());
    let named = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(kmb_core::DOCUMENT_EXTENSION));
    if named && !exists {
        return Err(refusal(
            ProblemKind::Input,
            "common-output-design-name",
            path,
            "",
        ));
    }
    if named || (exists && holds_design(path)?) {
        return Err(refusal(
            ProblemKind::Input,
            "common-output-design",
            path,
            "",
        ));
    }
    Ok(())
}

/// もう在るファイル `path` が設計の中身か。ほかのソフトが掴んでいる間は待って読み直す(確かめずに
/// 進むと、手放された後の置き換えで設計が消える)。
fn holds_design(path: &Path) -> Result<bool, Problem> {
    let mut design = false;
    let what = format!("行き先を確かめる {}", path.display());
    crate::retry::retry(&mut crate::retry::RealSteps, &what, |_| {
        design = crate::projects::holds_document(File::open(path)?)?;
        Ok(())
    })
    .map_err(|g| {
        let reason = g.error.to_string();
        refusal(ProblemKind::File, "common-output-unreadable", path, &reason)
    })?;
    Ok(design)
}

/// 断る文。書き出しの共通の口は表示の言語を受け取らないので、日本語の既定で返す。
fn refusal(kind: ProblemKind, id: &str, path: &Path, reason: &str) -> Problem {
    let args = [
        ("path", path.display().to_string().into()),
        ("reason", reason.into()),
    ];
    Problem::new(
        kind,
        kmb_i18n::Catalog::new().text_with(kmb_i18n::Lang::Ja, id, &args),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_output;
    use kmb_core::{DOCUMENT_EXTENSION, Document};

    fn temp(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("kmb-output-guard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 頭の 64 KB の先まで機能が続き、日本語を含む設計。`sorted` なら上の階の鍵が名前の順に並ぶ
    /// (知らない項目を持つ文書はこの並びで保存され、版の印が機能の後ろに来る)。
    fn large(sorted: bool) -> String {
        let mut v: serde_json::Value = serde_json::from_str(&Document::new().to_json()).unwrap();
        v["body_names"] = (0..4000)
            .map(|i| (i.to_string(), serde_json::json!("あ板")))
            .collect::<serde_json::Map<_, _>>()
            .into();
        if sorted {
            return serde_json::to_string(&v).unwrap();
        }
        format!(
            r#"{{"format_version": {}, "next_id": 1, "params": [], "body_names": {}, "features": []}}"#,
            v["format_version"], v["body_names"]
        )
    }

    // 確かめること: 行き先が設計なら、名前が文書の拡張子でも、json でも、ほかの拡張子でも断り、
    // 中身を 1 バイトも変えない
    #[test]
    fn an_output_never_replaces_a_design() {
        let d = temp("design");
        let small = Document::new().to_json();
        for (name, text) in [
            (format!("板.{DOCUMENT_EXTENSION}"), &small),
            (
                format!("大文字.{}", DOCUMENT_EXTENSION.to_uppercase()),
                &small,
            ),
            (format!("壊れた.{DOCUMENT_EXTENSION}"), &"{".to_string()),
            ("古い形.json".into(), &small),
            ("板.json.bak".into(), &small),
            ("写し.nc".into(), &small),
            ("大きい.json".into(), &large(false)),
            ("鍵の順.json".into(), &large(true)),
        ] {
            let p = d.join(&name);
            std::fs::write(&p, text).unwrap();
            let e = write_output(&p, b"G0 X0").expect_err(&name);
            assert_eq!(e.kind, ProblemKind::Input, "{name}: {e}");
            assert!(e.message.contains(&name), "{e}");
            assert!(e.message.contains("設計のファイルなので"), "{e}");
            assert_eq!(&std::fs::read_to_string(&p).unwrap(), text, "{name}");
        }
        // まだ無い文書の名前へも、開けない設計を作らない
        let new = d.join(format!("新しい.{DOCUMENT_EXTENSION}"));
        assert_eq!(
            write_output(&new, b"G0").unwrap_err().kind,
            ProblemKind::Input
        );
        assert!(!new.exists());
        std::fs::remove_dir_all(&d).ok();
    }

    // 確かめること: 設計でない前の書き出しへの上書きと、新しい名前への書き出しは通る。版や機能という
    // 字を深い所や文の中に持つだけの JSON は設計と見なさない
    #[test]
    fn earlier_outputs_and_new_names_are_still_written() {
        let d = temp("outputs");
        for (name, before) in [
            ("新しい.nc", None),
            ("新しい.json", None),
            ("前の.nc", Some("G0 X1\nM30\n")),
            ("空.nc", Some("")),
            ("表.json", Some(r#"[{"name": "w", "expr": "10 mm"}]"#)),
            ("途中で切れた.json", Some(r#"{"a": 1"#)),
            (
                "メモ.json",
                Some(
                    r#"{"memo": "\"format_version\" \"features\"", "in": {"format_version": 7, "next_id": 1}}"#,
                ),
            ),
        ] {
            let p = d.join(name);
            if let Some(text) = before {
                std::fs::write(&p, text).unwrap();
            }
            write_output(&p, b"G0 X2").unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(std::fs::read(&p).unwrap(), b"G0 X2", "{name}");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    // 確かめること: いくつも並べて書く口も、行き先の 1 つが設計なら入力の誤りで断る
    #[test]
    fn writing_many_files_keeps_the_kind_of_the_refusal() {
        let d = temp("many");
        let design = d.join("板-ボディ1.json");
        std::fs::write(&design, Document::new().to_json()).unwrap();
        let files = [("ボディ1.json".to_string(), b"{}".to_vec())];
        let e = crate::Headless::write_files(&d.join("板.json"), &files).unwrap_err();
        assert_eq!(e.kind, ProblemKind::Input, "{e}");
        assert_eq!(
            std::fs::read_to_string(&design).unwrap(),
            Document::new().to_json()
        );
        std::fs::remove_dir_all(&d).ok();
    }
}
