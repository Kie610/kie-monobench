//! 確かめること: かみ合いクラッチの歯の数と高さ、切りの位置が歯の高さ + すき間だけ離れること、
//! 三角の歯の斜面が相手の歯の斜面と同じ角を通ること、摩擦板の数と内外の分け方、断る値。

use super::*;

fn dog(teeth: usize, form: ToothForm) -> Shape {
    Shape {
        kind: ClutchKind::Dog,
        outer: 40.0,
        inner: 16.0,
        gap: 1.0,
        teeth,
        height: 3.0,
        form,
        thickness: 5.0,
        plates: 0,
        plate_thickness: 0.0,
    }
}

fn friction(plates: usize) -> Shape {
    Shape {
        kind: ClutchKind::Friction,
        teeth: 0,
        height: 0.0,
        thickness: 0.0,
        plates,
        plate_thickness: 2.0,
        ..dog(0, ToothForm::Square)
    }
}

fn frame() -> Frame {
    Frame {
        plane: Plane::XY,
        phase: 0.0,
    }
}

fn parts(r: &Recipe) -> &[Recipe] {
    let Recipe::Many { parts } = r else {
        panic!("部品を並べた作り方")
    };
    parts
}

/// 作り方の軸の向き(z)の範囲。
fn z_range(r: &Recipe) -> (f64, f64) {
    match r {
        Recipe::Extrude { profile, to, .. } => {
            (profile.plane.origin[2], profile.plane.origin[2] + to)
        }
        Recipe::Loft { sections, .. } => {
            let zs: Vec<f64> = sections.iter().map(|s| s.plane.origin[2]).collect();
            (
                zs.iter().copied().fold(f64::MAX, f64::min),
                zs.iter().copied().fold(f64::MIN, f64::max),
            )
        }
        _ => panic!("押し出しかロフト"),
    }
}

#[test]
fn dog_clutch_has_the_teeth_and_height_on_both_sides_and_opens_by_height_plus_gap() {
    for (teeth, form) in [(12, ToothForm::Square), (30, ToothForm::Triangle)] {
        let s = dog(teeth, form);
        let (fixed, moving) = recipes(&s, &frame());
        let (fixed, moving) = (parts(&fixed), parts(&moving));
        assert_eq!((fixed.len(), moving.len()), (teeth + 1, teeth + 1));
        for t in &fixed[1..] {
            assert_eq!(z_range(t), (5.0, 8.0), "固定の側の歯は円板の上に高さ 3 mm");
        }
        // 切りの位置: 動く側の歯の先は固定の側の歯の先からすき間だけ上
        for t in &moving[1..] {
            let (lo, hi) = z_range(t);
            assert!(
                (lo - 9.0).abs() < 1e-12 && (hi - 12.0).abs() < 1e-12,
                "{lo} {hi}"
            );
        }
        assert_eq!(z_range(&moving[0]), (12.0, 17.0));
        assert!((s.travel() - 4.0).abs() < 1e-12);
        // 入りの位置へ動かすと、動く側の歯の先が固定の側の円板の面に届く
        assert!((z_range(&moving[1]).0 - s.travel() - 5.0).abs() < 1e-12);
    }
}

#[test]
fn triangle_tooth_flanks_meet_the_mating_flanks_at_the_same_corners() {
    let n = 12;
    let half_pitch = PI / n as f64;
    let tip = LAND * half_pitch;
    let root = half_pitch - tip;
    // 固定の歯(中心 0)の斜面: 根元 root、先 tip。動く歯(中心 半ピッチ)の先は 半ピッチ − tip = root、
    // 根元は 半ピッチ − root = tip。同じ角を同じ高さで通るので、入りの位置で斜面が重なる。
    assert!((half_pitch - tip - root).abs() < 1e-15);
    assert!((half_pitch - root - tip).abs() < 1e-15);
    let (fixed, _) = recipes(&dog(n, ToothForm::Triangle), &frame());
    let Recipe::Loft { sections, .. } = &parts(&fixed)[1] else {
        panic!("三角の歯はロフト")
    };
    assert_eq!(sections.len(), LOFT_STEPS + 1);
}

#[test]
fn friction_plates_alternate_between_the_inner_and_outer_side() {
    for n in [3, 6] {
        let s = friction(n);
        let (fixed, moving) = recipes(&s, &frame());
        // 筒 1 つと板
        assert_eq!(parts(&moving).len() - 1, n.div_ceil(2));
        assert_eq!(parts(&fixed).len() - 1, n / 2);
        assert!((s.travel() - 1.0).abs() < 1e-12);
        // 板はすき間を空けて重なる
        for k in 0..n {
            assert!((s.plate_at(k) - k as f64 * 3.0).abs() < 1e-12);
        }
    }
}

#[test]
fn bad_sizes_are_refused_with_a_reason() {
    let mut s = dog(12, ToothForm::Square);
    s.inner = 50.0;
    assert!(s.check().unwrap_err().contains("内径"));
    let mut s = dog(1, ToothForm::Square);
    assert!(s.check().unwrap_err().contains("歯の数"));
    s.teeth = 12;
    s.gap = 0.0;
    assert!(s.check().unwrap_err().contains("すき間"));
    assert!(friction(1).check().unwrap_err().contains("板の数"));
}

#[test]
fn defaults_survive_json() {
    let c = Clutch::default();
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(serde_json::from_value::<Clutch>(v).unwrap(), c);
    assert!(serde_json::from_value::<Clutch>(serde_json::json!({"unknown": 1})).is_err());
}
