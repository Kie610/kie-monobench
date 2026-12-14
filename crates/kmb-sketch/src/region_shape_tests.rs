//! 接する円弧・長穴・1 点で接する穴・重なる輪・線の多い輪郭が、閉じた領域として拾えるかの試験。

use super::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn line(id: u32, a: P2, b: P2) -> (EntityId, Segment) {
    (EntityId(id), Segment::Line { a, b })
}

fn arc(id: u32, center: P2, radius: f64, start: f64, end: f64) -> (EntityId, Segment) {
    (
        EntityId(id),
        Segment::Arc {
            center,
            radius,
            start,
            end,
        },
    )
}

fn circle(id: u32, center: P2, radius: f64) -> (EntityId, Segment) {
    (EntityId(id), Segment::Circle { center, radius })
}

/// 領域の面積(外周から穴を引く)。
fn area(r: &Region) -> f64 {
    r.outer.signed_area().abs() - r.holes.iter().map(|h| h.signed_area().abs()).sum::<f64>()
}

/// 端の残らない並べ。塗る領域の面積を大きい順に返す。
fn filled_areas(segs: &[(EntityId, Segment)]) -> Vec<f64> {
    let a = Arrangement::new(segs);
    assert!(a.open_ends.is_empty(), "閉じない端: {:?}", a.open_ends);
    assert!(a.unused.is_empty(), "使われない線: {:?}", a.unused);
    let mut v: Vec<f64> = a
        .faces
        .iter()
        .filter(|f| f.filled)
        .map(|f| area(&f.region))
        .collect();
    v.sort_by(|a, b| b.total_cmp(a));
    v
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < b.abs() * 2e-3 + 1e-6, "{a} と {b} が違う");
}

#[test]
fn a_ring_whose_inner_circle_is_drawn_twice_keeps_its_area() {
    let ring = filled_areas(&[
        circle(1, [0.0, 0.0], 10.0),
        circle(2, [0.0, 0.0], 5.0),
        circle(3, [0.0, 0.0], 5.0),
    ]);
    assert_eq!(ring.len(), 1);
    near(ring[0], PI * (100.0 - 25.0));
}

#[test]
fn a_line_with_a_tangent_arc_closes_the_outline() {
    // 直線から接して出る円弧で閉じた D 形
    let d = filled_areas(&[
        line(1, [0.0, 0.0], [10.0, 0.0]),
        arc(2, [10.0, 5.0], 5.0, -FRAC_PI_2, FRAC_PI_2),
        line(3, [10.0, 10.0], [0.0, 10.0]),
        line(4, [0.0, 10.0], [0.0, 0.0]),
    ]);
    assert_eq!(d.len(), 1);
    near(d[0], 100.0 + PI * 25.0 / 2.0);
}

#[test]
fn a_slot_with_round_ends_closes() {
    let slot = filled_areas(&[
        line(1, [0.0, 0.0], [20.0, 0.0]),
        arc(2, [20.0, 5.0], 5.0, -FRAC_PI_2, FRAC_PI_2),
        line(3, [20.0, 10.0], [0.0, 10.0]),
        arc(4, [0.0, 5.0], 5.0, FRAC_PI_2, 3.0 * FRAC_PI_2),
    ]);
    assert_eq!(slot.len(), 1);
    near(slot[0], 200.0 + PI * 25.0);
}

#[test]
fn two_tangent_arcs_meeting_in_an_s_close_the_outline() {
    // 上辺を、向きの逆な 2 本の接する円弧(S 字)にした四角。膨らみとへこみが打ち消して 200
    let s = filled_areas(&[
        line(1, [0.0, 0.0], [20.0, 0.0]),
        line(2, [20.0, 0.0], [20.0, 10.0]),
        arc(3, [15.0, 10.0], 5.0, 0.0, PI),
        arc(4, [5.0, 10.0], 5.0, PI, TAU),
        line(5, [0.0, 10.0], [0.0, 0.0]),
    ]);
    assert_eq!(s.len(), 1);
    near(s[0], 200.0);
}

#[test]
fn two_holes_touching_at_one_point_are_both_cut_out() {
    let plate = filled_areas(&[
        line(1, [0.0, 0.0], [30.0, 0.0]),
        line(2, [30.0, 0.0], [30.0, 20.0]),
        line(3, [30.0, 20.0], [0.0, 20.0]),
        line(4, [0.0, 20.0], [0.0, 0.0]),
        circle(5, [10.0, 10.0], 5.0),
        circle(6, [20.0, 10.0], 5.0),
    ]);
    assert_eq!(plate.len(), 1, "{plate:?}");
    near(plate[0], 600.0 - 2.0 * PI * 25.0);
    // 2 つの円も 1 つずつ選べる
    let faces = Arrangement::new(&[
        line(1, [0.0, 0.0], [30.0, 0.0]),
        line(2, [30.0, 0.0], [30.0, 20.0]),
        line(3, [30.0, 20.0], [0.0, 20.0]),
        line(4, [0.0, 20.0], [0.0, 0.0]),
        circle(5, [10.0, 10.0], 5.0),
        circle(6, [20.0, 10.0], 5.0),
    ])
    .faces;
    assert_eq!(faces.len(), 3);
}

#[test]
fn an_island_inside_overlapping_rings_is_not_filled() {
    // 重なる 2 つの輪(外の円と内の円の組を 2 つ)。内の円どうしが重なる所は輪 2 つの内側で、
    // 塗らない(切り取りで残る)。外の円の重なりは合わせて 1 つの領域にする。
    let segs = [
        circle(1, [0.0, 0.0], 10.0),
        circle(2, [0.0, 0.0], 6.0),
        circle(3, [4.0, 0.0], 10.0),
        circle(4, [4.0, 0.0], 6.0),
    ];
    let a = Arrangement::new(&segs);
    // 両方の内の円の中の点は塗らない
    let probe = [2.0, 0.0];
    for f in &a.faces {
        if region_contains(&f.region, probe) {
            assert!(!f.filled, "輪の内側の島 {} が塗られた", f.key);
        }
    }
    // 輪の肉(片方だけ・両方の重なり)は塗る
    for p in [[-8.0, 0.0], [12.0, 0.0], [5.0, 8.0]] {
        assert!(
            a.faces
                .iter()
                .any(|f| f.filled && region_contains(&f.region, p)),
            "輪の肉 {p:?} が塗られない"
        );
    }
    let (profile, _) = regions_of_segments(&segs, Plane::XY);
    assert!(
        profile.regions.iter().all(|r| !region_contains(r, probe)),
        "既定の輪郭が島を含む"
    );
}

#[test]
fn an_outline_of_hundreds_of_lines_is_found_quickly() {
    // 筆記体の文字の輪郭のような、600 本の短い線で閉じた波形の輪
    let n = 600;
    let pts: Vec<P2> = (0..n)
        .map(|k| {
            let t = TAU * k as f64 / n as f64;
            let r = 20.0 + 3.0 * (12.0 * t).sin();
            [r * t.cos(), r * t.sin()]
        })
        .collect();
    let segs: Vec<_> = (0..n)
        .map(|k| line(k as u32 + 1, pts[k], pts[(k + 1) % n]))
        .collect();
    let start = std::time::Instant::now();
    let filled = filled_areas(&segs);
    let took = start.elapsed();
    assert_eq!(filled.len(), 1);
    near(filled[0], polygon_area(&pts));
    assert!(took.as_secs_f64() < 5.0, "{took:?} かかった");
}

fn plate_with_tangent_holes() -> Vec<(EntityId, Segment)> {
    vec![
        line(1, [0.0, 0.0], [30.0, 0.0]),
        line(2, [30.0, 0.0], [30.0, 20.0]),
        line(3, [30.0, 20.0], [0.0, 20.0]),
        line(4, [0.0, 20.0], [0.0, 0.0]),
        circle(5, [10.0, 10.0], 5.0),
        circle(6, [20.0, 10.0], 5.0),
    ]
}

#[test]
fn choosing_the_plate_around_two_touching_holes_is_accepted() {
    let (_, faces) = regions_of_segments(&plate_with_tangent_holes(), Plane::XY);
    let plate = faces
        .faces
        .iter()
        .find(|f| f.key.contains("e1"))
        .expect("板の領域");
    let p = faces
        .profile(std::slice::from_ref(&plate.key))
        .expect("板を選べる");
    assert_eq!(p.regions.len(), 1);
    near(area(&p.regions[0]), 600.0 - 2.0 * PI * 25.0);
}

#[test]
fn choosing_the_same_region_twice_is_the_same_as_once() {
    let (_, faces) = regions_of_segments(&plate_with_tangent_holes(), Plane::XY);
    for f in &faces.faces {
        let once = faces.profile(std::slice::from_ref(&f.key));
        let twice = faces.profile(&[f.key.clone(), f.key.clone()]);
        assert_eq!(twice, once, "{}", f.key);
    }
}
