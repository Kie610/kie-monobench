//! 角の点で切り離す(Claude 106)と、円と楕円の交わる所で切る・吸い付く(Claude 112)。

use crate::*;
use std::collections::HashMap;

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

fn pos(s: &Sketch, p: EntityId) -> [f64; 2] {
    match s.entity(p) {
        Some(Entity::Point { x, y, .. }) => [*x, *y],
        _ => panic!("{p} は点ではない"),
    }
}

fn line_ends(s: &Sketch, l: EntityId) -> (EntityId, EntityId) {
    match s.entity(l) {
        Some(Entity::Line { a, b, .. }) => (*a, *b),
        _ => panic!("{l} は線分ではない"),
    }
}

fn solve_plain(s: &Sketch) -> Solution {
    let values: HashMap<ConstraintId, f64> = HashMap::new();
    solve(s, &values).expect("解ける")
}

/// 続けて描いた 2 本の線分(角の点 p1 を共有する)。
fn corner() -> (Sketch, [EntityId; 3], [EntityId; 2]) {
    let mut s = Sketch::default();
    let p = [
        s.add_point(0.0, 0.0),
        s.add_point(10.0, 0.0),
        s.add_point(10.0, 10.0),
    ];
    let a = s.add_line(p[0], p[1]);
    let b = s.add_line(p[1], p[2]);
    s.add_constraint(ConstraintKind::Horizontal { line: a });
    s.add_constraint(ConstraintKind::Vertical { line: b });
    (s, p, [a, b])
}

#[test]
fn breaking_a_corner_point_gives_each_line_its_own_end() {
    let (mut s, p, [a, b]) = corner();
    s.add_constraint(ConstraintKind::Fix { point: p[1] });
    // 角の点を線分で破断しようとしても、切る所が無い(線の端なので)
    assert!(s.clone().break_at(a, [10.0, 0.0]).is_empty());
    let apart = s.break_corner(p[1]);
    assert_eq!(apart.len(), 1, "2 本目の線分の端が新しい点になる");
    assert_eq!(line_ends(&s, a), (p[0], p[1]), "1 本目は角の点を持ったまま");
    let (q, r) = line_ends(&s, b);
    assert_eq!((q, r), (apart[0], p[2]));
    assert!(near(pos(&s, q), [10.0, 0.0]), "分けた端は同じ位置");
    assert!(
        s.constraints
            .iter()
            .any(|c| matches!(c.kind, ConstraintKind::Fix { point } if point == p[1])),
        "角の点の拘束は 1 本目の端に残る"
    );
    assert_eq!(s.constraints.len(), 3, "水平・垂直・固定はそのまま");
    solve_plain(&s);
}

#[test]
fn a_corner_joined_by_a_coincident_constraint_breaks_too() {
    let mut s = Sketch::default();
    let (p0, p1, q1, p2) = (
        s.add_point(0.0, 0.0),
        s.add_point(10.0, 0.0),
        s.add_point(10.0, 0.0),
        s.add_point(10.0, 10.0),
    );
    s.add_line(p0, p1);
    s.add_line(q1, p2);
    s.add_constraint(ConstraintKind::Coincident { a: p1, b: q1 });
    assert_eq!(s.break_corner(q1), vec![p1]);
    assert!(s.constraints.is_empty(), "一致の拘束を外す");
}

#[test]
fn a_point_that_is_not_a_corner_is_not_broken() {
    let (mut s, p, _) = corner();
    let before = s.clone();
    assert!(s.break_corner(p[0]).is_empty(), "線の端が 1 本だけの点");
    let lone = s.add_point(5.0, 5.0);
    assert!(s.break_corner(lone).is_empty(), "単独の点");
    // 円の中心は端ではないので、円弧の端と重なっていても分けない
    let mut c = Sketch::default();
    let (m, e0, e1) = (
        c.add_point(0.0, 0.0),
        c.add_point(5.0, 0.0),
        c.add_point(0.0, 5.0),
    );
    c.add_arc(m, e0, e1);
    c.add_line(m, e0);
    assert!(c.break_corner(m).is_empty(), "中心として使う点");
    assert_eq!(before.entities.len() + 1, s.entities.len());
}

#[test]
fn deleting_a_corner_point_keeps_the_lines_and_frees_their_ends() {
    let (mut s, p, [a, b]) = corner();
    s.add_constraint(ConstraintKind::Fix { point: p[1] });
    s.delete(&[p[1]]);
    assert!(s.entity(p[1]).is_none(), "角の点は消える");
    let (a0, a1) = line_ends(&s, a);
    let (b0, b1) = line_ends(&s, b);
    assert_eq!((a0, b1), (p[0], p[2]));
    assert_ne!(a1, b0, "2 本の端は別々の点");
    assert!(near(pos(&s, a1), [10.0, 0.0]) && near(pos(&s, b0), [10.0, 0.0]));
    assert!(
        !s.constraints
            .iter()
            .any(|c| matches!(c.kind, ConstraintKind::Fix { .. })),
        "消した点の拘束は外れる"
    );
    assert_eq!(s.constraints.len(), 2, "線の水平・垂直は残る");
    solve_plain(&s);
}

#[test]
fn deleting_a_free_end_or_a_line_with_its_corner_works_as_before() {
    // 端が 1 本だけの点を消すと、その線分ごと消える(今までどおり)
    let (mut s, p, [a, b]) = corner();
    s.delete(&[p[0]]);
    assert!(s.entity(a).is_none());
    assert_eq!(
        line_ends(&s, b),
        (p[1], p[2]),
        "角の点はもう片方の線分に残る"
    );
    // 線分と角の点を一緒に選んで消すと、選んだ線分だけ消え、もう片方は端を変えて残る
    let (mut s, p, [a, b]) = corner();
    s.delete(&[a, p[1]]);
    assert!(s.entity(a).is_none() && s.entity(p[1]).is_none());
    let (b0, b1) = line_ends(&s, b);
    assert_eq!(b1, p[2]);
    assert!(near(pos(&s, b0), [10.0, 0.0]));
    // 角の点と 2 本とも選ぶと全部消える
    let (mut s, p, [a, b]) = corner();
    s.delete(&[a, b, p[1]]);
    assert!(s.entities.is_empty(), "{:?}", s.entities);
}

// ---- 円と楕円(Claude 112) ----

/// 中心が原点の楕円(長半径 8 を x 方向、短半径 3)。
fn ellipse(s: &mut Sketch) -> EntityId {
    s.add_ellipse((None, [0.0, 0.0]), (None, [8.0, 0.0]), [0.0, 3.0])
        .unwrap()
}

fn circle(s: &mut Sketch, c: [f64; 2], r: f64) -> EntityId {
    let m = s.add_point(c[0], c[1]);
    s.add_circle(m, r)
}

fn on_ellipse(p: [f64; 2]) -> bool {
    (p[0] * p[0] / 64.0 + p[1] * p[1] / 9.0 - 1.0).abs() < 1e-6
}

fn on_circle(p: [f64; 2], c: [f64; 2], r: f64) -> bool {
    ((p[0] - c[0]).hypot(p[1] - c[1]) - r).abs() < 1e-6
}

/// 楕円の上半分の楕円弧(横の線でトリムしてから線を消す)。軸の補助線も外して、円と楕円弧の
/// 交わりだけを見る。
fn upper_half(s: &mut Sketch) -> EntityId {
    let e = ellipse(s);
    let (p, q) = (s.add_point(-20.0, 0.0), s.add_point(20.0, 0.0));
    let cut = s.add_line(p, q);
    assert!(s.trim(e, [0.0, -3.0]));
    let axes: Vec<EntityId> = s
        .entities
        .iter()
        .filter(|x| matches!(x, Entity::Line { .. }) && x.is_construction())
        .map(Entity::id)
        .collect();
    s.remove_entities(&[cut]);
    s.remove_entities(&axes);
    s.entities
        .iter()
        .find(|x| matches!(x, Entity::Ellipse { ends: Some(_), .. }))
        .map(Entity::id)
        .unwrap()
}

fn ellipse_ends(s: &Sketch) -> Vec<([f64; 2], [f64; 2])> {
    s.entities
        .iter()
        .filter_map(|e| match e {
            Entity::Ellipse {
                ends: Some((a, b)), ..
            } => Some((pos(s, *a), pos(s, *b))),
            _ => None,
        })
        .collect()
}

fn arc_ends(s: &Sketch) -> Vec<([f64; 2], [f64; 2])> {
    s.entities
        .iter()
        .filter_map(|e| match e {
            Entity::Arc { start, end, .. } => Some((pos(s, *start), pos(s, *end))),
            _ => None,
        })
        .collect()
}

/// 吸い付く先の交点のうち、円 `c` と楕円 `e` の組の物(楕円の軸の補助線との交点は除く)。
fn snaps(s: &Sketch, c: EntityId, e: EntityId) -> Vec<[f64; 2]> {
    let sol = solve_plain(s);
    s.free_curve_crossings(&sol)
        .into_iter()
        .filter(|(_, a, b)| (*a, *b) == (c, e) || (*a, *b) == (e, c))
        .map(|(p, ..)| p)
        .collect()
}

/// 円(半径 5)と楕円 x²/64 + y²/9 = 1 の交点は x² = 9216/495、y² = 25 − x² の 4 つ。
fn crossing() -> [f64; 2] {
    let x2: f64 = 9216.0 / 495.0;
    [x2.sqrt(), (25.0 - x2).sqrt()]
}

#[test]
fn a_circle_and_an_ellipse_cross_at_four_points_and_snap_there() {
    let mut s = Sketch::default();
    let c = circle(&mut s, [0.0, 0.0], 5.0);
    let e = ellipse(&mut s);
    let found = snaps(&s, c, e);
    let [x, y] = crossing();
    assert_eq!(found.len(), 4, "{found:?}");
    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        assert!(
            found.iter().any(|p| near(*p, [sx * x, sy * y])),
            "{found:?}"
        );
    }
}

#[test]
fn trimming_a_circle_or_an_ellipse_cuts_at_their_crossings() {
    let [x, y] = crossing();
    // 円の、楕円の外へ出た上の区間を消す
    let mut s = Sketch::default();
    let c = circle(&mut s, [0.0, 0.0], 5.0);
    ellipse(&mut s);
    assert!(s.trim(c, [0.0, 5.0]));
    let arcs = arc_ends(&s);
    assert_eq!(arcs.len(), 1, "円は円弧になる");
    let (a, b) = arcs[0];
    assert!(near(a, [-x, y]) && near(b, [x, y]), "{a:?} {b:?}");
    solve_plain(&s);
    // 楕円の、円の外へ出た右の区間を消す
    let mut s = Sketch::default();
    circle(&mut s, [0.0, 0.0], 5.0);
    let e = ellipse(&mut s);
    assert!(s.trim(e, [8.0, 0.0]));
    let ends = ellipse_ends(&s);
    assert_eq!(ends.len(), 1, "楕円は楕円弧になる");
    for p in [ends[0].0, ends[0].1] {
        assert!(on_ellipse(p) && on_circle(p, [0.0, 0.0], 5.0), "{p:?}");
        assert!((p[0] - x).abs() < 1e-6, "右の交点 2 つの間を消す {p:?}");
    }
    solve_plain(&s);
}

#[test]
fn breaking_a_circle_or_an_ellipse_at_their_crossings() {
    let mut s = Sketch::default();
    let c = circle(&mut s, [0.0, 0.0], 5.0);
    let e = ellipse(&mut s);
    assert_eq!(s.break_at(c, [0.0, 5.0]).len(), 2, "円は 2 つの円弧に");
    assert_eq!(s.break_at(e, [8.0, 0.0]).len(), 2, "楕円は 2 つの楕円弧に");
    solve_plain(&s);
}

#[test]
fn an_elliptical_arc_trims_and_breaks_against_a_circle() {
    let [x, y] = crossing();
    // 上半分の楕円弧の、円の中の真ん中の区間を消すと、左右の 2 つが残る
    let mut s = Sketch::default();
    let arc = upper_half(&mut s);
    circle(&mut s, [0.0, 0.0], 5.0);
    assert!(s.trim(arc, [0.0, 3.0]));
    let ends = ellipse_ends(&s);
    assert_eq!(ends.len(), 2, "{ends:?}");
    for (a, b) in &ends {
        assert!(
            near(*a, [x, y]) || near(*b, [x, y]) || near(*a, [-x, y]) || near(*b, [-x, y]),
            "{a:?} {b:?}"
        );
    }
    // 円の、楕円弧と交わらない下の区間を消すと、上の円弧が残る
    let mut s = Sketch::default();
    upper_half(&mut s);
    let c = circle(&mut s, [0.0, 0.0], 5.0);
    assert!(s.trim(c, [0.0, -5.0]));
    let arcs = arc_ends(&s);
    assert_eq!(arcs.len(), 1);
    let (a, b) = arcs[0];
    assert!(near(a, [x, y]) && near(b, [-x, y]), "{a:?} {b:?}");
    // 破断も同じ所で分ける
    let mut s = Sketch::default();
    let arc = upper_half(&mut s);
    circle(&mut s, [0.0, 0.0], 5.0);
    assert_eq!(s.break_at(arc, [0.0, 3.0]).len(), 3, "楕円弧は 3 つに");
    solve_plain(&s);
}

#[test]
fn a_circle_touching_an_ellipse_gives_one_crossing_at_the_touch() {
    // 外から接する円(中心 (0, 5)、半径 2)は (0, 3) で 1 点だけ触れる
    let mut s = Sketch::default();
    let arc = upper_half(&mut s);
    let c = circle(&mut s, [0.0, 5.0], 2.0);
    let found = snaps(&s, c, arc);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(near(found[0], [0.0, 3.0]), "{found:?}");
    // 接点で切れる: 右の区間だけ消え、楕円弧は残る
    assert!(s.trim(arc, [6.0, 3.0 * (1.0f64 - 36.0 / 64.0).sqrt()]));
    let ends = ellipse_ends(&s);
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!(near(ends[0].0, [-8.0, 0.0]) || near(ends[0].1, [-8.0, 0.0]));
    assert!(near(ends[0].0, [0.0, 3.0]) || near(ends[0].1, [0.0, 3.0]));
}

#[test]
fn a_circle_inside_an_ellipse_touches_it_at_two_points() {
    // 半径 3 の円は楕円の内側から (0, ±3) で接する
    let mut s = Sketch::default();
    let c = circle(&mut s, [0.0, 0.0], 3.0);
    let e = ellipse(&mut s);
    let found = snaps(&s, c, e);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|p| near(*p, [0.0, 3.0])));
    assert!(found.iter().any(|p| near(*p, [0.0, -3.0])));
    // 楕円の右半分を消すと、左半分の楕円弧が残る
    assert!(s.trim(e, [8.0, 0.0]));
    let ends = ellipse_ends(&s);
    assert_eq!(ends.len(), 1, "{ends:?}");
    for p in [ends[0].0, ends[0].1] {
        assert!(near(p, [0.0, 3.0]) || near(p, [0.0, -3.0]), "{p:?}");
    }
}
