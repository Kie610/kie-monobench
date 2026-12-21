//! 確かめること: パターンで並べた円の 1 つをトリムしても断られず、トリムした写しは並びから
//! 外れ、ほかの写しの並びは保たれる(パターンを直しても、トリムした所に円が戻らない)。
use crate::*;
use std::collections::HashMap;
use std::f64::consts::TAU;

/// 中心 (0, 0) の周りに、半径 3 の円(中心 (20, 0))を 4 つ並べ、写し 1(中心 (0, 20))を
/// 横切る線分を引いたスケッチ。円の半径は寸法 3 mm で決める。
fn four_circles() -> (Sketch, PatternId, EntityId) {
    let mut s = Sketch::default();
    let c = s.add_point(20.0, 0.0);
    s.add_constraint(ConstraintKind::Fix { point: c });
    let circle = s.add_circle(c, 3.0);
    s.add_constraint(ConstraintKind::Radius {
        circle,
        value: "3 mm".into(),
    });
    let id = s
        .add_circular_pattern(CircularPattern {
            entities: vec![circle],
            center: PatternCenter::At([0.0, 0.0]),
            count: 4,
            spacing: AngularSpacing::Total,
            angle: TAU,
            suppressed: vec![],
        })
        .unwrap();
    let a = s.add_point(-10.0, 20.0);
    let b = s.add_point(10.0, 20.0);
    s.add_constraint(ConstraintKind::Fix { point: a });
    s.add_constraint(ConstraintKind::Fix { point: b });
    s.add_line(a, b);
    (s, id, circle)
}

fn radius_values(s: &Sketch, mm: f64) -> HashMap<ConstraintId, f64> {
    s.constraints
        .iter()
        .filter(|c| matches!(c.kind, ConstraintKind::Radius { .. }))
        .map(|c| (c.id, mm))
        .collect()
}

/// 写し `k` の円(なければ `None`)。
fn copy_circle(s: &Sketch, id: PatternId, k: i32) -> Option<EntityId> {
    let p = s.pattern(id)?;
    let c = p.copies.iter().find(|c| c.index == [k, 0])?;
    c.entities
        .iter()
        .copied()
        .find(|e| matches!(s.entity(*e), Some(Entity::Circle { .. })))
}

/// 中心が `at` の円の数。
fn circles_at(s: &Sketch, at: [f64; 2]) -> usize {
    s.entities
        .iter()
        .filter(|e| match e {
            Entity::Circle { center, .. } => s
                .pos(*center)
                .is_some_and(|p| (p[0] - at[0]).hypot(p[1] - at[1]) < 1e-6),
            _ => false,
        })
        .count()
}

#[test]
fn trimming_one_copied_circle_takes_it_out_of_the_pattern_and_keeps_the_others() {
    let (mut s, id, source) = four_circles();
    let top = copy_circle(&s, id, 1).expect("写し 1 の円");
    // 線分の上へはみ出した側を消す
    assert!(s.trim(top, [0.0, 23.0]), "トリムを断らない");
    let arc = s
        .entities
        .iter()
        .find_map(|e| match e {
            Entity::Arc { id, .. } => Some(*id),
            _ => None,
        })
        .expect("円弧が残る");
    assert!(s.entity(top).is_none());
    // パターンに消えた番号が残らず、トリムした写しは並びから外れる
    let p = s.pattern(id).expect("パターンは残る");
    let live: Vec<EntityId> = p.copies.iter().flat_map(|c| c.entities.clone()).collect();
    assert!(live.iter().all(|e| s.entity(*e).is_some()), "{live:?}");
    assert!(!live.contains(&arc));
    assert!(p.copies.iter().all(|c| c.index != [1, 0]));
    assert_eq!(s.pattern_of(arc), None);
    // ほかの写しは元に付いて来る(元の半径を変えると写しの半径も変わり、位置はそのまま)
    let sol = solve(&s, &radius_values(&s, 4.0)).expect("解ける");
    assert!(sol.max_residual < 1e-7, "{}", sol.max_residual);
    assert!((sol.radii[&source] - 4.0).abs() < 1e-7);
    for k in [2, 3] {
        let c = copy_circle(&s, id, k).expect("ほかの写しは残る");
        assert!((sol.radii[&c] - 4.0).abs() < 1e-7, "写し {k}");
    }
    // 円弧は並びから外れたので、元の半径を変えても付いて来ない
    let Some(Entity::Arc { start, .. }) = s.entity(arc).cloned() else {
        panic!()
    };
    let r = (sol.points[&start][0]).hypot(sol.points[&start][1] - 20.0);
    assert!((r - 3.0).abs() < 1e-6, "{r}");
    // パターンを直しても、トリムした所に円は戻らない
    let def = s.pattern(id).unwrap().def.clone();
    assert!(s.edit_pattern(id, def));
    assert_eq!(circles_at(&s, [0.0, 20.0]), 0);
    assert_eq!(circles_at(&s, [-20.0, 0.0]), 1);
    assert_eq!(circles_at(&s, [0.0, -20.0]), 1);
    assert!(s.entity(arc).is_some());
}

#[test]
fn trimming_the_source_circle_leaves_the_copies_where_they_are() {
    let (mut s, id, source) = four_circles();
    // 元を横切る線分
    let a = s.add_point(20.0, -10.0);
    let b = s.add_point(20.0, 10.0);
    s.add_constraint(ConstraintKind::Fix { point: a });
    s.add_constraint(ConstraintKind::Fix { point: b });
    s.add_line(a, b);
    let copies: Vec<EntityId> = (1..4).filter_map(|k| copy_circle(&s, id, k)).collect();
    assert!(s.trim(source, [23.0, 0.0]), "トリムを断らない");
    assert!(s.entity(source).is_none());
    // パターンに消えた番号が残らない
    for p in &s.patterns {
        assert!(p.def.entities().iter().all(|e| s.entity(*e).is_some()));
        for c in &p.copies {
            assert!(c.entities.iter().all(|e| s.entity(*e).is_some()));
        }
    }
    let sol = solve(&s, &radius_values(&s, 3.0)).expect("解ける");
    assert!(sol.max_residual < 1e-7, "{}", sol.max_residual);
    for (c, at) in copies.iter().zip([[0.0, 20.0], [-20.0, 0.0], [0.0, -20.0]]) {
        let Some(Entity::Circle { center, .. }) = s.entity(*c).cloned() else {
            panic!("写しの円は残る")
        };
        let p = sol.points[&center];
        assert!((p[0] - at[0]).hypot(p[1] - at[1]) < 1e-6, "{p:?}");
        assert!((sol.radii[c] - 3.0).abs() < 1e-6);
    }
}
