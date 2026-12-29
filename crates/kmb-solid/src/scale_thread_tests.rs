//! 確かめること: ねじ穴やねじの付いたボディの大きさを尺度で変えても、3D のビューのねじの印が穴の壁に
//! 合い、加工に渡る穴の情報が元の規格の呼びのまま残らない。

use super::*;
use crate::tests::*;
use kmb_core::kernel::Matrix4;
use kmb_core::{
    Context, Document, FeatureId, FeatureStatus, Kernel, Payload, RecomputeReport, Value, body_root,
};
use kmb_interchange::{HoleInfo, MarkSource, ShownBody, Tap as HoleTap, ThreadMark, ThreadMarks};
use kmb_kernel_smlib::SmlibKernel;
use serde_json::json;
use std::sync::Arc;

struct Bench {
    doc: Document,
    reg: kmb_core::Registry,
    k: Arc<dyn Kernel>,
    report: RecomputeReport,
    /// ボディの最後の機能
    on: FeatureId,
}

impl Bench {
    /// 30×20×10 の板の (10, 10) に、深さ 6 mm の M6 のねじ穴(下穴 5、ピッチ 1)。
    fn tapped() -> Self {
        Self::new(plate_with_hole(
            &[[10.0, 10.0]],
            |t, s, points| Hole {
                points,
                depth: Some("6 mm".into()),
                tap: Tap::Tapped,
                size: Some("M6".into()),
                ..Hole::new(t, s)
            },
            false,
        ))
    }

    fn new(doc: Document) -> Self {
        let mut t = Bench {
            on: doc.data().features.last().unwrap().id,
            doc,
            reg: registry(),
            k: Arc::new(SmlibKernel::new()),
            report: Default::default(),
        };
        t.recompute();
        t
    }

    fn recompute(&mut self) {
        self.report = self.doc.recompute(&self.reg, &*self.k);
        assert_ok(&self.report);
    }

    fn insert(&mut self, type_id: &str, data: serde_json::Value) -> FeatureId {
        let id = self
            .doc
            .apply_edits(
                "足す",
                vec![kmb_core::Edit::Insert {
                    type_id: type_id.into(),
                    name: type_id.into(),
                    data,
                }],
            )
            .unwrap()[0];
        self.on = id;
        self.recompute();
        id
    }

    fn scale(&mut self, factors: [&str; 3], point: [f64; 3]) -> FeatureId {
        let body = self.on.0;
        let [x, y, z] = factors;
        let data = if x == y && y == z {
            json!({"body": body, "factor": x, "point": point})
        } else {
            json!({"body": body, "mode": "non_uniform", "x": x, "y": y, "z": z, "point": point})
        };
        self.insert(kmb_cad_modify::SCALE, data)
    }

    fn cx(&self) -> Context<'_> {
        Context::new(self.doc.data(), &self.report, &self.reg, &self.k)
    }

    fn outputs(&self, id: FeatureId) -> &kmb_core::Outputs {
        match self.report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => outputs,
            s => panic!("{id}: {s:?}"),
        }
    }

    /// 最後の機能のボディに出るねじの印(3D のビューと同じ集め方)。
    fn marks(&self) -> Vec<ThreadMark> {
        let data = self.doc.data();
        let shown: Vec<ShownBody> = visible_bodies(data, &self.reg, &self.report)
            .into_iter()
            .map(|(last, h)| (last, h, body_root(data, &self.reg, last)))
            .collect();
        let made: Vec<_> = data
            .features
            .iter()
            .filter_map(|f| {
                let out = self.outputs(f.id);
                let marks =
                    ThreadMarks::from_value(out.get(kmb_interchange::THREAD_MARKS_OUTPUT)?)?;
                let Some(Value::Shape(h)) = out.get("body") else {
                    return None;
                };
                Some((body_root(data, &self.reg, f.id), Some(*h), marks))
            })
            .collect();
        let sources: Vec<MarkSource<'_>> = made.iter().map(|(r, h, m)| (*r, *h, m)).collect();
        kmb_interchange::marks_by_body(&self.cx(), &shown, &sources)
            .remove(&self.on)
            .unwrap_or_default()
    }

    /// 印の全部が、最後の機能のボディの円筒の面に合う(軸の上・同じ径・面の長さの中)。
    fn marks_fit(&self, what: &str) -> Vec<ThreadMark> {
        let marks = self.marks();
        let Value::Shape(h) = self.outputs(self.on)["body"] else {
            panic!("ボディ");
        };
        let arcs = self.k.arc_edges(h).unwrap();
        for m in &marks {
            assert!(
                arcs.iter().filter_map(|e| e.arc).any(|a| {
                    a.center.iter().zip(m.start).all(|(a, b)| near(*a, b))
                        && (a.radius - m.radius).abs() < 1e-6
                        && kmb_core::kernel::dot(a.axis, m.axis).abs() > 1.0 - 1e-9
                }),
                "{what}: 印が穴の口に合わない {m:?}"
            );
        }
        marks
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// 均一の尺度では、印の位置・径・長さ・ピッチが同じ倍率で変わる。
#[test]
fn thread_marks_follow_a_uniformly_scaled_body() {
    for (factor, s) in [("2", 2.0), ("0.5", 0.5)] {
        for point in [[0.0; 3], [30.0, 5.0, 4.0]] {
            let mut t = Bench::tapped();
            t.scale([factor; 3], point);
            let [m] = t.marks_fit(factor)[..] else {
                panic!("{:?}", t.marks());
            };
            assert!(
                near(m.radius, 2.5 * s) && near(m.length, 6.0 * s) && near(m.pitch, s),
                "{m:?}"
            );
            assert!(m.internal);
        }
    }
}

/// 向きごとに違う尺度では、穴の軸だけを伸ばせば印は残り(長さとピッチだけ変わる)、穴が楕円になれば
/// 印を出さず、円でなくなったことを注意で知らせる。
#[test]
fn thread_marks_are_dropped_when_the_hole_becomes_oval() {
    let mut t = Bench::tapped();
    let sc = t.scale(["1", "1", "3"], [0.0; 3]);
    let [m] = t.marks_fit("軸の向き")[..] else {
        panic!("{:?}", t.marks());
    };
    assert!(near(m.radius, 2.5) && near(m.length, 18.0) && near(m.pitch, 3.0));
    let told = |t: &Bench, id| {
        kmb_core::warnings_of(t.outputs(id))
            .iter()
            .any(|w| w.contains("円でなくなりました"))
    };
    assert!(!told(&t, sc));

    let mut t = Bench::tapped();
    let sc = t.scale(["2", "1", "1"], [0.0; 3]);
    assert!(t.marks().is_empty(), "{:?}", t.marks());
    assert!(told(&t, sc), "{:?}", t.outputs(sc));
}

/// 尺度の後ろで動かす・形を変える・もう一度大きさを変える・ミラーで写す・並べると、元のボディの印は付いて行く。
#[test]
fn thread_marks_still_fit_after_moving_editing_and_copying_a_scaled_body() {
    let mut t = Bench::tapped();
    t.scale(["2"; 3], [3.0, 0.0, 0.0]);
    for data in [
        json!({"x": "7 mm", "y": "-4 mm"}),
        json!({"mode": "rotate", "axis": [0.0, 1.0, 0.0], "angle": "30 deg"}),
    ] {
        let mut data = data;
        data["body"] = json!(t.on.0);
        t.insert(kmb_cad_modify::MOVE, data);
    }
    assert_eq!(t.marks_fit("移動").len(), 1);
    // 動かした後に形を変えると、置き直しではない新しい形になる
    let bottom = format!("f{}:start", t.doc.data().features[1].id.0);
    t.insert(
        kmb_cad_modify::OFFSET_FACES,
        json!({"faces": [{"kind": "face", "feature": t.on.0, "face": bottom}], "distance": "2 mm"}),
    );
    assert_eq!(t.marks_fit("移動の後の面のオフセット").len(), 1);
    t.scale(["0.75"; 3], [0.0; 3]);
    let marks = t.marks_fit("移動の後の尺度");
    assert!(marks.len() == 1 && near(marks[0].pitch, 1.5), "{marks:?}");

    let mut t = Bench::tapped();
    t.scale(["2"; 3], [0.0; 3]);
    let body = t.on.0;
    t.insert(
        MIRROR,
        json!({"kind": "bodies", "bodies": [body], "origin": [-60.0, 0.0, 0.0], "normal": [1.0, 0.0, 0.0]}),
    );
    assert!(!t.marks_fit("ボディのミラー").is_empty());

    let mut t = Bench::tapped();
    t.scale(["2"; 3], [0.0; 3]);
    let body = t.on.0;
    t.insert(
        LINEAR_PATTERN,
        json!({"kind": "bodies", "bodies": [body], "direction": [0.0, 1.0, 0.0], "spacing": "50 mm", "count": "3"}),
    );
    assert!(!t.marks_fit("ボディの並び").is_empty());
}

/// 円筒の面に付けたねじ(属性のみ)の印も、尺度に付いて行く。
#[test]
fn a_thread_on_a_face_follows_the_scale() {
    let mut t = Bench::new(plate_with_hole(
        &[[10.0, 10.0]],
        |t, s, points| Hole {
            points,
            diameter: "5 mm".into(),
            ..Hole::new(t, s)
        },
        false,
    ));
    let hole = t.on;
    let Value::Shape(h) = t.outputs(hole)["body"] else {
        panic!("ボディ");
    };
    let face = t.k.arc_edges(h).unwrap()[0].faces[1].clone();
    t.insert(
        THREAD,
        json!({"target": hole.0, "face": face, "size": "M6"}),
    );
    t.scale(["2"; 3], [1.0, 2.0, 3.0]);
    let [m] = t.marks_fit("ねじ")[..] else {
        panic!("{:?}", t.marks());
    };
    assert!(near(m.radius, 5.0) && near(m.length, 20.0));
}

/// 加工に渡る穴の情報は、均一の尺度で寸法が変わり、規格の呼びは外れる。楕円になった穴は無くなる。
#[test]
fn scaled_hole_info_is_no_longer_a_standard_thread() {
    let mut t = Bench::tapped();
    let hole = t.on;
    let info = HoleInfo::from_value(&t.outputs(hole)[kmb_interchange::HOLE_OUTPUT]).unwrap();
    let grow = |x: f64, y: f64, z: f64| -> Matrix4 {
        [
            [x, 0.0, 0.0, 0.0],
            [0.0, y, 0.0, 0.0],
            [0.0, 0.0, z, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    };
    assert_eq!(info.moved(&grow(1.0, 1.0, 1.0)), Some(info.clone()));
    let twice = info.moved(&grow(2.0, 2.0, 2.0)).unwrap();
    assert!(near(twice.diameter, 10.0) && twice.size.is_none());
    assert_eq!((twice.tap, twice.count), (HoleTap::Simple, 1));
    assert_eq!(info.moved(&grow(2.0, 1.0, 1.0)), None);
    // 尺度のボディまでの動きを、系譜の表からたどれる
    t.scale(["2"; 3], [0.0; 3]);
    let shape = |id| match t.outputs(id)["body"] {
        Value::Shape(h) => h,
        _ => panic!("ボディ"),
    };
    let root = body_root(t.doc.data(), &t.reg, hole);
    let m = kmb_interchange::carried(&t.cx(), root, shape(hole), shape(t.on)).unwrap();
    assert!(near(m[0][0], 2.0) && near(m[2][2], 2.0), "{m:?}");
}
