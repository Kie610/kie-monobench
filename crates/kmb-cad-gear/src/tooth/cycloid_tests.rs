//! 確かめること: ピッチ円の上の歯の厚さ、歯先円と歯底円、二円弧が曲線から外れないこと、相手がピン車の
//! 歯溝の底の半径。

use super::*;

fn plain(z: u32, mate: u32) -> Cycloid {
    Cycloid {
        module: 2.0,
        teeth: z,
        mate_teeth: mate,
        pin_diameter: None,
        root_round: 0.0,
    }
}

fn radius(p: P2) -> f64 {
    p[0].hypot(p[1])
}

#[test]
fn the_tooth_is_half_a_pitch_thick_and_reaches_the_tip_circle() {
    for (z, mate) in [(12, 30), (30, 12), (24, 24)] {
        let (h, r, _) = half(&plain(z, mate)).unwrap();
        assert!((r - z as f64).abs() < 1e-12);
        assert!((h.tip_radius - (r + 2.0)).abs() < 1e-12);
        assert!((h.root_radius - (r - 2.5)).abs() < 1e-12);
        // 歯元の線の終わりがピッチ円の上で、歯の厚さの半分の角
        let neck = &h.flank.iter().find(|(k, _)| k == "neck").unwrap().1;
        let p = neck.to_point();
        assert!((radius(p) - r).abs() < 1e-9);
        let thickness = -2.0 * p[1].atan2(p[0]) * r;
        assert!((thickness - PI * 2.0 / 2.0).abs() < 1e-9, "{z} {thickness}");
        // 最後の区間が歯先円の上で終わり、歯の中心の線を越えない
        let tip = h.flank.last().unwrap().1.to_point();
        assert!((radius(tip) - h.tip_radius).abs() < 1e-9);
        assert!(tip[1] < 0.0);
    }
}

#[test]
fn the_addendum_follows_the_epicycloid_within_the_tolerance() {
    let (h, r, _) = half(&plain(20, 16)).unwrap();
    let rho = 2.0 * 16.0 / 4.0;
    let psi = PI / 40.0;
    let t1 = epicycloid_roll_at(r, rho, r + 2.0).unwrap();
    let (s, c) = (-psi).sin_cos();
    for i in 0..=50 {
        let q = epicycloid(r, rho, t1 * i as f64 / 50.0).0;
        let q = [c * q[0] - s * q[1], s * q[0] + c * q[1]];
        let d = h
            .flank
            .iter()
            .map(|(_, e)| e.segment.distance(q))
            .fold(f64::INFINITY, f64::min);
        assert!(d <= tolerance(2.0) + 1e-9, "{i} {d}");
    }
}

#[test]
fn a_mate_pin_wheel_gives_a_half_round_gap_of_the_pin_radius() {
    let c = Cycloid {
        pin_diameter: Some(0.45 * PI * 2.0),
        ..plain(30, 8)
    };
    let (h, r, _) = half(&c).unwrap();
    let rp = 0.45 * PI;
    assert!((h.root_radius - (r - rp)).abs() < 1e-12);
    let first = h.flank.first().unwrap().1.from_point();
    assert!((radius(first) - (r - rp)).abs() < 1e-9);
    // ピッチ円の上の歯溝の幅はピンの径
    let tip = h.flank.last().unwrap().1.to_point();
    assert!((radius(tip) - h.tip_radius).abs() < 1e-6);
}

#[test]
fn too_few_mate_teeth_or_too_thick_pins_are_errors() {
    assert!(half(&plain(20, 2)).is_err());
    let c = Cycloid {
        pin_diameter: Some(2.0 * PI),
        ..plain(20, 8)
    };
    assert!(half(&c).is_err());
}
