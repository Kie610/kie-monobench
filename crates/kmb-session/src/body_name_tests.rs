//! 確かめること: ほかのボディを消しても、途中に足しても、順を替えても、残ったボディの名前(付けて
//! いない「ボディN」)が変わらず、別のボディの名前にならない。
use super::*;
use kmb_core::{FeatureId, FeatureStatus};
use serde_json::json;

/// (x, 0) から始まる板を足した番号(スケッチ、押し出し)。
fn plate(h: &mut Headless, x: f64) -> [FeatureId; 2] {
    let at = [[x, 0.0], [x + 10.0, 0.0], [x + 10.0, 10.0], [x, 10.0]];
    let points =
        (0..4).map(|k| json!({"type": "point", "id": k + 1, "x": at[k][0], "y": at[k][1]}));
    let lines =
        (0..4).map(|k| json!({"type": "line", "id": k + 5, "a": k + 1, "b": (k + 1) % 4 + 1}));
    let entities: Vec<_> = points.chain(lines).collect();
    let data = json!({"plane": {"kind": "xy"}, "entities": entities, "constraints": []});
    let sketch = h.add_feature("cad.sketch@1", None, data).unwrap();
    let data = json!({"profile": sketch.0, "distance": "5 mm"});
    [
        sketch,
        h.add_feature("solid.extrude@1", None, data).unwrap(),
    ]
}

/// ボディごとの名前(機能の番号の順)。
fn labels(h: &Headless) -> Vec<(FeatureId, String)> {
    let (data, reg) = (h.doc().data(), &h.modules().registry);
    let ids: Vec<FeatureId> = kmb_core::visible_bodies(data, reg, h.report())
        .iter()
        .map(|b| b.0)
        .collect();
    let names = kmb_core::body_labels(data, reg, &ids);
    let mut labels: Vec<_> = ids.into_iter().zip(names).collect();
    labels.sort();
    labels
}

fn list(ids: &[(FeatureId, &str)]) -> Vec<(FeatureId, String)> {
    let mut list: Vec<_> = ids.iter().map(|(id, n)| (*id, n.to_string())).collect();
    list.sort();
    list
}

/// 機能 `id` のボディの体積と、x の範囲の中心。
fn volume_and_centre(h: &Headless, id: FeatureId) -> (f64, f64) {
    let Some(FeatureStatus::Ok { outputs, .. }) = h.report().feature(id) else {
        panic!("{id}: {:?}", h.report().feature(id));
    };
    let kmb_core::Value::Shape(body) = outputs["body"] else {
        panic!("ボディでない")
    };
    let (lo, hi) = h.kernel().bounds(body).unwrap();
    (h.kernel().volume(body).unwrap(), (lo[0] + hi[0]) / 2.0)
}

#[test]
fn deleting_another_body_keeps_the_names_and_the_cut_edge_of_the_rest() {
    let mut h = Headless::new(kmb_bundle::modules());
    let [sketch, a] = plate(&mut h, 0.0);
    let [_, b] = plate(&mut h, 20.0);
    let [_, c] = plate(&mut h, 40.0);
    let faces = [format!("{b}:side:e5"), format!("{b}:side:e6")].map(|f| f.replace('F', "f"));
    let cut = json!({"target": b.0, "rows": [
        {"edges": [{"kind": "edge", "feature": b.0, "faces": faces}], "distance": "1 mm"}
    ]});
    let cut = h.add_feature("solid.chamfer@1", None, cut).unwrap();
    let before = labels(&h);
    assert_eq!(
        before,
        list(&[(a, "ボディ1"), (cut, "ボディ2"), (c, "ボディ3")])
    );
    let shape = volume_and_centre(&h, cut);
    assert!(
        (shape.0 - 497.5).abs() < 1e-6,
        "角を 1 つ落とした板: {shape:?}"
    );

    let (tx, _) = h.remove_with_users_tx(&[sketch]);
    h.apply(tx).unwrap();
    assert_eq!(labels(&h), list(&[(cut, "ボディ2"), (c, "ボディ3")]));
    assert_eq!(volume_and_centre(&h, cut), shape);
    // 次に足すボディは、残っている名前と重ならない
    let [_, d] = plate(&mut h, 60.0);
    let kept = [(cut, "ボディ2"), (c, "ボディ3"), (d, "ボディ4")];
    assert_eq!(labels(&h), list(&kept));
    // 消したのと同じ取り消し単位なので、1 回で名前も元に戻る
    h.undo().unwrap();
    h.undo().unwrap();
    h.undo().unwrap();
    assert_eq!(labels(&h), before);
    assert!(h.doc().data().body_names.is_empty());
}

#[test]
fn moving_or_inserting_a_body_keeps_the_names_of_the_rest() {
    let mut h = Headless::new(kmb_bundle::modules());
    let [sa, a] = plate(&mut h, 0.0);
    let [_, b] = plate(&mut h, 20.0);
    let [_, c] = plate(&mut h, 40.0);
    h.move_features(&[sa, a], c, true).unwrap();
    assert_eq!(
        labels(&h),
        list(&[(b, "ボディ2"), (c, "ボディ3"), (a, "ボディ1")])
    );
    h.undo().unwrap();
    assert_eq!(
        labels(&h),
        list(&[(a, "ボディ1"), (b, "ボディ2"), (c, "ボディ3")])
    );
}
