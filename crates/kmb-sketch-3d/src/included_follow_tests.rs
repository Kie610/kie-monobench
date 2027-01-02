//! 確かめること: ボディの円弧の縁の端・まっすぐな縁の端につないだ 3D の線が、円弧の範囲を変えても離れない。

use crate::body::{BodyItem, BodyShape, body_items, include_item};
use crate::*;
use kmb_core::{Document, FeatureEntry, FeatureId, FeatureStatus, Modules, Op, Transaction, Value};
use kmb_sketch::{EntityId, SKETCH, Sketch, SketchPlane};
use serde_json::json;

struct Model {
    doc: Document,
    m: Modules,
}

impl Model {
    fn add(&mut self, type_id: &str, data: serde_json::Value) -> FeatureId {
        let id = self.doc.alloc_feature_id();
        let entry = FeatureEntry {
            id,
            type_id: type_id.into(),
            name: format!("形{}", id.0),
            data,
            suppressed: false,
            pin_bodies: false,
        };
        let op = Op::InsertFeature { index: None, entry };
        self.doc.apply(Transaction::new("足す", vec![op])).unwrap();
        id
    }

    fn set(&mut self, id: FeatureId, data: serde_json::Value) {
        let op = Op::SetFeatureData { id, data };
        self.doc.apply(Transaction::new("直す", vec![op])).unwrap();
    }

    fn outputs(&mut self, id: FeatureId) -> kmb_core::Outputs {
        let report = self.doc.recompute(&self.m.registry, self.m.kernel.as_ref());
        match report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => outputs.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn items(&mut self, body: FeatureId) -> Vec<BodyItem> {
        let Value::Shape(h) = self.outputs(body)["body"] else {
            panic!("ボディが無い")
        };
        body_items(self.m.kernel.as_ref(), body, h)
    }
}

/// 内の半径 10・外の半径 20・高さ 5 の、`angle` 度だけ回した輪。
fn ring(profile: FeatureId, angle: f64) -> serde_json::Value {
    json!({"profile": profile.0, "axis": {"kind": "origin_z"}, "angle": format!("{angle} deg")})
}

fn at(angle: f64, r: f64, z: f64) -> [f64; 3] {
    let (s, c) = angle.to_radians().sin_cos();
    [r * c, r * s, z]
}

/// 60 度回した輪の角・まっすぐな縁を取り込んで線をつなぎ、回す角度を変える。つないだ線の端は、円弧の先の
/// 同じ角に付いて行く。内と外の入れ替わりや、始まりの側への移りが無い。
#[test]
fn lines_hung_on_an_arc_end_follow_when_the_arc_gets_longer_or_shorter() {
    let mut m = Model {
        doc: Document::new(),
        m: kmb_bundle::modules(),
    };
    let mut s = Sketch {
        plane: SketchPlane::Zx,
        ..Sketch::default()
    };
    let p = [[0.0, 10.0], [0.0, 20.0], [5.0, 20.0], [5.0, 10.0]].map(|q| s.add_point(q[0], q[1]));
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4]);
    }
    let profile = m.add(SKETCH, serde_json::to_value(&s).unwrap());
    let body = m.add("solid.revolve@1", ring(profile, 60.0));
    let mut sk = Sketch3d::default();
    let far = sk.add_point([50.0, 50.0, 50.0]);
    // つないだ端の点と、初めの位置
    let mut ends: Vec<(EntityId, P3, String)> = vec![];
    for item in m.items(body) {
        let id = include_item(&mut sk, &item, &kmb_core::Plane::XY);
        let on = match item.shape {
            BodyShape::Point(_) => vec![id],
            BodyShape::Line(..) => sk.line_ends(id).map(|(a, b)| vec![a, b]).unwrap(),
            BodyShape::Circle { .. } => panic!("一周の円は無い"),
        };
        for end in on {
            sk.add_line(end, far);
            ends.push((end, sk.point(end).unwrap(), format!("{:?}", item.source)));
        }
    }
    assert_eq!(ends.len(), 8 + 2 * 4, "角 8 つと、まっすぐな縁 4 本の端");
    let hung = m.add(SKETCH3D, serde_json::to_value(&sk).unwrap());
    for angle in [90.0, 150.0, 181.0, 350.0, 1.0] {
        m.set(body, ring(profile, angle));
        let out = m.outputs(hung);
        assert!(kmb_core::warnings_of(&out).is_empty(), "{angle}");
        let sol = Solution3d::from_value(&out["sketch"]).unwrap();
        for (end, was, source) in &ends {
            let turned = if was[1].abs() < 1e-6 { 0.0 } else { angle };
            let want = at(turned, was[0].hypot(was[1]), was[2]);
            let got = sol.points[end];
            let gap = geom::len(geom::sub(got, want));
            assert!(gap < 1e-6, "{source} {angle} 度: {got:?} 望む {want:?}");
        }
    }
}
