//! 組立のジョイントの付け先の試験。確かめること: 歯車の歯数を直した後も、規格部品の呼びを替えた後も、
//! 合わせるジョイント(`asm.snap_joint`)は選んだ同じ面に付いたままで、部品はその面に載ったまま動く。

use super::tests::{assert_ok, rect_sketch, registry};
use super::*;
use kmb_asm::fastener::HoleMouth;
use kmb_asm::{AsmCommands, NEW_FASTENER, NEW_SNAP_JOINT};
use kmb_core::{
    Context, Document, Extension, FacePick, FeatureId, Kernel, Outcome, RecomputeReport,
    Transaction, visible_bodies,
};
use kmb_kernel_smlib::SmlibKernel;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::sync::Arc;

struct Bench {
    doc: Document,
    reg: kmb_core::Registry,
    k: Arc<dyn Kernel>,
    report: RecomputeReport,
}

impl Bench {
    fn new(doc: Document) -> Self {
        let mut b = Bench {
            doc,
            reg: registry(),
            k: Arc::new(SmlibKernel::new()),
            report: RecomputeReport::default(),
        };
        b.recompute();
        b
    }

    fn recompute(&mut self) {
        self.report = self.doc.recompute(&self.reg, &*self.k);
        assert_ok(&self.report);
    }

    fn cx<'a>(&'a self, args: &'a serde_json::Value, pick: Option<&'a FacePick>) -> Context<'a> {
        Context {
            args,
            picked: pick,
            ..Context::new(self.doc.data(), &self.report, &self.reg, &self.k)
        }
    }

    fn run(&mut self, id: &str, args: serde_json::Value, pick: Option<FacePick>) -> Vec<FeatureId> {
        let cx = self.cx(&args, pick.as_ref());
        let Some(Ok(Outcome::Change { label, edits })) = AsmCommands.run(id, &cx) else {
            panic!("{id} を実行できない");
        };
        let added = self.doc.apply_edits(&label, edits).unwrap();
        self.recompute();
        added
    }

    fn set_data(&mut self, id: FeatureId, data: serde_json::Value) {
        self.doc
            .apply(Transaction::new(
                "値",
                vec![kmb_core::Op::SetFeatureData { id, data }],
            ))
            .unwrap();
        self.recompute();
    }

    /// ボディの機能 `id` の今の(ジョイントで動かした後の)外形の箱。
    fn bounds(&self, id: FeatureId) -> ([f64; 3], [f64; 3]) {
        let h = visible_bodies(self.doc.data(), &self.reg, &self.report)
            .into_iter()
            .find(|(f, _)| *f == id)
            .expect("見えているボディ")
            .1;
        self.k.bounds(h).unwrap()
    }

    /// ボディ `id` の、外向きが `n` でいちばん先にある平らな面。
    fn face(&self, id: FeatureId, n: [f64; 3]) -> FacePick {
        let empty = json!({});
        let Some(kmb_core::Value::Shape(h)) = self.cx(&empty, None).output(id, "body") else {
            panic!("ボディ {id:?} の形がありません")
        };
        let at = |p: [f64; 3]| p[0] * n[0] + p[1] * n[1] + p[2] * n[2];
        let face = self
            .k
            .faces(*h)
            .unwrap()
            .into_iter()
            .filter_map(|f| Some((f.planar?, f.name)))
            .filter(|(p, _)| (0..3).all(|i| (p.normal[i] - n[i]).abs() < 1e-6))
            .max_by(|(p, _), (q, _)| at(p.point).total_cmp(&at(q.point)))
            .expect("その向きの面")
            .1;
        FacePick { feature: id, face }
    }

    /// 面 `at` の上の原点の候補のうち、名前が `label` で始まる物。
    fn pick(&self, at: &FacePick, label: &str) -> serde_json::Value {
        let empty = json!({});
        kmb_asm::snap::choices(&self.cx(&empty, None), at)
            .into_iter()
            .find(|c| c.label.starts_with(label))
            .unwrap_or_else(|| panic!("面 {} に {label} がありません", at.face))
            .value
    }

    /// `from` の面の原点を `to` の面の原点に合わせるジョイントを足す。
    fn snap(&mut self, from: serde_json::Value, to: serde_json::Value) -> FeatureId {
        self.run(
            NEW_SNAP_JOINT,
            json!({"moving": "f", "from": from, "base": "f", "to": to}),
            None,
        )[0]
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn mid(lo: [f64; 3], hi: [f64; 3], i: usize) -> f64 {
    (lo[i] + hi[i]) / 2.0
}

/// 40×40×2 の台(上の面の中心 (20, 20, 2))。
fn base(b: &mut DocBuilder) -> FeatureId {
    let s = rect_sketch(b, SketchPlane::Xy, 0.0, 0.0, 40.0, 40.0);
    b.feature(
        EXTRUDE,
        "台",
        Extrude {
            profile: Some(s),
            distance: "2 mm".into(),
            ..Default::default()
        },
    )
}

/// 軸の穴の面 `bore` の、高さ `z` の端の円の中心の候補。
fn bore_end(t: &Bench, bore: &FacePick, z: f64) -> serde_json::Value {
    let empty = json!({});
    kmb_asm::snap::choices(&t.cx(&empty, None), bore)
        .into_iter()
        .find(|c| {
            c.label == "円の中心(端)" && near(c.value["frame"]["origin"][2].as_f64().unwrap(), z)
        })
        .unwrap_or_else(|| panic!("軸の穴の z = {z} の端の円の中心"))
        .value
}

/// 確かめること: 歯車の軸の穴の下の端を台の上の面の中心に、離れた箱の下の面を歯車の軸の穴の上の
/// 端に合わせた後、歯数を 14 から 20 に、歯の幅を 5 から 8 mm に直しても、2 つのジョイントは同じ
/// 面(軸の穴)に付いたまま。歯車は台の中心に載ったまま大きくなり、箱は厚くなった歯車の上に載った
/// まま上がる(座標で覚えていれば前の高さに残る)。
#[test]
fn joints_on_a_gear_stay_on_the_same_face_after_the_teeth_and_width_change() {
    let mut b = DocBuilder::new();
    b.param("z", "14");
    b.param("w", "5 mm");
    let plate = base(&mut b);
    let s = rect_sketch(&mut b, SketchPlane::Xy, 60.0, 0.0, 4.0, 4.0);
    let block = b.feature(
        EXTRUDE,
        "箱",
        Extrude {
            profile: Some(s),
            distance: "2 mm".into(),
            ..Default::default()
        },
    );
    let gear = b.feature(
        kmb_cad_gear::GEAR,
        "歯車",
        kmb_cad_gear::Gear {
            module: "1.5 mm".into(),
            teeth: "z".into(),
            bore: Some("6 mm".into()),
            ..Default::default()
        },
    );
    let body = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "歯車のボディ",
        kmb_cad_gear::GearBody {
            width: "w".into(),
            ..kmb_cad_gear::GearBody::new(gear)
        },
    );
    let mut t = Bench::new(b.finish("台と歯車と箱"));
    let bore = FacePick {
        feature: body,
        face: format!("f{}:side:bore", body.0),
    };
    let to = t.pick(&t.face(plate, [0.0, 0.0, 1.0]), "面の中心");
    let under = t.snap(bore_end(&t, &bore, 0.0), to);
    // 歯車は台に載った後なので、上の端は z = 2 + 5
    let from = t.pick(&t.face(block, [0.0, 0.0, -1.0]), "面の中心");
    let over = t.snap(from, bore_end(&t, &bore, 7.0));
    let check = |t: &Bench, tip: f64, width: f64| {
        let (lo, hi) = t.bounds(body);
        assert!(
            near(mid(lo, hi, 0), 20.0) && near(mid(lo, hi, 1), 20.0),
            "軸が台の中心: {lo:?} {hi:?}"
        );
        assert!(
            near(lo[2], 2.0) && near(hi[2], 2.0 + width),
            "台に載る: {lo:?} {hi:?}"
        );
        let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        assert!((span - 2.0 * tip).abs() < 0.1, "歯先円: {lo:?} {hi:?}");
        let (lo, hi) = t.bounds(block);
        assert!(
            near(mid(lo, hi, 0), 20.0) && near(mid(lo, hi, 1), 20.0) && near(lo[2], 2.0 + width),
            "箱は歯車の上の端に載る: {lo:?} {hi:?}"
        );
    };
    // 歯先円の半径は m (z / 2 + 1)
    check(&t, 1.5 * 8.0, 5.0);
    let param = |name: &str| t.doc.data().param_by_name(name).unwrap().id;
    let (z, w) = (param("z"), param("w"));
    t.doc
        .apply(Transaction::new(
            "歯数と幅",
            vec![
                kmb_core::Op::SetParamExpr {
                    id: z,
                    expr: "20".into(),
                },
                kmb_core::Op::SetParamExpr {
                    id: w,
                    expr: "8 mm".into(),
                },
            ],
        ))
        .unwrap();
    t.recompute();
    check(&t, 1.5 * 11.0, 8.0);
    // ジョイントは軸の穴の面を指したまま(別の面に付け替えていない)
    for j in [under, over] {
        let data = &t.doc.data().feature(j).unwrap().data;
        assert!(
            data.to_string().contains(&bore.face),
            "ジョイントは同じ面を指す: {data}"
        );
    }
}

/// 30×20×8 の板の中心 (8, 10) に M3 の通し穴(直径 3.4)と、離れた 6×6×2 の箱。
fn plate_and_block() -> (Document, FeatureId, FeatureId) {
    let mut b = DocBuilder::new();
    let s = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 30.0, 20.0);
    let plate = b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(s),
            distance: "8 mm".into(),
            ..Default::default()
        },
    );
    let mut hs = SketchBuilder::new(SketchPlane::face(plate, format!("f{}:end", plate.0)));
    let o = hs.fixed_point(0.0, 0.0);
    let p = hs.point_from(o, "8 mm", "10 mm", [8.0, 10.0]);
    let sk = b.feature(kmb_sketch::SKETCH, "穴の位置", hs.build());
    let hole = b.feature(
        HOLE,
        "穴",
        Hole {
            points: vec![kmb_core::PointId(p.0)],
            diameter: "3.4 mm".into(),
            ..Hole::new(plate, sk)
        },
    );
    let s = rect_sketch(&mut b, SketchPlane::Xy, 50.0, 0.0, 6.0, 6.0);
    let block = b.feature(
        EXTRUDE,
        "箱",
        Extrude {
            profile: Some(s),
            distance: "2 mm".into(),
            ..Default::default()
        },
    );
    (b.finish("板とボルトと箱"), hole, block)
}

/// 確かめること: 穴に挿したボルトの頭の上の面に箱を載せた後、呼びを M3 から M4 に替えても、
/// ジョイントは同じ頭の上の面に付いたままで、箱は高くなった頭(3 → 4 mm)に載ったまま上がる。
#[test]
fn a_joint_on_a_fastener_stays_on_the_same_face_after_the_size_change() {
    let (doc, hole, block) = plate_and_block();
    let mut t = Bench::new(doc);
    let top = t.face(hole, [0.0, 0.0, 1.0]);
    let args = json!({"face": top.face});
    let handles = AsmCommands
        .handles(NEW_FASTENER, &t.cx(&args, Some(&top)))
        .expect("手順がある");
    let holes: Vec<serde_json::Value> =
        handles[1].choices.iter().map(|c| c.value.clone()).collect();
    assert_eq!(holes.len(), 1);
    let mouth: HoleMouth = serde_json::from_value(holes[0].clone()).unwrap();
    assert!(near(mouth.center[0], 8.0) && near(mouth.center[1], 10.0));
    let added = t.run(
        NEW_FASTENER,
        json!({"face": top.face, "holes": holes}),
        Some(top),
    );
    let (group, bolt) = (added[0], added[1]);
    // ボルトの頭(高さ 3)は板の上の面(z = 8)に載る
    assert!(near(t.bounds(bolt).1[2], 11.0), "{:?}", t.bounds(bolt));
    let head = t.face(bolt, [0.0, 0.0, 1.0]);
    let from = t.pick(&t.face(block, [0.0, 0.0, -1.0]), "面の中心");
    let to = t.pick(&head, "面の中心");
    let joint = t.snap(from, to);
    let foot = |t: &Bench| {
        let (lo, hi) = t.bounds(block);
        [mid(lo, hi, 0), mid(lo, hi, 1), lo[2]]
    };
    let f = foot(&t);
    assert!(
        near(f[0], 8.0) && near(f[1], 10.0) && near(f[2], 11.0),
        "{f:?}"
    );

    let mut data = t.doc.data().feature(group).unwrap().data.clone();
    data["size"] = json!("M4");
    t.set_data(group, data);
    // M4 の頭の高さは 4 mm
    assert!(near(t.bounds(bolt).1[2], 12.0), "{:?}", t.bounds(bolt));
    let f = foot(&t);
    assert!(
        near(f[0], 8.0) && near(f[1], 10.0) && near(f[2], 12.0),
        "箱は高くなった頭に載ったまま: {f:?}"
    );
    let data = &t.doc.data().feature(joint).unwrap().data;
    assert!(
        data.to_string().contains(&head.face),
        "ジョイントは同じ面を指す: {data}"
    );
    assert_eq!(t.face(bolt, [0.0, 0.0, 1.0]).face, head.face);
}
