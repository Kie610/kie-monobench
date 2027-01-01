//! 1 点で接する 2 つの穴を持つ板と、3D スケッチの平らな輪が、押し出せることを確かめる。
use crate::tests::{TestKernel, assert_ok, close, registry};
use crate::{EXTRUDE, Extrude};
use kmb_core::visible_bodies;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use std::f64::consts::PI;

#[test]
fn a_plate_with_two_holes_touching_at_one_point_extrudes() {
    let kernel = TestKernel::new();
    let reg = registry();
    let mut b = DocBuilder::new();
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(0.0, 0.0);
    s.rectangle(o, "30 mm", "20 mm", [0.0, 0.0, 30.0, 20.0]);
    for x in [10.0, 20.0] {
        let c = s.fixed_point(x, 10.0);
        s.circle(c, "10 mm", 5.0);
    }
    let sketch = b.feature(kmb_sketch::SKETCH, "板", s.build());
    b.feature(
        EXTRUDE,
        "押し出し",
        Extrude {
            profile: Some(sketch),
            distance: "5 mm".into(),
            ..Default::default()
        },
    );
    let mut doc = b.finish("接する穴");
    let report = doc.recompute(&reg, &*kernel);
    assert_ok(&report);
    let bodies = visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 1);
    let v = kernel.mass(bodies[0].1).unwrap().volume;
    // truck の体積は面を細かい三角で近づけて測るので、円の穴で 1e-3 ほどずれる
    let rel = if kernel.is_truck() { 2e-3 } else { 1e-4 };
    assert!(close(v, (600.0 - 50.0 * PI) * 5.0, rel), "{v}");
}

/// 高さ 5 mm の平面の上の、1 辺 10 mm の正方形の輪。(スケッチ、下の辺の両端)
fn square_3d() -> (kmb_sketch_3d::Sketch3d, [kmb_sketch::EntityId; 2]) {
    let mut s = kmb_sketch_3d::Sketch3d::default();
    let p: Vec<_> = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
        .iter()
        .map(|[x, y]| s.add_point([*x, *y, 5.0]))
        .collect();
    for k in 0..4 {
        s.add_line(p[k], p[(k + 1) % 4]);
    }
    (s, [p[0], p[1]])
}

/// 寸法が合わず解けない 3D スケッチからは形を作らず、押し出しに理由を出す。
#[test]
fn a_3d_sketch_that_cannot_be_solved_stops_the_extrude() {
    let kernel = TestKernel::new();
    let mut reg = registry();
    kmb_sketch_3d::register(&mut reg);
    for (second, whole) in [("10 mm", true), ("12 mm", false)] {
        let (mut s, [a, b]) = square_3d();
        for value in ["10 mm", second] {
            s.add_constraint(kmb_sketch_3d::Kind3d::Distance {
                a,
                b,
                value: value.into(),
            });
        }
        let mut b = DocBuilder::new();
        let sketch = b.feature(kmb_sketch_3d::SKETCH3D, "3D スケッチ", s);
        let extrude = Extrude {
            profile: Some(sketch),
            distance: "4 mm".into(),
            ..Default::default()
        };
        let body = b.feature(EXTRUDE, "押し出し", extrude);
        let report = b.finish("平らな輪").recompute(&reg, &*kernel);
        match report.feature(body).expect("押し出しの結果") {
            kmb_core::FeatureStatus::Ok { .. } => assert!(whole, "{second}"),
            kmb_core::FeatureStatus::Error { message } => {
                assert!(!whole && message.contains("3D スケッチ"), "{message}")
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_flat_loop_of_a_3d_sketch_extrudes() {
    let kernel = TestKernel::new();
    let mut reg = registry();
    kmb_sketch_3d::register(&mut reg);
    let (s, _) = square_3d();
    let mut b = DocBuilder::new();
    let sketch = b.feature(kmb_sketch_3d::SKETCH3D, "3D スケッチ", s);
    b.feature(
        EXTRUDE,
        "押し出し",
        Extrude {
            profile: Some(sketch),
            distance: "4 mm".into(),
            ..Default::default()
        },
    );
    let mut doc = b.finish("平らな輪");
    let report = doc.recompute(&reg, &*kernel);
    assert_ok(&report);
    let bodies = visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 1);
    let v = kernel.mass(bodies[0].1).unwrap().volume;
    assert!(close(v, 400.0, 1e-6), "{v}");
}
