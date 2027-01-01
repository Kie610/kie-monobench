//! 確かめること: 寸法が合わず解けないスケッチからは、寸法と違う大きさのボディを作らず、後ろの機能に理由を出す。
//! 合うように戻せばボディも戻る。余っているだけで寸法の合っている拘束では止めない。

use crate::ConstraintKind as K;
use crate::*;
use kmb_core::{Document, FeatureEntry, FeatureId, FeatureStatus, Op, Param, ParamId, Transaction};

/// 下の辺がパラメータ `w`、上の辺が 100 mm、高さが 50 mm の長方形。`w` が 100 mm の時だけ寸法が合う。
fn rectangle() -> Sketch {
    let mut s = Sketch::default();
    let [bottom, right, top, _] = s
        .add_rectangle((None, [0.0, 0.0]), (None, [100.0, 50.0]))
        .expect("描ける");
    for (line, value) in [(bottom, "w"), (top, "100 mm"), (right, "50 mm")] {
        s.add_constraint(K::Length {
            line,
            value: value.into(),
        });
    }
    s
}

/// 長方形のスケッチと、高さ 5 mm の押し出し。
struct Model {
    modules: kmb_core::Modules,
    doc: Document,
    width: ParamId,
    sketch: FeatureId,
    body: FeatureId,
}

impl Model {
    fn new(w: &str) -> Model {
        let mut doc = Document::new();
        let width = doc.alloc_param_id();
        doc.apply(Transaction::new(
            "幅",
            vec![Op::AddParam {
                index: None,
                param: Param::new(width, "w", w),
            }],
        ))
        .unwrap();
        let mut m = Model {
            modules: kmb_bundle::modules(),
            doc,
            width,
            sketch: FeatureId(0),
            body: FeatureId(0),
        };
        m.sketch = m.add(SKETCH, serde_json::to_value(rectangle()).unwrap());
        m.body = m.extrude(m.sketch);
        m
    }

    fn add(&mut self, type_id: &str, data: serde_json::Value) -> FeatureId {
        let id = self.doc.alloc_feature_id();
        let entry = FeatureEntry {
            id,
            type_id: type_id.into(),
            name: format!("{type_id} {}", id.0),
            data,
            suppressed: false,
            pin_bodies: false,
        };
        let op = Op::InsertFeature { index: None, entry };
        self.doc.apply(Transaction::new("足す", vec![op])).unwrap();
        id
    }

    fn extrude(&mut self, sketch: FeatureId) -> FeatureId {
        let data = serde_json::json!({"profile": sketch.0, "distance": "5 mm"});
        self.add("solid.extrude@1", data)
    }

    fn set_width(&mut self, w: &str) {
        let op = Op::SetParamExpr {
            id: self.width,
            expr: w.into(),
        };
        self.doc.apply(Transaction::new("幅", vec![op])).unwrap();
    }

    fn status(&mut self, id: FeatureId) -> FeatureStatus {
        self.doc
            .recompute(&self.modules.registry, self.modules.kernel.as_ref())
            .feature(id)
            .expect("機能の結果")
            .clone()
    }

    /// スケッチの解。解けない時も、直せるように解を持つ。
    fn solution(&mut self) -> Solution {
        match self.status(self.sketch) {
            FeatureStatus::Ok { outputs, .. } => solution_of(&outputs["sketch"]).expect("解"),
            other => panic!("スケッチは解を持つ: {other:?}"),
        }
    }

    /// 押し出しの体積か、作らない理由。
    fn volume(&mut self, id: FeatureId) -> Result<f64, String> {
        match self.status(id) {
            FeatureStatus::Ok { outputs, .. } => {
                let kmb_core::Value::Shape(shape) = outputs["body"] else {
                    panic!("{outputs:?}")
                };
                Ok(self.modules.kernel.mass(shape).unwrap().volume.round())
            }
            FeatureStatus::Error { message } => Err(message),
            other => panic!("{other:?}"),
        }
    }

    /// 押し出しが、元のスケッチの名前と合わない寸法を言って止まっている。
    fn assert_stopped(&mut self, when: &str) {
        let SolveStatus::Inconsistent { conflicting } = self.solution().status else {
            panic!("{when}: スケッチは解けない");
        };
        let why = self.volume(self.body).expect_err(when);
        assert!(
            why.contains(&format!("{SKETCH} {}", self.sketch.0)),
            "{why}"
        );
        assert!(why.contains(&conflicting[0].to_string()), "{when}: {why}");
    }
}

/// パラメータで寸法が合わなくなったら押し出しを止め、合う値に戻せば同じボディに戻る。合っている時の
/// 拘束は 1 つ余っているが、止めない。
#[test]
fn a_parameter_that_breaks_the_dimensions_stops_the_body_and_going_back_restores_it() {
    let mut m = Model::new("100 mm");
    for (w, whole) in [
        ("100 mm", true),
        ("80 mm", false),
        ("100.001 mm", false),
        ("100 mm", true),
    ] {
        m.set_width(w);
        if whole {
            let status = m.solution().status;
            assert!(
                matches!(status, SolveStatus::OverConstrained { .. }),
                "{w}: {status:?}"
            );
            assert_eq!(m.volume(m.body), Ok(25000.0), "{w}");
        } else {
            m.assert_stopped(w);
        }
    }
}

/// 解けないまま保存した文書は、開くとスケッチの解と止めた理由が見え、寸法を直せばボディが作れる。
#[test]
fn a_document_saved_unsolved_opens_with_the_reason_and_can_be_fixed() {
    let mut m = Model::new("80 mm");
    m.doc = Document::from_json(&m.doc.to_json()).expect("開ける");
    m.assert_stopped("開いた時");
    m.set_width("100 mm");
    assert_eq!(m.volume(m.body), Ok(25000.0));
}

/// 解けないスケッチの線を写したスケッチも止め、前の位置のままの写しから形を作らない。
#[test]
fn a_sketch_that_copies_an_unsolved_sketch_stops_too() {
    let mut m = Model::new("100 mm");
    let status = m.status(m.sketch);
    let FeatureStatus::Ok { outputs, .. } = status else {
        panic!("{status:?}")
    };
    let items = SketchItems::from_value(&outputs["items"]).expect("線の一覧");
    let mut copy = Sketch::default();
    for r in sketch_refs(&items, m.sketch, &kmb_core::Plane::XY) {
        if matches!(r.shape, RefShape::Line(..)) {
            copy.add_projection_as(&r, false);
        }
    }
    let copy = m.add(SKETCH, serde_json::to_value(copy).unwrap());
    let body = m.extrude(copy);
    assert_eq!(m.volume(body), Ok(25000.0));
    m.set_width("80 mm");
    let why = m.status(copy);
    assert!(matches!(why, FeatureStatus::Error { .. }), "{why:?}");
    let blocked = m.status(body);
    assert!(
        matches!(blocked, FeatureStatus::Blocked { feature: Some(f), .. } if f == copy),
        "{blocked:?}"
    );
    m.set_width("100 mm");
    assert_eq!(m.volume(body), Ok(25000.0));
}
