//! 確かめること: 形の上のいちばん近い点(面・ボディ全体・辺)が式の値に合い、点の内外が穴・角の
//! 近く・面の上で正しく分かれる。面のボディの内外は断る。面の面積(円柱・穴の開いた平面・球)は
//! 形そのもので求めた値が式の値に合う。辺の長さ(穴の縁の円・板の縁の直線)も形そのもので式の値に合う。
use kmb_contract::kernel::{plate_profile, rect_loop};
use kmb_core::kernel::*;
use kmb_kernel_smlib::*;

/// 60×40×10 の板の真ん中 (30, 20) に半径 4 の穴。
fn plate(k: &SmlibKernel) -> ShapeHandle {
    k.extrude(&plate_profile(), 0.0, 10.0, "f1").unwrap()
}

fn near(a: P3, b: P3) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

#[test]
fn the_closest_point_on_a_face_the_body_and_an_edge_is_on_the_true_shape() {
    let k = SmlibKernel::new();
    let h = plate(&k);
    // 穴の壁(円柱): 軸から 1 寄った点のいちばん近い点は、壁の向かいの 3 先
    let wall = ShapePart::Face {
        name: "f1:side:e9".into(),
    };
    let c = k.closest_point(h, &wall, [31.0, 20.0, 5.0]).unwrap();
    assert!(near(c.point, [34.0, 20.0, 5.0]), "{c:?}");
    assert!((c.distance - 3.0).abs() < 1e-6, "{c:?}");
    assert_eq!(c.face.as_deref(), Some("f1:side:e9"));
    // 壁の外向き(材料から離れる向き)は穴の軸へ向かう
    let n = c.normal.expect("法線");
    assert!(near(n, [-1.0, 0.0, 0.0]), "{n:?}");
    // ボディ全体: 上の面のいちばん近い点と、上向きの法線
    let c = k
        .closest_point(h, &ShapePart::Body, [10.0, 10.0, 15.0])
        .unwrap();
    assert!(near(c.point, [10.0, 10.0, 10.0]), "{c:?}");
    assert!(near(c.normal.unwrap(), [0.0, 0.0, 1.0]), "{c:?}");
    // 辺: 穴の上の縁(点で指す)。軸の上 2 の点からは √(4² + 2²)
    let rim = ShapePart::Edge {
        at: [34.0, 20.0, 10.0],
    };
    let c = k.closest_point(h, &rim, [30.0, 20.0, 12.0]).unwrap();
    assert!((c.distance - 20f64.sqrt()).abs() < 1e-6, "{c:?}");
    assert!((c.point[2] - 10.0).abs() < 1e-6, "{c:?}");
    assert!(c.face.is_none() && c.normal.is_none());
    // 無い面は断る
    let none = ShapePart::Face {
        name: "無い面".into(),
    };
    assert!(k.closest_point(h, &none, [0.0; 3]).is_err());
}

#[test]
fn a_point_is_inside_outside_or_on_the_body() {
    let k = SmlibKernel::new();
    let h = plate(&k);
    let side = |p: P3| k.classify_point(h, p, 1e-3).unwrap();
    assert_eq!(side([10.0, 10.0, 5.0]), PointSide::Inside);
    assert_eq!(side([10.0, 10.0, 9.99]), PointSide::Inside);
    // 穴の中と、板の外
    assert_eq!(side([30.0, 20.0, 5.0]), PointSide::Outside);
    assert_eq!(side([100.0, 0.0, 0.0]), PointSide::Outside);
    // 角(いちばん近い所が辺や頂点)の外と内
    assert_eq!(side([-1.0, -1.0, 11.0]), PointSide::Outside);
    assert_eq!(side([-0.5, 20.0, 10.5]), PointSide::Outside);
    assert_eq!(side([0.5, 0.5, 9.5]), PointSide::Inside);
    // 面の上(許容差の中)
    assert_eq!(side([10.0, 10.0, 10.0]), PointSide::Boundary);
    assert_eq!(side([34.0005, 20.0, 5.0]), PointSide::Boundary);
}

#[test]
fn a_sheet_has_no_inside() {
    let k = SmlibKernel::new();
    let sheet = k
        .planar_sheet(
            &Profile {
                plane: Plane::XY,
                regions: vec![Region {
                    outer: rect_loop(0.0, 0.0, 10.0, 10.0, 1),
                    holes: vec![],
                }],
            },
            "s1",
        )
        .unwrap();
    let e = k.classify_point(sheet, [1.0, 1.0, 1.0], 1e-3).unwrap_err();
    assert!(e.to_string().contains("面のボディ"), "{e}");
    // いちばん近い点は面のボディでも答える
    let c = k
        .closest_point(sheet, &ShapePart::Body, [1.0, 1.0, 1.0])
        .unwrap();
    assert!(near(c.point, [1.0, 1.0, 0.0]), "{c:?}");
}

#[test]
fn the_area_of_a_face_is_measured_on_the_true_shape() {
    use std::f64::consts::PI;
    let k = SmlibKernel::new();
    let h = plate(&k);
    let close = |got: f64, want: f64| {
        assert!((got - want).abs() < 1e-6 * want, "{got} vs {want}");
    };
    // 穴の壁(半径 4・高さ 10)と、穴の開いた上の面(60×40 − π·4²)
    close(k.face_area(h, "f1:side:e9").unwrap(), 2.0 * PI * 4.0 * 10.0);
    close(k.face_area(h, "f1:end").unwrap(), 2400.0 - PI * 16.0);
    assert!(k.face_area(h, "f1:none").is_err());
    // 半径 6 の球(半円を軸まわりに一周)
    let half = Profile {
        plane: Plane::XY,
        regions: vec![Region {
            outer: ProfileLoop {
                edges: vec![
                    ProfileEdge {
                        curve: None,
                        name: "e1".into(),
                        segment: Segment::Arc {
                            center: [0.0, 0.0],
                            radius: 6.0,
                            start: -PI / 2.0,
                            end: PI / 2.0,
                        },
                        reversed: false,
                    },
                    ProfileEdge {
                        curve: None,
                        name: "e2".into(),
                        segment: Segment::Line {
                            a: [0.0, 6.0],
                            b: [0.0, -6.0],
                        },
                        reversed: false,
                    },
                ],
            },
            holes: vec![],
        }],
    };
    let s = k
        .revolve(&half, [0.0; 3], [0.0, 1.0, 0.0], 2.0 * PI, "f2")
        .unwrap();
    close(k.face_area(s, "f2:side:e1").unwrap(), 4.0 * PI * 36.0);
}

#[test]
fn the_length_of_an_edge_is_measured_on_the_true_shape() {
    let k = SmlibKernel::new();
    let h = plate(&k);
    // 穴の縁の円(半径 4、上の面 z = 10)は 2π·4。円の継ぎ目((34, 20) の縦の線)を避けた点で指す
    let l = k.edge_length(h, [30.0, 24.0, 10.0]).unwrap();
    assert!((l - 2.0 * std::f64::consts::PI * 4.0).abs() < 1e-9, "{l}");
    // 板の上の縁の直線(y = 0、長さ 60)
    let l = k.edge_length(h, [30.0, 0.0, 10.0]).unwrap();
    assert!((l - 60.0).abs() < 1e-9, "{l}");
    // 穴の継ぎ目の縦の線(高さ 10)
    let l = k.edge_length(h, [34.0, 20.0, 5.0]).unwrap();
    assert!((l - 10.0).abs() < 1e-9, "{l}");
}
