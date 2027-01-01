//! 確かめること: 1 つのスケッチに描いた 2 本の溝が板の上面を 3 つに分けている時、溝の片方を板から
//! 外しても戻しても、選んだ面を使う機能(面の押し出し・面のまわりの丸め・シェルで開ける面)は選んだ面に
//! 残り、回転の軸に選んだ辺も同じ線に残る。どれか言い切れない時は、別の面や辺に付けずに理由を出して
//! 止まる。まわりの面を覚えていない文書は、開いただけでは何も変わらない。

use kmb_core::kernel::P3;
use kmb_core::{Document, FeatureId, FeatureStatus, Op, ShapeHandle, Transaction, Value};
use kmb_session::Headless;
use serde_json::{Value as Json, json};

const EXTRUDE: &str = "solid.extrude@1";
const FILLET: &str = "solid.fillet@1";
const SHELL: &str = "solid.shell@1";
const REVOLVE: &str = "solid.revolve@1";

/// 溝が板に掛かっているか(先の溝、後の溝)
type Slots = [bool; 2];
const BOTH: Slots = [true, true];
const NO_FIRST: Slots = [false, true];
const NO_SECOND: Slots = [true, false];
const NONE: Slots = [false, false];

/// 40 × 30 × 10 mm の板の上面を、奥行きの向きに貫いて分ける 2 本の溝の x の範囲(深さ 5 mm)
const FIRST: [f64; 2] = [10.0, 15.0];
const SECOND: [f64; 2] = [28.0, 33.0];

/// 四角 `[x0, y0, x1, y1]` を並べたスケッチの要素。番号は四角の順に決まるので、動かしても辺の名前は
/// 変わらない。
fn rectangles(list: &[[f64; 4]]) -> Vec<Json> {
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
    entities
}

fn on_truck() -> bool {
    kmb_bundle::KernelKind::from_env() == kmb_bundle::KernelKind::Truck
}

struct Scene {
    work: Headless,
    slots: FeatureId,
    target: FeatureId,
    /// 溝のスケッチのデータ
    draw: fn(Slots) -> Json,
}

impl Scene {
    /// 輪郭 `plate` を 10 mm 押し出し、`draw` の溝を `cut` の押し出しで切り取ったボディ。
    fn new(plate: Vec<Json>, draw: fn(Slots) -> Json, mut cut: Json, on: Slots) -> Self {
        let mut work = Headless::new(kmb_bundle::modules());
        let plate = json!({"entities": plate, "constraints": []});
        let plate = work.add_feature("cad.sketch@1", None, plate).unwrap();
        let plate = json!({"profile": plate.0, "distance": "10 mm"});
        let plate = work.add_feature(EXTRUDE, None, plate).unwrap();
        let slots = work.add_feature("cad.sketch@1", None, draw(on)).unwrap();
        cut["profile"] = json!(slots.0);
        cut["operation"] = json!("cut");
        cut["target"] = json!(plate.0);
        let target = work.add_feature(EXTRUDE, None, cut).unwrap();
        Scene {
            work,
            slots,
            target,
            draw,
        }
    }

    /// 上面を 3 つに分けた板。外した溝は板の上に離して置く。
    fn plate(on: Slots) -> Self {
        fn draw(on: Slots) -> Json {
            let list: Vec<[f64; 4]> = [FIRST, SECOND]
                .iter()
                .zip(on)
                .map(|([x0, x1], on)| {
                    let z = if on { 5.0 } else { 60.0 };
                    [z, *x0, z + 20.0, *x1]
                })
                .collect();
            json!({"plane": {"kind": "zx"}, "entities": rectangles(&list), "constraints": []})
        }
        let cut = json!({"distance": "100 mm", "direction": "symmetric"});
        Scene::new(rectangles(&[[0.0, 0.0, 40.0, 30.0]]), draw, cut, on)
    }

    fn set_slots(&mut self, on: Slots) {
        let (id, data) = (self.slots, (self.draw)(on));
        self.work
            .apply(Transaction::new(
                "溝を動かす",
                vec![Op::SetFeatureData { id, data }],
            ))
            .unwrap();
    }

    fn body(&self, id: FeatureId) -> Result<ShapeHandle, String> {
        match self.work.report().feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
                Value::Shape(h) => Ok(h),
                ref v => panic!("ボディでない {v:?}"),
            },
            Some(FeatureStatus::Error { message }) => Err(message.clone()),
            other => panic!("{id}: {other:?}"),
        }
    }

    /// 高さ 10 mm の上面のうち、x = `x` に掛かる面の参照。
    fn top(&self, x: f64) -> Json {
        let mesh = self
            .work
            .kernel()
            .mesh(self.body(self.target).unwrap(), 0.1)
            .unwrap();
        let mut range: std::collections::BTreeMap<&str, [f64; 2]> = Default::default();
        for (t, f) in mesh.triangles.iter().zip(&mesh.triangle_faces) {
            let p = t.map(|i| mesh.positions[i as usize].map(f64::from));
            if p.iter().all(|p| (p[2] - 10.0).abs() < 1e-4) {
                let r = range
                    .entry(&mesh.face_names[*f as usize])
                    .or_insert([f64::INFINITY, f64::NEG_INFINITY]);
                for p in p {
                    *r = [r[0].min(p[0]), r[1].max(p[0])];
                }
            }
        }
        let hit: Vec<&str> = range
            .iter()
            .filter(|(_, [a, b])| *a < x && x < *b)
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(hit.len(), 1, "x = {x} の上面 {range:?}");
        json!({"kind": "face", "feature": self.target.0, "face": hit[0]})
    }

    /// 面 `face` を使う機能を足す。
    fn on_face(&mut self, kind: &str, face: Json) -> FeatureId {
        let data = match kind {
            EXTRUDE => json!({
                "source": "faces", "faces": [face], "distance": "4 mm", "operation": "new",
            }),
            FILLET => json!({
                "target": self.target.0, "rows": [{"edges": [face], "radius": "1 mm"}],
            }),
            SHELL => json!({"faces": [face], "thickness": "1 mm"}),
            _ => unreachable!(),
        };
        self.work.add_feature(kind, None, data).unwrap()
    }

    /// 機能 `id` が掛かっている上面の x の範囲: 押し出したボディ・丸めの面・シェルの口の内側。
    fn range(&self, kind: &str, id: FeatureId) -> Result<[f64; 2], String> {
        let mesh = self.work.kernel().mesh(self.body(id)?, 0.01).unwrap();
        let (mine, inner) = (format!("f{}:", id.0), format!("f{}:in:", id.0));
        let mut r = [f64::INFINITY, f64::NEG_INFINITY];
        for (t, f) in mesh.triangles.iter().zip(&mesh.triangle_faces) {
            let name = &mesh.face_names[*f as usize];
            for p in t.map(|i| mesh.positions[i as usize].map(f64::from)) {
                let hit = match kind {
                    EXTRUDE => true,
                    FILLET => name.starts_with(&mine),
                    // 開けた面の側では、くり抜いた内側の壁が上面の高さまで届く
                    _ => name.starts_with(&inner) && (p[2] - 10.0).abs() < 1e-4,
                };
                if hit {
                    r = [r[0].min(p[0]), r[1].max(p[0])];
                }
            }
        }
        Ok(r)
    }

    fn warnings(&self, id: FeatureId) -> String {
        match self.work.report().feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => kmb_core::warnings_of(outputs).join("\n"),
            other => panic!("{id}: {other:?}"),
        }
    }

    fn data(&self, id: FeatureId) -> &Json {
        &self.work.doc().data().feature(id).unwrap().data
    }
}

#[test]
fn a_chosen_face_between_two_slots_stays_when_either_slot_leaves_the_plate() {
    if on_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(板を抜ける溝)");
    }
    // 選ぶ時の溝・上面の x・溝を動かした時に付いている x の範囲(無ければ理由を出して止まる)と、
    // 広さが変わった知らせが出るか
    type Row = (Slots, f64, &'static [(Slots, Option<[f64; 2]>, bool)]);
    let rows: [Row; 5] = [
        (
            BOTH,
            20.0,
            &[
                (BOTH, Some([15.0, 28.0]), false),
                (NO_FIRST, Some([0.0, 28.0]), true),
                (BOTH, Some([15.0, 28.0]), false),
                (NO_SECOND, Some([15.0, 40.0]), true),
                (NONE, Some([0.0, 40.0]), true),
                (BOTH, Some([15.0, 28.0]), false),
            ],
        ),
        (
            BOTH,
            5.0,
            &[
                (NO_FIRST, Some([0.0, 28.0]), true),
                (NO_SECOND, Some([0.0, 10.0]), false),
            ],
        ),
        (
            BOTH,
            37.0,
            &[
                (NO_FIRST, Some([33.0, 40.0]), false),
                (NO_SECOND, Some([15.0, 40.0]), true),
            ],
        ),
        // 溝が 1 本の時に選ぶ。もう 1 本が掛かって番号が増えても移らない
        (
            NO_FIRST,
            37.0,
            &[
                (BOTH, Some([33.0, 40.0]), false),
                (NO_FIRST, Some([33.0, 40.0]), false),
            ],
        ),
        // 選んだ面の途中が溝で無くなり 2 枚に分かれると、どちらか言い切れない
        (
            NO_FIRST,
            20.0,
            &[(BOTH, None, false), (NO_FIRST, Some([0.0, 28.0]), false)],
        ),
    ];
    let mut wrong = Vec::new();
    for (chosen, x, steps) in rows {
        for kind in [EXTRUDE, FILLET, SHELL] {
            let mut s = Scene::plate(chosen);
            let face = s.top(x);
            let id = s.on_face(kind, face);
            // シェルの口は、厚さ 1 mm の縁の分だけ内側
            let rim = if kind == SHELL { 1.0 } else { 0.0 };
            for &(on, want, note) in steps {
                s.set_slots(on);
                let got = s.range(kind, id);
                let ok = match (&got, want) {
                    (Ok([a, b]), Some([x0, x1])) => {
                        let close = |a: f64, b: f64| (a - b).abs() < 0.01;
                        close(*a, x0 + rim)
                            && close(*b, x1 - rim)
                            && s.warnings(id).contains("まわりの面が替わって") == note
                    }
                    (Err(m), None) => m.contains("どれか決まらない"),
                    _ => false,
                };
                if !ok {
                    wrong.push(format!(
                        "{kind} x = {x} {chosen:?} → {on:?}: {got:?} 正しくは {want:?}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// 半径 15 mm の円柱を、幅 6 mm の溝 2 本の十字で 4 つに分ける。
fn cross(on: Slots) -> Json {
    let at = |on: bool| if on { 0.0 } else { 100.0 };
    let (x, y) = (at(on[0]), at(on[1]));
    let list = [
        [x - 3.0, -30.0, x + 3.0, 30.0],
        [-30.0, y - 3.0, 30.0, y + 3.0],
    ];
    json!({"entities": rectangles(&list), "constraints": []})
}

impl Scene {
    /// 点 `on` を通るまっすぐな縁か、`on` で終わる円の縁を軸に、縁と同じ平面 `plane` の四角 `profile` を 90 度回したボディを足す。
    fn on_axis(&mut self, on: P3, plane: [&str; 2], profile: [f64; 4]) -> FeatureId {
        let (k, body) = (self.work.kernel(), self.body(self.target).unwrap());
        let mut edges = k.edges(body).unwrap();
        let len = |a: P3, b: P3| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
        edges.extend(k.arc_edges(body).unwrap());
        edges.retain(|e| {
            let ends = len(e.a, on).min(len(e.b, on)) < 1e-6;
            let inside = (len(e.a, on) + len(on, e.b) - len(e.a, e.b)).abs() < 1e-6;
            if e.arc.is_some() {
                ends
            } else {
                inside && !ends
            }
        });
        assert_eq!(edges.len(), 1, "{on:?} を通る縁");
        let sketch = json!({
            "plane": {"kind": plane[0]}, "offset": plane[1],
            "entities": rectangles(&[profile]), "constraints": [],
        });
        let sketch = self.work.add_feature("cad.sketch@1", None, sketch).unwrap();
        let data = json!({
            "profile": sketch.0, "angle": "90 deg",
            "axis": {"kind": "edge", "feature": self.target.0, "faces": edges[0].faces},
        });
        self.work.add_feature(REVOLVE, None, data).unwrap()
    }

    fn bounds(&self, id: FeatureId) -> Result<[P3; 2], String> {
        let (a, b) = self.work.kernel().bounds(self.body(id)?).unwrap();
        Ok([a, b])
    }
}

#[test]
fn a_chosen_axis_edge_stays_on_its_line_when_either_slot_leaves_the_body() {
    if on_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(板を抜ける溝)");
    }
    const TOP: [&str; 2] = ["xy", "10 mm"];
    let plate: fn() -> Scene = || Scene::plate(BOTH);
    let round: fn() -> Scene = || {
        let circle = vec![
            json!({"type": "point", "id": 1, "x": 0.0, "y": 0.0}),
            json!({"type": "circle", "id": 2, "center": 1, "radius": 15.0}),
        ];
        Scene::new(circle, cross, json!({"distance": "10 mm"}), BOTH)
    };
    // 円柱の上の縁が、先の溝の壁で終わる点の y
    let y = (15.0f64.powi(2) - 9.0).sqrt();
    const UPRIGHT: [&str; 2] = ["yz", "0 mm"];
    let side = [60.0, 5.0, 70.0, 10.0];
    let front = [5.0, 60.0, 10.0, 70.0];
    let ring = [60.0, 2.0, 70.0, 8.0];
    // ボディ・縁の上の点・縁と同じ平面・回す四角・先の溝と後の溝を外した時に軸が残るか(残らなければ
    // 理由を出して止まる)
    type Row = (fn() -> Scene, P3, [&'static str; 2], [f64; 4], [bool; 2]);
    let rows: Vec<Row> = vec![
        // 溝の縁。自分の溝が外れると無くなる
        (plate, [10.0, 15.0, 10.0], TOP, side, [false, true]),
        (plate, [15.0, 15.0, 10.0], TOP, side, [false, true]),
        (plate, [28.0, 15.0, 10.0], TOP, side, [true, false]),
        (plate, [33.0, 15.0, 10.0], TOP, side, [true, false]),
        // 板の手前の縁。どの切れ端の縁も同じ直線にある
        (plate, [5.0, 0.0, 10.0], TOP, front, [true, true]),
        (plate, [20.0, 0.0, 10.0], TOP, front, [true, true]),
        (plate, [37.0, 0.0, 10.0], TOP, front, [true, true]),
        // 円柱の縁。どの切れ端の縁も同じ円の軸を持つ
        (round, [3.0, y, 10.0], UPRIGHT, ring, [true, true]),
        (round, [3.0, -y, 10.0], UPRIGHT, ring, [true, true]),
        (round, [-3.0, y, 10.0], UPRIGHT, ring, [true, true]),
        (round, [-3.0, -y, 10.0], UPRIGHT, ring, [true, true]),
    ];
    let mut wrong = Vec::new();
    for (scene, on, plane, profile, stays) in rows {
        let mut s = scene();
        let id = s.on_axis(on, plane, profile);
        let first = s.bounds(id).unwrap();
        let steps = [
            (NO_FIRST, stays[0]),
            (BOTH, true),
            (NO_SECOND, stays[1]),
            (NONE, stays == [true, true]),
            (BOTH, true),
        ];
        for (slots, stays) in steps {
            s.set_slots(slots);
            let ok = match s.bounds(id) {
                Ok(b) => {
                    stays && (0..6).all(|i| (b[i / 3][i % 3] - first[i / 3][i % 3]).abs() < 1e-4)
                }
                Err(m) => !stays && m.contains("軸の辺"),
            };
            if !ok {
                wrong.push(format!(
                    "{on:?} {slots:?}: {:?} 正しくは {}",
                    s.bounds(id),
                    if stays {
                        format!("{first:?}")
                    } else {
                        "誤り".into()
                    }
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// まわりの面を覚えていない文書は、名前のまま読み、開いて計算しただけではデータを変えない。直した時に、
/// 今付いている面の物を、直した変更と同じ取り消し単位で覚える。
#[test]
fn a_document_without_remembered_neighbours_opens_unchanged() {
    if on_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(板を抜ける溝)");
    }
    for kind in [EXTRUDE, FILLET, SHELL] {
        let mut s = Scene::plate(BOTH);
        let face = s.top(20.0);
        let id = s.on_face(kind, face);
        let want = s.range(kind, id).unwrap();
        let new: Json = serde_json::from_str(&s.work.doc().to_json()).unwrap();
        let mut old = new.clone();
        let data = &mut old["features"].as_array_mut().unwrap().last_mut().unwrap()["data"];
        let owner = match kind {
            FILLET => &mut data["rows"][0],
            _ => data,
        };
        assert!(owner.as_object_mut().unwrap().remove("around").is_some());
        let doc = Document::from_json(&old.to_string()).unwrap();
        s.work = Headless::with_document(kmb_bundle::modules(), doc, None);
        s.work.recompute();
        assert_eq!(s.range(kind, id).unwrap(), want);
        let now: Json = serde_json::from_str(&s.work.doc().to_json()).unwrap();
        assert_eq!(now["features"], old["features"], "開いただけでは変えない");

        let data = s.data(id).clone();
        s.work
            .apply_edits("直す", vec![kmb_core::Edit::SetData { id, data }])
            .unwrap();
        let now: Json = serde_json::from_str(&s.work.doc().to_json()).unwrap();
        assert_eq!(now["features"], new["features"], "直した時に覚える");
    }
}
