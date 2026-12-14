//! 確かめること: 輪郭の平面から (s, a) への写し方・巻く側・厚みの範囲・誤りの種類。
use super::*;
use kmb_core::kernel::{Plane, ProfileLoop};

fn square(x0: f64, y0: f64, w: f64) -> Region {
    let p = [[x0, y0], [x0 + w, y0], [x0 + w, y0 + w], [x0, y0 + w]];
    Region {
        outer: ProfileLoop {
            edges: (0..4)
                .map(|i| {
                    ProfileEdge::new(
                        format!("e{i}"),
                        Segment::Line {
                            a: p[i],
                            b: p[(i + 1) % 4],
                        },
                        false,
                    )
                })
                .collect(),
        },
        holes: Vec::new(),
    }
}

/// 軸が z・直径 20 の円筒と、法線が -y の平面(xz の平面、横が x・縦が z)。
fn setup(internal: bool) -> (Profile, Cylinder) {
    let plane = Plane {
        origin: [0.0, -30.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 0.0, 1.0],
    };
    let cyl = Cylinder {
        diameter: 20.0,
        center: [0.0, 0.0, 0.0],
        axis: [0.0, 0.0, 1.0],
        length: 10.0,
        internal,
    };
    let p = Profile {
        plane,
        regions: vec![square(1.0, 2.0, 3.0), square(-6.0, 2.0, 3.0)],
    };
    (p, cyl)
}

/// 確かめること: 外の面は平面の手前(法線の側)、筒の内側は奥の壁に巻き、どちらも平面の横の
/// 並びが見る人から見て同じ並び(裏返らない)。軸の向きの位置と面積の向きはそのまま。
#[test]
fn wraps_on_the_side_seen_from_the_front_without_mirroring() {
    for internal in [false, true] {
        let (p, cyl) = setup(internal);
        let (w, flat) = wrap_profile(&p, &cyl).unwrap();
        let n = p.plane.normal();
        let mid = |r: &Region| {
            let pts = r.outer.polyline();
            let c = pts
                .iter()
                .fold([0.0, 0.0], |c, q| [c[0] + q[0], c[1] + q[1]]);
            [c[0] / pts.len() as f64, c[1] / pts.len() as f64]
        };
        let right = w.point(mid(&flat[0])[0], mid(&flat[0])[1], w.radius);
        let left = w.point(mid(&flat[1])[0], mid(&flat[1])[1], w.radius);
        // 手前は法線の側、奥は反対側
        let side = k::dot(right, n);
        assert!(if internal { side < 0.0 } else { side > 0.0 }, "{internal}");
        // 平面の横(x)の並びが保たれる
        assert!(right[0] > left[0], "{internal}: {right:?} {left:?}");
        assert!((right[2] - 3.5).abs() < 1e-9);
        assert!(flat.iter().all(|r| r.outer.signed_area() > 0.0));
        assert_eq!(w.right_handed(), !internal);
    }
}

/// 確かめること: 平面が軸と平行でない・一周を超える輪郭は理由つきの誤り。
#[test]
fn rejects_tilted_planes_and_more_than_one_turn() {
    let (mut p, cyl) = setup(false);
    p.plane.y_axis = k::normalize([0.0, 0.1, 1.0]);
    assert!(wrap_profile(&p, &cyl).unwrap_err().contains("平行"));
    let (mut p, cyl) = setup(false);
    p.regions = vec![square(-40.0, 0.0, 80.0)];
    assert!(wrap_profile(&p, &cyl).unwrap_err().contains("一周"));
}

/// 確かめること: 道具の厚みの範囲(外へ伸ばすのは外の浮き彫りと内の彫り込み)と、軸に届く誤り。
#[test]
fn tool_spans_follow_kind_and_side() {
    let near =
        |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12;
    assert!(near(
        span(10.0, 0.5, WrapKind::Emboss, false).unwrap(),
        (9.99, 10.5)
    ));
    assert!(near(
        span(10.0, 0.5, WrapKind::Engrave, false).unwrap(),
        (9.5, 10.01)
    ));
    assert!(near(
        span(10.0, 0.5, WrapKind::Emboss, true).unwrap(),
        (9.5, 10.01)
    ));
    assert!(near(
        span(10.0, 0.004, WrapKind::Engrave, true).unwrap(),
        (9.998, 10.004)
    ));
    assert!(span(10.0, 12.0, WrapKind::Engrave, false).is_err());
}

/// 確かめること: 面の長さからはみ出す輪郭は、はみ出した長さを書いた誤り。
#[test]
fn rejects_profiles_outside_the_face_length() {
    let flat = vec![square(0.0, 8.0, 3.0)];
    assert!(check_axial(&flat, 0.0, 12.0).is_ok());
    let e = check_axial(&flat, 0.0, 10.0).unwrap_err();
    assert!(e.contains("1.000 mm"), "{e}");
}
