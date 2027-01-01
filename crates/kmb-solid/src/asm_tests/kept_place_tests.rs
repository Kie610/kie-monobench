//! 部品を動かした後に、動かす前の機能を止める・消す・足す時の、部品の位置。
//!
//! 確かめること: 動かす前に作った機能を抑制しても、消しても、抑制や削除を戻しても、間に機能を足しても、
//! ボディは動かした先に見え、後の機能もそこにある形を受け取る。

use super::nested_parts_tests::{Box3, boss_on, boxes, raised, same};
use super::occurrence_places_tests::{insert, part, run};
use super::*;
use kmb_asm::occurrence::occurrences_of;
use kmb_asm::{PLACE_OCCURRENCE, POSITION};

fn apply(t: &mut Bench, ops: Vec<Op>) {
    t.doc.apply(Transaction::new("変える", ops)).unwrap();
    recompute(t);
}

/// 計算し直し、誤りの機能が無いことを確かめる(抑制した機能はあってよい)。
pub(super) fn recompute(t: &mut Bench) {
    t.report = t.doc.recompute(&t.reg, &*t.k);
    assert_eq!(t.report.error_count(), 0, "{:?}", t.report.features);
}

/// ボディ `root` のすぐ外側の部品を値で動かす(抑制した機能のある文書でも使える)。
pub(super) fn shift(t: &mut Bench, root: FeatureId, mut by: serde_json::Value) {
    by["bodies"] = json!([root.0]);
    let cx = Context {
        args: &by,
        ..t.cx()
    };
    let Some(Ok(Outcome::Change { label, edits })) = AsmCommands.run(MOVE_PART, &cx) else {
        panic!("部品を動かせない");
    };
    t.doc.apply_edits(&label, edits).unwrap();
    recompute(t);
}

pub(super) fn suppress(t: &mut Bench, id: FeatureId, suppressed: bool) {
    apply(t, vec![Op::SetSuppressed { id, suppressed }]);
}

/// 位置の機能が動かすボディを、`from` の番号から `to` の番号に書き替える。
fn rename_moved_bodies(t: &mut Bench, from: FeatureId, to: FeatureId) {
    let mut ops = Vec::new();
    for f in t
        .doc
        .data()
        .features
        .iter()
        .filter(|f| f.type_id == POSITION)
    {
        let mut data = f.data.clone();
        for key in ["bodies", "center_bodies"] {
            for b in data[key].as_array_mut().unwrap() {
                if *b == json!(from.0) {
                    *b = json!(to.0);
                }
            }
        }
        ops.push(Op::SetFeatureData { id: f.id, data });
    }
    assert!(!ops.is_empty());
    apply(t, ops);
}

/// 高さ 15 の出っ張りのある板(30×20×10)の部品の中に、つまみ(5×5×4)の部品がある台を、X に 100 動かして
/// 90 度回した物。(台, 外の部品, [板, 出っ張り, つまみ] の機能)。
fn moved_nest() -> (Bench, u64, [FeatureId; 3]) {
    let mut b = DocBuilder::new();
    let board = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    let boss = boss_on(&mut b, board);
    let knob = block(&mut b, "つまみ", [10.0, 5.0, 5.0, 5.0], 4.0, 10.0);
    let mut t = Bench::new(b.finish("引き出し"));
    let knob = body_root(t.doc.data(), &t.reg, knob);
    let top = part(&mut t, "引き出し", vec![board], None);
    part(&mut t, "取っ手", vec![knob], Some(top));
    shift(&mut t, board, json!({"x": 100, "rz": 90}));
    (t, top, [board, boss, knob])
}

/// [`moved_nest`] の外形の箱(板、つまみ)。板の高さは `height`。
fn nest_at(height: f64) -> [Box3; 2] {
    [
        ([105.0, -5.0, 0.0], [125.0, 25.0, height]),
        ([115.0, 5.0, 10.0], [120.0, 10.0, 14.0]),
    ]
}

/// 動かした部品の、動かす前の最後の機能を抑制する・戻す・消す・取り消す。入れ子の中の部品も、2 回動かした
/// 時も、抑制したまま動かした時も、動かした先に残る。位置の機能がボディを途中の機能の番号で指していても、
/// 抑制なら同じ。
#[test]
fn a_moved_part_stays_when_a_feature_made_before_the_move_goes_away() {
    for by_last_feature in [false, true] {
        let (mut t, top, [board, boss, _]) = moved_nest();
        if by_last_feature {
            rename_moved_bodies(&mut t, board, boss);
        }
        same("動かした", &boxes(&t, top), &nest_at(15.0));
        suppress(&mut t, boss, true);
        same("抑制", &boxes(&t, top), &nest_at(10.0));
        suppress(&mut t, boss, false);
        same("抑制を戻す", &boxes(&t, top), &nest_at(15.0));

        shift(&mut t, board, json!({"y": 50}));
        if by_last_feature {
            rename_moved_bodies(&mut t, board, boss);
        }
        suppress(&mut t, boss, true);
        let low = raised(&nest_at(10.0), [0.0, 50.0, 0.0]);
        same("2 回動かして抑制", &boxes(&t, top), &low);
        shift(&mut t, board, json!({"z": 7}));
        let up = [0.0, 50.0, 7.0];
        let low = raised(&nest_at(10.0), up);
        same("抑制したまま動かす", &boxes(&t, top), &low);
        suppress(&mut t, boss, false);
        let high = raised(&nest_at(15.0), up);
        same("最後に抑制を戻す", &boxes(&t, top), &high);

        if !by_last_feature {
            apply(&mut t, vec![Op::RemoveFeature { id: boss }]);
            same("消す", &boxes(&t, top), &low);
            assert!(t.doc.undo());
            recompute(&mut t);
            same("消すのを取り消す", &boxes(&t, top), &high);
        }
    }
}

/// 動かした後に足した機能は、動かす前の機能を抑制した時も消した時も、動かした先の形を受け取る。
#[test]
fn a_later_feature_gets_the_moved_body_when_an_earlier_one_goes_away() {
    let (mut t, _, [board, boss, _]) = moved_nest();
    // 動かした先の板の隅 (105, -5) の 4×4 を、上まで切り落とす
    let mut b = DocBuilder::new();
    rect_sketch(&mut b, SketchPlane::Xy, 105.0, -5.0, 4.0, 4.0);
    let sketch = b.finish("隅").data().features[0].clone();
    let profile = insert(&mut t, &sketch.type_id, "隅のスケッチ", sketch.data);
    let cut = Extrude {
        profile: Some(profile),
        distance: "100 mm".into(),
        operation: Operation::Cut,
        target: Some(board),
        ..Default::default()
    };
    insert(
        &mut t,
        EXTRUDE,
        "隅を落とす",
        serde_json::to_value(cut).unwrap(),
    );
    let volume = |t: &Bench| t.k.mass(t.shape(board)).unwrap().volume;
    assert!((volume(&t) - 5940.0).abs() < 1e-2, "{}", volume(&t));
    let ops = [
        Op::SetSuppressed {
            id: boss,
            suppressed: true,
        },
        Op::RemoveFeature { id: boss },
    ];
    for op in ops {
        apply(&mut t, vec![op]);
        assert!((volume(&t) - 5840.0).abs() < 1e-2, "{}", volume(&t));
        same("板", &[t.bounds(board)], &nest_at(10.0)[..1]);
    }
}

/// 部品のボディ 2 つを結合してから動かし、結合を抑制すると、別々に戻った 2 つとも動かした先にある。
#[test]
fn both_bodies_stay_moved_when_the_join_made_before_the_move_is_suppressed() {
    let mut b = DocBuilder::new();
    let board = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    let knob = block(&mut b, "つまみ", [10.0, 5.0, 5.0, 5.0], 4.0, 10.0);
    let data = json!({"target": board.0, "tool": knob.0, "operation": "join"});
    let join = b.feature(crate::BOOLEAN, "結合", data);
    let mut t = Bench::new(b.finish("引き出し"));
    let knob = body_root(t.doc.data(), &t.reg, knob);
    let top = part(&mut t, "引き出し", vec![board, knob], None);
    shift(&mut t, board, json!({"x": 100}));
    let moved = [
        ([100.0, 0.0, 0.0], [130.0, 20.0, 10.0]),
        ([110.0, 5.0, 10.0], [115.0, 10.0, 14.0]),
    ];
    let joined = ([100.0, 0.0, 0.0], [130.0, 20.0, 14.0]);
    same("結合", &[t.bounds(board)], &[joined]);
    suppress(&mut t, join, true);
    same("結合を抑制", &boxes(&t, top), &moved);
}

/// 動かす機能の手前に後から足した機能の形も、動かした先に見える。
#[test]
fn a_feature_put_in_before_the_move_is_shown_where_the_part_is() {
    let (mut t, _, [board, boss, _]) = moved_nest();
    let at = t.doc.data().index_of(boss).unwrap() + 1;
    let mut entry = t.doc.data().feature(boss).unwrap().clone();
    entry.id = t.doc.alloc_feature_id();
    entry.data["distance"] = json!("18 mm");
    entry.data["target"] = json!(boss.0);
    let index = Some(at);
    apply(&mut t, vec![Op::InsertFeature { index, entry }]);
    same("間に足す", &[t.bounds(board)], &nest_at(18.0)[..1]);
}

/// 写した部品のボディを動かした機能を抑制しても、写しは、後から直した元の形で見える。
#[test]
fn a_copy_shows_the_latest_source_when_its_move_is_suppressed() {
    let mut b = DocBuilder::new();
    let board = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    let mut t = Bench::new(b.finish("台"));
    let top = part(&mut t, "板", vec![board], None);
    let args = json!({"part": top, "x": 200, "y": 0, "z": 0});
    run(&mut t, PLACE_OCCURRENCE, args, None);
    let copy = occurrences_of(t.doc.data(), top)[0];
    let copied = t.doc.data().component(copy).unwrap().bodies[0];
    let data = json!({"body": copied.0, "y": "40 mm"});
    let moved = insert(&mut t, MOVE, "移動", data);
    let mut b = DocBuilder::new();
    rect_sketch(&mut b, SketchPlane::Xy, 2.0, 3.0, 4.0, 5.0);
    let sketch = b.finish("出っ張り").data().features[0].clone();
    let profile = insert(&mut t, &sketch.type_id, "スケッチ", sketch.data);
    let boss = Extrude {
        profile: Some(profile),
        distance: "15 mm".into(),
        operation: Operation::Join,
        target: Some(board),
        ..Default::default()
    };
    insert(
        &mut t,
        EXTRUDE,
        "出っ張り",
        serde_json::to_value(boss).unwrap(),
    );
    let at = |y: f64| ([200.0, y, 0.0], [230.0, y + 20.0, 15.0]);
    same("動かした写し", &[t.bounds(copied)], &[at(40.0)]);
    suppress(&mut t, moved, true);
    same("移動を抑制", &[t.bounds(copied)], &[at(0.0)]);
}
