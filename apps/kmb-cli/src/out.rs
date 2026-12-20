//! 標準出力への書き手。書けない時に落ちず、誤りの種類で終わり方を分ける。
//!
//! `println!` は書き込みの誤りで落ちる(クラッシュ報告が残り、終了の番号も 101 になる)。
//! そこで CLI の出力はすべてここを通す。
//! - 読み手が途中で閉じた(`| head` など): 残りの出力を捨てて作業(保存など)は最後まで行い、
//!   静かに終わる。読み手はもう要らないと言っているので、誤りにしない。
//! - それ以外(ディスクが一杯など): ファイルの誤り(番号 5)にする。黙って出力を欠かさない。

use kmb_core::{Problem, ProblemKind};
use std::fmt;
use std::io::{self, Write};

/// 出力の書き手。読み手が閉じた後は何も書かない。
pub(crate) struct Out {
    w: Box<dyn Write>,
    closed: bool,
}

impl Out {
    pub(crate) fn new(w: Box<dyn Write>) -> Out {
        Out { w, closed: false }
    }

    pub(crate) fn stdout() -> Out {
        Out::new(Box::new(io::stdout()))
    }

    /// 書いて、終わりに改行を足す。
    pub(crate) fn line(&mut self, args: fmt::Arguments) -> Result<(), Problem> {
        self.write(|w| writeln!(w, "{args}"))
    }

    /// そのまま書く(改行を足さない)。
    pub(crate) fn text(&mut self, args: fmt::Arguments) -> Result<(), Problem> {
        self.write(|w| write!(w, "{args}"))
    }

    /// 誤りを返す途中の出力(再計算の結果など)。書けなくても元の誤りを優先して返すので、
    /// 書き込みの誤りはログに残すだけにする。
    pub(crate) fn best_effort(&mut self, args: fmt::Arguments) {
        let _ = self.text(args);
    }

    /// 溜まっている出力を書き切る。終わる前に呼ぶ(`print!` の分は改行まで溜まっている)。
    pub(crate) fn finish(&mut self) -> Result<(), Problem> {
        self.write(|w| w.flush())
    }

    fn write(&mut self, f: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> Result<(), Problem> {
        if self.closed {
            return Ok(());
        }
        match f(&mut self.w) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                log::info!("読み手が出力を閉じたので、残りの出力は捨てて続けます");
                self.closed = true;
                Ok(())
            }
            Err(e) => {
                log::warn!("標準出力に書けません: {e}");
                Err(Problem::new(
                    ProblemKind::File,
                    format!("標準出力に書けません: {e}"),
                ))
            }
        }
    }
}

/// 標準出力に 1 行書く。`println!` の代わり。書けなければ `Err(Problem)`(閉じられた時は `Ok`)。
macro_rules! outln {
    ($out:expr) => {
        $out.line(format_args!(""))
    };
    ($out:expr, $($arg:tt)*) => {
        $out.line(format_args!($($arg)*))
    };
}

/// 標準出力にそのまま書く。`print!` の代わり。
macro_rules! out {
    ($out:expr, $($arg:tt)*) => {
        $out.text(format_args!($($arg)*))
    };
}

/// 標準エラーに 1 行書く。`eprintln!` の代わり。標準エラーは最後の知らせ先で、書けなければ
/// 伝える先が無いので捨てる(`2>&1 | head` で読み手が閉じた時に落ちない)。
macro_rules! errln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

pub(crate) use {errln, out, outln};

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// 決めた誤りで書き込みに失敗する書き手。書こうとした回数を数える。
    struct Failing {
        kind: io::ErrorKind,
        tries: Rc<RefCell<usize>>,
    }

    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            *self.tries.borrow_mut() += 1;
            Err(self.kind.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn failing(kind: io::ErrorKind) -> (Out, Rc<RefCell<usize>>) {
        let tries = Rc::new(RefCell::new(0));
        let w = Failing {
            kind,
            tries: tries.clone(),
        };
        (Out::new(Box::new(w)), tries)
    }

    #[test]
    fn a_closed_reader_is_not_an_error_and_the_rest_is_dropped() {
        let (mut out, tries) = failing(io::ErrorKind::BrokenPipe);
        assert_eq!(outln!(out, "1"), Ok(()));
        assert_eq!(out!(out, "2"), Ok(()));
        assert_eq!(out.finish(), Ok(()));
        // 閉じた後は書きに行かない
        assert_eq!(*tries.borrow(), 1);
    }

    #[test]
    fn a_full_disk_is_a_file_problem() {
        let (mut out, _) = failing(io::ErrorKind::StorageFull);
        let e = outln!(out, "1").unwrap_err();
        assert_eq!(e.kind, ProblemKind::File);
        assert!(e.message.contains("標準出力"), "{}", e.message);
    }

    #[test]
    fn lines_and_text_reach_the_writer() {
        struct Shared(Rc<RefCell<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.0.borrow_mut().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let buf = Rc::new(RefCell::new(Vec::new()));
        let mut out = Out::new(Box::new(Shared(buf.clone())));
        outln!(out, "a{}", 1).unwrap();
        out!(out, "b").unwrap();
        outln!(out).unwrap();
        assert_eq!(&*buf.borrow(), "a1\nb\n".as_bytes());
    }
}
