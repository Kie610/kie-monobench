//! 確かめること: ほかの線と端を共有する線分を延長しても、共有相手の線と固定した点は動かず、
//! 延長した線分の新しい端だけが動く(どちらの端を延ばしても、延ばした線分に付いた拘束が
//! 長さで決まる物でも)。

use crate::*;
use std::collections::{BTreeMap, HashMap};

fn values_of(s: &Sketch) -> HashMap<ConstraintId, f64> {
    dimension_values(s, &|_| None).unwrap()
}

fn line_ends(s: &Sketch, l: EntityId) -> (EntityId, EntityId) {
    match s.entity(l) {
        Some(Entity::Line { a, b, .. }) => (*a, *b),
        _ => panic!("{l} は線分ではない"),
    }
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// 角: 横の線分 (0,0)-(5,0) と縦の線分 (5,0)-(5,8) が端の点 (5,0) を共有する。右の x = 10 に
/// 縦の壁、左の x = -10 にも縦の壁。共有する角の点と、縦の線分の上の端と、横の線分の左の端を
/// 固定する。(スケッチ、横の線分、縦の線分)。
fn corner() -> (Sketch, EntityId, EntityId) {
    use ConstraintKind as K;
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let p = s.add_point(5.0, 0.0);
    let top = s.add_point(5.0, 8.0);
    let l = s.add_line(a, p);
    let up = s.add_line(p, top);
    for x in [10.0, -10.0] {
        let (u, v) = (s.add_point(x, -5.0), s.add_point(x, 5.0));
        s.add_line(u, v);
    }
    for point in [a, p, top] {
        s.add_constraint(K::Fix { point });
    }
    s.add_constraint(K::Perpendicular { a: l, b: up });
    (s, l, up)
}

/// 延長の前後で、`l` 以外の要素の点が解いた後も同じ所にあるか。動いた点を返す。
fn moved_besides(before: &Sketch, after: &Sketch, l: EntityId) -> Vec<EntityId> {
    let at = |s: &Sketch| -> BTreeMap<EntityId, [f64; 2]> {
        solve(s, &values_of(s))
            .unwrap()
            .points
            .into_iter()
            .collect()
    };
    let (b, a) = (at(before), at(after));
    let (la, lb) = line_ends(after, l);
    b.iter()
        .filter(|(id, _)| **id != la && **id != lb)
        .filter(|(id, p)| a.get(id).is_some_and(|q| !near(**p, *q)))
        .map(|(id, _)| *id)
        .collect()
}

#[test]
fn extending_a_line_at_its_shared_end_keeps_the_partner_and_fixed_points() {
    let (mut s, l, up) = corner();
    let before = s.clone();
    let (a, p) = line_ends(&s, l);
    // 共有した角の端を右の壁まで延ばす
    assert!(s.extend(l, [4.9, 0.0]));
    let (a2, b2) = line_ends(&s, l);
    assert_eq!(a2, a, "延ばさない側の端はそのまま");
    assert_ne!(b2, p, "延ばした端は新しい点");
    assert_eq!(line_ends(&s, up).0, p, "縦の線分は角の点を持ったまま");
    let sol = solve(&s, &values_of(&s)).unwrap();
    assert!(sol.max_residual < 1e-7, "{:?}", sol.status);
    assert!(near(sol.points[&b2], [10.0, 0.0]));
    assert!(near(sol.points[&p], [5.0, 0.0]));
    assert!(moved_besides(&before, &s, l).is_empty());
}

#[test]
fn extending_the_free_end_of_a_line_with_a_shared_end_keeps_the_shared_end() {
    let (mut s, l, _) = corner();
    // 左の端(固定)を、横の線分の共有した端を保ったまま左の壁まで延ばす
    let before = s.clone();
    let (a, p) = line_ends(&s, l);
    assert!(s.extend(l, [0.1, 0.0]));
    let (a2, b2) = line_ends(&s, l);
    assert_ne!(a2, a);
    assert_eq!(b2, p, "共有した端はそのまま");
    let sol = solve(&s, &values_of(&s)).unwrap();
    assert!(sol.max_residual < 1e-7, "{:?}", sol.status);
    assert!(near(sol.points[&a2], [-10.0, 0.0]));
    assert!(near(sol.points[&a], [0.0, 0.0]), "固定した前の端は残る");
    assert!(
        s.constraints
            .iter()
            .any(|c| matches!(c.kind, ConstraintKind::Fix { point } if point == a)),
        "前の端の固定は残る"
    );
    assert!(moved_besides(&before, &s, l).is_empty());
}

#[test]
fn extending_a_line_drops_its_midpoint_so_fixed_points_stay() {
    use ConstraintKind as K;
    // 横の線分の中点に、固定した点を置く。延ばすと中点が変わるので、中点の拘束が残ると
    // 固定した点か延ばさない側の端が動く(解けない)
    let (mut s, l, _) = corner();
    let m = s.add_point(2.5, 0.0);
    s.add_constraint(K::Fix { point: m });
    s.add_constraint(K::Midpoint { point: m, line: l });
    let before = s.clone();
    assert!(s.extend(l, [4.9, 0.0]));
    let sol = solve(&s, &values_of(&s)).unwrap();
    assert!(
        sol.max_residual < 1e-7,
        "延長の後に解けない: {:?}",
        sol.status
    );
    assert!(near(sol.points[&m], [2.5, 0.0]));
    assert!(moved_besides(&before, &s, l).is_empty());
    assert!(
        !s.constraints
            .iter()
            .any(|c| matches!(c.kind, K::Midpoint { line, .. } if line == l)),
        "延ばした線分の中点の拘束は外す"
    );
}
