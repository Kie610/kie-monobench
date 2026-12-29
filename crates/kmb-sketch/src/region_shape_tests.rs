//! 確かめること: 接する円弧・長穴・1 点で接する穴・重なる輪・線の多い輪郭が、閉じた領域として拾える。
//! ほぼ同じ線を 2 度描いても大きい方の領域が残り、触れ合う穴に挟まれた所は塗られたまま残る。
//! 外形の縁に内側から接する穴は抜け、円とほぼ重なる円弧は細い領域を作らない。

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

fn rect(id: u32, [x0, y0, x1, y1]: [f64; 4]) -> Vec<(EntityId, Segment)> {
    let p = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    (0..4)
        .map(|i| line(id + i as u32, p[i], p[(i + 1) % 4]))
        .collect()
}

/// 既定の輪郭の面積と、いちばん大きい選べる領域の面積。
fn picked(segs: &[(EntityId, Segment)]) -> (f64, f64) {
    let (profile, faces) = regions_of_segments(segs, Plane::XY);
    let all = profile.regions.iter().map(area).sum();
    let largest = faces.faces.iter().map(|f| area(&f.region));
    (all, largest.fold(0.0, f64::max))
}

/// 点 `p` が既定の輪郭で塗られるか。
fn painted(segs: &[(EntityId, Segment)], p: P2) -> bool {
    let (profile, _) = regions_of_segments(segs, Plane::XY);
    profile.regions.iter().any(|r| region_contains(r, p))
}

#[test]
fn an_outline_drawn_nearly_twice_keeps_the_large_region() {
    // 頂点をまとめる距離(1e-5)の手前と先、点を同じとみなす距離(1e-6)の手前と先
    for g in [3e-7, 9e-7, 2e-6, 5e-6, 7.5e-6, 9e-6, 1.2e-5, 5e-5, 1e-3] {
        let base = rect(1, [0.0, 0.0, 40.0, 20.0]);
        let top = |a: P2, b: P2| vec![line(9, a, b)];
        let mut cases = vec![
            ("外に平行", top([0.0, 20.0 + g], [40.0, 20.0 + g])),
            ("中に平行", top([0.0, 20.0 - g], [40.0, 20.0 - g])),
            ("片端だけ外", top([0.0, 20.0], [40.0, 20.0 + g])),
            ("片端だけ中", top([0.0, 20.0], [40.0, 20.0 - g])),
            ("斜めに交わる", top([0.0, 20.0 + g], [40.0, 20.0 - g])),
            ("両端が短い", top([g, 20.0 - g], [40.0 - g, 20.0 - g])),
            ("一部だけ", top([10.0, 20.0 + g], [30.0, 20.0 - g])),
            ("ずれた全体", rect(11, [g, g, 40.0 + g, 20.0 + g])),
            ("少し小さい全体", rect(11, [g, g, 40.0 - g, 20.0 - g])),
        ];
        for (what, more) in &mut cases {
            let mut segs = base.clone();
            segs.append(more);
            let (all, largest) = picked(&segs);
            // 隙間の面積は、周の長さ 120 mm × 隙間まで
            for got in [all, largest] {
                assert!(
                    (got - 800.0).abs() < 121.0 * g + 1e-9,
                    "{what} 隙間 {g:e}: 既定 {all}、いちばん大きい領域 {largest}"
                );
            }
        }
    }
}

#[test]
fn a_circle_drawn_nearly_twice_is_one_disc_or_one_hole() {
    for g in [3e-7, 2e-6, 9e-6, 1.2e-5, 1e-3] {
        for (what, second) in [
            ("横にずれた", circle(12, [g, 0.0], 5.0)),
            ("少し大きい", circle(12, [0.0, 0.0], 5.0 + g)),
        ] {
            let twice = [circle(11, [0.0, 0.0], 5.0), second];
            assert!(painted(&twice, [0.0, 0.0]), "{what} 円 {g:e}");
            let mut plate = rect(1, [-20.0, -20.0, 20.0, 20.0]);
            plate.extend(twice);
            assert!(!painted(&plate, [0.0, 0.0]), "{what} 穴 {g:e}");
            assert!(painted(&plate, [10.0, 0.0]), "{what} 板 {g:e}");
            // 2 度描いた穴の中の島は塗る
            plate.push(circle(13, [0.0, 0.0], 2.0));
            assert!(painted(&plate, [0.0, 0.0]), "{what} 島 {g:e}");
        }
    }
    // 近似の許容差より厚い輪は、描いたとおりの輪
    let ring = [
        circle(11, [0.0, 0.0], 5.0),
        circle(12, [0.0, 0.0], 5.0 + 3.0 * crate::ARC_TOLERANCE),
    ];
    assert!(!painted(&ring, [0.0, 0.0]));
}

/// 半径 5 の円を `n` 個、隣どうしの中心を `10 + e` 離して輪に並べた物。
fn ring_of_circles(n: usize, e: f64) -> Vec<(EntityId, Segment)> {
    let far = (5.0 + e / 2.0) / (PI / n as f64).sin();
    (0..n)
        .map(|i| {
            let a = TAU * (i as f64 + 0.5) / n as f64;
            circle(11 + i as u32, [far * a.cos(), far * a.sin()], 5.0)
        })
        .collect()
}

#[test]
fn the_part_of_a_plate_between_touching_holes_stays() {
    for n in [3, 4, 6] {
        // ちょうど触れる・丸めの分だけ離れる・ほんの少し重なる・はっきり重なる
        for e in [0.0, 1e-7, -1e-7, -1e-3, -0.5] {
            let what = format!("{n} 個 隔たり {e:e}");
            let holes = ring_of_circles(n, e);
            let mut plate = rect(1, [-30.0, -30.0, 30.0, 30.0]);
            plate.extend(holes.clone());
            assert!(painted(&plate, [0.0, 0.0]), "{what}: 挟まれた所");
            for h in &holes {
                let Segment::Circle { center, .. } = h.1 else {
                    panic!()
                };
                assert!(!painted(&plate, center), "{what}: 穴 {center:?}");
                // 円が重なる所も穴のまま
                let next = holes.iter().find(|o| o.0.0 == h.0.0 + 1);
                if let Some((_, Segment::Circle { center: d, .. })) = next
                    && e < -0.1
                {
                    let mid = [(center[0] + d[0]) / 2.0, (center[1] + d[1]) / 2.0];
                    assert!(!painted(&plate, mid), "{what}: 重なり {mid:?}");
                }
            }
            // 挟まれた所に描いた穴は抜ける
            plate.push(circle(31, [0.0, 0.0], 0.3));
            assert!(!painted(&plate, [0.0, 0.0]), "{what}: 中の穴");
        }
    }
}

#[test]
fn the_part_between_square_holes_touching_at_corners_stays() {
    let mut plate = rect(1, [-30.0, -30.0, 30.0, 30.0]);
    let holes = [
        [-15.0, -5.0, -5.0, 5.0],
        [5.0, -5.0, 15.0, 5.0],
        [-5.0, -15.0, 5.0, -5.0],
        [-5.0, 5.0, 5.0, 15.0],
    ];
    for (i, b) in holes.into_iter().enumerate() {
        plate.extend(rect(11 + 4 * i as u32, b));
    }
    assert!(painted(&plate, [0.0, 0.0]));
    for b in holes {
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        assert!(!painted(&plate, c), "{c:?}");
    }
    near(picked(&plate).0, 3200.0);
}

#[test]
fn a_hole_crossed_by_its_own_lines_is_not_taken_for_a_gap_between_holes() {
    // 5 本の線で描いた星形の穴: 真ん中の五角形も穴の中
    let tip = |k: usize| {
        let a = TAU * (0.25 + 2.0 * k as f64 / 5.0);
        [10.0 * a.cos(), 10.0 * a.sin()]
    };
    let mut plate = rect(1, [-30.0, -30.0, 30.0, 30.0]);
    plate.extend((0..5).map(|k| line(11 + k as u32, tip(k), tip((k + 1) % 5))));
    assert!(!painted(&plate, [0.0, 0.0]));
    // 仕切りの線で 2 つに分けた四角い穴は、どちらも穴のまま
    let mut plate = rect(1, [-30.0, -30.0, 30.0, 30.0]);
    plate.extend(rect(11, [-10.0, -5.0, 10.0, 5.0]));
    plate.push(line(20, [0.0, -5.0], [0.0, 5.0]));
    assert!(!painted(&plate, [-5.0, 0.0]) && !painted(&plate, [5.0, 0.0]));
}

#[test]
fn a_hole_touching_the_rim_from_inside_is_not_filled() {
    let frame = || rect(1, [0.0, 0.0, 40.0, 20.0]);
    let with = |more: Vec<(EntityId, Segment)>| [frame(), more].concat();
    let hole = with(vec![circle(11, [20.0, 15.0], 5.0)]);
    assert!(!painted(&hole, [20.0, 15.0]) && painted(&hole, [5.0, 5.0]));
    near(picked(&hole).0, 800.0 - 25.0 * PI);
    // 穴の中の島は、穴の縁に接していても離れていても塗る
    for y in [15.0, 17.0] {
        let island = with(vec![
            circle(11, [20.0, 15.0], 5.0),
            circle(12, [20.0, y - 1.0], 2.0),
        ]);
        assert!(painted(&island, [20.0, y - 1.0]), "島 {y}");
        assert!(!painted(&island, [16.5, 15.0]), "島のまわり {y}");
    }
    let corner = [[20.0, 20.0], [15.0, 15.0], [20.0, 10.0], [25.0, 15.0]];
    let square = (0..4).map(|i| line(11 + i as u32, corner[i], corner[(i + 1) % 4]));
    near(picked(&with(square.collect())).0, 750.0);
    // どの向きで接しても抜ける
    for i in 0..48 {
        let a = TAU * f64::from(i) / 48.0 + 0.01;
        let c = [15.0 * a.cos(), 15.0 * a.sin()];
        let disc = [circle(1, [0.0, 0.0], 20.0), circle(2, c, 5.0)];
        assert!(!painted(&disc, c), "向き {a}");
        near(picked(&disc).0, 375.0 * PI);
    }
}

#[test]
fn shapes_that_only_touch_from_outside_stay_filled() {
    let two = [
        rect(1, [0.0, 0.0, 10.0, 10.0]),
        rect(11, [10.0, 10.0, 20.0, 20.0]),
    ];
    near(picked(&two.concat()).0, 200.0);
    let discs = [circle(1, [0.0, 0.0], 5.0), circle(2, [10.0, 0.0], 5.0)];
    near(picked(&discs).0, 50.0 * PI);
    // 縁を共有する四角は仕切られた 2 つの領域で、どちらも塗る
    let shared = [
        rect(1, [0.0, 0.0, 40.0, 20.0]),
        rect(11, [15.0, 10.0, 25.0, 20.0]),
    ];
    near(picked(&shared.concat()).0, 800.0);
}

#[test]
fn an_arc_nearly_on_a_circle_makes_no_thin_region() {
    let closed = |id: u32, c: P2, r: f64| {
        let at = |t: f64| [c[0] + r * t.cos(), c[1] + r * t.sin()];
        [arc(id, c, r, 0.2, 2.5), line(id + 1, at(2.5), at(0.2))]
    };
    for g in [1e-6, 1e-5, 1.3e-5, 1e-4, 1e-3] {
        for (what, more, faces) in [
            ("円弧だけ", vec![arc(2, [0.0, 0.0], 10.0 - g, 0.2, 1.8)], 1),
            ("小さい D 形", closed(2, [0.0, 0.0], 10.0 - g).to_vec(), 2),
            ("大きい D 形", closed(2, [0.0, 0.0], 10.0 + g).to_vec(), 2),
            (
                "ずれた D 形",
                closed(2, [g / 2.0, -g / 2.0], 10.0).to_vec(),
                2,
            ),
        ] {
            let segs = [vec![circle(1, [0.0, 0.0], 10.0)], more].concat();
            let a = Arrangement::new(&segs);
            assert_eq!(a.faces.len(), faces, "{what} {g:e}");
            assert!(a.faces.iter().all(|f| f.filled), "{what} {g:e}");
            near(picked(&segs).0, 100.0 * PI);
        }
    }
    // 近似の許容差より離れた物は、描いたとおりの薄い壁
    let wall = [
        vec![circle(1, [0.0, 0.0], 10.0)],
        closed(2, [0.0, 0.0], 9.95).to_vec(),
    ];
    assert!(!painted(&wall.concat(), [0.0, 9.0]));
}
