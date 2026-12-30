//! 確かめること: 軸の線に接する拘束を付けた円を一周回すと、描いた向きによらず式どおりの体積になり、
//! 続けて軸を通る平面で半分に切れる。

use crate::tests::{TestKernel, close, registry};
use crate::*;
use kmb_core::{FeatureId, FeatureStatus, PointId, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::ConstraintKind;

#[test]
fn a_circle_drawn_tangent_to_the_axis_turns_into_a_ring_that_can_be_cut() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は軸に触れる回転体を切り取れない");
    }
    for side in [[1.0, 0.0], [0.0, 1.0], [-0.6, -0.8]] {
        let mut b = DocBuilder::new();
        let mut s = SketchBuilder::xy();
        let along = [-side[1], side[0]];
        let [p, q] = [-9.0, 9.0].map(|t| s.fixed_point(t * along[0], t * along[1]));
        let axis = s.line(p, q);
        // 円は軸から離して描き、接する拘束で寄せる
        let c = s.point(7.7 * side[0], 7.7 * side[1]);
        let circle = s.circle(c, "10 mm", 4.0);
        s.constrain(ConstraintKind::Tangent { line: axis, circle });
        let sketch = b.sketch("円", s);
        let ring = Revolve {
            profile: Some(sketch),
            axis: Axis::Points {
                sketch: Some(sketch),
                a: Some(PointId(p.0)),
                b: Some(PointId(q.0)),
            },
            angle: "360 deg".into(),
            ..Default::default()
        };
        let ring = b.feature(REVOLVE, "輪", ring);
        let mut s = SketchBuilder::xy();
        let o = s.fixed_point(-20.0, -20.0);
        s.rectangle(o, "40 mm", "40 mm", [-20.0, -20.0, 40.0, 40.0]);
        let sketch = b.sketch("半分", s);
        let half = Extrude {
            profile: Some(sketch),
            distance: "20 mm".into(),
            operation: Operation::Cut,
            target: Some(ring),
            ..Default::default()
        };
        let half = b.feature(EXTRUDE, "半分", half);
        let report = b.finish("輪").recompute(&registry(), &*k);
        let volume = |id: FeatureId| match report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
                Value::Shape(h) => k.volume(h).unwrap(),
                ref v => panic!("ボディでない {v:?}"),
            },
            other => panic!("{side:?}: {other:?}"),
        };
        let want = 2.0 * std::f64::consts::PI.powi(2) * 5.0 * 25.0;
        assert!(close(volume(ring), want, 1e-5), "{side:?}");
        assert!(close(volume(half), want / 2.0, 1e-5), "{side:?}");
    }
}
