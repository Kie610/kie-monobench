//! 確かめること: 軸の間と外の半径、溝の数と深さ、閉じた輪、止まりの位置で駆動車と当たらない、入力の拒否。

use super::*;
use crate::kinds::testkit::{apart, area, closed, points};

fn params(g: Geneva) -> Params {
    Params {
        geneva: Some(g),
        ..Params::default()
    }
}

#[test]
fn four_slots_with_a_20_mm_pin_radius_have_the_textbook_distances() {
    let d = Geneva::default().dimensions().unwrap();
    assert!((d.center_distance - 28.284).abs() < 1e-3);
    assert!((d.outer_radius - 20.0).abs() < 1e-9);
    assert!((d.slot_width - 5.2).abs() < 1e-12);
    assert!((d.slot_inner - (d.center_distance - 20.0 - 0.2)).abs() < 1e-12);
    assert!((d.lock_radius - 15.0).abs() < 1e-12);
}

#[test]
fn slots_are_counted_and_cut_to_the_pin_depth() {
    for slots in [3, 4, 6, 8] {
        let g = Geneva {
            slots,
            ..Geneva::default()
        };
        let d = g.dimensions().unwrap();
        let o = outline(&params(g)).unwrap();
        assert_eq!(o.edges.len(), 6 * slots as usize);
        assert!(closed(&o.edges, 1e-8));
        assert!(area(&points(&o.edges, 16)) > 0.0);
        let bottoms: Vec<_> = o
            .edges
            .iter()
            .filter(|e| e.name.ends_with(":bottom"))
            .collect();
        assert_eq!(bottoms.len(), slots as usize);
        // 溝の底の一番深い所は C − R − すき間 − 溝の幅の半分
        let deepest = points(&o.edges, 64)
            .iter()
            .map(|p| p[0].hypot(p[1]))
            .fold(f64::INFINITY, f64::min);
        assert!((deepest - (d.slot_inner - d.slot_width / 2.0)).abs() < 1e-3);
    }
}

#[test]
fn the_driver_at_rest_clears_the_wheel_and_its_pin_reaches_the_slot_path() {
    for slots in [3, 4, 6] {
        let g = Geneva {
            slots,
            ..Geneva::default()
        };
        let o = outline(&params(g)).unwrap();
        let mate = o.mate.unwrap();
        assert_eq!(mate.name, "driver");
        assert_eq!(mate.regions.len(), 2);
        assert!(closed(&mate.regions[0].outer.edges, 1e-8));
        for r in &mate.regions {
            assert!(apart(&o.edges, &r.outer.edges));
        }
        // 止める円板と凹みの間はすき間だけ
        let d = g.dimensions().unwrap();
        let gap = points(&mate.regions[0].outer.edges, 64)
            .iter()
            .flat_map(|p| {
                points(&o.edges, 32)
                    .into_iter()
                    .map(move |q| (p[0] - q[0]).hypot(p[1] - q[1]))
            })
            .fold(f64::INFINITY, f64::min);
        assert!(gap > 0.1 && gap < 0.25, "{gap}");
        // ピンが溝に入る所(溝の中心線の上、中心から √(C² − R²))は駆動車のピンの円の上にあり、
        // ピンの進む向きが溝の中心線にそろう(軸の間 = R / sin(π / n) の決まり)
        let a = std::f64::consts::PI / slots as f64;
        let r = (d.center_distance.powi(2) - g.drive_radius.powi(2)).sqrt();
        let pin = [r * a.cos(), r * a.sin()];
        let arm = [pin[0] - d.center_distance, pin[1]];
        assert!((arm[0].hypot(arm[1]) - g.drive_radius).abs() < 1e-9);
        assert!((arm[0] * pin[0] + arm[1] * pin[1]).abs() < 1e-9);
        // 入る所は外周の上(√(C² − R²) = R / tan(π / n))
        assert!((r - d.outer_radius).abs() < 1e-9);
    }
}

#[test]
fn bad_inputs_are_refused() {
    for g in [
        Geneva {
            slots: 2,
            ..Geneva::default()
        },
        Geneva {
            slots: 13,
            ..Geneva::default()
        },
        Geneva {
            pin_diameter: 0.0,
            ..Geneva::default()
        },
        Geneva {
            lock_radius: Some(19.0),
            ..Geneva::default()
        },
        Geneva {
            pin_diameter: 30.0,
            ..Geneva::default()
        },
    ] {
        assert!(outline(&params(g)).is_err(), "{g:?}");
    }
}
