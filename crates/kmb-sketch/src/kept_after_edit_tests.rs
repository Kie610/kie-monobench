//! 確かめること: 線を足す・拘束を付ける・引く時に、先に決めた所と写した形が崩れず、余分な点も残らない。
use crate::*;
use std::collections::{BTreeSet, HashMap};

use ConstraintKind as K;

type P2 = [f64; 2];

fn values_of(s: &Sketch) -> HashMap<ConstraintId, f64> {
    dimension_values(s, &|_| None).unwrap()
}

fn gap(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn fits(sol: &Solution) -> bool {
    matches!(
        sol.status,
        SolveStatus::WellConstrained | SolveStatus::UnderConstrained { .. }
    )
}

fn circle(s: &mut Sketch, at: P2, r: f64) -> (EntityId, EntityId) {
    let c = s.add_point(at[0], at[1]);
    (s.add_circle(c, r), c)
}

/// 固定した線の端から引いた線に水平・垂直を付けても、固定した線は 1 桁も動かず、足した線だけが動く。
#[test]
fn leveling_a_line_from_a_fixed_line_moves_only_the_new_line() {
    let (p, q) = ([3.1, 4.7], [23.3, 11.9]);
    // 引いた線の始まりが同じ点か、一致の拘束でつながるか。固定した線の拘束が先か後か
    for shared in [true, false] {
        for fix_last in [true, false] {
            for (to, level) in [([50.0, 14.0], true), ([25.0, 40.0], false)] {
                for backwards in [true, false] {
                    let case = format!("{shared} {fix_last} {level} {backwards}");
                    let mut s = Sketch::default();
                    let (a, b) = (s.add_point(p[0], p[1]), s.add_point(q[0], q[1]));
                    s.add_line(a, b);
                    let fix = |s: &mut Sketch| {
                        s.add_constraint(K::Fix { point: a });
                        s.add_constraint(K::Fix { point: b });
                    };
                    if !fix_last {
                        fix(&mut s);
                    }
                    let from = if shared {
                        b
                    } else {
                        let c = s.add_point(q[0], q[1]);
                        s.add_constraint(K::Coincident { a: b, b: c });
                        c
                    };
                    let end = s.add_point(to[0], to[1]);
                    let line = if backwards {
                        s.add_line(end, from)
                    } else {
                        s.add_line(from, end)
                    };
                    s.add_constraint(if level {
                        K::Horizontal { line }
                    } else {
                        K::Vertical { line }
                    });
                    if fix_last {
                        fix(&mut s);
                    }
                    let sol = solve(&s, &values_of(&s)).unwrap();
                    assert!(fits(&sol), "{case}: {:?}", sol.status);
                    assert_eq!(sol.dof, 1, "{case}: 長さだけが残る");
                    assert_eq!((sol.points[&a], sol.points[&b]), (p, q), "{case}");
                    let (f, e) = (sol.points[&from], sol.points[&end]);
                    let axis = usize::from(level);
                    assert!((f[axis] - e[axis]).abs() < 1e-6, "{case}: {f:?} {e:?}");
                    assert!(gap(f, q) < 1e-6, "{case}: 端はつながったまま {f:?}");
                    assert!(
                        gap(e, to) < 1.01 * (to[axis] - q[axis]).abs(),
                        "{case}: {e:?}"
                    );
                }
            }
        }
    }
}

/// 等しい 2 つの円に、外側の接線も間を横切る接線も引ける。
#[test]
fn a_line_can_touch_two_equal_circles() {
    // (円 1 の側, 円 2 の側): 同じ側なら外側の接線、違えば間を横切る接線
    for (s1, s2) in [(1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)] {
        for (fixed, on_circle, equal_last) in [
            (true, false, false),
            (true, true, false),
            (true, true, true),
            (false, false, true),
            (false, true, false),
        ] {
            let case = format!("{s1} {s2} {fixed} {on_circle} {equal_last}");
            let mut s = Sketch::default();
            let (c1, m1) = circle(&mut s, [0.0, 0.0], 5.0);
            let (c2, m2) = circle(&mut s, [30.0, 4.0], 5.0);
            // 接する所から少し外れた線
            let a = s.add_point(0.4, 5.3 * s1);
            let b = s.add_point(29.5, 4.0 + 4.8 * s2);
            let line = s.add_line(a, b);
            let equal = K::Equal { a: c1, b: c2 };
            if !equal_last {
                s.add_constraint(equal.clone());
            }
            if fixed {
                s.add_constraint(K::Fix { point: m1 });
                s.add_constraint(K::Fix { point: m2 });
            }
            for (p, c) in [(a, c1), (b, c2)] {
                if on_circle {
                    s.add_constraint(K::PointOnCircle {
                        point: p,
                        circle: c,
                    });
                }
                s.add_constraint(K::Tangent { line, circle: c });
            }
            if equal_last {
                s.add_constraint(equal);
            }
            let sol = solve(&s, &values_of(&s)).unwrap();
            assert!(fits(&sol), "{case}: {:?}", sol.status);
            let (r1, r2) = (sol.radii[&c1], sol.radii[&c2]);
            assert!((r1 - r2).abs() < 1e-6, "{case}: {r1} {r2}");
            assert!((r1 - 5.0).abs() < 0.5, "{case}: 大きさを保つ {r1}");
            let (p, q) = (sol.points[&a], sol.points[&b]);
            let l = gap(p, q);
            for (m, side, r) in [(m1, s1, r1), (m2, s2, r2)] {
                let c = sol.points[&m];
                // 線が中心より上(side = 1)なら負
                let d = ((q[0] - p[0]) * (c[1] - p[1]) - (q[1] - p[1]) * (c[0] - p[0])) / l;
                assert!((d + side * r).abs() < 1e-6, "{case}: {d} {r}");
            }
        }
    }
}

/// どの図形にも使われていない点。
fn loose_points(s: &Sketch) -> Vec<EntityId> {
    let used: BTreeSet<EntityId> = s.entities.iter().flat_map(|e| e.points()).collect();
    s.entities
        .iter()
        .filter(|e| matches!(e, Entity::Point { .. }) && !used.contains(&e.id()))
        .map(Entity::id)
        .collect()
}

/// `held` を `steps` へ順に引いて放す(放した形を保存する)。コマごとに `check` を呼ぶ。
fn drag(s: &mut Sketch, held: EntityId, steps: &[P2], check: impl Fn(&Sketch, &Solution, P2)) {
    let v = values_of(s);
    let mut last: Option<Solution> = None;
    for &to in steps {
        let mut m = s.clone();
        m.set_point(held, to[0], to[1]);
        let sol = solve_dragging(s, &m, &v, &[held].into(), last.as_ref()).unwrap();
        check(s, &sol, to);
        last = Some(sol);
    }
    s.adopt_solution(&last.expect("1 コマは引いた"));
}

/// オフセットの元の曲線を引いて戻しても、写しの途中の点が置き去りにならない。
#[test]
fn dragging_the_source_of_an_offset_leaves_no_stray_points() {
    let mut s = Sketch::default();
    let pts: Vec<_> = [[0.0, 0.0], [10.0, 5.0], [20.0, 0.0], [30.0, 5.0]]
        .iter()
        .map(|p| (None, *p))
        .collect();
    let source = s.add_spline(&pts, false, false).unwrap();
    let copy = s.offset(&[source], 1.0, "1 mm", true)[0];
    let ends = |s: &Sketch, id| s.entity(id).unwrap().points();
    let held = ends(&s, source)[1];
    for to in [[10.0, 14.0], [10.0, 5.0], [12.0, 9.0], [10.0, 5.0]] {
        let from = s.pos(held).unwrap();
        let steps: Vec<P2> = (1..=3)
            .map(|k| k as f64 / 3.0)
            .map(|t| {
                [
                    from[0] + (to[0] - from[0]) * t,
                    from[1] + (to[1] - from[1]) * t,
                ]
            })
            .collect();
        drag(&mut s, held, &steps, |_, sol, to| {
            assert!(fits(sol), "{to:?}: {:?} {:?}", sol.status, sol.offset_fault);
        });
        assert_eq!(loose_points(&s), vec![], "{to:?}");
        let points = s
            .entities
            .iter()
            .filter(|e| matches!(e, Entity::Point { .. }))
            .count();
        assert_eq!(
            points,
            ends(&s, source).len() + ends(&s, copy).len(),
            "{to:?}"
        );
    }
}

/// オフセットの元の線を消す・トリムしても、使われない点が残らない。
#[test]
fn trimming_the_source_of_an_offset_leaves_no_stray_points() {
    for round in [false, true] {
        for side in 0..4 {
            for whole in [false, true] {
                let mut s = Sketch::default();
                let l = s
                    .add_rectangle((None, [0.0, 0.0]), (None, [20.0, 10.0]))
                    .unwrap();
                s.offset_corners(&l, 2.0, "2 mm", true, round);
                let (at, cut) = match side {
                    0 => ([4.0, 0.0], [[10.0, -1.0], [10.0, 1.0]]),
                    1 => ([20.0, 2.0], [[19.0, 5.0], [21.0, 5.0]]),
                    2 => ([4.0, 10.0], [[10.0, 9.0], [10.0, 11.0]]),
                    _ => ([0.0, 2.0], [[-1.0, 5.0], [1.0, 5.0]]),
                };
                if !whole {
                    let [a, b] = cut.map(|p| s.add_point(p[0], p[1]));
                    s.add_line(a, b);
                }
                assert!(s.trim(l[side], at));
                let case = format!("{round} {side} {whole}");
                assert_eq!(loose_points(&s), vec![], "{case}");
                let sol = solve(&s, &values_of(&s)).unwrap();
                assert!(fits(&sol), "{case}: {:?}", sol.status);
            }
        }
    }
    for free in [false, true] {
        let mut s = Sketch::default();
        let id = if free {
            s.add_ellipse((None, [0.0, 0.0]), (None, [20.0, 0.0]), [0.0, 12.0])
                .unwrap()
        } else {
            circle(&mut s, [0.0, 0.0], 12.0).0
        };
        s.offset(&[id], 1.0, "1 mm", true);
        let [a, b] = [[-30.0, 0.5], [30.0, 0.5]].map(|p| s.add_point(p[0], p[1]));
        s.add_line(a, b);
        assert!(s.trim(id, [0.0, 12.0]));
        assert_eq!(loose_points(&s), vec![], "曲線 {free}");
    }
}

/// 縦の軸(固定)について写した形。
fn mirrored(make: impl Fn(&mut Sketch) -> EntityId) -> (Sketch, EntityId, EntityId) {
    let mut s = Sketch::default();
    let (a, b) = (s.add_point(0.0, -50.0), s.add_point(0.0, 50.0));
    let axis = s.add_line(a, b);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Fix { point: b });
    let id = make(&mut s);
    let made = s.mirror(&[id], axis);
    let copy = *made.last().unwrap();
    (s, id, copy)
}

/// 曲線の上の等間隔の点。
fn along(s: &Sketch, sol: &Solution, id: EntityId) -> Vec<P2> {
    let mut t = s.clone();
    t.adopt_solution(sol);
    let segs: Vec<_> = entity_segments(&t, sol, true)
        .into_iter()
        .filter(|(e, _)| *e == id)
        .map(|(_, g)| g)
        .collect();
    assert!(!segs.is_empty(), "{id:?}");
    segs.iter()
        .flat_map(|g| {
            let mut line = g.polyline(16);
            line.push(g.end_point());
            line
        })
        .collect()
}

/// 2 つの曲線が、縦の軸について互いの写しになっている(どちらの点も、写すともう一方の上にある)。
fn assert_mirror(s: &Sketch, sol: &Solution, a: EntityId, b: EntityId, case: &str) {
    let (p, q) = (along(s, sol, a), along(s, sol, b));
    let away = |p: P2, line: &[P2]| {
        line.windows(2)
            .map(|w| {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                let t = ((p[0] - w[0][0]) * d[0] + (p[1] - w[0][1]) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]).max(1e-30);
                let t = t.clamp(0.0, 1.0);
                gap(p, [w[0][0] + d[0] * t, w[0][1] + d[1] * t])
            })
            .fold(f64::INFINITY, f64::min)
    };
    for (from, to) in [(&p, &q), (&q, &p)] {
        for x in from.iter() {
            let d = away([-x[0], x[1]], to);
            assert!(d < 0.05, "{case}: {x:?} の写しが {d} mm 離れる");
        }
    }
}

/// ミラーした曲線の片方のどの点を引いても、両側が同じ形のままでいる。
#[test]
fn dragging_one_side_of_a_mirrored_curve_keeps_both_sides_alike() {
    type Make = fn(&mut Sketch) -> EntityId;
    let shapes: [(&str, Make); 8] = [
        ("線分", |s| {
            let (a, b) = (s.add_point(10.0, 0.0), s.add_point(25.0, 8.0));
            s.add_line(a, b)
        }),
        ("円", |s| circle(s, [20.0, 0.0], 6.0).0),
        ("円弧", |s| {
            let c = s.add_point(20.0, 0.0);
            let (a, b) = (s.add_point(28.0, 0.0), s.add_point(20.0, 8.0));
            s.add_arc(c, a, b)
        }),
        ("半円を超える円弧", |s| {
            let c = s.add_point(20.0, 0.0);
            let (a, b) = (s.add_point(28.0, 0.0), s.add_point(20.0, -8.0));
            s.add_arc(c, a, b)
        }),
        ("通る点のスプライン", |s| {
            let p = [[8.0, 0.0], [14.0, 9.0], [22.0, 2.0], [30.0, 10.0]];
            s.add_spline(&p.map(|p| (None, p)), false, false).unwrap()
        }),
        ("制御点のスプライン", |s| {
            let p = [[8.0, 0.0], [14.0, 9.0], [22.0, 2.0], [30.0, 10.0]];
            s.add_spline(&p.map(|p| (None, p)), true, false).unwrap()
        }),
        ("楕円", |s| {
            s.add_ellipse((None, [25.0, 0.0]), (None, [35.0, 3.0]), [24.0, 5.0])
                .unwrap()
        }),
        ("円錐曲線", |s| {
            s.add_conic(
                (None, [8.0, 0.0]),
                (None, [30.0, 2.0]),
                (None, [18.0, 20.0]),
                0.6,
            )
            .unwrap()
        }),
    ];
    for (name, make) in shapes {
        let (s, id, copy) = mirrored(make);
        let v = values_of(&s);
        assert_mirror(&s, &solve(&s, &v).unwrap(), id, copy, name);
        for side in [id, copy] {
            for held in s.entity(side).unwrap().points() {
                let mut t = s.clone();
                let from = t.pos(held).unwrap();
                let case = format!("{name} の {held:?}");
                let steps = [
                    [1.0, 0.5],
                    [2.0, 1.0],
                    [3.0, 3.0],
                    [2.0, 4.0],
                    [0.5, 5.0],
                    [-1.0, 4.0],
                    [-2.0, 2.0],
                    [-3.0, 0.0],
                    [-3.0, -2.0],
                ]
                .map(|d| [from[0] + d[0], from[1] + d[1]]);
                drag(&mut t, held, &steps, |s, sol, to| {
                    assert!(fits(sol), "{case} {to:?}: {:?}", sol.status);
                    assert_mirror(s, sol, id, copy, &format!("{case} {to:?}"));
                });
                // 引いた物が動いたこと(動かなければ同じ形なのは当たり前)。形の崩れる手前で 1 コマ
                // 遅れることがあり、その量は計算の末の桁で変わるので、カーソルとの差では見ない
                let moved = gap(t.pos(held).unwrap(), from);
                assert!(moved > 1.0, "{case}: {moved} mm しか動かない");
                let again = solve(&t, &v).unwrap();
                assert_mirror(&t, &again, id, copy, &format!("{case} 放した後"));
            }
        }
    }
}
