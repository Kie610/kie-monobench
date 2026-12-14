//! 保存したスケッチの要素と拘束の番号が、番号の上限を超えていないかの確かめ。
//! 上限の近くの番号を読むと、次に足す要素の番号が型の範囲を越えて、ほかの要素と同じ番号になる。

use super::*;
use crate::tests::{doc_with_rectangle, registry};
use kmb_core::{Document, FeatureStatus, NullKernel};
use serde_json::json;

/// 長方形のスケッチの文書を JSON にし、スケッチの中身を `edit` で書き換えて開き直す。
fn reopen(edit: impl Fn(&mut serde_json::Value)) -> (Document, kmb_core::FeatureId) {
    let (doc, f) = doc_with_rectangle();
    let mut raw: serde_json::Value = serde_json::from_str(&doc.to_json()).unwrap();
    edit(&mut raw["features"][0]["data"]);
    let doc = Document::from_json(&raw.to_string()).expect("文書は開ける(スケッチだけが誤り)");
    (doc, f)
}

fn error_of(doc: &mut Document, f: kmb_core::FeatureId) -> String {
    match doc.recompute(&registry(), &NullKernel).feature(f) {
        Some(FeatureStatus::Error { message }) => message.clone(),
        other => panic!("スケッチが誤りになりません: {other:?}"),
    }
}

#[test]
fn ids_past_the_limit_stop_only_the_sketch() {
    // 点の番号を型の最大に(線の端の参照も一緒に替え、参照は切らない)
    let (mut doc, f) = reopen(|s| {
        for e in s["entities"].as_array_mut().unwrap() {
            for k in ["id", "a", "b"] {
                if e[k] == json!(1) {
                    e[k] = json!(u32::MAX);
                }
            }
        }
        for c in s["constraints"].as_array_mut().unwrap() {
            for (_, v) in c.as_object_mut().unwrap().iter_mut() {
                if *v == json!(1) {
                    *v = json!(u32::MAX);
                }
            }
        }
    });
    let e = error_of(&mut doc, f);
    assert!(e.contains(&u32::MAX.to_string()), "{e}");
    // 拘束の番号と、次に配る番号の控えも同じ
    let (mut doc, f) = reopen(|s| s["next_ids"] = json!({"entity": 0, "constraint": u32::MAX}));
    let e = error_of(&mut doc, f);
    assert!(e.contains(&u32::MAX.to_string()), "{e}");
}

#[test]
fn ids_at_the_limit_still_leave_room_to_add() {
    let ok: Sketch = serde_json::from_value(json!({
        "entities": [{"type": "point", "id": ID_LIMIT, "x": 0.0, "y": 0.0}],
        "next_ids": {"entity": ID_LIMIT + 1, "constraint": ID_LIMIT + 1}
    }))
    .unwrap();
    let mut s = ok.clone();
    let id = s.add_entity(&Entity::Point {
        id: EntityId(0),
        x: 1.0,
        y: 0.0,
    });
    assert_eq!(id, EntityId(ID_LIMIT + 1));
    let past = serde_json::from_value::<Sketch>(json!({
        "entities": [{"type": "point", "id": ID_LIMIT + 1, "x": 0.0, "y": 0.0}]
    }));
    assert!(past.is_err());
}
