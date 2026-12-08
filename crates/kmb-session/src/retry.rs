//! 書き込みの 1 回の動き([`Steps`])。壊れない書き込みは、ファイルを書く・`.bak` へ写す・置き換える
//! の 3 つをここを通して行う。試験は偽の動きに替えて、ほかのソフトにファイルを掴まれた時を作る。

use std::io;
use std::path::Path;
use std::time::Duration;

/// 書き込みの 1 回の動きと、待ち方。既定は本物のファイルと本物の待ち。
pub(crate) trait Steps {
    fn write(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        std::fs::write(path, bytes)
    }
    fn copy(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::copy(from, to).map(|_| ())
    }
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
    fn sleep(&mut self, d: Duration) {
        std::thread::sleep(d)
    }
    /// 動いている OS が Windows か(誤りの番号の読み方が OS で違うため)。
    fn windows(&self) -> bool {
        cfg!(windows)
    }
}

/// 本物のファイルと本物の待ち。
pub(crate) struct RealSteps;
impl Steps for RealSteps {}

/// 掴まれた時に試し直す前の待ち(ミリ秒)。最大 7 回試し、待ちは合わせて約 1.6 秒。保存を押して
/// 待たされても気にならない長さで、ウイルス対策や同期のソフトが書いたばかりのファイルを調べ終える
/// のに足りる長さ。
pub(crate) const WAITS_MS: [u64; 6] = [25, 50, 100, 200, 400, 800];

/// ほかのソフトがファイルを一瞬掴んでいる時の誤りか。Windows の共有違反(32)・ロック違反(33)・
/// アクセス拒否だけを真にする。ほかの OS の拒否は権限の誤りで待っても直らないので偽にする
/// (誤りの番号も OS で意味が違う)。場所が無い・容量が無いなどもすぐ止める。
pub(crate) fn is_held(e: &io::Error, windows: bool) -> bool {
    windows
        && (matches!(e.raw_os_error(), Some(32 | 33))
            || e.kind() == io::ErrorKind::PermissionDenied)
}

/// 試し直した結果。`waited` は待った時間の合計。
pub(crate) struct Gave {
    pub error: io::Error,
    pub tries: usize,
    pub waited: Duration,
}

/// `op` を行い、掴まれた誤り([`is_held`])の時だけ [`WAITS_MS`] の間を置いて試し直す。
/// 試し直した時は回数と待った時間をログに残す。`what` はログに出す動きの名前とファイル。
pub(crate) fn retry(
    steps: &mut dyn Steps,
    what: &str,
    mut op: impl FnMut(&mut dyn Steps) -> io::Result<()>,
) -> Result<(), Gave> {
    let mut waited = Duration::ZERO;
    let mut tries = 0;
    let mut waits = WAITS_MS.iter();
    loop {
        tries += 1;
        let error = match op(steps) {
            Ok(()) => {
                if tries > 1 {
                    log::info!(
                        "{what}: {tries} 回目で通った(待ち 合わせて {} ms)",
                        waited.as_millis()
                    );
                }
                return Ok(());
            }
            Err(e) => e,
        };
        let windows = steps.windows();
        match waits.next() {
            Some(ms) if is_held(&error, windows) => {
                let d = Duration::from_millis(*ms);
                log::warn!(
                    "{what}: ほかのソフトが掴んでいる恐れ。{} ms 待って試し直す({tries} 回目: {error})",
                    d.as_millis()
                );
                steps.sleep(d);
                waited += d;
            }
            _ => {
                if tries > 1 {
                    log::warn!(
                        "{what}: {tries} 回試して諦めた(待ち 合わせて {} ms): {error}",
                        waited.as_millis()
                    );
                }
                return Err(Gave {
                    error,
                    tries,
                    waited,
                });
            }
        }
    }
}
