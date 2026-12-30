//! 確かめること: 切り取りのスケッチの寸法を変えて、切り取りがボディに掛かる・外れる・また掛かると
//! 動いても、後の面取りとフィレットは選んだ辺に付いたままでいる。選んだ辺が無い間は、別の辺に
//! 付け替えずに、どの面の間の辺が無いかを言って止まる。

use crate::tests::{TestKernel, close, registry};
use crate::*;
use kmb_core::kernel::P3;
use kmb_core::{Document, Edit, FeatureId, FeatureStatus, Op, ShapeHandle, Transaction, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use serde_json::json;

/// 40 × 30 × 10 mm の板を、高さ `from` から上へ切り取る四角。左下の角の x か y が寸法 `at` で動く。
struct Cut {
    name: &'static str,
    corner: [&'static str; 2],
    size: [f64; 2],
    from: f64,
    /// 掛かる時と、外れる時(壁に触れるだけ・離れる)の `at`
    on: &'static str,
    off: [&'static str; 2],
}

const CORNER: Cut = Cut {
    name: "角",
    corner: ["at", "24 mm"],
    size: [20.0, 20.0],
    from: 0.0,
    on: "34 mm",
    off: ["40 mm", "50 mm"],
};
/// 手前の壁を左右に分ける溝
const WALL_SLOT: Cut = Cut {
    name: "壁を抜ける溝",
    corner: ["15 mm", "at"],
    size: [8.0, 20.0],
    from: 0.0,
    on: "-14 mm",
    off: ["-20 mm", "-30 mm"],
};
/// 上の面を左右に分ける浅い溝
const TOP_SLOT: Cut = Cut {
    name: "上面の溝",
    corner: ["at", "-5 mm"],
    size: [8.0, 40.0],
    from: 6.0,
    on: "15 mm",
    off: ["40 mm", "50 mm"],
};
const STEP: Cut = Cut {
    name: "段",
    corner: ["at", "-5 mm"],
    size: [20.0, 40.0],
    from: 6.0,
    on: "34 mm",
    off: ["40 mm", "50 mm"],
};

struct Scene {
    k: TestKernel,
    doc: Document,
    /// 面取りとフィレットを付けるボディを作る機能
    target: FeatureId,
}

impl Scene {
    fn new(cut: &Cut) -> Self {
        let mut b = DocBuilder::new();
        b.param("at", cut.on);
        let mut s = SketchBuilder::xy();
        let o = s.fixed_point(0.0, 0.0);
        s.rectangle(o, "40 mm", "30 mm", [0.0, 0.0, 40.0, 30.0]);
        let sketch = b.sketch("板", s);
        let plate = Extrude {
            profile: Some(sketch),
            distance: "10 mm".into(),
            ..Default::default()
        };
        let plate = b.feature(EXTRUDE, "板", plate);
        let mut s = SketchBuilder::xy();
        // 寸法が負にならないよう、板から離れた点から測る
        let far = s.fixed_point(-100.0, -100.0);
        let [dx, dy] = cut.corner.map(|e| format!("100 mm + {e}"));
        let [x, y] = cut.corner.map(|e| {
            let e = if e == "at" { cut.on } else { e };
            e.trim_end_matches(" mm").parse::<f64>().unwrap()
        });
        let corner = s.point_from(far, &dx, &dy, [x, y]);
        let [w, h] = cut.size;
        s.rectangle(corner, &format!("{w} mm"), &format!("{h} mm"), [x, y, w, h]);
        let sketch = b.sketch(cut.name, s);
        let data = cut_data(sketch, plate, cut.from);
        let target = b.feature(EXTRUDE, cut.name, data);
        Scene {
            k: TestKernel::new(),
            doc: b.finish(cut.name),
            target,
        }
    }

    /// 切り取りを `at` へ動かす。
    fn cut_at(&mut self, at: &str) {
        let id = self.doc.data().param_by_name("at").unwrap().id;
        let expr = at.into();
        self.doc
            .apply(Transaction::new(
                "寸法",
                vec![Op::SetParamExpr { id, expr }],
            ))
            .unwrap();
    }

    fn insert(&mut self, kind: &str, data: serde_json::Value) -> FeatureId {
        let edit = Edit::Insert {
            type_id: kind.into(),
            name: "試験".into(),
            data,
        };
        self.doc.apply_edits("機能", vec![edit]).unwrap()[0]
    }

    /// 点 `on` を通る辺に、`kind`(面取りかフィレット)を 1 mm で付ける。
    fn finish_edge(&mut self, kind: &str, on: P3) -> FeatureId {
        let target = self.target;
        let body = self.body(target).unwrap().0;
        let mut edges = self.k.edges(body).unwrap();
        edges.retain(|e| {
            let len = |a: P3, b: P3| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
            (len(e.a, on) + len(on, e.b) - len(e.a, e.b)).abs() < 1e-6
        });
        assert_eq!(edges.len(), 1, "{on:?} を通る辺");
        let edge = json!({"kind": "edge", "feature": target.0, "faces": edges[0].faces});
        let size = if kind == CHAMFER {
            "distance"
        } else {
            "radius"
        };
        let data = json!({"target": target.0, "rows": [{"edges": [edge], size: "1 mm"}]});
        self.insert(kind, data)
    }

    /// 機能 `id` のボディと注意。作れなければ誤りの文。
    fn body(&mut self, id: FeatureId) -> Result<(ShapeHandle, Vec<String>), String> {
        let report = self.doc.recompute(&registry(), &*self.k);
        match report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
                Value::Shape(h) => Ok((h, kmb_core::warnings_of(outputs))),
                ref v => panic!("{id}: ボディでない {v:?}"),
            },
            Some(FeatureStatus::Error { message }) => Err(message.clone()),
            other => panic!("{id}: {other:?}"),
        }
    }

    /// 切り取りを `at` へ動かした時に、`id` が落としている角の長さ(mm)と注意。
    fn finished_length(
        &mut self,
        kind: &str,
        id: FeatureId,
        at: &str,
    ) -> Result<(f64, Vec<String>), String> {
        self.cut_at(at);
        let before = self.body(self.target).unwrap().0;
        let (after, notes) = self.body(id)?;
        let removed = self.k.volume(before).unwrap() - self.k.volume(after).unwrap();
        let section = if kind == CHAMFER {
            0.5
        } else {
            1.0 - std::f64::consts::FRAC_PI_4
        };
        Ok((removed / section, notes))
    }
}

fn cut_data(sketch: FeatureId, target: FeatureId, from: f64) -> serde_json::Value {
    json!({
        "profile": sketch.0, "distance": "20 mm", "operation": "cut", "target": target.0,
        "start": "offset", "start_offset": format!("{from} mm"),
    })
}

/// 丸めの体積は、丸めの面の近づけ方で 1% ほど小さく出る。見分ける辺の長さは 1 割より大きく違う。
fn same_length(got: f64, want: f64) -> bool {
    close(got, want, 0.02)
}

const REJOINED: &str = "1 枚に戻った";

#[test]
fn a_finished_edge_stays_when_a_cut_leaves_the_wall_and_comes_back() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(壁に触れる切り取り)");
    }
    // 辺の通る点・選ぶ時に掛かっているか・掛かる時の長さ・外れた時の長さ(無ければ止まる)
    type Row = (P3, bool, Option<f64>, Option<f64>);
    let cuts: [(&Cut, &[Row]); 4] = [
        (
            &CORNER,
            &[
                // 関係の無い角、縮む上の縁、切り取りが作る角、切り取りが落とす角
                ([0.0, 0.0, 5.0], true, Some(10.0), Some(10.0)),
                ([20.0, 30.0, 10.0], true, Some(34.0), Some(40.0)),
                ([34.0, 30.0, 5.0], true, Some(10.0), None),
                ([40.0, 30.0, 5.0], false, None, Some(10.0)),
            ],
        ),
        (
            &WALL_SLOT,
            &[
                // 分かれる壁の両端の角は、溝が動いても変わらない
                ([40.0, 0.0, 5.0], true, Some(10.0), Some(10.0)),
                ([40.0, 0.0, 5.0], false, Some(10.0), Some(10.0)),
                ([0.0, 0.0, 5.0], true, Some(10.0), Some(10.0)),
                ([15.0, 0.0, 5.0], true, Some(10.0), None),
                // 上の縁は、溝の左だけを選ぶと外れた時に 1 本へ戻り、1 本を選ぶと溝の間は止まる
                ([5.0, 0.0, 10.0], true, Some(15.0), Some(40.0)),
                ([5.0, 0.0, 10.0], false, None, Some(40.0)),
            ],
        ),
        (
            &TOP_SLOT,
            &[
                ([40.0, 15.0, 10.0], true, Some(30.0), Some(30.0)),
                ([0.0, 15.0, 10.0], false, Some(30.0), Some(30.0)),
                ([15.0, 15.0, 10.0], true, Some(30.0), None),
            ],
        ),
        (
            &STEP,
            &[
                ([0.0, 15.0, 10.0], true, Some(30.0), Some(30.0)),
                ([40.0, 0.0, 3.0], true, Some(6.0), Some(10.0)),
                ([34.0, 15.0, 10.0], true, Some(30.0), None),
                ([40.0, 15.0, 10.0], false, None, Some(30.0)),
            ],
        ),
    ];
    for (cut, rows) in cuts {
        for &(point, chosen_on, on, off) in rows {
            for kind in [CHAMFER, FILLET] {
                let mut s = Scene::new(cut);
                s.cut_at(if chosen_on { cut.on } else { cut.off[1] });
                let id = s.finish_edge(kind, point);
                let [touching, away] = cut.off;
                let mut first = None;
                for (at, want) in [(cut.on, on), (touching, off), (away, off), (cut.on, on)] {
                    let what = format!("{} {point:?} {kind} {at}", cut.name);
                    match (s.finished_length(kind, id, at), want) {
                        (Ok((got, notes)), Some(want)) => {
                            assert!(same_length(got, want), "{what}: 長さ {got} 正しくは {want}");
                            if at == cut.on {
                                let first = *first.get_or_insert(got);
                                assert!(
                                    close(got, first, 1e-6),
                                    "{what}: 初めは {first}、戻して {got}"
                                );
                            }
                            // 分かれた面の辺を選んで 1 枚に戻った時だけ知らせる
                            let split = chosen_on
                                && at != cut.on
                                && match cut.name {
                                    "壁を抜ける溝" => point[1] == 0.0,
                                    "上面の溝" => point[2] == 10.0,
                                    _ => false,
                                };
                            let told = notes.iter().any(|n| n.contains(REJOINED));
                            assert_eq!(told, split, "{what}: {notes:?}");
                        }
                        (Err(m), None) => assert!(
                            m.contains("の間の辺が見つかりません") && m.contains("面 f"),
                            "{what}: {m}"
                        ),
                        (got, want) => panic!("{what}: {got:?} 正しくは {want:?}"),
                    }
                }
            }
        }
    }
}

/// 溝が板の端まで動いて片側の切れ端が消えると、残った切れ端は番号の無い名前になる。消えた側の辺を
/// 選んでいた機能は、残った側の辺へ移らずに止まる。
#[test]
fn an_edge_lost_with_its_piece_does_not_move_to_the_other_piece() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(上の面を抜ける溝)");
    }
    for (point, at, want) in [
        // 左の切れ端が消える。手前の縁の左側・左の縁は無くなり、右の縁は残る
        ([5.0, 0.0, 10.0], "-4 mm", None),
        ([0.0, 15.0, 10.0], "-4 mm", None),
        ([40.0, 15.0, 10.0], "-4 mm", Some(30.0)),
        // 右の切れ端が消える
        ([30.0, 0.0, 10.0], "36 mm", None),
        ([0.0, 15.0, 10.0], "36 mm", Some(30.0)),
    ] {
        let mut s = Scene::new(&TOP_SLOT);
        let id = s.finish_edge(CHAMFER, point);
        let got = s.finished_length(CHAMFER, id, at);
        match (&got, want) {
            (Ok((got, _)), Some(want)) => assert!(same_length(*got, want), "{point:?} {at}: {got}"),
            (Err(_), None) => {}
            _ => panic!("{point:?} {at}: {got:?} 正しくは {want:?}"),
        }
    }
}

/// 2 本の溝が壁を 3 つに分け、先の溝だけが外れて番号が変わっても、端の角の面取りは続く。間の切れ端の
/// 縁は、左の切れ端とつながって見分けられないので止まる。
#[test]
fn an_edge_beside_two_slots_stays_when_one_of_them_leaves() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は同じ平面で接する形のブーリアンに失敗する(壁を抜ける溝)");
    }
    for (point, off) in [
        ([40.0, 0.0, 5.0], Some(10.0)),
        ([0.0, 0.0, 5.0], Some(10.0)),
        ([25.0, 0.0, 10.0], None),
    ] {
        let mut s = Scene::new(&WALL_SLOT);
        let mut second = SketchBuilder::xy();
        let o = second.fixed_point(28.0, -14.0);
        second.rectangle(o, "5 mm", "20 mm", [28.0, -14.0, 5.0, 20.0]);
        let data = serde_json::to_value(second.build()).unwrap();
        let sketch = s.insert(kmb_sketch::SKETCH, data);
        s.target = s.insert(EXTRUDE, cut_data(sketch, s.target, 0.0));
        let id = s.finish_edge(CHAMFER, point);
        let first = s.finished_length(CHAMFER, id, WALL_SLOT.on).unwrap().0;
        let away = s.finished_length(CHAMFER, id, WALL_SLOT.off[1]);
        assert_eq!(away.is_ok(), off.is_some(), "{point:?}: {away:?}");
        if let (Ok((got, _)), Some(want)) = (away, off) {
            assert!(same_length(got, want), "{point:?}: {got}");
        }
        let back = s.finished_length(CHAMFER, id, WALL_SLOT.on).unwrap().0;
        assert!(close(back, first, 1e-9), "{point:?}: {first} {back}");
    }
}
