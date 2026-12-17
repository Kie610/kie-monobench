//! いくつものファイルを並べて書き出す時の名前(ボディごとの STL・STEP など)。
//!
//! 選んだファイルの名前に `-<名前の後ろ>` を付けた場所を 1 つずつ決める([`kmb_core::sibling_path`])。
//! 大文字・小文字の違いや、濁点を合わせた字と分けた字の違いだけの名前は、Windows や macOS では
//! 同じファイルになり後のファイルが前のファイルを上書きする。そこで比べる時は小文字にして
//! 合成した形(NFC)にそろえ、重なれば後ろの方に `(2)` などを付ける。
//! 名前が長すぎると書けないので、拡張子と番号を含めて [`MAX_NAME_BYTES`] までに切る。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// 書き出すファイルの名前(フォルダを除く)の長さの上限(UTF-8 のバイト数)。
/// 多くのファイルの仕組みの上限 255 バイトに、余りを残した値。
pub const MAX_NAME_BYTES: usize = 200;

/// `tails` のそれぞれを `base` の隣に書く場所。互いに同じファイルにならない。
pub fn output_paths(base: &Path, tails: &[&str]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    tails
        .iter()
        .map(|tail| {
            let path = kmb_core::sibling_path(base, tail);
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (stem, ext) = split_ext(&name);
            let mut k = 1;
            loop {
                let candidate = fit(stem, ext, k);
                if seen.insert(fold(&candidate)) {
                    if k > 1 || candidate != name {
                        log::info!("書き出しの名前を {name} から {candidate} にした(重なりか長さ)");
                    }
                    return path.with_file_name(candidate);
                }
                k += 1;
            }
        })
        .collect()
}

/// 比べるための形: 小文字にし、合成した形(NFC)にそろえる。
fn fold(name: &str) -> String {
    name.nfd()
        .flat_map(char::to_lowercase)
        .nfc()
        .collect::<String>()
}

/// `名前.拡張子` を名前と `.拡張子` に分ける(拡張子が無ければ空)。
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// `stem` に番号 `(k)`(k が 2 以上の時)と `ext` を付け、全体を上限までに収める。
/// 切るのは `stem` の方で、文字の途中では切らない。切った後ろの空白と点は除く
/// (Windows は名前の終わりの空白と点を落とすため)。
fn fit(stem: &str, ext: &str, k: usize) -> String {
    let number = if k > 1 {
        format!("({k})")
    } else {
        String::new()
    };
    let budget = MAX_NAME_BYTES.saturating_sub(ext.len() + number.len());
    let mut cut = stem;
    if cut.len() > budget {
        let mut end = budget;
        while !cut.is_char_boundary(end) {
            end -= 1;
        }
        cut = cut[..end].trim_end_matches([' ', '.']);
    }
    format!("{cut}{number}{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(base: &str, tails: &[&str]) -> Vec<String> {
        output_paths(Path::new(base), tails)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn names_differing_only_in_case_or_composition_get_numbers() {
        assert_eq!(
            names("/x/部品.stl", &["Box.stl", "box.stl", "BOX.stl"]),
            ["部品-Box.stl", "部品-box(2).stl", "部品-BOX(3).stl"]
        );
        // 濁点を合わせた「が」と、「か」+ 濁点を分けて書いた字
        assert_eq!(
            names("/x/a.step", &["が.step", "か\u{3099}.step"]),
            ["a-が.step", "a-か\u{3099}(2).step"]
        );
        // 違う名前と、拡張子の違うものは番号を付けない
        assert_eq!(
            names("/x/a.stl", &["板.stl", "板.step", "棒.stl"]),
            ["a-板.stl", "a-板.step", "a-棒.stl"]
        );
    }

    #[test]
    fn long_names_are_cut_at_a_character_and_keep_extension_and_number() {
        let long = "歯".repeat(100) + ".stl";
        let got = names("/x/部品.stl", &[&long, &long]);
        for n in &got {
            assert!(n.len() <= MAX_NAME_BYTES, "{} バイト", n.len());
            assert!(n.starts_with("部品-歯"));
        }
        assert!(got[0].ends_with("歯.stl"));
        assert!(got[1].ends_with("歯(2).stl"));
        assert_ne!(got[0], got[1]);
    }

    #[test]
    fn writing_each_body_keeps_every_file() {
        let dir = std::env::temp_dir().join(format!("kmb-output-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("部品.stl");
        let long = "a".repeat(300) + ".stl";
        let files: Vec<(String, Vec<u8>)> = [("Box.stl", 1u8), ("box.stl", 2), (&long, 3)]
            .iter()
            .map(|(n, b)| (n.to_string(), vec![*b]))
            .collect();
        let written = crate::Headless::write_files(&base, &files).unwrap();
        let folded: HashSet<String> = written
            .iter()
            .map(|p| fold(&p.file_name().unwrap().to_string_lossy()))
            .collect();
        assert_eq!(folded.len(), 3, "{written:?}");
        for (p, (_, bytes)) in written.iter().zip(&files) {
            assert_eq!(&std::fs::read(p).unwrap(), bytes);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
