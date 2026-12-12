//! 確かめること: ピン車の層(円板・ピン・円板)、ピンの位置、入力の誤り、相手がピン車のサイクロイドの
//! 歯車とピン車が 3 つの角度で干渉しないこと。

use super::*;
use crate::kinds::testkit;
use crate::tooth::{P2, cycloid::Mate, rotate};

fn params(z: u32) -> Params {
    Params {
        module: 2.0,
        teeth: z,
        ..Params::default()
    }
}

#[test]
fn the_body_is_two_discs_and_the_pins_between_them() {
    let p = params(8);
    let (profile, layers) = stacked(&p).unwrap();
    assert_eq!(profile.holes.len(), 8);
    assert_eq!(layers.len(), 3);
    let d = Lantern::defaults(2.0, 8);
    assert!((d.pin_diameter - 0.9 * PI).abs() < 1e-12);
    assert!((d.disc_diameter - (16.0 + 0.9 * PI + 4.0)).abs() < 1e-12);
    let top = 2.0 * d.disc_thickness + d.pin_length;
    assert_eq!((layers[0].from, layers[2].to), (0.0, top));
    // ピンの両端は円板の中(同じ平面で接しない)
    assert!(layers[1].from > 0.0 && layers[1].from < layers[0].to);
    assert!(layers[1].to < top && layers[1].to > layers[2].from);
    assert_eq!(layers[1].profile.regions.len(), 8);
    let first = &layers[1].profile.regions[0].outer.edges[0];
    assert_eq!(first.name, "pin0");
    assert!(
        matches!(first.segment, Segment::Circle { center, .. } if (center[0] - 8.0).abs() < 1e-12 && center[1].abs() < 1e-12)
    );
}

#[test]
fn pins_that_touch_or_a_small_disc_are_errors() {
    let thick = Params {
        lantern: Some(Lantern {
            pin_diameter: 7.0,
            ..Lantern::defaults(2.0, 8)
        }),
        ..params(8)
    };
    assert!(outline(&thick).is_err());
    let small = Params {
        lantern: Some(Lantern {
            disc_diameter: 16.0,
            ..Lantern::defaults(2.0, 8)
        }),
        ..params(8)
    };
    assert!(outline(&small).is_err());
}

/// 点 `q` から輪の区間までのいちばん近い隔たり。
fn gap(edges: &[ProfileEdge], q: P2) -> f64 {
    edges
        .iter()
        .map(|e| e.segment.distance(q))
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_cycloid_wheel_and_its_pin_wheel_do_not_interfere() {
    let (m, z, zp) = (2.0, 30u32, 8u32);
    let pin = default_pin(m);
    let wheel = super::super::outline(
        kmb_interchange::GearKind::External,
        &Params {
            module: m,
            teeth: z,
            cycloid: Some(Mate {
                mate_teeth: zp,
                pin_diameter: Some(pin),
            }),
            ..Params::default()
        },
    )
    .unwrap();
    let (r, big) = (m * z as f64 / 2.0, m * zp as f64 / 2.0);
    let step = 2.0 * PI / z as f64;
    let tol = crate::tooth::tolerance(m) + 1e-6;
    for k in [0.0, 0.35, 0.7] {
        // 歯車を反時計回りに θ、ピン車を逆に θ z / zp 回す。θ = 0 で歯溝とピンがかみ合う点にある
        let theta = k * step;
        let edges: Vec<ProfileEdge> = wheel
            .edges
            .iter()
            .map(|e| rotate(e, step / 2.0 + theta))
            .collect();
        let poly = testkit::points(&edges, 64);
        for j in 0..zp {
            let a = PI + 2.0 * PI * j as f64 / zp as f64 - theta * z as f64 / zp as f64;
            let c = [r + big + big * a.cos(), big * a.sin()];
            assert!(!testkit::inside(&poly, c), "{k} ピン {j} の中心が歯の中");
            let d = gap(&edges, c);
            assert!(d >= pin / 2.0 - tol, "{k} ピン {j}: {d}");
        }
    }
}
