//! 確かめること: 角の丸めの半径・2 本の線の角度の寸法を変えても、先に描いた線が動かない。
use crate::*;
use std::collections::HashMap;

use ConstraintKind as K;

fn values_of(s: &Sketch) -> HashMap<ConstraintId, f64> {
    dimension_values(s, &|_| None).unwrap()
}

/// 寸法 `id` を `value` にして解く。残差が残れば落とす。
fn solved(s: &Sketch, id: ConstraintId, value: &str) -> Solution {
    let mut s = s.clone();
    let c = s.constraints.iter_mut().find(|c| c.id == id).unwrap();
    *c.kind.value_mut().unwrap() = value.into();
    let sol = solve(&s, &values_of(&s)).unwrap();
    assert!(sol.max_residual < 1e-6, "{value}: {}", sol.max_residual);
    sol
}

fn at(s: &Sketch, p: EntityId) -> [f64; 2] {
    match s.entity(p) {
        Some(Entity::Point { x, y, .. }) => [*x, *y],
        _ => panic!("{p} は点ではない"),
    }
}

fn gap(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 点 `p` から直線 `a`-`b` までの距離。
fn off(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs() / gap(a, b)
}

fn arc_radius(s: &Sketch, sol: &Solution, arc: EntityId) -> f64 {
    let Some(Entity::Arc { center, start, .. }) = s.entity(arc) else {
        panic!("円弧")
    };
    gap(sol.points[center], sol.points[start])
}

/// 線分 `line` の両端(スケッチの順)。
fn ends(s: &Sketch, line: EntityId) -> [EntityId; 2] {
    let (a, b) = s.entity(line).unwrap().ends().unwrap();
    [a, b]
}

/// 線分 `line` が元の直線の上に残り、`near` でない端が動かないこと。`near` だけが線の上を動く。
fn stays(s: &Sketch, sol: &Solution, line: EntityId, near: &[EntityId], what: &str) {
    let e = ends(s, line);
    let was = e.map(|p| at(s, p));
    for (i, p) in e.into_iter().enumerate() {
        let now = sol.points[&p];
        let moved = if near.contains(&p) {
            off(now, was[0], was[1])
        } else {
            gap(now, was[i])
        };
        assert!(
            moved < 1e-6,
            "{what}: {line} の端 {p} が {moved} mm ずれた({:?} → {now:?})",
            was[i]
        );
    }
}

/// 斜めの 2 本の線の角を半径 3 mm で丸めた形。拘束は丸めの物だけ。
struct Corner {
    s: Sketch,
    lines: [EntityId; 2],
    contacts: [EntityId; 2],
    radius: ConstraintId,
}

fn radius_of(s: &Sketch, arc: EntityId) -> ConstraintId {
    s.constraints
        .iter()
        .find(|c| matches!(c.kind, K::Radius { circle, .. } if circle == arc))
        .unwrap()
        .id
}

fn corner() -> Corner {
    let mut s = Sketch::default();
    let p = [[2.0, 1.0], [32.0, 6.0], [24.0, 31.0]].map(|q| s.add_point(q[0], q[1]));
    let lines = [s.add_line(p[0], p[1]), s.add_line(p[1], p[2])];
    let arc = s.fillet_corner(p[1], 3.0, "3 mm").expect("丸められる");
    let (a, b) = s.entity(arc).unwrap().ends().unwrap();
    let radius = radius_of(&s, arc);
    Corner {
        s,
        lines,
        contacts: [a, b],
        radius,
    }
}

#[test]
fn changing_a_fillet_radius_only_slides_the_contacts() {
    let c = corner();
    // 22 mm は、短い方の線を使い切る(約 22.7 mm)手前
    for v in ["1 mm", "2.9 mm", "8 mm", "15 mm", "22 mm"] {
        let sol = solved(&c.s, c.radius, v);
        for l in c.lines {
            stays(&c.s, &sol, l, &c.contacts, v);
        }
    }
}

#[test]
fn a_radius_the_lines_cannot_hold_is_still_solved() {
    // 線の長さに収まらない半径でも、線を動かして解く(誤りにしない)
    let c = corner();
    solved(&c.s, c.radius, "40 mm");
}

#[test]
fn a_constrained_neighbour_keeps_the_other_line_too() {
    for which in 0..2 {
        let mut s = Sketch::default();
        // 1 本目か 2 本目が水平。もう 1 本は斜め
        let q = if which == 0 {
            [[0.0, 0.0], [30.0, 0.0], [20.0, 25.0]]
        } else {
            [[5.0, 25.0], [0.0, 0.0], [30.0, 0.0]]
        };
        let p = q.map(|q| s.add_point(q[0], q[1]));
        let lines = [s.add_line(p[0], p[1]), s.add_line(p[1], p[2])];
        s.add_constraint(K::Horizontal { line: lines[which] });
        let arc = s.fillet_corner(p[1], 3.0, "3 mm").expect("丸められる");
        let (a, b) = s.entity(arc).unwrap().ends().unwrap();
        let radius = radius_of(&s, arc);
        for v in ["1 mm", "8 mm"] {
            let sol = solved(&s, radius, v);
            for l in lines {
                stays(&s, &sol, l, &[a, b], &format!("水平 {which}・{v}"));
            }
        }
    }
}

/// 拘束の無い四角の 4 つの角を半径 3 mm で丸めた形。`equal` なら丸めを「等しい」で結び、寸法は
/// 1 つ目だけに残す。
fn rounded_quad(equal: bool) -> (Sketch, Vec<EntityId>, Vec<EntityId>, Vec<EntityId>) {
    let mut s = Sketch::default();
    let p = [[0.0, 0.0], [40.0, 3.0], [37.0, 28.0], [-4.0, 25.0]].map(|q| s.add_point(q[0], q[1]));
    let lines: Vec<_> = (0..4).map(|i| s.add_line(p[i], p[(i + 1) % 4])).collect();
    let arcs: Vec<_> = p
        .iter()
        .map(|q| s.fillet_corner(*q, 3.0, "3 mm").expect("丸められる"))
        .collect();
    if equal {
        for a in &arcs[1..] {
            let id = radius_of(&s, *a);
            s.constraints.retain(|c| c.id != id);
            s.add_constraint(K::Equal { a: arcs[0], b: *a });
        }
    }
    let contacts = arcs
        .iter()
        .flat_map(|a| {
            let (a, b) = s.entity(*a).unwrap().ends().unwrap();
            [a, b]
        })
        .collect();
    (s, lines, arcs, contacts)
}

#[test]
fn one_round_of_four_leaves_the_other_corners_alone() {
    let (s, lines, arcs, contacts) = rounded_quad(false);
    let radius = radius_of(&s, arcs[1]);
    let sol = solved(&s, radius, "8 mm");
    for l in lines {
        stays(&s, &sol, l, &contacts, "1 つだけ");
    }
    for a in [arcs[0], arcs[2], arcs[3]] {
        let (p, q) = s.entity(a).unwrap().ends().unwrap();
        for p in [p, q] {
            let moved = gap(sol.points[&p], at(&s, p));
            assert!(moved < 1e-6, "ほかの丸めの端が {moved} mm ずれた");
        }
    }
}

#[test]
fn equal_rounds_change_together_without_moving_the_outline() {
    let (s, lines, arcs, contacts) = rounded_quad(true);
    let radius = radius_of(&s, arcs[0]);
    for v in ["1 mm", "8 mm"] {
        let sol = solved(&s, radius, v);
        for l in &lines {
            stays(&s, &sol, *l, &contacts, v);
        }
    }
}

#[test]
fn a_round_between_a_line_and_an_arc_keeps_both() {
    // 円弧(中心 (0, 0)、半径 20)の終点から右へ延びる線との角
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let a = s.add_point(0.0, -20.0);
    let b = s.add_point(20.0, 0.0);
    let far = s.add_point(50.0, 4.0);
    let big = s.add_arc(c, a, b);
    let line = s.add_line(b, far);
    let arc = s.fillet_corner(b, 2.0, "2 mm").expect("丸められる");
    let (p, q) = s.entity(arc).unwrap().ends().unwrap();
    let radius = radius_of(&s, arc);
    for v in ["1 mm", "5 mm"] {
        let sol = solved(&s, radius, v);
        stays(&s, &sol, line, &[p, q], v);
        assert!(gap(sol.points[&c], [0.0, 0.0]) < 1e-6, "{v}: 弧の中心");
        assert!(gap(sol.points[&a], [0.0, -20.0]) < 1e-6, "{v}: 弧の端");
        assert!(
            (arc_radius(&s, &sol, big) - 20.0).abs() < 1e-6,
            "{v}: 弧の半径"
        );
    }
}

#[test]
fn the_width_of_a_slot_still_opens_around_its_first_center() {
    // 平行な 2 本の線をつなぐ半円は角の丸めではない。先に作った中心を据え、線が両側へ離れる
    let mut s = Sketch::default();
    let made = s
        .add_slot((None, [0.0, 0.0]), (None, [30.0, 0.0]), 5.0)
        .unwrap();
    let arcs: Vec<EntityId> = made
        .iter()
        .copied()
        .filter(|id| matches!(s.entity(*id), Some(Entity::Arc { .. })))
        .collect();
    let id = s.add_constraint(K::Radius {
        circle: arcs[0],
        value: "5 mm".into(),
    });
    let Some(Entity::Arc { center, .. }) = s.entity(arcs[0]) else {
        panic!()
    };
    let center = *center;
    let sol = solved(&s, id, "8 mm");
    assert!(gap(sol.points[&center], at(&s, center)) < 1e-4);
    assert!((arc_radius(&s, &sol, arcs[1]) - 8.0).abs() < 1e-6);
}

/// 頂点 (3, 2) を共有する 2 本の線と、45 度の角度の寸法。
fn angled(first: f64) -> (Sketch, [EntityId; 2], EntityId, ConstraintId) {
    let mut s = Sketch::default();
    let v = s.add_point(3.0, 2.0);
    let dir = |deg: f64, l: f64| {
        let r = deg.to_radians();
        [3.0 + l * r.cos(), 2.0 + l * r.sin()]
    };
    let (a, b) = (dir(first, 30.0), dir(first + 45.0, 20.0));
    let a = s.add_point(a[0], a[1]);
    let b = s.add_point(b[0], b[1]);
    let lines = [s.add_line(v, a), s.add_line(v, b)];
    let id = s.add_constraint(K::Angle {
        a: lines[0],
        b: lines[1],
        value: "45 deg".into(),
    });
    (s, lines, b, id)
}

fn length(s: &Sketch, sol: &Solution, line: EntityId) -> f64 {
    let [a, b] = ends(s, line);
    gap(sol.points[&a], sol.points[&b])
}

#[test]
fn changing_an_angle_turns_only_the_later_line() {
    for first in [0.0, 17.0] {
        let (s, lines, end, id) = angled(first);
        for deg in [5.0, 30.0, 80.0, 90.0, 120.0, 175.0_f64] {
            let what = format!("{first} 度から {deg} 度");
            let sol = solved(&s, id, &format!("{deg} deg"));
            stays(&s, &sol, lines[0], &[], &what);
            assert!(
                (length(&s, &sol, lines[1]) - 20.0).abs() < 1e-3,
                "{what}: 後の線の長さ {}",
                length(&s, &sol, lines[1])
            );
            let r = (first + deg).to_radians();
            let want = [3.0 + 20.0 * r.cos(), 2.0 + 20.0 * r.sin()];
            assert!(
                gap(sol.points[&end], want) < 1e-3,
                "{what}: 後の線の端 {:?} ≠ {want:?}",
                sol.points[&end]
            );
        }
    }
}

#[test]
fn a_line_that_cannot_turn_makes_the_earlier_one_turn() {
    // 後から描いた線が水平なら、先に描いた線が頂点のまわりに回る
    let (mut s, lines, _, id) = angled(-45.0);
    s.add_constraint(K::Horizontal { line: lines[1] });
    let sol = solved(&s, id, "80 deg");
    stays(&s, &sol, lines[1], &[], "水平な線");
    assert!((length(&s, &sol, lines[0]) - 30.0).abs() < 1e-3);
}

#[test]
fn an_angle_next_to_a_round_keeps_the_earlier_line() {
    // 角を丸めた 2 本の角度を変えても、先に描いた線は元の直線の上に残る
    let mut c = corner();
    let id = c.s.add_constraint(K::Angle {
        a: c.lines[0],
        b: c.lines[1],
        value: "0 deg".into(),
    });
    let kind = c.s.constraints.last().unwrap().kind.clone();
    c.s.constraints.pop();
    let sol = solve(&c.s, &values_of(&c.s)).unwrap();
    let now = dimension::measure(&c.s, &sol, &kind).unwrap().to_degrees();
    let id = c.s.add_constraint(kind).max(id);
    for v in [now - 20.0, now + 20.0] {
        let sol = solved(&c.s, id, &format!("{v} deg"));
        stays(&c.s, &sol, c.lines[0], &c.contacts, "丸めた角の角度");
    }
}
