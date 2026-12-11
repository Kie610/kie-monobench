//! ゼネバ車・カウントホイール・つめ車のボディ(kmb-cad-gear)の試験。確かめること: 車の体積が輪郭の
//! 面積 × 歯の幅、相手(駆動車・つめ)が別のボディになり、駆動車は腕の円板を 1 段ずらして重ねること、
//! 諸元に種類ごとの値が入ること。

use super::tests::{TestKernel, assert_ok, close, registry};
use kmb_core::{FeatureStatus, Payload, Profile, visible_bodies};
use kmb_interchange::{GearKind, GearSpec, Mechanism, Turn};
use kmb_samples::sample::DocBuilder;

fn area(p: &Profile) -> f64 {
    p.regions
        .iter()
        .map(|r| r.outer.signed_area() + r.holes.iter().map(|h| h.signed_area()).sum::<f64>())
        .sum()
}

/// 輪郭・車のボディ・相手のボディを作り、(車の輪郭, 相手の輪郭, 車の体積, 相手の体積, 諸元) を返す。
fn build(
    gear: kmb_cad_gear::Gear,
    mate: Option<&str>,
) -> (Profile, Option<Profile>, f64, Option<f64>, GearSpec) {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let g = b.feature(kmb_cad_gear::GEAR, "車", gear);
    let wheel = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "車のボディ",
        kmb_cad_gear::GearBody {
            width: "4 mm".into(),
            ..kmb_cad_gear::GearBody::new(g)
        },
    );
    let other = mate.map(|_| {
        b.feature(
            kmb_cad_gear::GEAR_BODY,
            "相手のボディ",
            kmb_cad_gear::GearBody {
                width: "4 mm".into(),
                part: kmb_cad_gear::body::Part::Mate,
                ..kmb_cad_gear::GearBody::new(g)
            },
        )
    });
    let mut doc = b.finish("車");
    let reg = registry();
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(g) else {
        unreachable!()
    };
    let profile = Profile::from_value(&outputs["profile"]).unwrap();
    let mate_profile = mate.map(|name| Profile::from_value(&outputs[name]).unwrap());
    let Some(FeatureStatus::Ok { outputs: wo, .. }) = report.feature(wheel) else {
        unreachable!()
    };
    let spec = GearSpec::from_value(&wo["gear"]).unwrap();
    let bodies = visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 1 + other.iter().count(), "{bodies:?}");
    let volume = |id| {
        let shape = bodies.iter().find(|(f, _)| *f == id).unwrap().1;
        k.mass(shape).unwrap().volume
    };
    (
        profile,
        mate_profile,
        volume(wheel),
        other.map(volume),
        spec,
    )
}

#[test]
fn a_geneva_wheel_and_its_driver_are_two_bodies_with_the_driver_arm_below() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!(
            "truck は同じ平面で接する形のブーリアンに失敗する(駆動車の腕の円板と止める円板・ピンの接する面)"
        );
    }
    let (wheel, driver, v, dv, spec) = build(
        kmb_cad_gear::Gear {
            kind: GearKind::Geneva,
            bore: Some("4 mm".into()),
            ..Default::default()
        },
        Some("driver"),
    );
    assert!(close(v, area(&wheel) * 4.0, 2e-3), "{v}");
    // 腕の円板(半径 = 駆動ピンの半径 + ピンの径 = 25 mm)を 1 段下に重ねる
    let arm = std::f64::consts::PI * 25.0f64.powi(2);
    let want = (area(&driver.unwrap()) + arm) * 4.0;
    assert!(close(dv.unwrap(), want, 2e-3), "{dv:?} vs {want}");
    let Some(Mechanism::Geneva {
        slots,
        center_distance,
        ..
    }) = spec.mechanism
    else {
        panic!("{spec:?}")
    };
    assert_eq!((slots, spec.teeth), (4, 4));
    assert!((center_distance - 20.0 * std::f64::consts::SQRT_2).abs() < 1e-9);
    assert_eq!(spec.face_width, Some(4.0));
}

#[test]
fn a_ratchet_and_its_pawl_are_two_bodies_and_a_count_wheel_is_one() {
    let (wheel, pawl, v, pv, spec) = build(
        kmb_cad_gear::Gear {
            kind: GearKind::Ratchet,
            teeth: "24".into(),
            locks: Turn::CounterClockwise,
            ..Default::default()
        },
        Some("pawl"),
    );
    assert!(close(v, area(&wheel) * 4.0, 2e-3), "{v}");
    assert!(
        close(pv.unwrap(), area(&pawl.unwrap()) * 4.0, 2e-3),
        "{pv:?}"
    );
    assert_eq!(
        spec.mechanism,
        Some(Mechanism::Ratchet {
            teeth: 24,
            locks: Turn::CounterClockwise
        })
    );
    let (wheel, _, v, _, spec) = build(
        kmb_cad_gear::Gear {
            kind: GearKind::CountWheel,
            counts: Some("1,2,3,4".into()),
            ..Default::default()
        },
        None,
    );
    assert!(close(v, area(&wheel) * 4.0, 2e-3), "{v}");
    let Some(Mechanism::CountWheel { counts, .. }) = spec.mechanism else {
        panic!("{spec:?}")
    };
    assert_eq!(counts, vec![1, 2, 3, 4]);
}
