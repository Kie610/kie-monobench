//! ウォームとウォームホイールの組。
//!
//! 確かめること: モジュール(ウォームは軸方向、ホイールは軸に直角な断面)・圧力角・条数・進み角
//! (ウォームのピッチ円の径 d₁ が同じ)が同じで、ねじれの向きが同じ、軸が直角でねじれの位置にある。
//! 軸の間は a = d₁/2 + m z₂/2 と比べ、ずれは注意。ウォームの軸がホイールの歯の幅の真ん中の平面に
//! 無ければ注意。比はウォーム 1 回りでホイール z₁ / z₂ 回り。
//!
//! 位置: ホイールの軸からウォームの軸へ向かう共通の垂線の向きを u、ウォームの軸の向きを w、ホイールの
//! 軸の向きを n とする。ウォームの歯の中心は、軸のまわりの角 θ の断面で軸の向きに
//! y ≡ h L (θ − φ₁) / 2π(円ピッチ π m を法、h は右ねじれで +1・左で −1、φ₁ はウォームの回す角)に並ぶ。
//! ホイールの歯の幅の真ん中の平面で、かみ合う点 P(垂線の足)に最も近いウォームの歯の中心が P から e
//! ずれていれば、ホイールの歯溝の中心はピッチ円の上で同じだけずれた所(角 ψ₂ − e s / r₂、
//! s = w·(n × u))に置く。はすばのねじりの分だけ、歯の幅の始まりの端の角へ戻した値が回す角。
//! ウォームを Δ 回すと歯は軸の向きに −h L Δ / 2π 進み、ホイールは −h s (z₁/z₂) Δ 回る。

use super::*;

/// 右ねじれで +1、左で −1。
fn hand_sign(h: Hand) -> f64 {
    if h == Hand::Left { -1.0 } else { 1.0 }
}

/// ホイールの軸からウォームの軸へ向かう共通の垂線の向きと、2 つの軸の隔たり。
fn common(worm: &GearSpec, wheel: &GearSpec) -> (P3, f64) {
    let (dw, _, _) = frame(worm);
    let (n, _, _) = frame(wheel);
    let c = k::cross(dw, n);
    let c = if len(c) > 1e-12 {
        k::normalize(c)
    } else {
        frame(wheel).1
    };
    let gap = k::dot(k::sub(worm.axis.origin, wheel.axis.origin), c);
    if gap < 0.0 {
        (k::scale(c, -1.0), -gap)
    } else {
        (c, gap)
    }
}

/// ホイールの歯の幅の真ん中の、軸の点。
fn wheel_middle(wheel: &GearSpec) -> P3 {
    let (n, _, _) = frame(wheel);
    k::add(
        wheel.axis.origin,
        k::scale(n, wheel.face_width.unwrap_or(0.0) / 2.0),
    )
}

/// 歯の幅の始まりの端から真ん中までの、はすばのねじり(軸のまわりの角)。
fn wheel_twist(wheel: &GearSpec) -> f64 {
    hand_sign(wheel.hand) * wheel.face_width.unwrap_or(0.0) / 2.0 * wheel.helix_angle.tan()
        / wheel.pitch_radius
}

/// 理論の軸の間 a = d₁/2 + m z₂/2。
pub(super) fn theory(worm: &GearSpec, wheel: &GearSpec) -> f64 {
    worm.pitch_radius + wheel.pitch_radius
}

/// 今の軸の隔たりと理論の値の差。
pub(super) fn gap(worm: &GearSpec, wheel: &GearSpec) -> f64 {
    common(worm, wheel).1 - theory(worm, wheel)
}

/// ウォームとホイールがかみ合う組かを確かめ、注意を返す。
pub(super) fn check(worm: &GearSpec, wheel: &GearSpec) -> Result<Vec<String>, Problem> {
    let (dw, _, _) = frame(worm);
    let (n, _, _) = frame(wheel);
    let cos = k::dot(dw, n).abs();
    if cos > PARALLEL {
        return Err(found(format!(
            "ウォームとホイールの軸が直角ではありません(軸の間の角 {:.3} deg)。ウォームはホイールの軸に直角な平面に置いてください",
            cos.acos().to_degrees()
        )));
    }
    if (worm.module - wheel.module).abs() > SAME * worm.module.abs().max(1.0) {
        return Err(found(format!(
            "モジュールが違います({:.4} mm と {:.4} mm)。ウォームは軸方向、ホイールは軸に直角な断面のモジュールで比べます",
            worm.module, wheel.module
        )));
    }
    if (worm.pressure_angle - wheel.pressure_angle).abs() > SAME {
        return Err(found(format!(
            "圧力角が違います({:.3} deg と {:.3} deg)",
            worm.pressure_angle.to_degrees(),
            wheel.pressure_angle.to_degrees()
        )));
    }
    if worm.starts != wheel.starts {
        return Err(found(format!(
            "条数が違います(ウォームは {}、ホイールの相手の条数は {})",
            worm.starts, wheel.starts
        )));
    }
    if (worm.helix_angle - wheel.helix_angle).abs() > SAME {
        let d = |s: &GearSpec| s.module * s.starts as f64 / s.helix_angle.tan();
        return Err(found(format!(
            "ウォームのピッチ円の径が違います(ウォームは {:.4} mm、ホイールの相手の径は {:.4} mm)",
            d(worm),
            d(wheel)
        )));
    }
    if worm.hand != wheel.hand {
        return Err(found(format!(
            "ねじれの向きが合いません({} と {})。ウォームとホイールは同じ向きにしてください",
            hand_label(worm.hand),
            hand_label(wheel.hand)
        )));
    }
    let mut notes = Vec::new();
    if common(worm, wheel).1 < 1e-9 {
        notes.push("ウォームの軸がホイールの軸と交わっています".into());
    }
    let off = k::dot(k::sub(worm.axis.origin, wheel_middle(wheel)), n);
    if off.abs() > GAP {
        notes.push(format!(
            "ウォームの軸がホイールの歯の幅の真ん中から {off:+.4} mm ずれています"
        ));
    }
    Ok(notes)
}

/// 2 つ目を合わせる位置。`worm` は 1 つ目がウォームか(0)2 つ目か(1)。
pub(super) fn placement(worm_at: usize, a: &GearSpec, b: &GearSpec, keep: bool) -> Placement {
    let (worm, wheel) = if worm_at == 0 { (a, b) } else { (b, a) };
    let (u, dist) = common(worm, wheel);
    let shift = if keep {
        0.0
    } else {
        dist - theory(worm, wheel)
    };
    let mut worm = worm.clone();
    let mut wheel = wheel.clone();
    // 2 つ目を共通の垂線に沿って理論の軸の間へ動かす
    let origin = if worm_at == 0 {
        wheel.axis.origin = k::add(wheel.axis.origin, k::scale(u, shift));
        wheel.axis.origin
    } else {
        worm.axis.origin = k::sub(worm.axis.origin, k::scale(u, shift));
        worm.axis.origin
    };
    let (dw, _, _) = frame(&worm);
    let (n, _, _) = frame(&wheel);
    let h = hand_sign(worm.hand);
    let lead = PI * worm.module * worm.starts as f64;
    let p = PI * worm.module;
    let s = k::dot(dw, k::cross(n, u));
    let yp = k::dot(k::sub(wheel_middle(&wheel), worm.axis.origin), dw);
    let theta = angle_of(&worm, k::scale(u, -1.0));
    let psi = angle_of(&wheel, u);
    let r2 = wheel.pitch_radius;
    let z2 = wheel.teeth as f64;
    let phase = if worm_at == 0 {
        let c = h * lead * (theta - worm.phase) / TAU;
        let e = wrap_mid(yp - c, p);
        let space = psi - e * s / r2;
        wrap(space + PI / z2 - wheel_twist(&wheel), wheel.pitch_angle())
    } else {
        let tooth = wheel.phase + wheel_twist(&wheel);
        let ds = wrap_mid(tooth - PI / z2 - psi, wheel.pitch_angle());
        let want = yp + ds * r2 * s;
        wrap(theta - TAU * want / (h * lead), TAU / worm.starts as f64)
    };
    Placement { origin, phase }
}

/// 比と向き([`super::link_amounts`] と同じ形)。
pub(super) fn link_amounts(
    worm_at: usize,
    a: &GearSpec,
    b: &GearSpec,
    a_axis: P3,
    b_axis: P3,
    a_leads: bool,
) -> (f64, String, String) {
    let (worm, wheel, w_axis, n_axis) = if worm_at == 0 {
        (a, b, a_axis, b_axis)
    } else {
        (b, a, b_axis, a_axis)
    };
    let (u, _) = common(worm, wheel);
    let (dw, _, _) = frame(worm);
    let (n, _, _) = frame(wheel);
    let s = k::dot(dw, k::cross(n, u));
    let sign = -hand_sign(worm.hand) * s * k::dot(w_axis, dw) * k::dot(n_axis, n);
    let (z1, z2) = (worm.starts, wheel.teeth);
    let worm_leads = (worm_at == 0) == a_leads;
    let follow = if worm_leads {
        format!("360 deg * {z1} / {z2}")
    } else {
        format!("360 deg * {z2} / {z1}")
    };
    (sign, "360 deg".into(), follow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kmb_interchange::GearAxis;

    fn spec(kind: GearKind, teeth: u32, origin: P3, direction: P3, reference: P3) -> GearSpec {
        GearSpec {
            kind,
            form: Default::default(),
            module: 2.0,
            normal_module: false,
            pressure_angle: 20f64.to_radians(),
            teeth,
            profile_shift: 0.0,
            pitch_radius: if kind == GearKind::Worm {
                10.0
            } else {
                teeth as f64
            },
            axis: GearAxis {
                origin,
                direction,
                reference,
            },
            phase: 0.0,
            face_width: Some(8.0),
            helix_angle: 0.2f64.atan(),
            hand: Hand::Right,
            cone_angle: 0.0,
            chain_pitch: None,
            starts: 2,
            escapement: None,
            pin_diameter: None,
            mate_teeth: 0,
            shaft_angle: 0.0,
            mechanism: None,
        }
    }

    fn worm_and_wheel() -> (GearSpec, GearSpec) {
        (
            spec(
                GearKind::Worm,
                2,
                [-15.0, 34.0, 4.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
            ),
            spec(
                GearKind::WormWheel,
                24,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
            ),
        )
    }

    /// 確かめること: 合う組は注意なしで通り、軸の間は 34 mm。軸が平行・条数・ねじれの向き・径が
    /// 違えば理由つきの誤り。歯の幅の真ん中から外れたら注意。
    #[test]
    fn checks_axes_starts_hand_and_diameter() {
        let (w, h) = worm_and_wheel();
        assert_eq!(check(&w, &h).unwrap(), Vec::<String>::new());
        assert!(gap(&w, &h).abs() < 1e-12);
        let (found, _) = super::super::check(&h, &w).unwrap();
        assert_eq!(found, Pair::Worm { worm: 1 });
        let bad = |f: &dyn Fn(&mut GearSpec), word: &str| {
            let (mut w, h) = worm_and_wheel();
            f(&mut w);
            let e = check(&w, &h).unwrap_err();
            assert!(e.message.contains(word), "{}", e.message);
        };
        bad(&|w| w.axis.direction = [0.0, 0.0, 1.0], "直角");
        bad(&|w| w.starts = 1, "条数");
        bad(&|w| w.hand = Hand::Left, "向き");
        bad(&|w| w.helix_angle = 0.1, "径");
        let (mut w, h) = worm_and_wheel();
        w.axis.origin[2] = 5.0;
        assert!(check(&w, &h).unwrap()[0].contains("真ん中"));
    }

    /// 確かめること: 比はウォーム 1 回りでホイール 2/24 回り(ホイールが前なら 24/2)。どちらが前でも
    /// 向きの符号は同じ。
    #[test]
    fn the_ratio_is_starts_over_teeth() {
        let (w, h) = worm_and_wheel();
        let x = [1.0, 0.0, 0.0];
        let z = [0.0, 0.0, 1.0];
        let (s1, l1, f1) = link_amounts(0, &w, &h, x, z, true);
        assert_eq!((l1.as_str(), f1.as_str()), ("360 deg", "360 deg * 2 / 24"));
        let (s2, _, f2) = link_amounts(1, &h, &w, z, x, true);
        assert_eq!(f2, "360 deg * 24 / 2");
        assert_eq!(s1, s2);
        let (s3, _, _) = link_amounts(0, &w, &h, [-1.0, 0.0, 0.0], z, true);
        assert_eq!(s3, -s1);
    }
}
