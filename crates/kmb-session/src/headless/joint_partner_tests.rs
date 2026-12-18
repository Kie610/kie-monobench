//! 確かめること: 同じ部品を 2 つ置いてジョイントでつないだ組立で、片方を「これだけ消す」で消すと、
//! つなぐ相手が無くなったジョイントも一緒に消え(計算の誤りが残らない)、1 回の取り消しで両方戻る。
//! CLI・MCP の「機能を消す」は同じ `Headless::remove_tx` を通る。消した物を直接使わない
//! ジョイントは残す。

use super::*;
use serde_json::json;

/// 板(スケッチと押し出し)と、その出現(x = 40 に置いた 2 つ目)と、出現を板に回転でつなぐジョイント。
/// (作業, スケッチ, 板, 出現, ジョイント)
fn two_placed() -> (Headless, FeatureId, FeatureId, FeatureId, FeatureId) {
    let mut work = Headless::new(kmb_bundle::modules());
    let sketch = work
        .add_feature(
            "cad.sketch@1",
            Some("板の輪郭"),
            json!({
                "entities": [
                    {"type":"point","id":1,"x":0.0,"y":0.0},
                    {"type":"point","id":2,"x":30.0,"y":0.0},
                    {"type":"point","id":3,"x":30.0,"y":20.0},
                    {"type":"point","id":4,"x":0.0,"y":20.0},
                    {"type":"line","id":5,"a":1,"b":2},
                    {"type":"line","id":6,"a":2,"b":3},
                    {"type":"line","id":7,"a":3,"b":4},
                    {"type":"line","id":8,"a":4,"b":1}
                ], "constraints":[]
            }),
        )
        .unwrap();
    let plate = work
        .add_feature(
            "solid.extrude@1",
            Some("板"),
            json!({"profile":sketch.0,"distance":"5 mm","operation":"new","direction":"normal"}),
        )
        .unwrap();
    let mut place = [0.0; 16];
    for i in 0..4 {
        place[i * 5] = 1.0;
    }
    place[3] = 40.0;
    let copy = work
        .add_feature(
            "asm.occurrence@1",
            Some("板:2"),
            json!({"of": plate.0, "place": place}),
        )
        .unwrap();
    let joint = work
        .add_feature(
            "asm.joint@1",
            Some("ジョイント1"),
            json!({
                "kind": "revolute",
                "moving": {"kind": "body", "root": copy.0},
                "base": {"kind": "body", "root": plate.0},
                "bodies": [copy.0],
                "origin": [40.0, 10.0, 0.0],
                "axis": [0.0, 0.0, 1.0],
            }),
        )
        .unwrap();
    assert_eq!(work.report().error_count(), 0, "組んだ時は誤りが無い");
    (work, sketch, plate, copy, joint)
}

#[test]
fn removing_one_placed_part_also_removes_its_joint_and_undo_brings_both_back() {
    let (mut work, sketch, _, copy, joint) = two_placed();
    assert!(
        work.joints_losing_partner(&[sketch]).is_empty(),
        "スケッチを消してもジョイントの相手は消えない(直せるよう残す)"
    );
    assert_eq!(work.joints_losing_partner(&[copy]), vec![joint]);
    let depth = work.doc().undo_depth();
    let (tx, all) = work.remove_tx(&[copy]);
    assert_eq!(all, vec![copy, joint], "消える物の全部");
    work.apply(tx).expect("消せる");
    let data = work.doc().data();
    assert!(data.feature(copy).is_none(), "出現が消える");
    assert!(
        data.feature(joint).is_none(),
        "相手の無いジョイントも消える"
    );
    assert_eq!(work.report().error_count(), 0, "計算の誤りが残らない");
    assert_eq!(work.doc().undo_depth(), depth + 1, "1 回の取り消し単位");
    work.undo().expect("取り消せる");
    let data = work.doc().data();
    assert!(data.feature(copy).is_some() && data.feature(joint).is_some());
    assert_eq!(work.report().error_count(), 0);
}
