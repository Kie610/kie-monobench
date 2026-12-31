//! 部品の中に部品がある時の、動かす・写す・ミラー。
//!
//! 確かめること: 親を動かした分だけ中の部品が 1 回動く。写した部品は、元と同じ位置関係で並び、元とは
//! 別に動く。動かした部品の中のミラー・パターンは、見えている所の形を、選んだ平面の反対側に写す。

use super::occurrence_places_tests::{insert, part, run};
use super::*;
use kmb_asm::PLACE_OCCURRENCE;
use kmb_asm::occurrence::occurrences_of;
use kmb_cad_pattern::{LINEAR_PATTERN, MIRROR};

pub(super) type Box3 = ([f64; 3], [f64; 3]);

/// 3 段の入れ子: 板(30×20×10)の部品の中に、つまみ(5×5×4)の部品、その中にピン(2×1×3)の部品。
/// (台、部品の番号 [外, 中, 奥]、ボディ [板, つまみ, ピン])。
fn nested() -> (Bench, [u64; 3], [FeatureId; 3]) {
    let mut b = DocBuilder::new();
    let made = [
        block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0),
        block(&mut b, "つまみ", [10.0, 5.0, 5.0, 5.0], 4.0, 10.0),
        block(&mut b, "ピン", [11.0, 6.0, 2.0, 1.0], 3.0, 14.0),
    ];
    let mut t = Bench::new(b.finish("引き出し"));
    let roots = made.map(|f| body_root(t.doc.data(), &t.reg, f));
    let top = part(&mut t, "引き出し", vec![roots[0]], None);
    let mid = part(&mut t, "取っ手", vec![roots[1]], Some(top));
    let low = part(&mut t, "ピン", vec![roots[2]], Some(mid));
    (t, [top, mid, low], roots)
}

/// ボディ `root` のすぐ外側の部品を値で動かす。
fn shift(t: &mut Bench, root: FeatureId, mut by: serde_json::Value) {
    by["bodies"] = json!([root.0]);
    run(t, MOVE_PART, by, None);
}

/// ボディ `root` の角を、上から見て 1×1 の柱で切り落とす(外形の箱は変わらない)。
fn notch(t: &mut Bench, root: FeatureId) {
    let (lo, _) = t.bounds(root);
    let mut b = DocBuilder::new();
    rect_sketch(&mut b, SketchPlane::Xy, lo[0], lo[1], 1.0, 1.0);
    let sketch = b.finish("角").data().features[0].clone();
    let profile = insert(t, &sketch.type_id, "角のスケッチ", sketch.data);
    let cut = Extrude {
        profile: Some(profile),
        distance: "100 mm".into(),
        operation: Operation::Cut,
        target: Some(root),
        ..Default::default()
    };
    insert(t, EXTRUDE, "角を落とす", serde_json::to_value(cut).unwrap());
}

/// 部品 `id` の中のボディ(中の部品の分も)の外形の箱。
pub(super) fn boxes(t: &Bench, id: u64) -> Vec<Box3> {
    let roots = t.doc.data().component_bodies(id);
    roots.into_iter().map(|r| t.bounds(r)).collect()
}

pub(super) fn raised(v: &[Box3], d: [f64; 3]) -> Vec<Box3> {
    let up = |p: [f64; 3]| [0, 1, 2].map(|i| p[i] + d[i]);
    v.iter().map(|(a, b)| (up(*a), up(*b))).collect()
}

#[track_caller]
pub(super) fn same(what: &str, got: &[Box3], want: &[Box3]) {
    let ok = got.len() == want.len()
        && got
            .iter()
            .zip(want)
            .all(|(g, w)| near(g.0, w.0) && near(g.1, w.1));
    assert!(ok, "{what}\n 今: {got:?}\n 期待: {want:?}");
}

/// 保存して開き直した台。
fn reopened(t: &Bench) -> Bench {
    let mut again = Bench::new(Document::from_json(&t.doc.to_json()).unwrap());
    again.recompute();
    again
}

/// 3 段の入れ子で、外の部品を動かす・回す、中と奥の部品を動かす、また外を動かして回す・引く。どの段でも、
/// 中の部品は外の部品と同じ動きを 1 回だけ受ける。
#[test]
fn nested_parts_move_once_with_the_parts_around_them() {
    let (mut t, [top, ..], [board, knob, pin]) = nested();
    let at = |t: &Bench| boxes(t, top);
    shift(&mut t, board, json!({"x": 100}));
    let moved = [
        ([100.0, 0.0, 0.0], [130.0, 20.0, 10.0]),
        ([110.0, 5.0, 10.0], [115.0, 10.0, 14.0]),
        ([111.0, 6.0, 14.0], [113.0, 7.0, 17.0]),
    ];
    same("外を X に 100", &at(&t), &moved);
    // 外形の箱の中心 (115, 10) のまわりに 90 度: (x, y) → (125 - y, x - 105)
    shift(&mut t, board, json!({"rz": 90}));
    let turned = [
        ([105.0, -5.0, 0.0], [125.0, 25.0, 10.0]),
        ([115.0, 5.0, 10.0], [120.0, 10.0, 14.0]),
        ([118.0, 6.0, 14.0], [119.0, 8.0, 17.0]),
    ];
    same("外を 90 度", &at(&t), &turned);
    shift(&mut t, knob, json!({"y": 7}));
    shift(&mut t, pin, json!({"z": 1}));
    let inner = [
        turned[0],
        raised(&turned[1..2], [0.0, 7.0, 0.0])[0],
        raised(&turned[2..], [0.0, 7.0, 1.0])[0],
    ];
    same("中と奥", &at(&t), &inner);
    shift(&mut t, board, json!({"z": 50, "rz": 90}));
    let again = [
        ([100.0, 0.0, 50.0], [130.0, 20.0, 60.0]),
        ([108.0, 10.0, 60.0], [113.0, 15.0, 64.0]),
        ([110.0, 13.0, 65.0], [112.0, 14.0, 68.0]),
    ];
    same("中を動かした後に外", &at(&t), &again);
    // 続けて引いた時は、同じ位置の機能の値に足す
    for _ in 0..2 {
        let args = json!({"body": board.0, "offset": [1.0, 2.0, 3.0]});
        run(&mut t, DRAG_POSITION, args, None);
    }
    let dragged = raised(&again, [2.0, 4.0, 6.0]);
    same("2 回引く", &at(&t), &dragged);
    same("開き直し", &at(&reopened(&t)), &dragged);
}

/// 動かして回した入れ子の部品を写すと、写しの中の部品も元と同じ位置関係で並ぶ。動かした後に外・中の
/// ボディを切っていても同じ。写した後は、元と写しを別々に動かせ、動かした方だけが中の部品ごと動く。
#[test]
fn a_copy_of_a_moved_nest_keeps_its_layout_and_moves_on_its_own() {
    for cut in [None, Some(0), Some(1)] {
        let (mut t, [top, ..], roots) = nested();
        shift(&mut t, roots[0], json!({"y": 100, "rz": 90}));
        shift(&mut t, roots[1], json!({"z": 7}));
        if let Some(i) = cut {
            notch(&mut t, roots[i]);
        }
        shift(&mut t, roots[0], json!({"y": 3}));
        let first = boxes(&t, top);
        // 最後の動き(Y に 3)は、切った後のボディも受ける
        assert!((first[0].0[1] - 98.0).abs() < 1e-3, "{first:?}");
        assert!((first[1].0[1] - 108.0).abs() < 1e-3, "{first:?}");
        let args = json!({"part": top, "x": 200, "y": 0, "z": 0});
        run(&mut t, PLACE_OCCURRENCE, args, None);
        let copy = occurrences_of(t.doc.data(), top)[0];
        let placed = raised(&first, [200.0, 0.0, 0.0]);
        same(&format!("写し({cut:?})"), &boxes(&t, copy), &placed);
        same(&format!("元({cut:?})"), &boxes(&t, top), &first);
        // 元のボディを受け継いだ機能は、元を読む写しへ移らない
        let heir = kmb_core::body_heir(t.doc.data(), &t.reg, &t.report, roots[0]);
        assert_eq!(body_root(t.doc.data(), &t.reg, heir), roots[0]);
        let copied = t.doc.data().component(copy).unwrap().bodies[0];
        shift(&mut t, copied, json!({"z": 1000}));
        shift(&mut t, roots[0], json!({"z": -1000}));
        let (up, down) = (
            raised(&placed, [0.0, 0.0, 1000.0]),
            raised(&first, [0.0, 0.0, -1000.0]),
        );
        for (what, t) in [("動かす", &t), ("開き直す", &reopened(&t))] {
            same(&format!("{what} 写し({cut:?})"), &boxes(t, copy), &up);
            same(&format!("{what} 元({cut:?})"), &boxes(t, top), &down);
        }
    }
}

/// 部品の中に、同じ部品の写しと、ミラーで作った別のボディがあっても、外の部品の写しは元と同じ位置関係で
/// 並ぶ。元の外の部品を動かすと、中の写しとミラーのボディも一緒に動き、写しの方は動かない。
#[test]
fn a_nest_with_a_copy_and_a_mirrored_body_inside_is_copied_as_shown() {
    let (mut t, [top, mid, _], roots) = nested();
    shift(&mut t, roots[0], json!({"y": 100, "rz": 90}));
    // 板の写し(X の 0 の平面の反対側)を、外の部品の別のボディにする
    let mirrored = insert(
        &mut t,
        MIRROR,
        "ミラー",
        json!({"kind": "bodies", "bodies": [roots[0].0], "separate": true,
               "plane_ref": {"kind": "origin_yz"}}),
    );
    let args = json!({"part": mid, "x": 0, "y": 6, "z": 0});
    run(&mut t, PLACE_OCCURRENCE, args, None);
    let mut components = t.doc.data().components.clone();
    let outer = components.iter_mut().find(|c| c.id == top).unwrap();
    outer.bodies.push(mirrored);
    t.doc
        .apply(Transaction::new(
            "ミラーのボディを入れる",
            vec![Op::SetComponents { components }],
        ))
        .unwrap();
    t.recompute();
    let first = boxes(&t, top);
    assert_eq!(first.len(), 6, "板・ミラー・つまみ 2・ピン 2: {first:?}");
    let args = json!({"part": top, "x": 200, "y": 0, "z": 0});
    run(&mut t, PLACE_OCCURRENCE, args, None);
    let copy = occurrences_of(t.doc.data(), top)[0];
    let placed = raised(&first, [200.0, 0.0, 0.0]);
    same("写し", &boxes(&t, copy), &placed);
    shift(&mut t, roots[0], json!({"z": 1000}));
    same("元", &boxes(&t, top), &raised(&first, [0.0, 0.0, 1000.0]));
    same("動かない写し", &boxes(&t, copy), &placed);
}

/// 板 `board` の左手前(x 2〜6、y 3〜8)に、高さ 15 の出っ張りを足す。
pub(super) fn boss_on(b: &mut DocBuilder, board: FeatureId) -> FeatureId {
    let s = rect_sketch(b, SketchPlane::Xy, 2.0, 3.0, 4.0, 5.0);
    let boss = Extrude {
        profile: Some(s),
        distance: "15 mm".into(),
        operation: Operation::Join,
        target: Some(board),
        ..Default::default()
    };
    b.feature(EXTRUDE, "出っ張り", boss)
}

/// 入れ子の中の部品(板 30×20×10 と、左手前の出っ張り 4×5 で高さ 15)を X に 100 動かして 90 度回した台と、
/// 板と出っ張りの機能。板は x 105〜125・y -5〜25、出っ張りは x 117〜122・y -3〜1 にある。
fn turned_boss() -> (Bench, FeatureId, FeatureId) {
    let mut b = DocBuilder::new();
    let board = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    let boss = boss_on(&mut b, board);
    let mut t = Bench::new(b.finish("台"));
    let outer = part(&mut t, "外", vec![], None);
    part(&mut t, "中", vec![board], Some(outer));
    shift(&mut t, board, json!({"x": 100, "rz": 90}));
    (t, board, boss)
}

/// 動かした部品の中で、動かす前に作った出っ張りをミラー・パターンすると、写しは見えている出っ張りの
/// 隣に同じ板の上にできる(動かす前の位置から写さない)。写した後に部品を動かしても、一緒に 1 回動く。
#[test]
fn mirroring_a_feature_of_a_moved_part_copies_it_where_it_is_shown() {
    // (体積, 重心)。出っ張りは板の上に 4×5×5 = 100
    let mass = |t: &Bench, root: FeatureId| {
        let m = t.k.mass(t.shape(root)).unwrap();
        (m.volume, m.centroid.unwrap())
    };
    let one = [119.5, -1.0];
    for (what, type_id, data, two) in [
        // 板の真ん中(y = 10)の平面について写す
        (
            "ミラー",
            MIRROR,
            json!({"normal": [0, 1, 0]}),
            [119.5, 21.0],
        ),
        (
            "パターン",
            LINEAR_PATTERN,
            json!({"direction": [0, 1, 0], "spacing": "12 mm", "count": "2"}),
            [119.5, 11.0],
        ),
    ] {
        let (mut t, board, boss) = turned_boss();
        assert!((mass(&t, board).0 - 6100.0).abs() < 1e-2);
        let mut data = data;
        data["feature"] = json!(boss.0);
        insert(&mut t, type_id, what, data);
        // 板(中心 115, 10)と出っ張り 2 つの重心
        let mean = |i: usize| ([115.0, 10.0][i] * 6000.0 + (one[i] + two[i]) * 100.0) / 6200.0;
        let mut after = reopened(&t);
        shift(&mut after, board, json!({"x": 40}));
        for (t, dx) in [(&t, 0.0), (&after, 40.0)] {
            let (v, c) = mass(t, board);
            assert!((v - 6200.0).abs() < 1e-2, "{what}: 体積 {v}");
            let want = [mean(0) + dx, mean(1)];
            assert!(
                (c[0] - want[0]).abs() < 1e-3 && (c[1] - want[1]).abs() < 1e-3,
                "{what}: 重心 {c:?}(期待 {want:?})"
            );
        }
    }
}

/// 動かした部品の中で、部品の面・原点の平面についてボディをミラーすると、像はその平面の反対側にできる。
/// 部品の面は動いた所の面、原点の平面は部品を動かしても文書の原点のまま。
#[test]
fn mirroring_a_moved_part_puts_the_image_across_the_picked_plane() {
    let (mut t, board, boss) = turned_boss();
    let side = t.face_facing(boss, [1.0, 0.0, 0.0]);
    for (what, plane, want) in [
        (
            "部品の面(x = 125)",
            json!({"kind": "face", "feature": boss.0, "face": side}),
            ([125.0, -5.0, 0.0], [145.0, 25.0, 15.0]),
        ),
        (
            "原点の YZ 平面(x = 0)",
            json!({"kind": "origin_yz"}),
            ([-125.0, -5.0, 0.0], [-105.0, 25.0, 15.0]),
        ),
    ] {
        let data = json!({"kind": "bodies", "bodies": [boss.0], "separate": true,
                          "plane_ref": plane});
        let image = insert(&mut t, MIRROR, "ミラー", data);
        same(what, &[t.bounds(image)], &[want]);
        let own = ([105.0, -5.0, 0.0], [125.0, 25.0, 15.0]);
        same("元", &[t.bounds(board)], &[own]);
        same("開き直し", &[reopened(&t).bounds(image)], &[want]);
    }
}

/// 部品でなくボディを移動の機能で動かした時も、動かす前に作った出っ張りのミラーは、見えている出っ張りの
/// 反対側にできる。
#[test]
fn mirroring_a_feature_of_a_moved_body_copies_it_where_it_is_shown() {
    let mut b = DocBuilder::new();
    let board = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    let boss = boss_on(&mut b, board);
    let moved = b.feature(MOVE, "移動", json!({"body": boss.0, "x": "100 mm"}));
    let data = json!({"feature": boss.0, "body": moved.0, "normal": [1, 0, 0]});
    b.feature(MIRROR, "ミラー", data);
    let mut t = Bench::new(b.finish("台"));
    t.recompute();
    let m = t.k.mass(t.shape(board)).unwrap();
    // 写しが板の上なら 100 だけ増え、板の真ん中 (x = 115) について左右がそろう
    assert!((m.volume - 6200.0).abs() < 1e-2, "体積 {}", m.volume);
    assert!((m.centroid.unwrap()[0] - 115.0).abs() < 1e-3, "{m:?}");
}

/// 部品を動かした後に、動かす前に作った出っ張りを抑制しても、位置の機能は誤りにならない(ボディの途中の
/// 機能の道具の作り方を参照しない)。抑制をやめると、動かした所に戻る。
#[test]
fn suppressing_a_feature_made_before_the_move_gives_no_error() {
    let (mut t, board, boss) = turned_boss();
    let shown = t.bounds(board);
    for suppressed in [true, false] {
        let op = Op::SetSuppressed {
            id: boss,
            suppressed,
        };
        t.doc.apply(Transaction::new("抑制", vec![op])).unwrap();
        t.report = t.doc.recompute(&t.reg, &*t.k);
        assert_eq!(t.report.error_count(), 0, "{:?}", t.report.features);
    }
    same("抑制をやめた", &[t.bounds(board)], &[shown]);
}
