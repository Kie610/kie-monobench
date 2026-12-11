//! 確かめること: ピッチ円錐の角と円錐の距離、外端の歯先円・歯底円の径(背円錐の歯の丈 × cos δ₁)、
//! ピッチ円の上の歯の厚さ、輪が閉じていること、歯の幅の注意、入力の誤り。

use super::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn params(z1: u32, z2: u32, shaft_deg: f64) -> Params {
    Params {
        module: 2.0,
        teeth: z1,
        bevel: Some(Bevel {
            mate_teeth: z2,
            shaft_angle: shaft_deg.to_radians(),
        }),
        ..Params::default()
    }
}

#[test]
fn equal_gears_at_a_right_angle_have_a_45_degree_pitch_cone() {
    let (delta, distance) = cone(&params(20, 20, 90.0)).unwrap();
    assert!((delta - PI / 4.0).abs() < 1e-12);
    // R = d / (2 sin δ) = 40 / √2
    assert!((distance - 40.0 / 2f64.sqrt()).abs() < 1e-12);
    // 2 つの角の和は軸の交わる角
    for (z1, z2, s) in [(12, 30, 90.0), (15, 24, 60.0), (20, 25, 120.0)] {
        let a = cone_angle(z1 as f64, z2 as f64, f64::to_radians(s));
        let b = cone_angle(z2 as f64, z1 as f64, f64::to_radians(s));
        assert!((a + b - f64::to_radians(s)).abs() < 1e-12, "{z1} {z2} {s}");
        // 外端のピッチ円は同じ円錐の距離で接する
        assert!((cone_distance(1.0, z1 as f64, a) - cone_distance(1.0, z2 as f64, b)).abs() < 1e-9);
    }
}

#[test]
fn the_outer_end_has_the_projected_tooth_depth_and_closes() {
    for (z1, z2) in [(20, 20), (12, 30), (30, 12)] {
        let p = params(z1, z2, 90.0);
        let o = outline(&p).unwrap();
        let (delta, _) = cone(&p).unwrap();
        let r = z1 as f64;
        let pts: Vec<P2> = o.edges.iter().flat_map(|e| e.polyline(720)).collect();
        let rad = |q: &P2| q[0].hypot(q[1]);
        let hi = pts.iter().map(rad).fold(0.0, f64::max);
        let lo = pts.iter().map(rad).fold(f64::INFINITY, f64::min);
        assert!(
            (hi - (r + 2.0 * delta.cos())).abs() < 1e-6,
            "{z1} 歯先 {hi}"
        );
        assert!(
            (lo - (r - 2.5 * delta.cos())).abs() < 1e-6,
            "{z1} 歯底 {lo}"
        );
        // 輪が閉じる(区間の終わりが次の始まり)
        for (i, e) in o.edges.iter().enumerate() {
            let next = &o.edges[(i + 1) % o.edges.len()];
            let (a, b) = (e.to_point(), next.from_point());
            assert!(
                (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9,
                "{z1} {i} {}",
                e.name
            );
        }
        // 歯先・歯底の円弧と名前は歯数だけある
        assert_eq!(
            o.edges.iter().filter(|e| e.name.ends_with(":tip")).count(),
            z1 as usize
        );
        assert!(o.edges.iter().any(|e| e.name == "t0:r0"));
        // ピッチ円の上の歯の厚さは円ピッチの半分(背円錐で πm/2、写しても弧の長さを保つ)
        let cross = o
            .edges
            .iter()
            .filter(|e| {
                e.name.starts_with("t0:r") && e.name[4..].chars().all(|c| c.is_ascii_digit())
            })
            .flat_map(|e| e.polyline(100_000))
            .min_by(|a, b| (rad(a) - r).abs().total_cmp(&(rad(b) - r).abs()))
            .unwrap();
        let thickness = -2.0 * cross[1].atan2(cross[0]) * r;
        assert!((thickness - PI).abs() < 5e-3, "{z1} 厚さ {thickness}");
    }
}

#[test]
fn wide_faces_warn_and_bad_inputs_are_errors() {
    assert!(width_warning(10.0, 30.0).is_none());
    assert!(width_warning(10.5, 30.0).is_some());
    let (k, depth) = inner(30.0, 10.0, PI / 4.0);
    assert!((k - 2.0 / 3.0).abs() < 1e-12);
    assert!((depth - 10.0 * FRAC_PI_2.sin() / 2f64.sqrt()).abs() < 1e-12);
    // 軸の交わる角が大きく相手が小さいとピッチ円錐の角が 90 deg を超える
    assert!(cone(&params(30, 12, 150.0)).unwrap_err().contains("88 deg"));
    assert!(cone(&params(20, 20, 0.0)).is_err());
    assert!(cone(&params(20, 2, 90.0)).is_err());
    // 欄が空なら相手の歯数 20・90 deg
    assert!((cone(&Params::default()).unwrap().0 - PI / 4.0).abs() < 1e-12);
}
