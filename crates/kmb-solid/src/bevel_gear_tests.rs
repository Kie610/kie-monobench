//! かさ歯車のボディ(kmb-cad-gear)の試験。確かめること: 外端の断面を頂点へ縮めてつないだ体積が錐台の
//! 体積(外端の面積 × 頂点までの高さ / 3 × (1 − k³))で、ボスの円柱が足されること、諸元に円錐の角と
//! 相手の歯数が入ること。truck ではロフトに対応していない誤りになること。

use super::tests::{TestKernel, assert_ok, close, final_mass, registry};
use kmb_core::{FeatureStatus, Payload, Profile};
use kmb_samples::sample::DocBuilder;

fn area(p: &Profile) -> f64 {
    p.regions
        .iter()
        .map(|r| {
            r.outer.signed_area().abs() - r.holes.iter().map(|h| h.signed_area().abs()).sum::<f64>()
        })
        .sum()
}

#[test]
fn a_bevel_gear_body_is_a_frustum_toward_the_apex_with_a_boss() {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let g = b.feature(
        kmb_cad_gear::GEAR,
        "かさ歯車",
        kmb_cad_gear::Gear {
            kind: kmb_interchange::GearKind::Bevel,
            module: "2 mm".into(),
            teeth: "20".into(),
            mate_teeth: Some("20".into()),
            boss_diameter: Some("20 mm".into()),
            ..Default::default()
        },
    );
    let e = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "かさ歯車のボディ",
        kmb_cad_gear::GearBody {
            width: "8 mm".into(),
            boss: Some("4 mm".into()),
            ..kmb_cad_gear::GearBody::new(g)
        },
    );
    let mut doc = b.finish("かさ歯車");
    let reg = registry();
    let report = doc.recompute(&reg, &*k);
    if k.is_truck() {
        // truck はロフトを作れないので、ボディは「対応していない」誤りで止まる
        let status = format!("{:?}", report.feature(e));
        assert!(status.contains("対応していません"), "{status}");
        kmb_contract::skip!("truck はロフトに対応していない");
    }
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(g) else {
        unreachable!()
    };
    let a = area(&Profile::from_value(&outputs["profile"]).unwrap());
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(e) else {
        unreachable!()
    };
    let spec = kmb_interchange::GearSpec::from_value(&outputs["gear"]).unwrap();
    assert!((spec.cone_angle - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
    assert_eq!(
        (spec.teeth, spec.mate_teeth, spec.face_width),
        (20, 20, Some(8.0))
    );
    // R = 40 / √2 ≈ 28.28 なので 8 mm は R/3 以下で注意は出ない
    assert!(!format!("{outputs:?}").contains("1/3"));
    let distance = spec.cone_distance();
    let height = distance * spec.cone_angle.cos();
    let kk = (distance - 8.0) / distance;
    let frustum = a * height / 3.0 * (1.0 - kk.powi(3));
    let boss = std::f64::consts::PI * 100.0 * 4.0;
    let m = final_mass(&mut doc, &k);
    assert!(
        close(m.volume, frustum + boss, 5e-3),
        "{} vs {}",
        m.volume,
        frustum + boss
    );
    // 外端から頂点の向き(+Z)へ b cos δ、ボスは逆の向きへ 4 mm
    assert!((m.min[2] + 4.0).abs() < 1e-3, "{:?}", m.min);
    assert!((m.max[2] - 8.0 * spec.cone_angle.cos()).abs() < 1e-3);
}
