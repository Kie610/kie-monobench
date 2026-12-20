//! `kmb-mcp` を実際に起動して、標準出力に書けない時の終わり方を確かめる試験。
//! MCP の通信の途中で書けなくなった時は、通信の層が誤りを返し「起動できません」「終了」の理由を出して
//! 1 で終わる(落ちない)。ここでは自前で標準出力に書く使い方の表示を確かめる。

use std::process::{Command, Stdio};

/// 確かめること: 使い方の表示を読み手が先に閉じても(`| head` など)、落ちずに 0 で終わる。
#[test]
fn help_to_a_closed_reader_ends_quietly() {
    let (reader, writer) = std::io::pipe().expect("管を作れる");
    drop(reader);
    let out = Command::new(env!("CARGO_BIN_EXE_kmb-mcp"))
        .arg("--help")
        .stdout(Stdio::from(writer))
        .output()
        .expect("kmb-mcp を起動できる");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}
