use crate::{Descriptor, FeatureId, Kernel, Quantity, ShapeHandle};
use kmb_expr::ExprError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

/// 機能の出力値。CAM の経路などコアが知らない型は `Custom` で運ぶ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Value {
    Scalar(Quantity),
    Shape(ShapeHandle),
    Custom {
        type_key: String,
        data: serde_json::Value,
    },
}

/// 出力の名前(スロット)と値。
pub type Outputs = BTreeMap<String, Value>;

/// 警告の出力スロット。評価はできたが、利用者に知らせたいこと(例: 材料に合う切削条件がない)。
pub const WARNINGS: &str = "warnings";

/// 警告の一覧を出力に入れる(空なら何もしない)。
pub fn add_warnings(out: &mut Outputs, list: Vec<String>) {
    if list.is_empty() {
        return;
    }
    let mut all = crate::legacy_warnings_of(out);
    all.extend(list);
    out.insert(
        WARNINGS.into(),
        crate::Payload::to_value(&crate::Warnings(all)),
    );
}

/// 後ろの機能に出力を使わせない理由のスロット。機能は計算できて直すための結果を持つが、その形が
/// 決まりどおりでない時に入れる(例: 寸法が合わないスケッチ)。画面は出力をそのまま読める。
pub const WITHHELD: &str = "withheld";

/// この出力を読む後ろの機能を、`reason` を付けた誤りにする。
pub fn withhold(out: &mut Outputs, reason: String) {
    out.insert(
        WITHHELD.into(),
        crate::Payload::to_value(&crate::Withheld(reason)),
    );
}

/// 出力の中の警告。
pub fn warnings_of(out: &Outputs) -> Vec<String> {
    crate::warnings_with(out, |_| None)
}

/// 機能が宣言する依存先。宣言していない入力は評価中に読めない。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputRef {
    Param {
        name: String,
    },
    Output {
        feature: FeatureId,
        slot: String,
    },
    /// 文書の長さの単位(設計の属性の `units`)。差し込みの文字が数を文字にする時に読む
    Units,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EvalError {
    /// 機能のデータが不正(必須項目がない、型が違う など)
    InvalidData(String),
    /// 宣言していない入力を読もうとした(契約違反)
    Undeclared(String),
    Expr(ExprError),
    Kernel(String),
    Other(String),
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalError::InvalidData(m) => write!(f, "データが不正です: {m}"),
            EvalError::Undeclared(m) => write!(f, "宣言していない入力を読みました: {m}"),
            EvalError::Expr(e) => write!(f, "式の誤り: {e}"),
            EvalError::Kernel(m) => write!(f, "形状カーネルの誤り: {m}"),
            EvalError::Other(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for EvalError {}

impl From<ExprError> for EvalError {
    fn from(e: ExprError) -> Self {
        EvalError::Expr(e)
    }
}

/// タイムラインの 1 項目の振る舞い。CAD の操作も CAM の操作もこれを実装する。
pub trait Feature {
    /// 依存先を宣言する。再計算はこれで依存を調べ、評価の順序とキャッシュを決める。
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError>;
    /// [`Feature::inputs`] のうち、元の機能が値を出していなくても(抑制した・削除した・計算できない)、
    /// 無いまま計算できる物。例えば部品を動かす機能が一緒に動かすスケッチは、無くなっても部品は動かせる。
    /// 値が無ければ [`EvalCtx::output`] は誤りを返すので、機能はそれを飛ばす。元の機能がタイムラインで
    /// 後ろにある時と、形が決まっていない時([`withhold`])は、ほかの入力と同じく止まる。
    fn optional_inputs(&self) -> Vec<InputRef> {
        Vec::new()
    }
    /// 入力から出力を作る。入力とカーネルには `ctx` からのみ触る。
    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError>;
    /// パラメータ名の変更に合わせて、式を書き換えたデータを返す。`old` が自分の持つ
    /// モデルのパラメータ([`Feature::model_params`])の名前なら、その名前も `new` にする。
    /// 式を持たない機能、または `old` を参照しない機能は `None` を返す。
    fn rename_param(&self, _old: &str, _new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        Ok(None)
    }
    /// 機能が持つ、名前の付いた式(スケッチの寸法の `d1` など)。
    /// 名前は文書の中で一意で、ほかの機能の式やパラメータから参照できる。式は形に依らず、
    /// 再計算の初めにパラメータと一緒に計算する。
    fn model_params(&self) -> Vec<ModelParam> {
        Vec::new()
    }
    /// 名前の無い式に名前を付け、文書の中でほかと重なる名前を付け直したデータを返す
    /// (変えなければ `None`)。名前は `names` から取る。
    fn name_model_params(&self, _names: &mut Names) -> Option<serde_json::Value> {
        None
    }
    /// モデルのパラメータ `name` の式を `expr` にしたデータを返す(持っていなければ `None`)。
    fn set_model_param(&self, _name: &str, _expr: &str) -> Option<serde_json::Value> {
        None
    }
    /// 抑制した時に、そのまま後ろへ渡す出力(出力の名前と、その元)。
    /// 例えば切り取りの押し出しは、抑制すると対象のボディを `body` として渡す。
    /// 何も渡さない機能を抑制すると、それを使う後ろの機能は止まる。
    fn pass_through(&self) -> Vec<(String, InputRef)> {
        Vec::new()
    }
    /// 読むが使い切らないボディ。ここに挙げた機能のボディは、
    /// この機能が読んでも、見えるボディに残る。
    fn keeps(&self) -> Vec<FeatureId> {
        Vec::new()
    }
    /// この機能の `body` が、入力のボディの形を別の位置に置き直しただけの出現なら、その入力。
    /// 出現は新しいボディになり([`crate::BodyLine::of`])、再計算はこの入力に元のボディの
    /// 定義の座標の形を渡す(機能はそれを [`crate::Kernel::instance`] で置く)。出現を読む後ろの
    /// 機能には、元のその時点の最新の形を出現の位置に置いた形を渡す。
    fn instance_of(&self) -> Option<InputRef> {
        None
    }
    /// この機能が新しいボディを作り、それが別のボディから作った物(写し・割った残り)なら、その元の
    /// ボディの機能。新しいボディは、自分に付けた物が無い間は元のボディの材料と外観に従う
    /// ([`crate::body_sources`])。元を替えれば写しも替わる。
    fn body_from(&self) -> Option<FeatureId> {
        None
    }
}

/// 機能が持つ、名前の付いた式([`Feature::model_params`])。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelParam {
    /// 機能の中で変わらない鍵(スケッチの寸法なら拘束の ID)。名前を変えても変わらないので、
    /// パラメータの表([`crate::ParamKey::Model`])はこれで指す
    #[serde(default)]
    pub key: String,
    pub name: String,
    pub expr: String,
    /// 何の値か(例: 「距離 C3」)。パラメータの一覧に出す
    pub label: String,
}

/// モデルのパラメータの名前の帳面。使った名前を覚え、新しい名前(`d1`、`d2`…)を出す。
#[derive(Debug, Clone, Default)]
pub struct Names {
    taken: std::collections::HashSet<String>,
    next: u64,
}

impl Names {
    /// 使っている名前から帳面を作る。新しい名前は `d` + 使っている最大の番号の次から。
    pub fn new<'a>(taken: impl IntoIterator<Item = &'a str>) -> Self {
        let mut n = Names::default();
        for t in taken {
            n.mark(t);
        }
        n
    }

    fn mark(&mut self, name: &str) {
        if let Some(k) = name.strip_prefix('d').and_then(|d| d.parse::<u64>().ok()) {
            self.next = self.next.max(k);
        }
        self.taken.insert(name.to_string());
    }

    /// `name` がまだ使われていなければ自分のものにして true。使われていれば false。
    pub fn claim(&mut self, name: &str) -> bool {
        if self.taken.contains(name) || !kmb_expr::is_valid_name(name) {
            return false;
        }
        self.mark(name);
        true
    }

    /// 新しい名前(`d` + 番号)を出して使ったことにする。
    pub fn fresh(&mut self) -> String {
        loop {
            self.next += 1;
            let name = format!("d{}", self.next);
            if self.claim(&name) {
                return name;
            }
        }
    }
}

/// 保存されたデータから機能を組み立てる関数。
pub type Factory = fn(&serde_json::Value) -> Result<Box<dyn Feature>, EvalError>;

/// [`Registry::mark`] の印のうち、コアが読むもの: 形を作らず、カーネルの形を読むだけの種類
/// (加工の経路など)。再計算は、互いに依存しないこの印の機能を、別々のスレッドで同時に計算する
/// (形を作る機能は、形の番号の付く順を毎回同じにするため、1 つずつ順に計算する)。
pub const CONCURRENT: &str = "concurrent";

/// 機能の種類 ID(例: `"cad.extrude@1"`)と組み立て関数の対応表。写しは同じ組み立て関数と共有の値を
/// 指す(操作の時間のかかる仕事が、別のスレッドで文書を計算するのに持って行く)。
#[derive(Default, Clone)]
pub struct Registry {
    factories: BTreeMap<String, Factory>,
    descriptors: BTreeMap<String, Descriptor>,
    marks: BTreeMap<String, BTreeSet<&'static str>>,
    /// モジュールが名乗る文書の区画(鍵 → 名前。[`crate::section`])
    sections: BTreeMap<&'static str, &'static str>,
    /// モジュールが組み立ての時に置く共有の値([`Registry::provide`])。型で引く
    services: std::collections::HashMap<
        std::any::TypeId,
        std::sync::Arc<dyn std::any::Any + Send + Sync>,
    >,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 種類を登録する。同じ ID を二度登録するのはプログラムの誤りとして panic する。
    pub fn register(&mut self, type_id: &str, factory: Factory) {
        let prev = self.factories.insert(type_id.to_string(), factory);
        assert!(
            prev.is_none(),
            "機能の種類 {type_id} が二重に登録されました"
        );
    }

    /// 説明つきで種類を登録する。
    pub fn register_described(&mut self, desc: Descriptor, factory: Factory) {
        self.register(&desc.type_id.clone(), factory);
        self.descriptors.insert(desc.type_id.clone(), desc);
    }

    /// 種類の説明。説明なしで登録された種類は区分 `other` の既定の説明になる。
    pub fn descriptor(&self, type_id: &str) -> Option<Descriptor> {
        if !self.contains(type_id) {
            return None;
        }
        Some(
            self.descriptors
                .get(type_id)
                .cloned()
                .unwrap_or_else(|| Descriptor::unknown(type_id)),
        )
    }

    /// 種類の区分(登録されていなければ `None`)。
    pub fn category(&self, type_id: &str) -> Option<&str> {
        if !self.contains(type_id) {
            return None;
        }
        Some(
            self.descriptors
                .get(type_id)
                .map_or(crate::category::OTHER, |d| d.category.as_str()),
        )
    }

    /// 区分 `category` の種類が `type_id` か。
    pub fn is(&self, type_id: &str, category: &str) -> bool {
        self.category(type_id) == Some(category)
    }

    /// 区分 `category` の種類の一覧(登録順ではなく ID の順)。
    pub fn in_category<'a>(&'a self, category: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.type_ids().filter(move |t| self.is(t, category))
    }

    /// すべての種類の説明(ID の順)。
    pub fn descriptors(&self) -> Vec<Descriptor> {
        self.type_ids().filter_map(|t| self.descriptor(t)).collect()
    }

    pub fn contains(&self, type_id: &str) -> bool {
        self.factories.contains_key(type_id)
    }

    /// 種類に印を付ける(例: 加工の「荒削りの格子で削る」)。印の意味は、付けるモジュールと
    /// 読むモジュールが決める(コアが読むのは [`CONCURRENT`] だけ)。
    pub fn mark(&mut self, type_id: &str, mark: &'static str) {
        self.marks
            .entry(type_id.to_string())
            .or_default()
            .insert(mark);
    }

    /// 種類 `type_id` に印 `mark` が付いているか。
    pub fn has_mark(&self, type_id: &str, mark: &str) -> bool {
        self.marks.get(type_id).is_some_and(|m| m.contains(mark))
    }

    pub fn type_ids(&self) -> impl Iterator<Item = &str> {
        self.factories.keys().map(String::as_str)
    }

    /// モジュールの共有の値を置く(例: マシンライブラリ、PC 全体の設定の入れ物)。組み立ての時に
    /// 種類の登録と一緒に置き、ほかのモジュールは [`Registry::service`] で型を名指しして読む。
    /// 設定や控えをプロセス全体の static に置かず、組み立てた物(文書を開く単位)ごとに持つため。
    /// 同じ型を二度置くのはプログラムの誤りとして panic する(黙って片方を捨てない)。
    pub fn provide<T: std::any::Any + Send + Sync>(&mut self, value: std::sync::Arc<T>) {
        let prev = self.services.insert(std::any::TypeId::of::<T>(), value);
        assert!(
            prev.is_none(),
            "共有の値 {} が二重に置かれました",
            std::any::type_name::<T>()
        );
    }

    /// 文書の区画 `T` を名乗る。同じ鍵を二度名乗るのはプログラムの誤りとして panic する
    /// (2 つのモジュールが同じ区画を書き合わないため)。
    pub fn declare_section<T: crate::SectionType>(&mut self) {
        crate::section::check_key(T::KEY).expect("区画の鍵");
        let prev = self.sections.insert(T::KEY, T::LABEL);
        assert!(
            prev.is_none(),
            "文書の区画 {} が二重に名乗られました",
            T::KEY
        );
    }

    /// 名乗られた文書の区画(鍵と名前、鍵の順)。
    pub fn sections(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        self.sections.iter().map(|(k, v)| (*k, *v))
    }

    /// [`Registry::provide`] で置いた値(置いたモジュールが組み立てに無ければ `None`)。
    pub fn service<T: std::any::Any + Send + Sync>(&self) -> Option<std::sync::Arc<T>> {
        self.services
            .get(&std::any::TypeId::of::<T>())
            .cloned()
            .and_then(|v| v.downcast::<T>().ok())
    }

    pub fn instantiate(
        &self,
        type_id: &str,
        data: &serde_json::Value,
    ) -> Option<Result<Box<dyn Feature>, EvalError>> {
        self.factories.get(type_id).map(|f| f(data))
    }
}

/// 式の文字列から、参照するパラメータを入力として列挙する。
pub fn expr_inputs(src: &str) -> Result<Vec<InputRef>, EvalError> {
    Ok(kmb_expr::parse(src)?
        .references()
        .into_iter()
        .map(|name| InputRef::Param { name })
        .collect())
}

/// 差し込みの文字([`kmb_expr::Template`])から、参照するパラメータを入力として列挙する。
/// 差し込みがあれば文書の長さの単位([`InputRef::Units`])も数える(名前 1 つの差し込みは、
/// 数か文字かが文書を見ないと決まらないので、数として数える)。
pub fn template_inputs(src: &str) -> Result<Vec<InputRef>, EvalError> {
    let t = kmb_expr::Template::parse(src)?;
    let mut out: Vec<InputRef> = t
        .references()
        .into_iter()
        .map(|name| InputRef::Param { name })
        .collect();
    if t.has_slots() {
        out.push(InputRef::Units);
    }
    Ok(out)
}

/// 評価中の機能に渡す文脈。宣言済みの入力だけを返す。
pub struct EvalCtx<'a> {
    pub(crate) id: FeatureId,
    pub(crate) declared: &'a [InputRef],
    pub(crate) params: &'a HashMap<String, Quantity>,
    /// 計算できた文字のパラメータ(名前 → 文字)
    pub(crate) texts: &'a HashMap<String, String>,
    pub(crate) outputs: &'a HashMap<FeatureId, Outputs>,
    /// この機能が前に計算した出力(再計算の控え。[`EvalCtx::previous`])
    pub(crate) previous: Option<&'a Outputs>,
    /// 読むボディの付け替え(データの形 → 読む形。[`crate::BodyTable::redirects`])
    pub(crate) redirect: &'a BTreeMap<crate::BodyState, crate::BodyState>,
    /// ボディの移り変わりの表([`EvalCtx::same_body`])
    pub(crate) bodies: &'a crate::BodyTable,
    /// 出現の置き直し(読む形 → 渡す値。[`crate::Feature::instance_of`])
    pub(crate) placed: &'a BTreeMap<crate::BodyState, Value>,
    /// ボディの動いた行列([`EvalCtx::moved_since`])
    pub(crate) placing: &'a crate::occurrence::Placing,
    pub(crate) kernel: &'a dyn Kernel,
    pub(crate) registry: &'a Registry,
    /// 計算している文書。誤りの文でボディ・部品を名前で指すためだけに読む
    pub(crate) data: &'a crate::DocumentData,
    /// 再計算をやめる・止める印([`EvalCtx::stopping`])
    pub(crate) stops: crate::recompute::Stops<'a>,
    /// 機能が印を見て、立っていた(途中でやめた結果かもしれないので、結果を残さない)
    pub(crate) saw_stop: std::cell::Cell<bool>,
}

impl EvalCtx<'_> {
    /// モジュールの共有の値([`Registry::service`])。
    pub fn service<T: std::any::Any + Send + Sync>(&self) -> Option<std::sync::Arc<T>> {
        self.registry.service::<T>()
    }

    /// 評価している機能の ID。面の名前の接頭辞に使う。
    pub fn feature_id(&self) -> FeatureId {
        self.id
    }

    /// この機能が前に計算した時の出力 `slot`(入力が変わる前の結果)。前の結果と比べて、入力の
    /// 変化で起きたことを知らせるのに使う。再計算の控えから読むので文書には残らず、開いた直後や
    /// 前の結果が無い時は `None`。形や値は前の結果で変えず、知らせだけに使う。
    pub fn previous(&self, slot: &str) -> Option<&Value> {
        self.previous?.get(slot)
    }

    /// 機能 `feature` がボディを作った・変えた後に、そのボディが今の形 `now` までに動いた行列(部品の
    /// 位置・ジョイント・移動)。機能の出力のうちボディの座標で持つ値(道具の作り方など)を、`now` に
    /// 合わせて使う時に掛ける。動いていなければ単位行列。
    pub fn moved_since(
        &self,
        feature: FeatureId,
        now: crate::ShapeHandle,
    ) -> crate::kernel::Matrix4 {
        self.placing.since(feature, now)
    }

    fn is_param_declared(&self, name: &str) -> bool {
        self.declared
            .iter()
            .any(|i| matches!(i, InputRef::Param { name: n } if n == name))
    }

    pub fn param(&self, name: &str) -> Result<Quantity, EvalError> {
        if !self.is_param_declared(name) {
            return Err(EvalError::Undeclared(format!("パラメータ {name}")));
        }
        if self.texts.contains_key(name) {
            return Err(EvalError::Other(format!(
                "パラメータ {name} は文字です(数の欄には使えません)"
            )));
        }
        // 宣言済みの入力は、再計算が評価の前に存在と成否を確かめている
        self.params
            .get(name)
            .copied()
            .ok_or_else(|| EvalError::Other(format!("パラメータ {name} がありません")))
    }

    /// 式を評価する。式が参照するパラメータはすべて宣言済みでなければならない。
    pub fn expr(&self, src: &str) -> Result<Quantity, EvalError> {
        let e = kmb_expr::parse(src)?;
        for name in e.references() {
            if !self.is_param_declared(&name) {
                return Err(EvalError::Undeclared(format!("パラメータ {name}")));
            }
        }
        if let Some(name) = e
            .references()
            .into_iter()
            .find(|n| self.texts.contains_key(n))
        {
            return Err(kmb_expr::ExprError::TextParam(name).into());
        }
        Ok(e.eval(&|n| self.params.get(n).copied())?)
    }

    /// 差し込みの文字([`kmb_expr::Template`])に値を入れた文字。参照するパラメータと、数を入れる
    /// なら文書の長さの単位([`InputRef::Units`])が宣言済みでなければならない([`template_inputs`])。
    pub fn text(&self, template: &str) -> Result<String, EvalError> {
        let t = kmb_expr::Template::parse(template)?;
        for name in t.references() {
            if !self.is_param_declared(&name) {
                return Err(EvalError::Undeclared(format!("パラメータ {name}")));
            }
        }
        if t.has_numbers(&|n| self.texts.contains_key(n))
            && !self.declared.contains(&InputRef::Units)
        {
            return Err(EvalError::Undeclared("文書の長さの単位".into()));
        }
        let lookup = |n: &str| match self.texts.get(n) {
            Some(s) => Some(kmb_expr::Value::Text(s.clone())),
            None => self.params.get(n).map(|q| kmb_expr::Value::Num(*q)),
        };
        Ok(t.render(&lookup, self.data.properties.units)?)
    }

    pub fn output(&self, feature: FeatureId, slot: &str) -> Result<&Value, EvalError> {
        let declared = self.declared.iter().any(
            |i| matches!(i, InputRef::Output { feature: f, slot: s } if *f == feature && s == slot),
        );
        if !declared {
            return Err(EvalError::Undeclared(format!("{feature} の出力 {slot}")));
        }
        // ボディは、この機能の手前でのそのボディの最新の形を読む
        let (feature, slot) = match self.redirect.get(&(feature, slot.to_string())) {
            Some((f, s)) => (*f, s.as_str()),
            None => (feature, slot),
        };
        if let Some(v) = self.placed.get(&(feature, slot.to_string())) {
            return Ok(v);
        }
        self.outputs
            .get(&feature)
            .and_then(|o| o.get(slot))
            .ok_or_else(|| EvalError::Other(format!("{feature} の出力 {slot} がありません")))
    }

    pub fn kernel(&self) -> &dyn Kernel {
        self.kernel
    }

    /// 機能の種類の登録(入れ子に計算した文書のボディを調べるのに使う)。
    pub fn registry(&self) -> &Registry {
        self.registry
    }

    /// 別の文書 `data` を、この計算の中で同じカーネルと機能の種類で計算する(リンクで組み込んだ部品)。
    /// 途中の形は、外の再計算の終わりに捨てられる(結果に残した形だけが残る)。入れ子は
    /// [`crate::NESTED_DEPTH`] 段まで。
    pub fn recompute_nested(
        &self,
        data: &crate::DocumentData,
    ) -> Result<crate::RecomputeReport, EvalError> {
        let r = crate::recompute::nested_in(
            data,
            self.registry,
            self.kernel,
            self.stops,
            &std::sync::atomic::AtomicUsize::new(0),
        );
        if r.is_err() {
            // 中の計算を印でやめた時は、この機能の結果も残さない
            self.stopping();
        }
        r
    }

    /// 再計算をやめるか止めるよう頼まれたか。長い計算をする機能は、区切りごとにこれを見て、
    /// 真なら誤りを返して早く終える。真を見た機能の結果は(誤りでも形でも)使わず、残さない
    /// (再計算は、その機能を止めた状態にする)。
    pub fn stopping(&self) -> bool {
        let s = self.stops.any();
        if s {
            self.saw_stop.set(true);
        }
        s
    }

    /// ボディ `body`(そのボディのどれかの機能)の名前: 付けた名前か「ボディN」
    /// ([`crate::body_labels`]。ブラウザと同じ)。
    ///
    /// 誤りの文で、どのボディが原因かを言うのに使う。出力には入れない(名前を変えても、出力は
    /// 作り直されない)。
    pub fn body_label(&self, body: FeatureId) -> String {
        crate::body_labels(self.data, self.registry, &[body])
            .pop()
            .unwrap_or_default()
    }

    /// 機能 `a` と `b`(選ぶ欄の参照の機能のように「そのボディ」を指す印)が、この機能の手前で同じ
    /// ボディを指すか。足されたボディは足された先と同じと見る。どちらかがこの機能の手前でボディを
    /// 出していない機能(無い番号・後ろの機能・スケッチなど)なら `None`(分からない)。
    ///
    /// 面の名前はボディをまたいで重なることがある(写して動かしたボディは元と同じ名前を持つ)ので、
    /// 名前だけで探す機能が、別のボディの参照を自分のボディの物と取り違えないよう確かめるのに使う。
    pub fn same_body(&self, a: FeatureId, b: FeatureId) -> Option<bool> {
        let tip = |f: FeatureId| match self.bodies.body_of(f) {
            Some(body) => self.bodies.tip_before(body, self.id),
            // まだどの機能も読んでいないボディは表に無い。出したボディがあれば、それ自身が最新の形
            None => matches!(
                self.outputs.get(&f).and_then(|o| o.get("body")),
                Some(Value::Shape(_))
            )
            .then(|| (f, "body".to_string())),
        };
        Some(tip(a)? == tip(b)?)
    }

    /// ボディの移り変わりの表。読むボディが、どの機能を経て今の形になったかをたどるのに使う
    /// ([`EvalCtx::on_body_line`])。
    pub fn bodies(&self) -> &crate::BodyTable {
        self.bodies
    }

    /// ボディの移り変わりの中の機能 `feature`(この機能より手前で、ボディを出した物)の出力 `slot`。
    ///
    /// 読むボディが通って来た機能の値は、宣言せずに読んでよい。間の機能が変われば読むボディの形も
    /// 新しくなり、宣言した入力の変化としてこの機能が計算し直されるため。読まないボディの機能の値は、
    /// 変わっても計算し直されないので、これで読まない。
    pub fn on_body_line(&self, feature: FeatureId, slot: &str) -> Option<&Value> {
        self.bodies.body_of(feature)?;
        self.outputs.get(&feature)?.get(slot)
    }

    /// ボディ `body` が入っている部品(すぐ外側の物)の名前。部品に入っていなければ無し。
    /// [`EvalCtx::body_label`] と同じく、誤りの文だけに使う。
    pub fn component_label(&self, body: FeatureId) -> Option<String> {
        let root = crate::body_root(self.data, self.registry, body);
        self.data.component_of(root).map(|c| c.name.clone())
    }
}
