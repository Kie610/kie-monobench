//! 起動の引数の読み方。名前が Unicode にならないフォルダを渡されても落ちない。

use std::ffi::OsString;
use std::process::Command;

/// Unicode にならない名前(Linux は不正な UTF-8 のバイト、Windows は対にならない代用の符号)。
fn not_unicode(name: &str) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let mut b = name.as_bytes().to_vec();
        b.push(0xff);
        OsString::from_vec(b)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let mut w: Vec<u16> = name.encode_utf16().collect();
        w.push(0xD800);
        OsString::from_wide(&w)
    }
}

/// 確かめること: Unicode にならない名前の作業フォルダ・知らない引数を渡されても、落ちずに
/// 理由を出して終える(落ちると終了の番号が 101 になる)。
#[test]
fn an_argument_that_is_not_unicode_does_not_crash() {
    let run = |args: &[OsString]| {
        Command::new(env!("CARGO_BIN_EXE_kmb-mcp"))
            .args(args)
            .output()
            .expect("kmb-mcp を起動できる")
    };
    let missing = run(&["--root".into(), not_unicode("無いフォルダ")]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("作業フォルダ"));
    let unknown = run(&[not_unicode("--何か")]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("知らない引数"));
}
