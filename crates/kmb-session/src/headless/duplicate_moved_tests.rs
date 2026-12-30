//! 確かめること: 動かしてから切った部品を複製すると、写しは今の元の横に並ぶ(作った位置へ戻らない)。
//! 画面のブラウザの「複製」も同じ `Headless::duplicate_component_tx` を通る。

use super::*;
use serde_json::json;

/// 左下 (x, y) から w × h の長方形のスケッチのデータ。
fn rect([x, y, w, h]: [f64; 4]) -> serde_json::Value {
    let p = |id: u32, x: f64, y: f64| json!({"type": "point", "id": id, "x": x, "y": y});
    let l = |id: u32, a: u32, b: u32| json!({"type": "line", "id": id, "a": a, "b": b});
    json!({"entities": [
        p(1, x, y), p(2, x + w, y), p(3, x + w, y + h), p(4, x, y + h),
        l(5, 1, 2), l(6, 2, 3), l(7, 3, 4), l(8, 4, 1)
    ], "constraints": []})
}

#[test]
fn duplicating_a_part_that_was_moved_and_then_cut_puts_the_copy_beside_it() {
    let mut work = Headless::new(kmb_bundle::modules());
    let add = |work: &mut Headless, kind: &str, data: serde_json::Value| {
        work.add_feature(kind, None, data).unwrap()
    };
    let s = add(&mut work, "cad.sketch@1", rect([0.0, 0.0, 30.0, 20.0]));
    let plate = add(
        &mut work,
        "solid.extrude@1",
        json!({"profile": s.0, "distance": "5 mm"}),
    );
    work.run(
        "asm.new_component",
        None,
        None,
        &json!({"selection": [plate.0]}),
    )
    .unwrap();
    let id = work.doc().data().components[0].id;
    work.run(
        "asm.move_part",
        None,
        None,
        &json!({"bodies": [plate.0], "y": 100}),
    )
    .unwrap();
    let s = add(&mut work, "cad.sketch@1", rect([0.0, 100.0, 5.0, 5.0]));
    add(
        &mut work,
        "solid.extrude@1",
        json!({"profile": s.0, "distance": "5 mm", "operation": "cut", "target": plate.0}),
    );
    assert_eq!(work.report().error_count(), 0);
    let made = work.duplicate_component(id).unwrap();
    assert_eq!(work.report().error_count(), 0);
    let low = |part: u64| {
        let data = work.doc().data();
        let root = data.component(part).unwrap().bodies[0];
        let (_, h) = kmb_core::visible_bodies(data, &work.modules.registry, work.report())
            .into_iter()
            .find(|(b, _)| kmb_core::body_root(data, &work.modules.registry, *b) == root)
            .unwrap();
        work.kernel().bounds(h).unwrap().0
    };
    let (own, copy) = (low(id), low(made));
    // 幅 30 と隙間 10 だけ横(外形の箱は、カーネルによって形より少し大きい)
    for i in 0..3 {
        let want = own[i] + [40.0, 0.0, 0.0][i];
        assert!((copy[i] - want).abs() < 0.2, "元 {own:?} 写し {copy:?}");
    }
    assert!((own[1] - 100.0).abs() < 0.2, "元は動いた所: {own:?}");
}
