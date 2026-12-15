//! リンクの写しを差し替える前に、リンクしたボディを使う側(パターン・ミラー・スケッチ・ジョイントなど)を
//! 挙げ、差し替えた後に作れなくなる物を確かめる。
//!
//! - 使う側: 入力にリンクのボディ(か、その上に重ねた機能)の出力を読む機能。リンク自身とそのボディの
//!   機能は除く。種類は機能の記述子の名前で数える(機能の種類の名前の字面は探さない)。
//! - 作れなくなる物: 読むボディが新しい元に見つからない物と、選んだ面の名前が新しい元のボディに無い物。
//!   面の参照は、機能のデータの中の「`feature` にボディの機能、横に面・辺・頂点の名前」の組で見つける
//!   (面・辺・頂点の参照の保存の形。辺と頂点の名前は面の名前を `|` でつないだ物)。
//! - 別のファイルに選び直すと、面の名前(元の文書の機能の番号から付く)は新しい元の別の面に偶然そろう
//!   ことがある。新しい元に同じ名前の面があっても、面で選んだ使う側は確かめるよう挙げる(黙って別の面に
//!   付いたままにしない)。
//!
//! 作れなくなった使う側は、計算の時に誤りになる(ボディが無ければ上流の誤りで止まり、面が無ければ
//! その機能が面の名前を言って誤りになる)。ここは差し替える操作の結果で、それを先に知らせる。

use kmb_core::{Context, FeatureId, InputRef, Value, body_root, face_feature};
use std::collections::{BTreeMap, HashMap, HashSet};

/// リンクのボディの機能 1 つの差し替え。
pub(crate) struct Swap {
    /// ボディの機能
    pub body: FeatureId,
    /// 前の写しの面の名前(今の計算の結果から)
    pub old_faces: HashSet<String>,
    /// 新しい元のボディの面の名前。新しい元に見つからないボディは `None`
    pub new_faces: Option<HashSet<String>>,
    /// ボディの名前(知らせに使う)
    pub name: String,
}

/// 使う側 1 つ。
struct User {
    id: FeatureId,
    /// 記述子の名前(「直線のパターン」など)。無ければ種類の名前
    kind: String,
    name: String,
    /// 作れなくなる理由
    broken: Vec<String>,
    /// 別のファイルで、同じ名前の面に付いたままの参照がある
    recheck: bool,
}

/// 前の写しのボディの面の名前(今の計算の結果から)。
pub(crate) fn faces_now(cx: &Context<'_>, body: FeatureId) -> HashSet<String> {
    let Some(kmb_core::FeatureStatus::Ok { outputs, .. }) = cx.report.feature(body) else {
        return HashSet::new();
    };
    let Some(Value::Shape(h)) = outputs.get("body") else {
        return HashSet::new();
    };
    cx.kernel
        .faces(*h)
        .unwrap_or_default()
        .into_iter()
        .map(|f| f.name)
        .collect()
}

/// 機能のデータの中の、ボディ `roots` の機能を指す参照の名前(面・辺・頂点)を集める。
/// (指す機能のボディの最初の機能、名前の 1 つ)の組。
fn picked_names(
    v: &serde_json::Value,
    root_of: &dyn Fn(u64) -> Option<FeatureId>,
    out: &mut Vec<(FeatureId, String)>,
) {
    match v {
        serde_json::Value::Object(m) => {
            if let Some(root) = m.get("feature").and_then(|f| f.as_u64()).and_then(root_of) {
                for (k, x) in m {
                    if k == "feature" {
                        continue;
                    }
                    let mut push = |s: &str| {
                        out.extend(
                            s.split('|')
                                .filter(|p| face_feature(p).is_some())
                                .map(|p| (root, p.to_string())),
                        )
                    };
                    match x {
                        serde_json::Value::String(s) => push(s),
                        serde_json::Value::Array(a) => {
                            a.iter().filter_map(|s| s.as_str()).for_each(&mut push)
                        }
                        _ => {}
                    }
                }
            }
            m.values().for_each(|x| picked_names(x, root_of, out));
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| picked_names(x, root_of, out)),
        _ => {}
    }
}

/// 差し替え `swaps` で使う側がどうなるかを、変更の名前に足す文にする(無ければ空)。
/// `link` はリンクの機能、`list` なら使う側を種類ごとの数で挙げる(選び直しの時)。
/// `other_file` は別のファイルに替える時(同じ名前の面は偶然そろうことがある)。
pub(crate) fn notes(
    cx: &Context<'_>,
    link: FeatureId,
    swaps: &[Swap],
    list: bool,
    other_file: bool,
) -> Vec<String> {
    let data = cx.data;
    let swap_of: HashMap<FeatureId, &Swap> = swaps.iter().map(|s| (s.body, s)).collect();
    let root_of = |id: u64| {
        let root = body_root(data, cx.registry, FeatureId(id));
        swap_of.contains_key(&root).then_some(root)
    };
    let mut users = Vec::new();
    for f in &data.features {
        if f.id == link || swap_of.contains_key(&f.id) {
            continue;
        }
        let Some(Ok(feature)) = cx.registry.instantiate(&f.type_id, &f.data) else {
            continue;
        };
        let read: Vec<FeatureId> = feature
            .inputs()
            .unwrap_or_default()
            .iter()
            .filter_map(|i| match i {
                InputRef::Output { feature, .. } => root_of(feature.0),
                _ => None,
            })
            .collect();
        if read.is_empty() {
            continue;
        }
        let mut broken = Vec::new();
        let mut recheck = false;
        for root in &read {
            let s = swap_of[root];
            if s.new_faces.is_none() {
                let why = format!("ボディ「{}」が新しい元に無い", s.name);
                if !broken.contains(&why) {
                    broken.push(why);
                }
            }
        }
        let mut picked = Vec::new();
        picked_names(&f.data, &root_of, &mut picked);
        for (root, face) in picked {
            let s = swap_of[&root];
            // 前の写しの面でない名前(上に重ねた機能が作った面など)は、差し替えで変わらない
            if !s.old_faces.contains(&face) {
                continue;
            }
            match &s.new_faces {
                Some(new) if !new.contains(&face) => {
                    let why = format!("面 {face} が新しい元のボディ「{}」に無い", s.name);
                    if !broken.contains(&why) {
                        broken.push(why);
                    }
                }
                Some(_) if other_file => recheck = true,
                _ => {}
            }
        }
        let kind = cx
            .registry
            .descriptor(&f.type_id)
            .map(|d| d.label)
            .unwrap_or_else(|| f.type_id.clone());
        users.push(User {
            id: f.id,
            kind,
            name: f.name.clone(),
            broken,
            recheck,
        });
    }
    log::debug!(
        "リンク {} の使う側: {:?}",
        link.0,
        users.iter().map(|u| u.id.0).collect::<Vec<_>>()
    );
    let mut out = Vec::new();
    if list && !users.is_empty() {
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        for u in &users {
            *count.entry(&u.kind).or_default() += 1;
        }
        let parts: Vec<String> = count.iter().map(|(k, n)| format!("{k} {n}")).collect();
        out.push(format!("使う側: {}", parts.join("・")));
    }
    let broken: Vec<String> = users
        .iter()
        .filter(|u| !u.broken.is_empty())
        .map(|u| format!("{}「{}」({})", u.kind, u.name, u.broken.join("、")))
        .collect();
    if !broken.is_empty() {
        out.push(format!("作れなくなる使う側: {}", broken.join("、")));
    }
    let recheck: Vec<String> = users
        .iter()
        .filter(|u| u.broken.is_empty() && u.recheck)
        .map(|u| format!("{}「{}」", u.kind, u.name))
        .collect();
    if !recheck.is_empty() {
        out.push(format!(
            "別のファイルの同じ名前の面に付いた使う側(選んだ面か確かめてください): {}",
            recheck.join("、")
        ));
    }
    out
}
