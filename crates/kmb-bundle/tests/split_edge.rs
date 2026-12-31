//! 確かめること: 1 つのスケッチに描いた 2 本の溝が壁の縁を 3 つに分けている時、溝の片方を壁から
//! 外しても戻しても、縁に付けた面取りとフィレットは選んだ縁に残る。どの縁か言い切れない時は、別の縁に
//! 付けずに理由を出して止まる。端の面を覚えていない文書は、開いただけでは何も変わらない。

use kmb_core::kernel::P3;
use kmb_core::{Document, FeatureId, FeatureStatus, Op, Transaction, Value};
use kmb_session::Headless;
use serde_json::{Value as Json, json};

const CHAMFER: &str = "solid.chamfer@1";
const FILLET: &str = "solid.fillet@1";
/// 40 × 30 × 10 mm の板の手前の壁(y = 0)を分ける 2 本の溝の x の範囲
const FIRST: [f64; 2] = [10.0, 15.0];
const SECOND: [f64; 2] = [28.0, 33.0];
/// 溝が壁に掛かっているか(先の溝、後の溝)
type Slots = [bool; 2];
const BOTH: Slots = [true, true];
const NO_FIRST: Slots = [false, true];
const NO_SECOND: Slots = [true, false];
const NONE: Slots = [false, false];

/// 四角 `[x0, y0, x1, y1]` を並べたスケッチ。番号は四角の順に決まるので、動かしても辺の名前は変わらない。
fn rectangles(list: &[[f64; 4]]) -> Json {
    let mut entities = Vec::new();
    for (k, [x0, y0, x1, y1]) in list.iter().enumerate() {
        let id = |i: usize| k * 8 + i + 1;
        for (i, (x, y)) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].iter().enumerate() {
            entities.push(json!({"type": "point", "id": id(i), "x": x, "y": y}));
        }
        for i in 0..4 {
            let (a, b) = (id(i), id((i + 1) % 4));
            entities.push(json!({"type": "line", "id": id(4 + i), "a": a, "b": b}));
        }
    }
    json!({"entities": entities, "constraints": []})
}

/// 壁から外した溝は、板から離れた手前に置く。
fn slots(on: Slots) -> Json {
    let list: Vec<[f64; 4]> = [FIRST, SECOND]
        .iter()
        .zip(on)
        .map(|([x0, x1], on)| {
            let y = if on { -14.0 } else { -60.0 };
            [*x0, y, *x1, y + 20.0]
        })
        .collect();
    rectangles(&list)
}

struct Scene {
    work: Headless,
    slots: FeatureId,
    target: FeatureId,
}

impl Scene {
    fn new(on: Slots) -> Self {
        let mut work = Headless::new(kmb_bundle::modules());
        let plate = work
            .add_feature(
                "cad.sketch@1",
                Some("板"),
                rectangles(&[[0.0, 0.0, 40.0, 30.0]]),
            )
            .unwrap();
        let plate = work
            .add_feature(
                "solid.extrude@1",
                None,
                json!({"profile": plate.0, "distance": "10 mm"}),
            )
            .unwrap();
        let sketch = work
            .add_feature("cad.sketch@1", Some("溝"), slots(on))
            .unwrap();
        let cut = json!({
            "profile": sketch.0, "distance": "20 mm", "operation": "cut", "target": plate.0,
        });
        let target = work.add_feature("solid.extrude@1", None, cut).unwrap();
        Scene {
            work,
            slots: sketch,
            target,
        }
    }

    fn set_slots(&mut self, on: Slots) {
        let (id, data) = (self.slots, slots(on));
        self.work
            .apply(Transaction::new(
                "溝を動かす",
                vec![Op::SetFeatureData { id, data }],
            ))
            .unwrap();
    }

    fn body(&self, id: FeatureId) -> Result<kmb_core::ShapeHandle, String> {
        match self.work.report().feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
                Value::Shape(h) => Ok(h),
                ref v => panic!("ボディでない {v:?}"),
            },
            Some(FeatureStatus::Error { message }) => Err(message.clone()),
            other => panic!("{id}: {other:?}"),
        }
    }

    /// 点 `on` を通る縁の参照。
    fn edge(&self, on: P3) -> Json {
        let mut edges = self
            .work
            .kernel()
            .edges(self.body(self.target).unwrap())
            .unwrap();
        let len = |a: P3, b: P3| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
        edges.retain(|e| (len(e.a, on) + len(on, e.b) - len(e.a, e.b)).abs() < 1e-6);
        assert_eq!(edges.len(), 1, "{on:?} を通る縁");
        json!({"kind": "edge", "feature": self.target.0, "faces": edges[0].faces})
    }

    fn finish(&mut self, kind: &str, on: P3) -> FeatureId {
        let size = if kind == CHAMFER {
            "distance"
        } else {
            "radius"
        };
        let data = json!({
            "target": self.target.0, "rows": [{"edges": [self.edge(on)], size: "1 mm"}],
        });
        self.work.add_feature(kind, None, data).unwrap()
    }

    /// `id` が落としている角の長さ(mm)。
    fn length(&self, kind: &str, id: FeatureId) -> Result<f64, String> {
        let after = self.body(id)?;
        let k = self.work.kernel();
        let removed = k.volume(self.body(self.target).unwrap()).unwrap() - k.volume(after).unwrap();
        let section = if kind == CHAMFER {
            0.5
        } else {
            1.0 - std::f64::consts::FRAC_PI_4
        };
        Ok(removed / section)
    }

    fn data(&self, id: FeatureId) -> &Json {
        &self.work.doc().data().feature(id).unwrap().data
    }
}

fn on_truck() -> bool {
    kmb_bundle::KernelKind::from_env() == kmb_bundle::KernelKind::Truck
}

/// 丸めの体積は 1% ほど小さく出る。取り違える縁の長さは 1 割より大きく違う。
fn close(got: f64, want: f64) -> bool {
    (got - want).abs() < want * 0.03
}

#[test]
fn a_finished_edge_between_two_slots_stays_when_either_slot_leaves_the_wall() {
    if on_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(壁を抜ける溝)");
    }
    // 選ぶ時の溝・縁の上の点・溝を動かした時に落ちる長さ(無ければ理由を出して止まる)
    type Row = (Slots, P3, &'static [(Slots, Option<f64>)]);
    let rows: [Row; 6] = [
        (
            BOTH,
            [20.0, 0.0, 10.0],
            &[
                (BOTH, Some(13.0)),
                (NO_FIRST, Some(28.0)),
                (BOTH, Some(13.0)),
                (NO_SECOND, Some(25.0)),
                (NONE, Some(40.0)),
                (BOTH, Some(13.0)),
            ],
        ),
        (
            BOTH,
            [5.0, 0.0, 10.0],
            &[(NO_FIRST, Some(28.0)), (NO_SECOND, Some(10.0))],
        ),
        (
            BOTH,
            [37.0, 0.0, 10.0],
            &[(NO_FIRST, Some(7.0)), (NO_SECOND, Some(25.0))],
        ),
        // 溝の角。溝が外れると無くなる
        (
            BOTH,
            [28.0, 0.0, 5.0],
            &[
                (NO_FIRST, Some(10.0)),
                (NO_SECOND, None),
                (BOTH, Some(10.0)),
            ],
        ),
        // 溝が 1 本の時に選ぶ。もう 1 本が掛かって番号が増えても移らない
        (
            NO_FIRST,
            [37.0, 0.0, 10.0],
            &[(BOTH, Some(7.0)), (NO_FIRST, Some(7.0))],
        ),
        // 選んだ縁の途中が溝で無くなり 2 本に分かれると、どちらか言い切れない
        (
            NO_FIRST,
            [20.0, 0.0, 10.0],
            &[(BOTH, None), (NO_FIRST, Some(28.0))],
        ),
    ];
    for (chosen, point, steps) in rows {
        for kind in [CHAMFER, FILLET] {
            let mut s = Scene::new(chosen);
            let id = s.finish(kind, point);
            for &(on, want) in steps {
                s.set_slots(on);
                let what = format!("{kind} {point:?} {on:?}");
                match (s.length(kind, id), want) {
                    (Ok(got), Some(want)) => {
                        assert!(close(got, want), "{what}: 長さ {got} 正しくは {want}")
                    }
                    (Err(m), None) => assert!(m.contains("の間の辺"), "{what}: {m}"),
                    (got, want) => panic!("{what}: {got:?} 正しくは {want:?}"),
                }
            }
        }
    }
}

/// 選び直すと、覚えた端の面も選び直した縁の物になる。
#[test]
fn choosing_the_edge_again_remembers_the_new_edge() {
    if on_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(壁を抜ける溝)");
    }
    let mut s = Scene::new(BOTH);
    let id = s.finish(CHAMFER, [20.0, 0.0, 10.0]);
    // 覚えた物は、足した変更と同じ取り消し単位に入る
    s.work.undo().unwrap();
    assert!(s.work.doc().data().feature(id).is_none());
    s.work.redo().unwrap();
    let row = |s: &Scene| s.data(id)["rows"][0].clone();
    let first = row(&s);
    assert_eq!(first["ends"].as_array().map(Vec::len), Some(1), "{first}");
    // 大きさだけを直しても、覚えた物は残る
    let mut data = s.data(id).clone();
    data["rows"][0]["distance"] = json!("2 mm");
    s.set_slots(NO_FIRST);
    s.work
        .apply(Transaction::new(
            "距離",
            vec![Op::SetFeatureData { id, data }],
        ))
        .unwrap();
    assert_eq!(row(&s)["ends"], first["ends"]);
    // 右の縁を選び直す(今の名前は、初めに選んだ間の縁と同じ)
    let right = s.edge([37.0, 0.0, 10.0]);
    assert_eq!(
        right["faces"], first["edges"][0]["faces"],
        "番号が詰まる場面"
    );
    let mut data = s.data(id).clone();
    data["rows"][0] = json!({"edges": right, "distance": "1 mm"});
    s.work
        .apply_edits("選び直す", vec![kmb_core::Edit::SetData { id, data }])
        .unwrap();
    assert!(close(s.length(CHAMFER, id).unwrap(), 7.0));
    assert_ne!(row(&s)["ends"], first["ends"]);
    s.set_slots(BOTH);
    assert!(close(s.length(CHAMFER, id).unwrap(), 7.0));
}

/// 端の面を覚えていない文書は、名前の組のまま読み、開いて計算しただけではデータを変えない。
#[test]
fn a_document_without_remembered_ends_opens_unchanged() {
    if on_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(壁を抜ける溝)");
    }
    for kind in [CHAMFER, FILLET] {
        let mut s = Scene::new(BOTH);
        let id = s.finish(kind, [20.0, 0.0, 10.0]);
        let want = s.length(kind, id).unwrap();
        let mut saved: Json = serde_json::from_str(&s.work.doc().to_json()).unwrap();
        let features = saved["features"].as_array_mut().unwrap();
        let row = &mut features.last_mut().unwrap()["data"]["rows"][0];
        assert!(row.as_object_mut().unwrap().remove("ends").is_some());
        let doc = Document::from_json(&saved.to_string()).unwrap();
        s.work = Headless::with_document(kmb_bundle::modules(), doc, None);
        s.work.recompute();
        assert!((s.length(kind, id).unwrap() - want).abs() < 1e-9);
        let now: Json = serde_json::from_str(&s.work.doc().to_json()).unwrap();
        assert_eq!(now["features"], saved["features"], "開いただけでは変えない");
    }
}
