//! 巻き掛け(kmb-cad-gear の `mech.belt@1`)の試験。確かめること: 2 つの鎖車に掛けた鎖が偶数の環で
//! ボディになり、環の数とずれが注意に出る。V ベルト・ロープ・十字掛けの平ベルトが経路に沿うスイープで
//! ボディになり、体積が断面の面積 × 経路の長さに近い。ピッチ円が同じ平面に無い車は誤り。

use super::tests::{TestKernel, assert_ok, close};
use kmb_cad_gear::mech::wrap::{BELT, Belt};
use kmb_core::{FeatureId, FeatureStatus, Payload, warnings_of};
use kmb_interchange::GearKind;
use kmb_interchange::gear::{BELT_DRIVE_OUTPUT, BeltDrive, BeltKind};
use kmb_samples::sample::DocBuilder;

/// 種類 `kind` の車を `x` に置いてボディにする。
fn wheel(b: &mut DocBuilder, kind: GearKind, x: f64, size: &str) -> FeatureId {
    let g = b.feature(
        kmb_cad_gear::GEAR,
        "車",
        kmb_cad_gear::Gear {
            kind,
            teeth: size.into(),
            pulley_diameter: Some(format!("{size} mm")),
            pulley_width: Some("20 mm".into()),
            rope_diameter: Some("8 mm".into()),
            x: format!("{x} mm"),
            ..Default::default()
        },
    );
    b.feature(
        kmb_cad_gear::GEAR_BODY,
        "車のボディ",
        kmb_cad_gear::GearBody {
            width: "8 mm".into(),
            ..kmb_cad_gear::GearBody::new(g)
        },
    )
}

fn registry() -> kmb_core::Registry {
    let mut reg = super::tests::registry();
    kmb_cad_gear::mech::register(&mut reg);
    reg
}

/// 巻き掛けのボディの体積(車のボディと合わせて 3 つのボディがある)。
fn belt_volume(doc: &mut kmb_core::Document, k: &TestKernel, id: FeatureId) -> f64 {
    let reg = registry();
    let report = doc.recompute(&reg, &**k);
    assert_ok(&report);
    let bodies = kmb_core::visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 3, "{bodies:?}");
    k.mass(bodies.iter().find(|b| b.0 == id).unwrap().1)
        .unwrap()
        .volume
}

fn drive(doc: &mut kmb_core::Document, k: &TestKernel, id: FeatureId) -> (BeltDrive, Vec<String>) {
    let reg = registry();
    let report = doc.recompute(&reg, &**k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
        panic!("巻き掛け")
    };
    (
        BeltDrive::from_value(&outputs[BELT_DRIVE_OUTPUT]).unwrap(),
        warnings_of(outputs),
    )
}

#[test]
fn a_chain_on_two_sprockets_has_an_even_link_count_and_a_body() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は 30 個の環を合わせるブーリアンに 2 分を超える");
    }
    let mut b = DocBuilder::new();
    let a = wheel(&mut b, GearKind::Sprocket, 0.0, "12");
    let c = wheel(&mut b, GearKind::Sprocket, 90.0, "18");
    let belt = b.feature(
        BELT,
        "鎖",
        Belt {
            wheels: vec![a, c],
            ..Default::default()
        },
    );
    let mut doc = b.finish("鎖");
    let (d, notes) = drive(&mut doc, &k, belt);
    assert_eq!(d.kind, BeltKind::Chain);
    assert_eq!(d.links % 2, 0);
    assert!((d.links as f64 * 12.7 - d.length).abs() <= 12.7);
    assert!(
        notes.iter().any(|n| n.contains("環に合う軸の間")),
        "{notes:?}"
    );
    assert!(d.wheels.iter().all(|w| w.forward));
    assert!(belt_volume(&mut doc, &k, belt) > 0.0);
}

#[test]
fn belts_and_ropes_are_swept_along_the_path() {
    let k = TestKernel::new();
    if k.is_truck() {
        let mut b = DocBuilder::new();
        let a = wheel(&mut b, GearKind::RopeSheave, 0.0, "80");
        let c = wheel(&mut b, GearKind::RopeSheave, 150.0, "50");
        let belt = b.feature(
            BELT,
            "ロープ",
            Belt {
                wheels: vec![a, c],
                ..Default::default()
            },
        );
        let mut doc = b.finish("ロープ");
        let report = doc.recompute(&registry(), &*k);
        let Some(FeatureStatus::Error { message }) = report.feature(belt) else {
            panic!("対応していない誤りになるはず")
        };
        assert!(message.contains("対応していません"), "{message}");
        kmb_contract::skip!("truck はスイープに対応していない(対応していない誤りだけ確かめる)");
    }
    for (kind, crossed) in [
        (GearKind::VPulley, false),
        (GearKind::RopeSheave, false),
        (GearKind::FlatPulley, true),
    ] {
        let mut b = DocBuilder::new();
        let a = wheel(&mut b, kind, 0.0, "80");
        let c = wheel(&mut b, kind, 150.0, "50");
        let belt = b.feature(
            BELT,
            "ベルト",
            Belt {
                wheels: vec![a, c],
                crossed,
                belt_width: Some("12 mm".into()),
                rope_diameter: Some("8 mm".into()),
                ..Default::default()
            },
        );
        let mut doc = b.finish("ベルト");
        let (d, _) = drive(&mut doc, &k, belt);
        assert_eq!(d.crossed, crossed);
        assert_eq!(d.wheels[1].forward, !crossed, "{kind:?}");
        let want = kmb_cad_gear::mech::wrap::two_wheel_length(150.0, 40.0, 25.0, crossed);
        assert!((d.length - want).abs() < 1e-6);
        let v = belt_volume(&mut doc, &k, belt);
        let area = match kind {
            GearKind::RopeSheave => std::f64::consts::PI * 16.0,
            GearKind::FlatPulley => 12.0 * 3.0,
            _ => {
                let s = kmb_cad_gear::mech::wrap::v_size(kmb_cad_gear::VSection::A, 50.0);
                let kmb_cad_gear::mech::wrap::SectionSize::V {
                    top,
                    bottom,
                    height,
                    ..
                } = s
                else {
                    unreachable!()
                };
                (top + bottom) / 2.0 * height
            }
        };
        // 断面の重心は経路から外れるので、体積は面積 × 経路の長さから少しずれる
        assert!(close(v, area * want, 0.1), "{kind:?} {v} {}", area * want);
    }
}

#[test]
fn wheels_whose_pitch_circles_are_not_on_one_plane_are_errors() {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let a = wheel(&mut b, GearKind::FlatPulley, 0.0, "80");
    let g = b.feature(
        kmb_cad_gear::GEAR,
        "車",
        kmb_cad_gear::Gear {
            kind: GearKind::FlatPulley,
            pulley_diameter: Some("50 mm".into()),
            x: "150 mm".into(),
            ..Default::default()
        },
    );
    let c = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "車のボディ",
        kmb_cad_gear::GearBody::new(g),
    );
    let belt = b.feature(
        BELT,
        "ベルト",
        Belt {
            wheels: vec![a, c],
            ..Default::default()
        },
    );
    let mut doc = b.finish("ずれ");
    let report = doc.recompute(&registry(), &*k);
    let Some(FeatureStatus::Error { message }) = report.feature(belt) else {
        panic!("誤りになるはず")
    };
    assert!(message.contains("同じ平面"), "{message}");
}

#[test]
fn a_chain_with_separate_links_gives_each_link_its_own_body() {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let a = wheel(&mut b, GearKind::Sprocket, 0.0, "12");
    let c = wheel(&mut b, GearKind::Sprocket, 70.0, "12");
    let belt = b.feature(
        BELT,
        "鎖",
        Belt {
            wheels: vec![a, c],
            separate: true,
            ..Default::default()
        },
    );
    let links: Vec<FeatureId> = (2..=3)
        .map(|index| {
            b.feature(
                kmb_cad_gear::mech::wrap::BELT_LINK,
                "鎖の環",
                kmb_cad_gear::mech::wrap::BeltLink { of: belt, index },
            )
        })
        .collect();
    let mut doc = b.finish("環");
    let (d, _) = drive(&mut doc, &k, belt);
    let reg = registry();
    let report = doc.recompute(&reg, &*k);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(belt) else {
        unreachable!()
    };
    let last = kmb_cad_gear::mech::wrap::link_slot(d.links as usize);
    assert!(outputs.contains_key(&last), "{last}");
    let bodies = kmb_core::visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 5);
    // 内の環(1 つ目)と外の環(2 つ目)はどちらも中身のあるボディ
    for id in [belt, links[0], links[1]] {
        let h = bodies.iter().find(|b| b.0 == id).unwrap().1;
        assert!(k.mass(h).unwrap().volume > 0.0, "{id}");
    }
}
