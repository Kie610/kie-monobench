//! 時間のかかる仕事の進み具合と結果。

/// 時間のかかる仕事の結果。
#[derive(Debug, Clone, PartialEq)]
pub struct JobReport {
    /// 問題がなかったか(例: シミュレーションで食い込みがない)
    pub ok: bool,
    /// 利用者に見せる文
    pub text: String,
    /// CLI・MCP 向けの詳しい結果(なければ `Null`)
    pub info: serde_json::Value,
    /// 文書を変える仕事(部品の挿入など)の結果: 終わりに文書へ適用する変更か、変更を組めなかった
    /// 種類つきの誤り(CLI・MCP は [`crate::Outcome::Change`] を返す操作と同じ誤りとして返す)。
    /// 文書を変えない仕事と、中止した仕事は `None`(何も変えない)
    pub change: Option<Result<JobChange, crate::Problem>>,
    /// 表を作る仕事(干渉など、時間のかかる調べ物)の結果の表と題。画面は表の窓に出し、CLI・MCP は
    /// [`crate::Outcome::Table`] を返す操作と同じ形で返す。表を作らない仕事と、中止した仕事は `None`
    pub table: Option<Box<(String, crate::Table)>>,
}

/// 時間のかかる仕事が終わりに返す文書の変更。[`crate::Outcome::Change`] と同じく 1 回の取り消し
/// 単位で適用する。仕事の間に利用者が文書を変えられるので、組んだ時の文書の
/// [`crate::DocumentData::next_id`] を持たせ、適用する側は今の文書と違えば適用せずに断る
/// (足す機能・部品の番号を前もって数えた変更が、別の番号を指さないように)。
#[derive(Debug, Clone, PartialEq)]
pub struct JobChange {
    pub label: String,
    pub edits: Vec<crate::Edit>,
    /// 変更を組んだ時の文書の `next_id`
    pub next_id: u64,
}

impl JobReport {
    pub fn failed(text: String) -> Self {
        JobReport {
            ok: false,
            text,
            info: serde_json::Value::Null,
            change: None,
            table: None,
        }
    }
}

/// 時間のかかる仕事。別のスレッドで走らせ、終わると結果を返す。走っている間の進み具合と
/// 中止・仕上げの頼みは [`JobControl`] で受け渡す(見ない仕事は、ただ最後まで走る)。
pub type Job = Box<dyn FnOnce(&JobControl) -> JobReport + Send>;

/// 時間のかかる仕事と画面の間の受け渡し。仕事は [`JobControl::progress`] で進みを知らせ、
/// 区切りごとに [`JobControl::cancelled`]・[`JobControl::finishing`] を見て止まる。
/// 画面は進みを [`JobControl::snapshot`] で読み、中止・仕上げのボタンで頼む。
/// 進みを知らせる仕事は、中止の頼みも見ること(画面は進みを知らせた仕事にだけ中止を出す)。
#[derive(Debug, Default)]
pub struct JobControl {
    cancel: std::sync::atomic::AtomicBool,
    finish: std::sync::atomic::AtomicBool,
    progress: std::sync::Mutex<Option<JobProgress>>,
}

/// 仕事の進み([`JobControl::progress`])。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JobProgress {
    /// 0〜1
    pub fraction: f32,
    /// 今の段の短い説明(例: 「光線追跡 24/64 回」)
    pub note: String,
    /// 途中で仕上げられる仕事なら、その操作の名前(例: 「ここで仕上げる」)。
    /// 押すと [`JobControl::finishing`] が真になる
    pub finish: Option<String>,
}

impl JobControl {
    pub fn new() -> Self {
        Self::default()
    }

    /// 進みを知らせる。
    pub fn progress(&self, p: JobProgress) {
        *self.progress.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    }

    /// 最後に知らせた進み(まだ無ければ `None`)。
    pub fn snapshot(&self) -> Option<JobProgress> {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 中止を頼む(結果を書かずにやめる)。
    pub fn cancel(&self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// 中止を頼まれたか。
    pub fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 中止の印そのもの。仕事の中の計算([`crate::recompute_nested_watched`] など)に、やめる印として渡す。
    pub fn cancel_flag(&self) -> &std::sync::atomic::AtomicBool {
        &self.cancel
    }

    /// 今の所までで仕上げるよう頼む([`JobProgress::finish`] のある仕事)。
    pub fn finish(&self) {
        self.finish
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// 仕上げを頼まれたか。
    pub fn finishing(&self) -> bool {
        self.finish.load(std::sync::atomic::Ordering::Relaxed)
    }
}
