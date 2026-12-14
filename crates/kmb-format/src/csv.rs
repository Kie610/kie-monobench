//! CSV(RFC 4180)の 1 欄の書き方と読み方。
//!
//! 書き出した CSV は表計算ソフトで開かれる。頭が `=`・`+`・`-`・`@`(とタブ・CR)の欄は
//! 表計算ソフトが式として動かすので、名前やコメントに式を仕込んだファイルを開くと勝手に計算や
//! 外への問い合わせが走る。文字の欄は [`text`] で書き、頭が記号なら `'` を付けて文字のまま
//! 見せる。数の欄は [`number`] で書き、負の数も数のまま残す。読む側は [`read_text`] で `'` を外す。

/// 表計算ソフトが式の始まりとみなす頭の文字。`'` は [`text`] が付ける印で、元から `'` で始まる
/// 文字も守らないと、読み戻す時に印と見分けられない。
const GUARDED: [char; 7] = ['=', '+', '-', '@', '\t', '\r', '\''];

/// 文字の欄。頭が式の記号なら `'` を付け、カンマ・二重引用符・改行・前後の空白があれば
/// 二重引用符で囲む。`-5`・`+1.5e3` のような有限の数だけの文字は、表計算ソフトでも数として
/// 読まれ式にならないので、そのまま書く。
pub fn text(s: &str) -> String {
    if s.starts_with(GUARDED) && !is_plain_number(s) {
        quote(&format!("'{s}"))
    } else {
        quote(s)
    }
}

/// 数の欄(負の数を含む)。頭の記号を守らず、要る時だけ二重引用符で囲む。
pub fn number(s: &str) -> String {
    quote(s)
}

/// [`text`] で書いた欄を元の文字に戻す(囲みを外した後の欄を渡す)。`'` の次が守る記号の
/// 時だけ `'` を外すので、手で書いた `'abc` はそのまま残る。
pub fn read_text(s: &str) -> &str {
    match s.strip_prefix('\'') {
        Some(rest) if rest.starts_with(GUARDED) => rest,
        _ => s,
    }
}

fn is_plain_number(s: &str) -> bool {
    // `inf`・`NaN` も f64 として読めるが、表計算ソフトでは名前になるので数とみなさない
    s.parse::<f64>().is_ok_and(f64::is_finite)
}

fn quote(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 確かめること: 頭が式の記号の文字には `'` が付き、数(負の数を含む)は数のまま、
    /// 書いた欄は読むと元に戻る。
    #[test]
    fn leading_formula_marks_are_guarded_and_read_back() {
        assert_eq!(text("=1+1"), "'=1+1");
        assert_eq!(text("+SUM(A1)"), "'+SUM(A1)");
        assert_eq!(text("-d1"), "'-d1");
        assert_eq!(text("@cmd"), "'@cmd");
        assert_eq!(text("\tx"), "'\tx");
        assert_eq!(text("\rx"), "\"'\rx\"");
        assert_eq!(
            text("=HYPERLINK(\"a\",\"b\")"),
            "\"'=HYPERLINK(\"\"a\"\",\"\"b\"\")\""
        );
        assert_eq!(text("'abc"), "''abc");
        // 数は数のまま。数に見えても inf・NaN は守る
        for n in ["-5", "+1.5", "-1e3", "0"] {
            assert_eq!(text(n), n);
            assert_eq!(number(n), n);
        }
        assert_eq!(text("-inf"), "'-inf");
        assert_eq!(text("-NaN"), "'-NaN");
        assert_eq!(text("-5 mm"), "'-5 mm");
        // 途中の記号は守らない
        assert_eq!(text("a=b"), "a=b");
        assert_eq!(text("a,b"), "\"a,b\"");
        assert_eq!(text(" a"), "\" a\"");

        for s in [
            "=1+1", "+x", "-d1", "@cmd", "\tx", "'abc", "'", "''", "-5", "abc", "-inf",
        ] {
            let written = text(s);
            let unquoted = written
                .strip_prefix('"')
                .and_then(|w| w.strip_suffix('"'))
                .map_or(written.clone(), |w| w.replace("\"\"", "\""));
            assert_eq!(read_text(&unquoted), s, "{s:?} → {written:?}");
        }
        // 手で書いた `'` だけの頭は残す
        assert_eq!(read_text("'abc"), "'abc");
    }
}
