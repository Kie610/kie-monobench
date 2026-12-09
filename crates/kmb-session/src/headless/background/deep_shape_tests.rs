//! 確かめること: 込み入った形(多角形の板の縦の辺を全部丸め、丸い切り欠きを縦横に並べる)を、
//! 画面と同じ裏の再計算の糸で計算しても落ちず、どの機能も計算できる。
//!
//! 裏の糸は作業場所(スタック)の大きさを指定せずに始める(Rust の既定の 2 MiB。Windows でも
//! 同じ)。この形の計算に要る作業場所を、環境変数 `RUST_MIN_STACK` で糸の既定を減らして測ると、
//! 128 KiB では足りず 192 KiB で足りた(Linux・デバッグの組み立て)。辺を 48 本・切り欠きを
//! 5 × 5 にしても 256 KiB 以下で足り、形が込み入っても要る量は増えなかったので、既定のままで
//! 余裕がある。

use super::*;
use kmb_core::{FeatureStatus, Op, Transaction};
use serde_json::{Value as Json, json};

/// 多角形の辺の数(丸める縦の辺の数)
const SIDES: u64 = 12;
/// 切り欠きを並べる数(縦横)
const GRID: u64 = 2;

fn put(doc: &mut Document, type_id: &str, data: Json) -> FeatureId {
    let id = doc.alloc_feature_id();
    doc.apply(Transaction::new(
        "足す",
        vec![Op::InsertFeature {
            index: None,
            entry: kmb_core::FeatureEntry {
                id,
                type_id: type_id.into(),
                name: type_id.into(),
                data,
                suppressed: false,
                pin_bodies: false,
            },
        }],
    ))
    .unwrap();
    id
}

/// 多角形の板の縦の辺を全部丸め、上面に小さな丸い切り欠きを縦横に並べた文書。
fn deep_document() -> (Document, Vec<FeatureId>) {
    let mut doc = Document::new();
    // 点 1..=SIDES、線 SIDES+1..=2*SIDES(線 SIDES+k は点 k から点 k+1 へ)
    let mut entities = Vec::new();
    for k in 0..SIDES {
        let a = std::f64::consts::TAU * k as f64 / SIDES as f64;
        entities.push(json!({"type":"point","id":k + 1,"x":60.0 * a.cos(),"y":60.0 * a.sin()}));
    }
    for k in 0..SIDES {
        let b = (k + 1) % SIDES + 1;
        entities.push(json!({"type":"line","id":SIDES + k + 1,"a":k + 1,"b":b}));
    }
    let outline = put(
        &mut doc,
        "cad.sketch@1",
        json!({"entities": entities, "constraints": []}),
    );
    let plate = put(
        &mut doc,
        "solid.extrude@1",
        json!({"profile":outline,"distance":"20 mm","operation":"new","direction":"normal"}),
    );
    let side = |k: u64| format!("f{}:side:e{}", plate.0, SIDES + k % SIDES + 1);
    let edges: Vec<_> = (0..SIDES).map(|k| json!([side(k), side(k + 1)])).collect();
    let round = put(
        &mut doc,
        "solid.fillet@1",
        json!({"target": plate, "edges": edges, "radius": "5 mm"}),
    );
    let spot = put(
        &mut doc,
        "cad.sketch@1",
        json!({
            "offset":"20 mm",
            "entities":[
                {"type":"point","id":1,"x":-20.0,"y":-20.0},
                {"type":"circle","id":2,"center":1,"radius":2.0}
            ],
            "constraints":[]
        }),
    );
    let cut = put(
        &mut doc,
        "solid.extrude@1",
        json!({
            "profile":spot,"distance":"5 mm","operation":"cut","direction":"reverse","target":round
        }),
    );
    let grid = put(
        &mut doc,
        "solid.linear_pattern@1",
        json!({
            "feature":[cut],
            "direction":[1.0,0.0,0.0],"spacing":"10 mm","count":GRID.to_string(),
            "direction2":[0.0,1.0,0.0],"spacing2":"10 mm","count2":GRID.to_string()
        }),
    );
    (doc, vec![outline, plate, round, spot, cut, grid])
}

#[test]
fn a_deep_shape_computes_on_the_background_thread() {
    let (doc, ids) = deep_document();
    let mut h = Headless::in_background(kmb_bundle::modules(), doc, None);
    h.start_recompute(Box::new(|_, _| None), None);
    let Polled::Done(_) = h.wait_recompute() else {
        panic!("裏の計算が結果を出さない");
    };
    for id in ids {
        assert!(
            matches!(h.report().feature(id), Some(FeatureStatus::Ok { .. })),
            "{id:?} が計算できない: {:?}",
            h.report().feature(id)
        );
    }
}
