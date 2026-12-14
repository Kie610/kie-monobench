//! 確かめること: 歯数と外径、押す面の傾き、閉じた輪、つめの先が歯先円の上、止まりの位置でつめと
//! つめ車が当たらない、止める向きで写る、入力の拒否。

use super::*;
use crate::kinds::testkit::{apart, area, closed, points};

fn params(r: Ratchet) -> Params {
    Params {
        teeth: r.teeth,
        ratchet: Some(r),
        ..Params::default()
    }
}

#[test]
fn teeth_and_tip_circle_follow_the_inputs() {
    for teeth in [12, 20, 30] {
        let r = Ratchet {
            teeth,
            ..Ratchet::default()
        };
        let o = outline(&params(r)).unwrap();
        assert_eq!(o.edges.len(), 3 * teeth as usize);
        assert!(closed(&o.edges, 1e-8));
        assert!(area(&points(&o.edges, 16)) > 0.0);
        let far = points(&o.edges, 16)
            .iter()
            .map(|p| p[0].hypot(p[1]))
            .fold(0.0, f64::max);
        assert!((far - 25.0).abs() < 1e-9);
    }
}

#[test]
fn the_face_leans_by_the_face_angle() {
    for deg in [0.0, 10.0, 20.0] {
        let r = Ratchet {
            face_angle: f64::to_radians(deg),
            ..Ratchet::default()
        };
        let t = tooth(&r).unwrap();
        let along = [
            t.face_tip[0] - t.face_root[0],
            t.face_tip[1] - t.face_root[1],
        ];
        let lean = (-along[1]).atan2(along[0]).to_degrees();
        assert!((lean - deg).abs() < 1e-9, "{lean}");
        assert!((t.face_tip[0].hypot(t.face_tip[1]) - 25.0).abs() < 1e-9);
    }
}

#[test]
fn the_pawl_tip_sits_on_the_tip_circle_without_cutting_the_wheel() {
    for (teeth, locks) in [
        (12, Turn::Clockwise),
        (20, Turn::Clockwise),
        (30, Turn::CounterClockwise),
    ] {
        let r = Ratchet {
            teeth,
            locks,
            ..Ratchet::default()
        };
        let tip = pawl_tip(&r).unwrap();
        assert!((tip[0].hypot(tip[1]) - 25.0).abs() < 1e-9);
        let o = outline(&params(r)).unwrap();
        let pawl = &o.mate.unwrap().regions[0];
        assert!(closed(&pawl.outer.edges, 1e-8));
        assert!(area(&points(&pawl.outer.edges, 16)) > 0.0);
        assert!(apart(&o.edges, &pawl.outer.edges));
        // 先の端は押す面に沿う(つめの先の中心が先の端の線の上)
        let end = pawl
            .outer
            .edges
            .iter()
            .find(|e| e.name == "pawl:tip")
            .unwrap();
        let (a, b) = (end.from_point(), end.to_point());
        let cross = (b[0] - a[0]) * (tip[1] - a[1]) - (b[1] - a[1]) * (tip[0] - a[0]);
        assert!(cross.abs() < 1e-9);
        // 反時計回りを止める形は写した形
        assert_eq!(tip[1] < 0.0, locks == Turn::Clockwise);
    }
}

#[test]
fn a_pivot_override_moves_the_pawl_and_a_bad_one_is_refused() {
    let base = Ratchet::default();
    let tip = pawl_tip(&base).unwrap();
    let r = Ratchet {
        pawl: Pawl {
            pivot_angle: Some(f64::to_radians(-30.0)),
            pivot_distance: Some(35.0),
            ..Pawl::default()
        },
        ..base
    };
    let o = outline(&params(r)).unwrap();
    let pawl = &o.mate.unwrap().regions[0];
    let kmb_core::Segment::Circle { center, .. } = pawl.holes[0].edges[0].segment else {
        panic!("支点の穴は円")
    };
    assert!((center[0].hypot(center[1]) - 35.0).abs() < 1e-9);
    assert!((center[1].atan2(center[0]).to_degrees() + 30.0).abs() < 1e-9);
    assert!(apart(&o.edges, &pawl.outer.edges));
    let _ = tip;
    let inside = Ratchet {
        pawl: Pawl {
            pivot_distance: Some(20.0),
            ..Pawl::default()
        },
        ..base
    };
    assert!(outline(&params(inside)).is_err());
}

#[test]
fn bad_inputs_are_refused() {
    for r in [
        Ratchet {
            teeth: 2,
            ..Ratchet::default()
        },
        Ratchet {
            height: 30.0,
            ..Ratchet::default()
        },
        Ratchet {
            face_angle: f64::to_radians(50.0),
            ..Ratchet::default()
        },
        Ratchet {
            pawl: Pawl {
                hole: Some(5.0),
                ..Pawl::default()
            },
            ..Ratchet::default()
        },
    ] {
        assert!(outline(&params(r)).is_err(), "{r:?}");
    }
}
