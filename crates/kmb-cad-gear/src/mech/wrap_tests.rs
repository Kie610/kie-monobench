//! 確かめること: 2 つの車の経路の長さが厳密な式と近似の式に近い、十字掛けの長さ、凸でない並びと重なる車の
//! 誤り、鎖の環の数が偶数で、それに合う軸の間で長さがちょうど環の数 × ピッチになる、巻き付きの角。

use super::*;

#[test]
fn an_open_two_wheel_path_matches_the_exact_and_the_approximate_length() {
    let (c, r1, r2) = (200.0, 50.0, 25.0);
    let p = belt_path(&[([0.0, 0.0], r1), ([c, 0.0], r2)], false).unwrap();
    assert!((p.length - two_wheel_length(c, r1, r2, false)).abs() < 1e-9);
    // 近似の式 L = 2C + π(D₁+D₂)/2 + (D₁−D₂)²/(4C)
    let (d1, d2) = (2.0 * r1, 2.0 * r2);
    let approx = 2.0 * c + PI * (d1 + d2) / 2.0 + (d1 - d2).powi(2) / (4.0 * c);
    assert!((p.length - approx).abs() < 0.5, "{} {approx}", p.length);
    // 大きい車に多く、小さい車に少なく巻き付き、合わせて 1 周
    assert!(p.wraps[0] > PI && p.wraps[1] < PI);
    assert!((p.wraps[0] + p.wraps[1] - TAU).abs() < 1e-9);
    // 区間は端と端がつながって閉じる
    let e = p.edges();
    for i in 0..e.len() {
        let (a, b) = (e[i].to_point(), e[(i + 1) % e.len()].from_point());
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9, "{i}");
    }
}

#[test]
fn a_crossed_path_turns_the_second_wheel_backwards_and_needs_a_gap() {
    let p = belt_path(&[([0.0, 0.0], 30.0), ([150.0, 0.0], 20.0)], true).unwrap();
    assert_eq!(p.ccw, vec![true, false]);
    assert!((p.length - two_wheel_length(150.0, 30.0, 20.0, true)).abs() < 1e-9);
    assert!((p.wraps[0] - p.wraps[1]).abs() < 1e-9 && p.wraps[0] > PI);
    assert!(belt_path(&[([0.0, 0.0], 30.0), ([45.0, 0.0], 20.0)], true).is_err());
    assert!(belt_path(&[([0.0, 0.0], 30.0), ([5.0, 0.0], 20.0)], false).is_err());
}

#[test]
fn three_wheels_must_be_convex_and_either_turning_order_works() {
    let w = [
        ([0.0, 0.0], 20.0),
        ([120.0, 0.0], 15.0),
        ([60.0, 80.0], 10.0),
    ];
    let ccw = belt_path(&w, false).unwrap();
    let rev: Vec<_> = w.iter().rev().copied().collect();
    let cw = belt_path(&rev, false).unwrap();
    assert!((ccw.length - cw.length).abs() < 1e-9);
    assert!((ccw.wraps.iter().sum::<f64>() - TAU).abs() < 1e-9);
    let bent = [w[0], w[1], ([60.0, 10.0], 5.0), ([60.0, 80.0], 10.0)];
    assert!(belt_path(&bent, false).unwrap_err().contains("凸"));
    assert!(belt_path(&w, true).is_err());
}

#[test]
fn a_chain_takes_an_even_link_count_and_the_fitting_center_distance() {
    let pitch = 12.7;
    let r = |z: f64| pitch / (PI / z).sin() / 2.0;
    let (r1, r2, c) = (r(12.0), r(24.0), 150.0);
    let l = two_wheel_length(c, r1, r2, false);
    let n = chain_links(l, pitch);
    assert_eq!(n % 2, 0);
    assert!((n as f64 * pitch - l).abs() <= pitch);
    let want = center_for_length(n as f64 * pitch, r1, r2, false).unwrap();
    assert!((two_wheel_length(want, r1, r2, false) - n as f64 * pitch).abs() < 1e-6);
    assert!((want - c).abs() < pitch);
    // 環の点は経路の上に等しい間隔で並ぶ
    let p = belt_path(&[([0.0, 0.0], r1), ([c, 0.0], r2)], false).unwrap();
    let pts = link_points(&p, n);
    assert_eq!(pts.len(), n as usize);
    let (shape, found) = ChainShape::from_pitch(pitch);
    assert!(found && (shape.roller - 7.92).abs() < 1e-9);
    assert!(!ChainShape::from_pitch(13.0).1);
}

#[test]
fn the_kind_follows_the_wheels_and_mixed_wheels_are_errors() {
    assert_eq!(
        kind_of(&[GearKind::Sprocket, GearKind::Sprocket]),
        Ok(BeltKind::Chain)
    );
    assert_eq!(kind_of(&[GearKind::VPulley; 2]), Ok(BeltKind::VBelt));
    assert!(kind_of(&[GearKind::FlatPulley, GearKind::VPulley]).is_err());
    assert!(kind_of(&[GearKind::External; 2]).is_err());
    // V ベルトはピッチ線の幅が溝のピッチの位置の幅になる高さに置く
    let SectionSize::V { top, top_at, .. } = v_size(VSection::A, 100.0) else {
        unreachable!()
    };
    let g = VSection::A.dimensions(100.0);
    assert!((top - 2.0 * top_at * (g.angle / 2.0).tan() - g.pitch_width).abs() < 1e-9);
}

#[test]
fn wheels_off_the_plane_or_with_tilted_axes_are_errors() {
    let spec = |x: f64, z: f64| GearSpec {
        kind: GearKind::FlatPulley,
        form: Default::default(),
        module: 0.0,
        normal_module: false,
        pressure_angle: 0.0,
        teeth: 0,
        profile_shift: 0.0,
        pitch_radius: 20.0,
        axis: kmb_interchange::GearAxis {
            origin: [x, 0.0, z],
            ..Default::default()
        },
        phase: 0.0,
        face_width: Some(10.0),
        helix_angle: 0.0,
        hand: Default::default(),
        cone_angle: 0.0,
        chain_pitch: None,
        starts: 1,
        escapement: None,
        pin_diameter: None,
        mate_teeth: 0,
        shaft_angle: 0.0,
        mechanism: None,
    };
    let (_, c) = wheel_plane(&[spec(0.0, 0.0), spec(100.0, 0.0)]).unwrap();
    assert!((c[1][0] - 100.0).abs() < 1e-9);
    assert!(
        wheel_plane(&[spec(0.0, 0.0), spec(100.0, 2.0)])
            .unwrap_err()
            .contains("同じ平面")
    );
    let mut tilted = spec(100.0, 0.0);
    tilted.axis.direction = [0.0, 1.0, 0.0];
    tilted.axis.reference = [1.0, 0.0, 0.0];
    assert!(
        wheel_plane(&[spec(0.0, 0.0), tilted])
            .unwrap_err()
            .contains("平行")
    );
}
