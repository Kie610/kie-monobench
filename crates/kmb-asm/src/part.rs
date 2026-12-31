//! 部品(ジョイントで動かす・土台にする物)と、ボディの受け継ぎ。
//!
//! 部品は文書の部品の木の 1 つ(中の部品ごと)か、部品に入っていないボディ 1 つ。ボディは
//! 最初に作った機能(`root`)で指し、ジョイントが読む時はその位置までの最後の機能(受け継いだ
//! 機能)に直す。

use kmb_core::{
    DocumentData, FeatureId, FeatureStatus, InputRef, RecomputeReport, Registry, body_root,
};
use serde::{Deserialize, Serialize};

/// ジョイントで動かす・土台にする物。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Part {
    /// 部品の木の部品(中の部品も一緒)
    Component { id: u64 },
    /// 部品に入っていないボディ(最初に作った機能)
    Body { root: FeatureId },
}

impl Part {
    /// ボディ `root` を含む部品: 入っている部品(すぐ外側の物)か、そのボディだけ。
    pub fn of_body(data: &DocumentData, root: FeatureId) -> Part {
        match data.component_of(root) {
            Some(c) => Part::Component { id: c.id },
            None => Part::Body { root },
        }
    }

    /// 中のボディすべて(最初に作った機能)。
    pub fn roots(&self, data: &DocumentData) -> Vec<FeatureId> {
        match self {
            Part::Component { id } => data.component_bodies(*id),
            Part::Body { root } => vec![*root],
        }
    }

    /// 画面に出す名前(部品の名前か、ボディの名前)。
    pub fn label(
        &self,
        data: &DocumentData,
        registry: &Registry,
        report: &RecomputeReport,
    ) -> String {
        match self {
            Part::Component { id } => data
                .component(*id)
                .map_or_else(|| format!("部品 {id}"), |c| c.name.clone()),
            Part::Body { root } => body_label(data, registry, report, *root),
        }
    }
}

/// ボディ `root` の名前(付けた名前か「ボディN」)。
pub fn body_label(
    data: &DocumentData,
    registry: &Registry,
    report: &RecomputeReport,
    root: FeatureId,
) -> String {
    let bodies: Vec<FeatureId> = kmb_core::visible_bodies(data, registry, report)
        .into_iter()
        .map(|b| b.0)
        .collect();
    let roots: Vec<FeatureId> = bodies
        .iter()
        .map(|b| body_root(data, registry, *b))
        .collect();
    match roots.iter().position(|r| *r == root) {
        Some(i) => kmb_core::body_labels(data, registry, &bodies)
            .into_iter()
            .nth(i)
            .unwrap_or_default(),
        None => data
            .body_names
            .get(&root)
            .cloned()
            .unwrap_or_else(|| format!("ボディ({root})")),
    }
}

/// ボディ `root` を、機能 `until` の手前(`None` なら最後)まで受け継いだ機能
/// ([`kmb_core::body_heir_before`])。
pub fn heir_before(
    data: &DocumentData,
    registry: &Registry,
    report: &RecomputeReport,
    root: FeatureId,
    until: Option<FeatureId>,
) -> FeatureId {
    kmb_core::body_heir_before(data, registry, report, root, until)
}

/// ボディ `root` の今の形を読む・動かす機能が、データに書く機能の番号。ボディの番号はそのボディを指す印で、
/// 再計算が読む機能の手前での最新の形に解くので、最初に作った機能を書く。途中の機能(穴・丸めなど)を
/// 消しても参照が切れず、結合を止めて別々に戻ったボディもそれぞれ動く。表([`kmb_core::BodyTable`])で
/// 解いた形が、受け継いだ機能([`heir_before`])と違う時は、受け継いだ機能を書く。
pub(crate) fn body_ref(cx: &kmb_core::Context<'_>, root: FeatureId) -> FeatureId {
    let heir = heir_before(cx.data, cx.registry, cx.report, root, None);
    let bodies = &cx.report.bodies;
    let tip = bodies.body_of(root).and_then(|b| {
        // 新しい機能はロールバックの棒の位置に入る
        match cx.data.features.get(cx.data.active_len()) {
            Some(next) => bodies.tip_before(b, next.id),
            None => bodies.tip(b),
        }
    });
    if tip.is_some_and(|(f, slot)| f == heir && slot == "body") {
        root
    } else {
        heir
    }
}

/// 部品と一緒に動かす機能 1 つと、その動かす出力の名前。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    pub feature: FeatureId,
    pub slots: Vec<String>,
}

/// 部品のボディ `bodies`(受け継いだ機能でもよい)に付いた作業物とスケッチ: ボディを出さない機能のうち、
/// 部品のボディの面・辺・角か、既に付いた物を元にする物(作業平面・作業軸・作業点・面や作業平面の上の
/// スケッチ)を、タイムラインの今の終わりまで並べた順に集める。動かせる出力
/// ([`crate::joint::moved_value`])の無い機能は入れない。部品を動かす機能(位置・ジョイント・拘束)が、
/// ボディと一緒に動かす。原点の平面や座標だけから作った物は部品に属さないので入れない。
pub fn attached_to(
    data: &DocumentData,
    registry: &Registry,
    report: &RecomputeReport,
    bodies: &[FeatureId],
) -> Vec<Attached> {
    let roots: Vec<FeatureId> = bodies
        .iter()
        .map(|b| body_root(data, registry, *b))
        .collect();
    let mut found: Vec<Attached> = Vec::new();
    for f in data.features.iter().filter(|f| !f.suppressed) {
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(f.id) else {
            continue;
        };
        if outputs.contains_key("body") {
            continue;
        }
        let mut slots: Vec<String> = outputs
            .iter()
            .filter(|(s, v)| {
                !s.starts_with(kmb_core::MOVED)
                    && crate::joint::moved_value(v, &kmb_core::kernel::IDENTITY).is_some()
            })
            .map(|(s, _)| s.clone())
            .collect();
        if slots.is_empty() {
            continue;
        }
        slots.sort();
        let Some(Ok(feature)) = registry.instantiate(&f.type_id, &f.data) else {
            continue;
        };
        let Ok(inputs) = feature.inputs() else {
            continue;
        };
        let on_part = inputs.iter().any(|i| match i {
            InputRef::Output { feature, slot } if slot == "body" => {
                roots.contains(&body_root(data, registry, *feature))
            }
            InputRef::Output { feature, .. } => found.iter().any(|a| a.feature == *feature),
            _ => false,
        });
        if on_part {
            found.push(Attached {
                feature: f.id,
                slots,
            });
        }
    }
    found
}
