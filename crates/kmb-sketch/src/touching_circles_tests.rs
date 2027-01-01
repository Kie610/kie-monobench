//! 確かめること: ちょうど接している円と円弧を、接点で延長・トリムできる。離れた円とは交わらない。

use crate::geom::{Curve, EPS, intersect};
use crate::*;
use std::collections::HashMap;
use std::f64::consts::TAU;

type P2 = [f64; 2];

fn on(c: P2, r: f64, angle: f64) -> P2 {
    [c[0] + r * angle.cos(), c[1] + r * angle.sin()]
}

fn gap(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn pos(s: &Sketch, p: EntityId) -> P2 {
    match s.entity(p) {
        Some(Entity::Point { x, y, .. }) => [*x, *y],
        _ => panic!("{p} は点ではない"),
    }
}

fn arcs(s: &Sketch) -> Vec<(EntityId, EntityId)> {
    s.entities
        .iter()
        .filter(|e| matches!(e, Entity::Arc { .. }))
        .filter_map(Entity::ends)
        .collect()
}

/// 相手の円の置き方。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    /// 外から接する
    Outside,
    /// 円弧の円の中で接する
    Inside,
    /// 円弧の円を中に入れて接する
    Around,
}

const SIDES: [Side; 3] = [Side::Outside, Side::Inside, Side::Around];

/// 半径 `r` の円弧と、角度 `touch` の点で接する円(中心と半径)。`apart` だけ離す。
struct Pair {
    c: P2,
    r: f64,
    touch: f64,
    other: P2,
    other_r: f64,
}

fn pair(i: usize, side: Side, apart: f64) -> Pair {
    let touch = 0.1 + i as f64 * 0.37;
    let (c, r) = (
        [3.1 + 0.7 * i as f64, -1.3 * i as f64],
        7.3 + 0.11 * i as f64,
    );
    let (reach, other_r) = match side {
        Side::Outside => (r + 2.7 + apart, 2.7),
        Side::Inside => (r - 2.7 - apart, 2.7),
        Side::Around => (apart - 4.9, r + 4.9),
    };
    let other = on(c, reach, touch);
    Pair {
        c,
        r,
        touch,
        other,
        other_r,
    }
}

impl Pair {
    /// 円弧(接点の手前 60° から手前 20° まで、または `through` なら接点の先 60° まで)と相手の円、
    /// 接点の先 40° を横切る短い線。
    fn sketch(&self, through: bool) -> (Sketch, EntityId, EntityId) {
        let mut s = Sketch::default();
        let c = s.add_point(self.c[0], self.c[1]);
        let to = if through { 60f64 } else { -20f64 }.to_radians();
        let [p, q] = [-60f64.to_radians(), to].map(|a| {
            let p = on(self.c, self.r, self.touch + a);
            s.add_point(p[0], p[1])
        });
        let arc = s.add_arc(c, p, q);
        let o = s.add_point(self.other[0], self.other[1]);
        let circle = s.add_circle(o, self.other_r);
        let beyond = self.touch + 40f64.to_radians();
        let [a, b] = [-0.2, 0.2].map(|d| {
            let p = on(self.c, self.r + d, beyond);
            s.add_point(p[0], p[1])
        });
        s.add_line(a, b);
        (s, arc, circle)
    }

    fn contact(&self) -> P2 {
        on(self.c, self.r, self.touch)
    }
}

#[test]
fn an_arc_extends_to_the_point_where_it_touches_a_circle() {
    for side in SIDES {
        for i in 0..100 {
            let t = pair(i, side, 0.0);
            let (mut s, arc, _) = t.sketch(false);
            let case = format!("{side:?} {i}");
            let near_end = on(t.c, t.r, t.touch - 25f64.to_radians());
            assert!(s.extend(arc, near_end), "{case}: 延ばせない");
            let (_, end) = arcs(&s)[0];
            let miss = gap(pos(&s, end), t.contact());
            assert!(miss < 1e-6, "{case}: 接点から {miss} mm ずれた");
            if i % 20 == 0 {
                let sol = solve(&s, &HashMap::new()).expect("解ける");
                assert!(!matches!(sol.status, SolveStatus::Inconsistent { .. }));
                assert!(gap(sol.points[&end], t.contact()) < 1e-6, "{case}");
            }
            // 接点まで来た後は、その先の線まで延びる
            assert!(s.extend(arc, t.contact()), "{case}: 先へ延ばせない");
            let (_, end) = arcs(&s)[0];
            let beyond = on(t.c, t.r, t.touch + 40f64.to_radians());
            assert!(gap(pos(&s, end), beyond) < 1e-6, "{case}");
        }
    }
}

#[test]
fn an_arc_is_trimmed_at_the_point_where_it_touches_a_circle() {
    for side in SIDES {
        for i in 0..100 {
            let t = pair(i, side, 0.0);
            let (mut s, arc, _) = t.sketch(true);
            let case = format!("{side:?} {i}");
            // 接点と、その先の線の間を消す
            assert!(s.trim(arc, on(t.c, t.r, t.touch + 0.3)), "{case}");
            let left = arcs(&s);
            assert_eq!(left.len(), 2, "{case}");
            let miss = gap(pos(&s, left[0].1), t.contact());
            assert!(miss < 1e-6, "{case}: 接点から {miss} mm ずれた");
        }
    }
}

#[test]
fn a_circle_touching_another_at_one_point_is_trimmed_away_whole() {
    // 接点が 1 つだけの円は、交点のない円と同じく丸ごと消える(接点の所に短い円弧を残さない)
    for side in SIDES {
        for i in 0..100 {
            let t = pair(i, side, 0.0);
            let mut s = Sketch::default();
            let c = s.add_point(t.c[0], t.c[1]);
            let target = s.add_circle(c, t.r);
            let o = s.add_point(t.other[0], t.other[1]);
            s.add_circle(o, t.other_r);
            assert!(s.trim(target, on(t.c, t.r, t.touch + 2.0)));
            assert_eq!(arcs(&s), vec![], "{side:?} {i}: 短い円弧が残る");
        }
    }
}

#[test]
fn circles_meet_once_within_the_tolerance_and_never_when_apart() {
    for side in SIDES {
        for i in 0..100 {
            let count = |apart: f64| {
                let t = pair(i, side, apart);
                let [a, b] =
                    [(t.c, t.r), (t.other, t.other_r)].map(|(c, r)| Curve::Arc(c, r, 0.0, TAU));
                let (there, back) = (intersect(&a, &b), intersect(&b, &a));
                assert_eq!(there.len(), back.len(), "{side:?} {i} {apart}");
                for p in &there {
                    assert!(gap(*p, t.contact()) < 0.1, "{side:?} {i} {apart}");
                }
                there.len()
            };
            for (apart, want) in [
                (0.0, 1),
                (0.9 * EPS, 1),
                (-0.9 * EPS, 1),
                (1.1 * EPS, 0),
                (1e-6, 0),
                (-1e-6, 2),
            ] {
                assert_eq!(count(apart), want, "{side:?} {i}: {apart:e} mm 離した");
            }
        }
    }
    // 中心も半径も同じ円は重なっているので、交点を作らない
    let same = Curve::Arc([1.0, 2.0], 3.0, 0.0, TAU);
    assert_eq!(intersect(&same, &same).len(), 0);
}
