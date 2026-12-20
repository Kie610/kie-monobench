//! スプラインが円弧に接して角で終わる輪郭と、細い隙間・小さな段のある輪郭が、割れずに 1 つの閉じた
//! 領域として拾えるかの試験(docs/機能/ の「スプラインと円弧の輪郭」「細い隙間のある輪郭」)。

use super::*;
use crate::curve::Shape;
use crate::{ConstraintKind, Spot, solve};

fn solved(s: &Sketch) -> Solution {
    let sol = solve(s, &HashMap::new()).expect("解ける");
    assert!(sol.max_residual < 1e-7, "{sol:?}");
    sol
}

/// 輪の面積。小さな円弧の近似の区間も弦で近づけないよう、1 周 4096 に細かく分けて測る。
fn loop_area(l: &ProfileLoop) -> f64 {
    let pts: Vec<P2> = l.edges.iter().flat_map(|e| e.polyline(4096)).collect();
    polygon_area(&pts).abs()
}

/// 領域の面積(外周から穴を引く)。
fn area(r: &Region) -> f64 {
    loop_area(&r.outer) - r.holes.iter().map(loop_area).sum::<f64>()
}

/// 輪郭が 1 つの領域で、選べる領域も 1 つ、使われない線と閉じない端が無いことを確かめ、その領域を返す。
fn one_region(s: &Sketch, sol: &Solution) -> Region {
    let plane = Plane::XY;
    let (profile, unused) = profile_of(s, sol, plane);
    assert!(unused.is_empty(), "使われない線: {unused:?}");
    assert!(open_ends_of(s, sol).is_empty(), "閉じない端");
    assert_eq!(profile.regions.len(), 1, "{:?}", profile.regions);
    let faces = faces_of(s, sol, plane);
    assert_eq!(
        faces.faces.len(),
        1,
        "選べる領域が割れた: {:?}",
        faces.faces
    );
    // 接する所で余分に割れていれば、とても短い辺ができる
    for e in &faces.faces[0].region.outer.edges {
        let len = segment_length(&e.segment);
        assert!(len > 1e-4, "短い辺 {} ({len} mm)", e.name);
    }
    faces.faces.into_iter().next().unwrap().region
}

/// 曲線を細かくたどった点の並び(向きは `from` から `to`)。
fn sampled(shape: &Shape, from: P2) -> Vec<P2> {
    let (lo, hi) = shape.domain();
    let mut pts: Vec<P2> = (0..=400)
        .map(|i| shape.at(lo + (hi - lo) * i as f64 / 400.0))
        .collect();
    if dist(pts[pts.len() - 1], from) < dist(pts[0], from) {
        pts.reverse();
    }
    pts
}

/// 直線 A→B、B から C への円弧(中心 (40, 10)、半径 10)、C で円弧に接して D で角になるスプライン、
/// 直線 D→A の輪郭。`via` はスプラインの途中の通る点、`g2` なら C で曲率もそろえる。
fn spline_after_arc(via: &[P2], g2: bool) -> (Sketch, Solution, f64) {
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(40.0, 0.0);
    let center = s.add_point(40.0, 10.0);
    let c = s.add_point(50.0, 10.0);
    let d = s.add_point(0.0, 30.0);
    s.add_line(a, b);
    let arc = s.add_arc(center, b, c);
    let mut pts: Vec<Spot> = vec![(Some(c), [50.0, 10.0])];
    pts.extend(via.iter().map(|p| (None, *p)));
    pts.push((Some(d), [0.0, 30.0]));
    let spline = s.add_spline(&pts, false, false).unwrap();
    s.add_line(d, a);
    s.add_constraint(ConstraintKind::TangentCurve { a: arc, b: spline });
    if g2 {
        s.add_constraint(ConstraintKind::Curvature { a: arc, b: spline });
    }
    let sol = solved(&s);
    // 本当の曲線を細かくたどった面積
    let p = |id| sol.points[&id];
    let mut outline = vec![p(a)];
    outline.extend(sampled(&s.solved_shape(&sol, arc).unwrap(), p(b)));
    outline.extend(sampled(&s.solved_shape(&sol, spline).unwrap(), p(c)));
    let expected = polygon_area(&outline).abs();
    (s, sol, expected)
}

#[test]
fn a_spline_leaving_an_arc_tangentially_and_ending_at_a_corner_is_one_region() {
    // 円弧から外へふくらんで角で終わる
    let (s, sol, expected) = spline_after_arc(&[[48.0, 25.0], [25.0, 32.0]], false);
    let r = one_region(&s, &sol);
    assert!(
        (area(&r) - expected).abs() < 0.3,
        "{} と {expected}",
        area(&r)
    );
}

#[test]
fn a_spline_continuing_the_arc_curve_and_ending_at_a_corner_is_one_region() {
    // 円弧と同じ向きに曲がり続け(接する円がほとんど重なる)、角で終わる
    let (s, sol, expected) = spline_after_arc(&[[48.66, 15.0], [45.0, 18.66], [30.0, 26.0]], false);
    let r = one_region(&s, &sol);
    assert!(
        (area(&r) - expected).abs() < 0.3,
        "{} と {expected}",
        area(&r)
    );
    // 曲率までそろえても同じ
    let (s, sol, expected) = spline_after_arc(&[[48.66, 15.0], [45.0, 18.66], [30.0, 26.0]], true);
    let r = one_region(&s, &sol);
    assert!(
        (area(&r) - expected).abs() < 0.3,
        "{} と {expected}",
        area(&r)
    );
}

#[test]
fn a_spline_curving_tighter_or_wider_than_the_arc_is_one_region() {
    // 円弧より強く曲がる(接する円が内側)・弱く曲がる(外側)・S 字に曲がり返す
    for via in [
        &[[48.0, 15.0], [44.0, 18.0], [30.0, 24.0]][..],
        &[[49.9, 20.0], [45.0, 28.0]][..],
        &[[49.0, 18.0], [45.0, 22.0], [42.0, 28.0], [20.0, 29.0]][..],
    ] {
        for g2 in [false, true] {
            let (s, sol, expected) = spline_after_arc(via, g2);
            let r = one_region(&s, &sol);
            assert!(
                (area(&r) - expected).abs() < 0.3,
                "{via:?} {g2}: {} と {expected}",
                area(&r)
            );
        }
    }
}

/// 角の並び `pts` の閉じた折れ線を線分で描いた区間。
fn polygon(first_id: u32, pts: &[P2]) -> Vec<(EntityId, Segment)> {
    (0..pts.len())
        .map(|i| {
            (
                EntityId(first_id + i as u32),
                Segment::Line {
                    a: pts[i],
                    b: pts[(i + 1) % pts.len()],
                },
            )
        })
        .collect()
}

/// 塗る領域の面積(大きい順)。閉じない端と使われない線が無いことも確かめる。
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
    assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a} と {b} が違う");
}

#[test]
fn a_thin_slot_from_the_edge_keeps_one_region_with_the_slot_cut_out() {
    // 40×20 の板の上の縁から、幅 w・深さ 10 の溝
    for w in [0.1, 0.01, 0.001] {
        let (x0, x1) = (20.0 - w / 2.0, 20.0 + w / 2.0);
        let v = filled_areas(&polygon(
            1,
            &[
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, 20.0],
                [x1, 20.0],
                [x1, 10.0],
                [x0, 10.0],
                [x0, 20.0],
                [0.0, 20.0],
            ],
        ));
        assert_eq!(v.len(), 1, "幅 {w}: {v:?}");
        near(v[0], 800.0 - w * 10.0);
    }
}

#[test]
fn two_plates_a_thin_gap_apart_stay_two_regions() {
    for w in [0.1, 0.001] {
        let mut segs = polygon(1, &[[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]]);
        let x = 20.0 + w;
        segs.extend(polygon(
            5,
            &[[x, 0.0], [x + 20.0, 0.0], [x + 20.0, 10.0], [x, 10.0]],
        ));
        let v = filled_areas(&segs);
        assert_eq!(v.len(), 2, "隙間 {w}: {v:?}");
        near(v[0], 200.0);
        near(v[1], 200.0);
    }
}

#[test]
fn a_small_step_on_an_edge_stays_in_the_outline() {
    // 上の縁の途中に高さ h の段
    for h in [0.1, 0.001] {
        let v = filled_areas(&polygon(
            1,
            &[
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, 20.0 + h],
                [20.0, 20.0 + h],
                [20.0, 20.0],
                [0.0, 20.0],
            ],
        ));
        assert_eq!(v.len(), 1, "段 {h}: {v:?}");
        near(v[0], 800.0 + 20.0 * h);
    }
}

#[test]
fn a_hole_a_thin_wall_from_the_edge_stays_a_hole() {
    // 縁から 0.1 の肉を残した円の穴
    let mut segs = polygon(1, &[[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]]);
    segs.push((
        EntityId(5),
        Segment::Circle {
            center: [10.0, 10.0],
            radius: 9.9,
        },
    ));
    let v = filled_areas(&segs);
    assert_eq!(v.len(), 1, "{v:?}");
    let hole = std::f64::consts::PI * 9.9 * 9.9;
    assert!((v[0] - (800.0 - hole)).abs() < hole * 1e-5, "{}", v[0]);
}

#[test]
fn a_thin_slot_with_a_round_end_drawn_in_a_sketch_is_one_region() {
    // スケッチに描いた、幅 0.1 の溝(底は半円)のある板
    let mut s = Sketch::default();
    let w = 0.1;
    let p = |s: &mut Sketch, x: f64, y: f64| s.add_point(x, y);
    let a = p(&mut s, 0.0, 0.0);
    let b = p(&mut s, 40.0, 0.0);
    let c = p(&mut s, 40.0, 20.0);
    let d = p(&mut s, 20.0 + w / 2.0, 20.0);
    let e = p(&mut s, 20.0 + w / 2.0, 10.0);
    let center = p(&mut s, 20.0, 10.0);
    let f = p(&mut s, 20.0 - w / 2.0, 10.0);
    let g = p(&mut s, 20.0 - w / 2.0, 20.0);
    let h = p(&mut s, 0.0, 20.0);
    for (u, v) in [(a, b), (b, c), (c, d), (d, e), (f, g), (g, h), (h, a)] {
        s.add_line(u, v);
    }
    // 底の半円(右の端から下を回って左の端へ)
    s.add_arc(center, f, e);
    let sol = solved(&s);
    let r = one_region(&s, &sol);
    let slot = w * 10.0 + std::f64::consts::PI * (w / 2.0) * (w / 2.0) / 2.0;
    assert!((area(&r) - (800.0 - slot)).abs() < 1e-4, "{}", area(&r));
}
