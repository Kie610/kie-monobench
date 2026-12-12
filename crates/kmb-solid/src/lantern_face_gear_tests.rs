//! ピン車とフェース歯車のボディ(kmb-cad-gear)の試験。確かめること: ピン車は 2 枚の円板と円板の間の
//! ピンの体積、フェース歯車は円板と面の上の歯の体積で、諸元の歯の幅が層の高さになること。truck では
//! ピン車のブーリアンが失敗して止まること。

use super::tests::{TestKernel, assert_ok, close, final_mass, registry};
use kmb_core::{FeatureStatus, Payload};
use kmb_samples::sample::DocBuilder;
use std::f64::consts::PI;

fn body_of(gear: kmb_cad_gear::Gear, name: &str) -> (kmb_core::Document, kmb_core::FeatureId) {
    let mut b = DocBuilder::new();
    let g = b.feature(kmb_cad_gear::GEAR, name, gear);
    let e = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "ボディ",
        kmb_cad_gear::GearBody::new(g),
    );
    (b.finish(name), e)
}

#[test]
fn a_pin_wheel_body_is_two_discs_and_the_pins_between() {
    let k = TestKernel::new();
    let (mut doc, e) = body_of(
        kmb_cad_gear::Gear {
            kind: kmb_interchange::GearKind::PinWheel,
            module: "2 mm".into(),
            teeth: "8".into(),
            pin_diameter: Some("2 mm".into()),
            disc_diameter: Some("24 mm".into()),
            disc_thickness: Some("3 mm".into()),
            pin_length: Some("10 mm".into()),
            ..Default::default()
        },
        "ピン車",
    );
    let report = doc.recompute(&registry(), &*k);
    if k.is_truck() {
        // truck は円板に差し込んだピンの円柱とのブーリアンに失敗する(止まって理由を出すことだけ確かめる)
        let status = format!("{:?}", report.feature(e));
        assert!(status.contains("ブーリアンに失敗"), "{status}");
        kmb_contract::skip!("truck は円板に差し込んだピンの円柱とのブーリアンに失敗する");
    }
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(e) else {
        unreachable!()
    };
    let spec = kmb_interchange::GearSpec::from_value(&outputs["gear"]).unwrap();
    assert_eq!((spec.teeth, spec.face_width), (8, Some(16.0)));
    assert_eq!(spec.pin_diameter, Some(2.0));
    let want = 2.0 * PI * 144.0 * 3.0 + 8.0 * PI * 1.0 * 10.0;
    let m = final_mass(&mut doc, &k);
    assert!(close(m.volume, want, 2e-3), "{} vs {want}", m.volume);
}

#[test]
fn a_face_gear_body_is_a_disc_and_the_teeth_on_its_face() {
    let k = TestKernel::new();
    let (mut doc, e) = body_of(
        kmb_cad_gear::Gear {
            kind: kmb_interchange::GearKind::Face,
            module: "1 mm".into(),
            teeth: "24".into(),
            ..Default::default()
        },
        "フェース歯車",
    );
    let report = doc.recompute(&registry(), &*k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(e) else {
        unreachable!()
    };
    let spec = kmb_interchange::GearSpec::from_value(&outputs["gear"]).unwrap();
    // 既定: 円板の厚さ 2、歯の高さ 2.5、歯の長さ 2、円板の径 = 24 + 2 + 2
    assert_eq!(spec.face_width, Some(4.5));
    let w = kmb_cad_gear::kinds::face::TOOTH_SHARE * PI / 24.0;
    let (ri, ro) = (11.0f64, 13.0f64);
    // 台形の面積: 外と内の 2 つの三角形(中心から)の差
    let tooth = (ro * ro - ri * ri) * w.sin() * w.cos();
    let want = PI * 14.0 * 14.0 * 2.0 + 24.0 * tooth * 2.5;
    let m = final_mass(&mut doc, &k);
    assert!(close(m.volume, want, 2e-3), "{} vs {want}", m.volume);
}
