//! 確かめること: 寸法の値を変えた時に先に描いた所が動かず、入れ子の円・丸めの弧が裏返らない。
use crate::*;
use std::collections::{BTreeSet, HashMap};

use ConstraintKind as K;

fn values_of(s: &Sketch) -> HashMap<ConstraintId, f64> {
    dimension_values(s, &|_| None).unwrap()
}

/// 据えた点は重みで動きにくくするだけなので、寸法の変化の 100 万分の 1 ほどは動く。
fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
}

/// 開き(度、始点から反時計回り)。
fn sweep_deg(s: &Sketch, sol: &Solution, arc: EntityId) -> f64 {
    let Some(Entity::Arc {
        center, start, end, ..
    }) = s.entity(arc)
    else {
        panic!("円弧")
    };
    let (c, a, b) = (sol.points[center], sol.points[start], sol.points[end]);
    let ang = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
    (ang(b) - ang(a))
        .rem_euclid(std::f64::consts::TAU)
        .to_degrees()
}

/// 幅 20・高さ 10 の長方形(角 1 が (0, 0)。`fix` なら角 1 を固定)。幅は辺の長さの寸法。
fn rectangle(fix: bool) -> (Sketch, [EntityId; 4], ConstraintId) {
    let mut s = Sketch::default();
    let p = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]].map(|q| s.add_point(q[0], q[1]));
    let l: Vec<_> = (0..4).map(|i| s.add_line(p[i], p[(i + 1) % 4])).collect();
    if fix {
        s.add_constraint(K::Fix { point: p[0] });
    }
    s.add_constraint(K::Horizontal { line: l[0] });
    s.add_constraint(K::Horizontal { line: l[2] });
    s.add_constraint(K::Vertical { line: l[1] });
    s.add_constraint(K::Vertical { line: l[3] });
    let width = s.add_constraint(K::Length {
        line: l[0],
        value: "20 mm".into(),
    });
    s.add_constraint(K::Length {
        line: l[1],
        value: "10 mm".into(),
    });
    (s, p, width)
}

fn set(s: &mut Sketch, id: ConstraintId, value: &str) {
    let c = s.constraints.iter_mut().find(|c| c.id == id).unwrap();
    *c.kind.value_mut().unwrap() = value.into();
}

#[test]
fn widening_a_rectangle_keeps_the_first_corner_and_moves_the_far_side() {
    for fix in [true, false] {
        let (mut s, p, width) = rectangle(fix);
        set(&mut s, width, "30 mm");
        let sol = solve(&s, &values_of(&s)).unwrap();
        let got = p.map(|q| sol.points[&q]);
        assert!(near(got[0], [0.0, 0.0]), "固定 {fix}: 最初の角 {got:?}");
        if fix {
            // 固定した角は、丸めの誤差でも保存された値から動かさない(形状カーネルが
            // 同じ平面の判定でつまずく)
            assert_eq!(got[0], [0.0, 0.0], "固定した角");
        }
        assert!(
            near(got[3], [0.0, 10.0]),
            "固定 {fix}: 最初の角の上 {got:?}"
        );
        assert!(near(got[1], [30.0, 0.0]), "固定 {fix}: 反対の辺 {got:?}");
        assert!(near(got[2], [30.0, 10.0]), "固定 {fix}: 反対の辺 {got:?}");
    }
}

#[test]
fn a_horizontal_distance_keeps_the_earlier_point() {
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(20.0, 5.0);
    let d = s.add_constraint(K::HorizontalDistance {
        a: b,
        b: a,
        value: "20 mm".into(),
    });
    set(&mut s, d, "26 mm");
    let sol = solve(&s, &values_of(&s)).unwrap();
    assert!(near(sol.points[&a], [0.0, 0.0]), "{:?}", sol.points);
    assert!(near(sol.points[&b], [26.0, 5.0]), "{:?}", sol.points);
}

#[test]
fn lengthening_a_line_keeps_its_start() {
    let mut s = Sketch::default();
    let a = s.add_point(3.0, 4.0);
    let b = s.add_point(9.0, 12.0);
    let l = s.add_line(a, b);
    let d = s.add_constraint(K::Length {
        line: l,
        value: "10 mm".into(),
    });
    set(&mut s, d, "15 mm");
    let sol = solve(&s, &values_of(&s)).unwrap();
    assert!(
        near(sol.points[&a], [3.0, 4.0]),
        "始点 {:?}",
        sol.points[&a]
    );
    assert!(
        near(sol.points[&b], [12.0, 16.0]),
        "終点 {:?}",
        sol.points[&b]
    );
}

#[test]
fn an_unchanged_sketch_does_not_move_when_opened() {
    let (s, p, _) = rectangle(false);
    let sol = solve(&s, &values_of(&s)).unwrap();
    assert!(near(sol.points[&p[2]], [20.0, 10.0]));
}

/// 外の円(中心 (0, 0)、径 40、固定)と中の円(中心 (8, 0)、径 10)。中の円の中心は外の円の
/// 中心から 8 の所に寸法で決め、中の円から外の円までの隙間(近い側)にも寸法を付ける。
fn nested() -> (Sketch, EntityId, EntityId, ConstraintId) {
    let mut s = Sketch::default();
    let o = s.add_point(0.0, 0.0);
    s.add_constraint(K::Fix { point: o });
    let outer = s.add_circle(o, 20.0);
    s.add_constraint(K::Diameter {
        circle: outer,
        value: "40 mm".into(),
    });
    let i = s.add_point(8.0, 0.0);
    let inner = s.add_circle(i, 5.0);
    let d = s.add_constraint(K::Diameter {
        circle: inner,
        value: "10 mm".into(),
    });
    s.add_constraint(K::CircleDistance {
        circle: inner,
        other: outer,
        far: false,
        value: "7 mm".into(),
    });
    (s, outer, inner, d)
}

fn inside(sol: &Solution, s: &Sketch, inner: EntityId, outer: EntityId) -> bool {
    let center = |id| match s.entity(id) {
        Some(Entity::Circle { center, .. }) => sol.points[center],
        _ => panic!(),
    };
    let (a, b) = (center(inner), center(outer));
    (a[0] - b[0]).hypot(a[1] - b[1]) + sol.radii[&inner] < sol.radii[&outer] + 1e-6
}

#[test]
fn growing_a_nested_circle_keeps_it_inside() {
    for v in ["16 mm", "20 mm", "24 mm", "26 mm"] {
        let (mut s, outer, inner, d) = nested();
        set(&mut s, d, v);
        let sol = solve(&s, &values_of(&s)).unwrap();
        assert!(sol.max_residual < 1e-6, "{v}: {}", sol.max_residual);
        assert!(
            inside(&sol, &s, inner, outer),
            "{v}: 内外が入れ替わった {sol:?}"
        );
    }
}

/// 長方形の右下の角を半径 3 で丸めた形と、その円弧。
fn rounded() -> (Sketch, [EntityId; 4], EntityId) {
    let (mut s, p, _) = rectangle(true);
    let arc = s.fillet_corner(p[1], 3.0, "3 mm").expect("丸められる");
    (s, p, arc)
}

#[test]
fn dragging_a_rounded_rectangle_keeps_the_round_a_quarter() {
    let (mut s, p, arc) = rounded();
    // 幅と高さの寸法を外して、右上の角を引けるようにする
    s.constraints
        .retain(|c| !matches!(c.kind, K::Length { .. }));
    let v = values_of(&s);
    let mut last: Option<Solution> = None;
    for to in [[25.0, 10.0], [35.0, 10.0], [10.0, 10.0], [6.0, 10.0]] {
        let mut m = s.clone();
        m.set_point(p[2], to[0], to[1]);
        let held: BTreeSet<EntityId> = [p[2]].into();
        let sol = solve_dragging(&s, &m, &v, &held, last.as_ref()).unwrap();
        assert!(
            near(sol.points[&p[2]], to),
            "{to:?}: 引いた角が付いて来る {:?}",
            sol.points
        );
        let deg = sweep_deg(&s, &sol, arc);
        assert!((deg - 90.0).abs() < 1e-3, "{to:?}: 開き {deg}");
        last = Some(sol);
    }
}

/// 角 `first` から出る下の辺(丸めた後も始点は角 `first`)。
fn bottom_line(s: &Sketch, first: EntityId) -> EntityId {
    s.entities
        .iter()
        .find_map(|e| match e {
            Entity::Line { id, a, .. } if *a == first => Some(*id),
            _ => None,
        })
        .unwrap()
}

#[test]
fn mirroring_a_rounded_corner_keeps_the_round_a_quarter() {
    let (mut s, p, arc) = rounded();
    let a = s.add_point(-5.0, -20.0);
    let b = s.add_point(-5.0, 20.0);
    let axis = s.add_line(a, b);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Vertical { line: axis });
    let ids: Vec<EntityId> = s
        .entities
        .iter()
        .map(Entity::id)
        .filter(|&i| i != axis && i != a && i != b)
        .collect();
    let made = s.mirror(&ids, axis);
    let copy = *made
        .iter()
        .find(|&&id| matches!(s.entity(id), Some(Entity::Arc { .. })))
        .expect("写した円弧");
    let sol = solve(&s, &values_of(&s)).unwrap();
    for id in [arc, copy] {
        let deg = sweep_deg(&s, &sol, id);
        assert!((deg - 90.0).abs() < 1e-3, "{id}: 開き {deg}");
    }
    // 写した後に幅を変えても、写した弧は裏返らない
    let bottom = bottom_line(&s, p[0]);
    let width = s
        .constraints
        .iter()
        .find(|c| matches!(c.kind, K::Length { line, .. } if line == bottom))
        .unwrap()
        .id;
    set(&mut s, width, "30 mm");
    let sol = solve(&s, &values_of(&s)).unwrap();
    for id in [arc, copy] {
        let deg = sweep_deg(&s, &sol, id);
        assert!((deg - 90.0).abs() < 1e-3, "幅 30: {id}: 開き {deg}");
    }
    let _ = p;
}
