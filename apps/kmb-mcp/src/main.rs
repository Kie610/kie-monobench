//! `kmb-mcp [--root <作業フォルダ>] [--allow <フォルダ>]... [--max-request <MB>]`。MCP クライアントの設定に、
//! このコマンドを登録して使う。AI が読み書きできるのは、作業フォルダと `--allow` のフォルダと、
//! 人が画面で開いている文書のフォルダだけ。

use rmcp::ServiceExt;
use std::path::PathBuf;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    // 起動の引数は OS の形のまま読む(名前が Unicode にならないフォルダでも落ちない)。フォルダは
    // PathBuf のまま渡し、鍵だけを文字列として見る
    let mut args = kmb_session::startup::launch_args().into_iter();
    let mut root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut allow: Vec<PathBuf> = Vec::new();
    let mut max_line = kmb_mcp::line_cap::MAX_LINE;
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--allow") => match args.next() {
                Some(d) => allow.push(PathBuf::from(d)),
                None => {
                    eprintln!("--allow の後に許すフォルダを書いてください");
                    return ExitCode::FAILURE;
                }
            },
            Some("--root") => match args.next() {
                Some(r) => root = PathBuf::from(r),
                None => {
                    eprintln!("--root の後に作業フォルダを書いてください");
                    return ExitCode::FAILURE;
                }
            },
            // 1 つの頼みの大きさの上限(MB)。超えた頼みは読まずに入力の誤りを答える
            Some("--max-request") => {
                match args
                    .next()
                    .and_then(|v| v.to_str().and_then(|v| v.parse::<usize>().ok()))
                    .filter(|mb| (1..=1024).contains(mb))
                {
                    Some(mb) => max_line = mb << 20,
                    None => {
                        eprintln!("--max-request の後に 1〜1024 の MB を書いてください");
                        return ExitCode::FAILURE;
                    }
                }
            }
            Some("--help" | "-h") => {
                // 読み手が先に閉じても落ちずに 0 で終わる(`| head` など)。ほかの理由で書けなければ理由を出す
                use std::io::Write as _;
                let help = "kmb-mcp [--root <作業フォルダ>] [--allow <フォルダ>]... [--max-request <MB>(既定 16)]  標準入出力で MCP サーバとして動く";
                return match writeln!(std::io::stdout(), "{help}") {
                    Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
                        let _ = writeln!(std::io::stderr(), "標準出力に書けません: {e}");
                        ExitCode::FAILURE
                    }
                    _ => ExitCode::SUCCESS,
                };
            }
            _ => {
                eprintln!("知らない引数です: {}", a.to_string_lossy());
                return ExitCode::FAILURE;
            }
        }
    }
    if !root.is_dir() {
        eprintln!("作業フォルダ {} がありません", root.display());
        return ExitCode::FAILURE;
    }
    // ログとクラッシュ報告を手元に残す(送信しない)。残せなくても動く
    let data_dir = kmb_session::default_data_dir();
    kmb_session::logging::init(data_dir.as_deref(), "kmb-mcp");
    log::info!(
        "作業フォルダ {}、許すフォルダ {allow:?}、頼みの上限 {} MB",
        root.display(),
        max_line >> 20
    );
    let _crash = data_dir.as_deref().and_then(|d| {
        kmb_session::crash::install(d, "kmb-mcp")
            .map_err(|e| eprintln!("クラッシュ報告を残せません: {e}"))
            .ok()
    });
    let mut session = kmb_mcp::Session::new(root);
    if let Some(d) = data_dir {
        session = session.with_data_dir(d);
    }
    for d in &allow {
        if let Err(e) = session.allow(d) {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    }
    kmb_session::apply_user_settings(session.modules());
    let server = kmb_mcp::Server::new(session);
    // 標準出力は MCP の通信に使うので、ログは標準エラーへ
    // 大きすぎる送り物で記憶を食い尽くさない。超えた頼みには入力の誤りを答える
    let (stdin, stdout) = rmcp::transport::stdio();
    let stdin = kmb_mcp::line_cap::LineCap::new(stdin, max_line);
    match server.serve((stdin, stdout)).await {
        Ok(running) => {
            if let Err(e) = running.waiting().await {
                eprintln!("終了: {e}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("起動できません: {e}");
            ExitCode::FAILURE
        }
    }
}
