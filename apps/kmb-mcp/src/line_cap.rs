//! 受け取る 1 行(1 つの送り物)の大きさの上限。MCP の部品は改行まで際限なく溜めるので、壊れた
//! クライアントが大きな送り物を流すと記憶を食い尽くす。上限を超えた行は読み切って溜める前に捨て、
//! 頼みの代わりに「大きすぎた」ことを伝える頼み([`TOO_LARGE_TOOL`] の呼び出し)を渡す。サーバは
//! それに入力の誤り(`kind`)を答えるので、クライアントは待ち続けず、接続も続く。
//!
//! 頼みの id は、捨てる中身の後ろに書かれることもある(鍵の順はクライアントによる)。捨てながら
//! 1 段目の `id` の値だけを拾う([`Scan`])。id の無い送り物(通知)は黙って捨てる(答える先が無い)。

use serde_json::{Value, json};
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, ReadBuf};

/// 1 行の上限の既定(バイト)。動いている画面への接続の上限 `kmb_session::live` と同じ 16 MB。
/// 起動の引数 `--max-request` で変えられる。
pub const MAX_LINE: usize = 16 << 20;

/// 大きすぎた頼みの代わりに渡す道具の名前。道具の一覧には出さず、サーバが入力の誤りを答える
/// (`crate::Server` の `call_tool`)。
pub const TOO_LARGE_TOOL: &str = "kmb.request_too_large";

/// 1 行を上限まで溜めてから渡し、超えた行は捨てて「大きすぎた」頼みに替える読み手。
pub struct LineCap<R> {
    inner: R,
    max: usize,
    /// 改行を待っている今の行
    line: Vec<u8>,
    /// 渡せる物(行の終わりまで決まった物)
    ready: Vec<u8>,
    /// `ready` のうち渡し終えた所
    sent: usize,
    /// 上限を超えて捨てている行の読み取り
    skipping: Option<Scan>,
    /// 下の読み手が終わった
    done: bool,
}

impl<R> LineCap<R> {
    pub fn new(inner: R, max: usize) -> Self {
        Self {
            inner,
            max,
            line: Vec::new(),
            ready: Vec::new(),
            sent: 0,
            skipping: None,
            done: false,
        }
    }

    /// 読んだ `bytes` を行に分け、渡せる物を `ready` に足す。
    fn take(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let end = rest.iter().position(|b| *b == b'\n');
            let (part, nl) = match end {
                Some(i) => (&rest[..i], true),
                None => (rest, false),
            };
            rest = &rest[part.len() + usize::from(nl)..];
            if let Some(scan) = &mut self.skipping {
                scan.feed(part);
            } else {
                self.line.extend_from_slice(part);
                if self.line.len() > self.max {
                    let mut scan = Scan::default();
                    scan.feed(&self.line);
                    log::warn!(
                        "MCP: {} バイトを超える送り物を受けたので、残りを読み捨てて誤りを答える",
                        self.max
                    );
                    self.line = Vec::new();
                    self.skipping = Some(scan);
                }
            }
            if nl {
                match self.skipping.take() {
                    Some(scan) => {
                        if let Some(line) = scan.too_large_request(self.max) {
                            self.ready.extend_from_slice(line.as_bytes());
                            self.ready.push(b'\n');
                        }
                    }
                    None => {
                        self.ready.append(&mut self.line);
                        self.ready.push(b'\n');
                    }
                }
            }
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for LineCap<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let me = &mut *self;
        loop {
            if me.sent < me.ready.len() {
                let n = (me.ready.len() - me.sent).min(buf.remaining());
                buf.put_slice(&me.ready[me.sent..me.sent + n]);
                me.sent += n;
                if me.sent == me.ready.len() {
                    me.ready.clear();
                    me.sent = 0;
                }
                return Poll::Ready(Ok(()));
            }
            if me.done {
                return Poll::Ready(Ok(()));
            }
            let mut chunk = [0u8; 8192];
            let mut rb = ReadBuf::new(&mut chunk);
            std::task::ready!(Pin::new(&mut me.inner).poll_read(cx, &mut rb))?;
            let got = rb.filled();
            if got.is_empty() {
                // 終わり: 改行の無い最後の行もそのまま渡す(捨てている行は捨てたまま)
                me.done = true;
                if me.skipping.is_none() {
                    me.ready.append(&mut me.line);
                }
                continue;
            }
            let got = got.to_vec();
            me.take(&got);
        }
    }
}

/// 捨てている行から、JSON の 1 段目の `id` と `method` の値だけを拾う読み取り。中身は持たない。
#[derive(Default)]
struct Scan {
    /// 読んだバイト数
    bytes: usize,
    depth: u32,
    in_str: bool,
    escaped: bool,
    /// 1 段目で次に来るのが鍵(`true`)か値か
    want_key: bool,
    /// 1 段目の今の鍵(短い物だけ。長い鍵は要らない)
    key: Vec<u8>,
    /// 拾っている値の鍵と、値の字
    value: Option<(Vec<u8>, Vec<u8>)>,
    id: Option<Vec<u8>>,
    method: Option<Vec<u8>>,
}

/// 拾う値の長さの上限(id と method はどちらも短い)。
const SHORT: usize = 256;

impl Scan {
    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.byte(b);
        }
    }

    fn byte(&mut self, b: u8) {
        self.bytes += 1;
        // 1 段目の値を拾っている間は字をためる(文字列の値は引用符ごと)
        if let Some((_, v)) = &mut self.value
            && self.depth == 1
            && (self.in_str || !matches!(b, b',' | b'}'))
            && v.len() < SHORT
        {
            v.push(b);
        }
        if self.in_str {
            if self.escaped {
                self.escaped = false;
            } else if b == b'\\' {
                self.escaped = true;
            } else if b == b'"' {
                self.in_str = false;
            } else if self.depth == 1 && self.want_key && self.key.len() < SHORT {
                self.key.push(b);
            }
            return;
        }
        match b {
            b'"' => {
                self.in_str = true;
                if self.depth == 1 && self.want_key {
                    self.key.clear();
                }
            }
            b'{' | b'[' => {
                self.depth += 1;
                if self.depth == 1 {
                    self.want_key = true;
                }
            }
            b'}' | b']' => {
                if self.depth == 1 {
                    self.end_value();
                }
                self.depth = self.depth.saturating_sub(1);
            }
            b':' if self.depth == 1 && self.want_key => {
                self.want_key = false;
                self.value = Some((std::mem::take(&mut self.key), Vec::new()));
            }
            b',' if self.depth == 1 => {
                self.end_value();
                self.want_key = true;
            }
            _ => {}
        }
    }

    fn end_value(&mut self) {
        if let Some((k, v)) = self.value.take() {
            match k.as_slice() {
                b"id" => self.id = Some(v),
                b"method" => self.method = Some(v),
                _ => {}
            }
        }
    }

    /// 捨てた頼みの代わりに渡す 1 行。id が拾えなければ(通知・壊れた物)`None`。
    fn too_large_request(&self, max: usize) -> Option<String> {
        let id: Value = serde_json::from_slice(self.id.as_deref()?.trim_ascii()).ok()?;
        if !(id.is_string() || id.is_number()) {
            return None;
        }
        let method = self
            .method
            .as_deref()
            .and_then(|m| serde_json::from_slice::<String>(m.trim_ascii()).ok())
            .unwrap_or_default();
        Some(
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {
                    "name": TOO_LARGE_TOOL,
                    "arguments": {"bytes": self.bytes, "max": max, "method": method},
                },
            })
            .to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 確かめること: 1 段目の id と method だけを拾い、中の段の同じ名前の鍵・文字列の中の記号は拾わない。
    #[test]
    fn the_scan_finds_the_top_level_id_wherever_it_is() {
        let mut s = Scan::default();
        s.feed(br#"{"method":"tools/call","params":{"id":9,"t":"a\",\"id\":7}"},"id" : "q-1" }"#);
        let line: Value = serde_json::from_str(&s.too_large_request(10).unwrap()).unwrap();
        assert_eq!(line["id"], "q-1");
        assert_eq!(line["params"]["arguments"]["method"], "tools/call");
        let mut n = Scan::default();
        n.feed(br#"{"method":"notifications/x","params":{"id":3}}"#);
        assert!(n.too_large_request(10).is_none(), "通知には答えない");
    }
}
