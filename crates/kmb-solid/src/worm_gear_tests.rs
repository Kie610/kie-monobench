//! ウォームとウォームホイールのボディ(kmb-cad-gear)の試験。確かめること: 2 条のウォームのボディが
//! 作れ、体積が長さの間の歯底の円柱と外径の円柱の間に入ること。ウォームホイールは、のどで切った分だけ
//! はすば歯車より体積が小さく、諸元の進み角がウォームと同じこと。truck では
//! らせんの掃引に対応していない誤りになる。

use super::tests::{TestKernel, registry};
use kmb_core::{FeatureStatus, Payload, visible_bodies};
use kmb_interchange::{GearKind, GearSpec};
use kmb_samples::sample::DocBuilder;
use std::f64::consts::PI;

fn worm_doc(starts: &str) -> (kmb_core::Document, kmb_core::FeatureId, kmb_core::FeatureId) {
    let mut b = DocBuilder::new();
    let worm = b.feature(
        kmb_cad_gear::GEAR,
        "ウォーム",
        kmb_cad_gear::Gear {
            kind: GearKind::Worm,
            module: "2 mm".into(),
            starts: Some(starts.into()),
            worm_diameter: Some("20 mm".into()),
            worm_length: Some("24 mm".into()),
            ..Default::default()
        },
    );
    let body = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "ウォームのボディ",
        kmb_cad_gear::GearBody::new(worm),
    );
    (b.finish("ウォーム"), worm, body)
}

#[test]
fn a_two_start_worm_body_lies_between_the_root_and_tip_cylinders() {
    let k = TestKernel::new();
    let (mut doc, _, body) = worm_doc("2");
    let reg = registry();
    let report = doc.recompute(&reg, &*k);
    if k.is_truck() {
        assert!(matches!(
            report.feature(body),
            Some(FeatureStatus::Error { .. })
        ));
        kmb_contract::skip!("truck はらせんの掃引に対応していない");
    }
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(body) else {
        panic!("{:?}", report.feature(body));
    };
    let spec = GearSpec::from_value(&outputs["gear"]).unwrap();
    assert_eq!((spec.kind, spec.starts, spec.teeth), (GearKind::Worm, 2, 2));
    assert_eq!(spec.face_width, Some(24.0));
    assert!((spec.helix_angle - 0.2f64.atan()).abs() < 1e-12);
    let shape = visible_bodies(doc.data(), &reg, &report)[0].1;
    let v = k.volume(shape).unwrap();
    let (root, tip) = (PI * 7.5f64.powi(2) * 24.0, PI * 12.0f64.powi(2) * 24.0);
    // 歯は歯溝とほぼ同じ量なので、歯底と歯先の円柱の間の真ん中あたり。長さの外へはみ出た歯を
    // 切っていなければ歯の量が倍近くになる(切った端の面の外形の箱は元の曲面で測るので使わない)
    assert!(v > root && v < tip, "{root} < {v} < {tip}");
    let teeth = (v - root) / (tip - root);
    assert!((0.35..0.65).contains(&teeth), "歯の割合 {teeth}");
}

#[test]
fn a_worm_wheel_is_cut_down_to_the_throat_in_the_middle() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円環のブーリアンを確かめない(ホイールは SMLib で作る)");
    }
    let mut b = DocBuilder::new();
    let wheel = b.feature(
        kmb_cad_gear::GEAR,
        "ホイール",
        kmb_cad_gear::Gear {
            kind: GearKind::WormWheel,
            module: "2 mm".into(),
            teeth: "24".into(),
            starts: Some("2".into()),
            worm_diameter: Some("20 mm".into()),
            ..Default::default()
        },
    );
    let body = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "ホイールのボディ",
        kmb_cad_gear::GearBody {
            width: "8 mm".into(),
            ..kmb_cad_gear::GearBody::new(wheel)
        },
    );
    let mut doc = b.finish("ホイール");
    let reg = registry();
    let report = doc.recompute(&reg, &*k);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(body) else {
        panic!("{:?}", report.feature(body));
    };
    let spec = GearSpec::from_value(&outputs["gear"]).unwrap();
    assert!((spec.helix_angle - 0.2f64.atan()).abs() < 1e-12);
    assert!(!spec.normal_module);
    assert_eq!((spec.teeth, spec.starts), (24, 2));
    let shape = visible_bodies(doc.data(), &reg, &report)[0].1;
    // のどで切った分だけ、はすば歯車(輪郭の面積 × 歯の幅)より小さい
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(wheel) else {
        unreachable!()
    };
    let profile = kmb_core::Profile::from_value(&outputs["profile"]).unwrap();
    let full = profile.regions[0].outer.signed_area() * 8.0;
    let v = k.volume(shape).unwrap();
    let root = PI * 21.5f64.powi(2) * 8.0;
    assert!(v > root && v < full - 1.0, "{root} < {v} < {full}");
}
