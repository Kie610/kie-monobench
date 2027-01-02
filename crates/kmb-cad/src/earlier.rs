//! 3D のビューで選んだ面や頂点を、直している機能より前の同じボディから探す。
//!
//! 画面に見えているのは最後の形なので、選んだ物の機能が直している機能より後ろのことがある。その時は
//! 同じボディの前の段階の物を使う。面の名前だけで探すと、移動/コピーの写し(元と同じ面の名前を持つ)
//! など、別のボディの面を取ってしまう。

use kmb_core::{Context, FeatureId, InputRef};
use std::collections::{BTreeSet, VecDeque};

/// 選んだ物の機能 `picked` と、そのボディを作った元の機能のうち、機能 `owner` より前にあって選んだ物を
/// 持つ(`has`)機能。`picked` から近い順に探す。結合などで使い切ったボディへはさかのぼり、元を残す
/// 写しと出現([`kmb_core::Feature::keeps`]・[`kmb_core::Feature::instance_of`])からは、別のボディ
/// なので元へさかのぼらない。
pub fn same_body_before(
    cx: &Context<'_>,
    picked: FeatureId,
    owner: FeatureId,
    has: impl Fn(FeatureId) -> bool,
) -> Option<FeatureId> {
    let at = |f: FeatureId| cx.data.index_of(f).unwrap_or(usize::MAX);
    let mut seen = BTreeSet::from([picked]);
    let mut queue = VecDeque::from([picked]);
    while let Some(f) = queue.pop_front() {
        if at(f) < at(owner) && has(f) {
            return Some(f);
        }
        for s in sources(cx, f) {
            if seen.insert(s) {
                queue.push_back(s);
            }
        }
    }
    None
}

/// 機能 `id` が受け継いだか使い切ったボディの機能。
fn sources(cx: &Context<'_>, id: FeatureId) -> Vec<FeatureId> {
    let Some(entry) = cx.data.feature(id) else {
        return Vec::new();
    };
    let Some(Ok(f)) = cx.registry.instantiate(&entry.type_id, &entry.data) else {
        return Vec::new();
    };
    let (kept, own) = (f.keeps(), f.instance_of());
    let read = f
        .inputs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| own.as_ref() != Some(i))
        .filter_map(|i| match &i {
            InputRef::Output { feature, slot } if slot == "body" && !kept.contains(feature) => {
                match cx.report.bodies.resolve(id, &i) {
                    InputRef::Output { feature, .. } => Some(feature),
                    _ => None,
                }
            }
            _ => None,
        });
    // 分割の残りは `body` でない出力を読むので、元のボディを名乗りからたどる
    let from = f.body_from().filter(|b| own.is_none() && !kept.contains(b));
    read.chain(from).collect()
}
