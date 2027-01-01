//! 部品の面に描いて一緒に動かしたスケッチ・作業平面を、止める・消す時の、部品の位置。
//!
//! 確かめること: 止めても消しても部品は動かした先に残り、残りのスケッチ・作業平面も動かした先にある。
//! 止めた・消したのを戻すと、それも動かした先に戻る。部品のボディが無くなった時は誤りで止まる。

use super::kept_place_tests::{recompute, shift, suppress};
use super::nested_parts_tests::{Box3, same};
use super::occurrence_places_tests::{insert, part};
use super::*;
use kmb_cad_datum::{Base, DATUM_PLANE, DatumPlaneFeature, Method};
use kmb_core::{FeatureStatus, Value};
use kmb_interchange::DATUM_OUTPUT;
use kmb_samples::sample::SketchBuilder;

const MOVED_BOARD: Box3 = ([100.0, 0.0, 0.0], [130.0, 20.0, 10.0]);

/// 点を 1 つ描いたスケッチを足す。
fn dot(t: &mut Bench, name: &str, plane: SketchPlane) -> FeatureId {
    let mut s = SketchBuilder::new(plane);
    s.fixed_point(5.0, 5.0);
    let data = serde_json::to_value(s.build()).unwrap();
    insert(t, kmb_sketch::SKETCH, name, data)
}

/// 板(30×20×10)の部品と、上の面のスケッチ・上の面から 5 mm の作業平面・その上のスケッチを、一緒に X に
/// 100 動かした物。(台, 板, [面のスケッチ, 作業平面, その上のスケッチ], 位置)。
fn moved_with_sketches() -> (Bench, FeatureId, [FeatureId; 3], FeatureId) {
    let mut b = DocBuilder::new();
    let board = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    let mut t = Bench::new(b.finish("板"));
    kmb_cad_datum::register(&mut t.reg);
    part(&mut t, "板", vec![board], None);
    let top = format!("f{}:end", board.0);
    let on_face = SketchPlane::Face {
        feature: board,
        face: top.clone(),
        origin: Default::default(),
    };
    let sketch = dot(&mut t, "面のスケッチ", on_face);
    let base = Base::Face {
        feature: board,
        face: top,
    };
    let plane = DatumPlaneFeature {
        method: Method::Offset,
        base: Some(base),
        distance: "5 mm".into(),
        ..Default::default()
    };
    let plane = serde_json::to_value(plane).unwrap();
    let plane = insert(&mut t, DATUM_PLANE, "作業平面", plane);
    let above = dot(
        &mut t,
        "平面のスケッチ",
        SketchPlane::Datum { feature: plane },
    );
    shift(&mut t, board, json!({"x": 100}));
    let position = t.doc.data().features.last().unwrap().id;
    (t, board, [sketch, plane, above], position)
}

/// スケッチ・作業平面の、画面に見える平面の原点(計算できていなければ `None`)。
fn origins(t: &Bench, ids: [FeatureId; 3]) -> [Option<[f64; 3]>; 3] {
    ids.map(|id| {
        let cx = t.cx();
        let value = cx
            .output(id, "profile")
            .or_else(|| cx.output(id, DATUM_OUTPUT))?;
        let Value::Custom { data, .. } = value else {
            panic!("{value:?}");
        };
        serde_json::from_value(data["plane"]["origin"].clone()).unwrap()
    })
}

#[test]
fn a_moved_part_stays_when_the_sketches_moved_with_it_go_away() {
    let (mut t, board, ids, position) = moved_with_sketches();
    let all = origins(&t, ids);
    assert!(
        all.iter().all(|o| o.is_some_and(|o| o[0] > 99.9)),
        "{all:?}"
    );
    // 板と位置は動かした先のまま、`gone` のほかのスケッチ・作業平面も動かした先にある
    let check = |t: &mut Bench, what: &str, gone: &[FeatureId]| {
        t.report = t.doc.recompute(&t.reg, &*t.k);
        let status = t.report.feature(position);
        assert!(
            matches!(status, Some(FeatureStatus::Ok { .. })),
            "{what}: {status:?}"
        );
        same(what, &[t.bounds(board)], &[MOVED_BOARD]);
        let mut want = all;
        for (o, id) in want.iter_mut().zip(ids) {
            *o = o.filter(|_| !gone.contains(&id));
        }
        assert_eq!(origins(t, ids), want, "{what}");
    };
    let [sketch, plane, above] = ids;
    // 作業平面が無くなると、その上のスケッチも計算できない
    let sets: [(&[FeatureId], &[FeatureId]); 4] = [
        (&[sketch], &[sketch]),
        (&[plane], &[plane, above]),
        (&[above], &[above]),
        (&ids, &ids),
    ];
    for (ops, gone) in sets {
        let set = |t: &mut Bench, suppressed: bool| {
            let op = |&id| Op::SetSuppressed { id, suppressed };
            let ops = ops.iter().map(op).collect();
            t.doc.apply(Transaction::new("抑制", ops)).unwrap();
        };
        set(&mut t, true);
        check(&mut t, "抑制", gone);
        set(&mut t, false);
        check(&mut t, "抑制を戻す", &[]);
        let remove = ops.iter().map(|&id| Op::RemoveFeature { id }).collect();
        t.doc.apply(Transaction::new("消す", remove)).unwrap();
        check(&mut t, "消す", gone);
        assert!(t.doc.undo());
        check(&mut t, "消すのを取り消す", &[]);
    }
}

/// 動かす部品のボディが無い時は、スケッチと違って飛ばさずに止まる。
#[test]
fn a_position_without_its_body_still_stops() {
    let (mut t, board, _, position) = moved_with_sketches();
    suppress(&mut t, board, true);
    let status = t.report.feature(position);
    assert!(
        matches!(status, Some(FeatureStatus::Blocked { feature, .. }) if *feature == Some(board)),
        "{status:?}"
    );
    suppress(&mut t, board, false);
    let remove = Op::RemoveFeature { id: board };
    t.doc.apply(Transaction::new("消す", vec![remove])).unwrap();
    t.report = t.doc.recompute(&t.reg, &*t.k);
    let status = t.report.feature(position);
    assert!(
        matches!(status, Some(FeatureStatus::Error { message }) if message.contains("がありません")),
        "{status:?}"
    );
    assert!(t.doc.undo());
    recompute(&mut t);
    same("戻す", &[t.bounds(board)], &[MOVED_BOARD]);
}
