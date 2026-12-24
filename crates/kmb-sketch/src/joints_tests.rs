use super::*;
use crate::import::{Place, Shape};
use crate::model::ConstraintKind as K;
use crate::{dimension_values, solve};

type P2 = [f64; 2];

fn solved(s: &Sketch) -> Solution {
    let v = dimension_values(s, &|_| None).unwrap();
    solve(s, &v).unwrap()
}

fn line(s: &mut Sketch, a: P2, b: P2) -> EntityId {
    let (a, b) = (s.add_point(a[0], a[1]), s.add_point(b[0], b[1]));
    s.add_line(a, b)
}

fn ends(s: &Sketch, id: EntityId) -> (EntityId, EntityId) {
    s.entity(id).and_then(Entity::ends).unwrap()
}

fn near(a: P2, b: P2) -> bool {
    len(sub(a, b)) < 1e-6
}

fn segment(s: &Sketch, id: EntityId) -> (P2, P2) {
    let (a, b) = ends(s, id);
    let sol = solved(s);
    (sol.points[&a], sol.points[&b])
}

/// 端の順によらず、線分が `p`・`q` の間にあるか。
fn spans(s: &Sketch, id: EntityId, p: P2, q: P2) -> bool {
    let (a, b) = segment(s, id);
    near(a, p) && near(b, q) || near(a, q) && near(b, p)
}

const CORNERS: [P2; 4] = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];

/// 1 本ずつ描いた長方形。`tied` なら端を一致の拘束で結び、偽なら位置を重ねるだけ。
/// 1 本おきに逆向きに描く。
fn loose_rectangle(tied: bool) -> (Sketch, Vec<EntityId>) {
    let mut s = Sketch::default();
    let ids: Vec<EntityId> = (0..4)
        .map(|i| {
            let (p, q) = (CORNERS[i], CORNERS[(i + 1) % 4]);
            if i % 2 == 0 {
                line(&mut s, p, q)
            } else {
                line(&mut s, q, p)
            }
        })
        .collect();
    if tied {
        let all: Vec<EntityId> = ids
            .iter()
            .flat_map(|l| <[_; 2]>::from(ends(&s, *l)))
            .collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                if near(s.pos(*a).unwrap(), s.pos(*b).unwrap()) {
                    s.add_constraint(K::Coincident { a: *a, b: *b });
                }
            }
        }
    }
    (s, ids)
}

/// `made` の線分が、角 `corners` を順に結ぶ 1 つの閉じた輪郭(端の点を共有する)か。
fn is_outline(s: &Sketch, made: &[EntityId], corners: &[P2]) {
    assert_eq!(made.len(), corners.len());
    let mut uses = BTreeMap::new();
    for id in made {
        let (a, b) = ends(s, *id);
        *uses.entry(a).or_insert(0) += 1;
        *uses.entry(b).or_insert(0) += 1;
    }
    assert!(
        uses.values().all(|n| *n == 2),
        "端を共有して閉じる: {uses:?}"
    );
    for i in 0..corners.len() {
        let (p, q) = (corners[i], corners[(i + 1) % corners.len()]);
        assert!(
            made.iter().any(|id| spans(s, *id, p, q)),
            "{p:?} から {q:?} の線がある"
        );
    }
}

const OUTER: [P2; 4] = [[-2.0, -2.0], [22.0, -2.0], [22.0, 12.0], [-2.0, 12.0]];

/// 確かめること: 1 本ずつ描いて端を合わせた長方形(一致の拘束で結んだ物、位置を重ねただけの物)を
/// 外と内へずらすと、交わる所で角のつながった 1 つの長方形になる。
#[test]
fn an_outline_of_separate_lines_is_offset_as_one_loop() {
    for tied in [true, false] {
        for (outward, want) in [
            (true, OUTER),
            (false, [[2.0, 2.0], [18.0, 2.0], [18.0, 8.0], [2.0, 8.0]]),
        ] {
            let (mut s, ids) = loose_rectangle(tied);
            let (made, why) = s.offset_corners_why(&ids, 2.0, "2 mm", outward, false);
            assert_eq!(why, None, "一致 {tied}");
            is_outline(&s, &made, &want);
        }
    }
}

/// 確かめること: 読み込んだ形(DXF の線と円弧)を、端の点が別々のまま 1 本ずつ入れた角丸の輪郭でも、
/// 外へずらすと線と円弧が端でつながったまま、円弧の半径だけが大きくなる。まとめて入れた物も同じ。
#[test]
fn an_imported_outline_keeps_its_shape_when_offset() {
    let shapes = [
        Shape::Line {
            a: [0.0, 0.0],
            b: [17.0, 0.0],
        },
        Shape::Arc {
            center: [17.0, 3.0],
            radius: 3.0,
            start: -std::f64::consts::FRAC_PI_2,
            end: 0.0,
        },
        Shape::Line {
            a: [20.0, 3.0],
            b: [20.0, 10.0],
        },
        Shape::Line {
            a: [0.0, 10.0],
            b: [20.0, 10.0],
        },
        Shape::Line {
            a: [0.0, 10.0],
            b: [0.0, 0.0],
        },
    ];
    for apart in [true, false] {
        let mut s = Sketch::default();
        let ids: Vec<EntityId> = if apart {
            shapes
                .iter()
                .flat_map(|x| s.insert_shapes(std::slice::from_ref(x), Place::default()))
                .collect()
        } else {
            s.insert_shapes(&shapes, Place::default())
        };
        assert_eq!(ids.len(), 5);
        let sol = solved(&s);
        assert_eq!(s.chain_of(&sol, ids[0]).len(), 5, "全部が 1 つの連なり");
        let (made, why) = s.offset_corners_why(&ids, 2.0, "2 mm", true, false);
        assert_eq!((made.len(), why), (5, None), "別々 {apart}");
        assert!(
            spans(&s, made[0], [-2.0, -2.0], [17.0, -2.0])
                || made.iter().any(|id| {
                    matches!(s.entity(*id), Some(Entity::Line { .. }))
                        && spans(&s, *id, [-2.0, -2.0], [17.0, -2.0])
                })
        );
        let sol = solved(&s);
        let arc = made
            .iter()
            .find_map(|id| match s.entity(*id) {
                Some(Entity::Arc { center, start, .. }) => Some((*center, *start)),
                _ => None,
            })
            .expect("円弧の写し");
        let r = len(sub(sol.points[&arc.0], sol.points[&arc.1]));
        assert!((r - 5.0).abs() < 1e-6, "半径 {r}");
        let mut uses = BTreeMap::new();
        for id in &made {
            let (a, b) = ends(&s, *id);
            *uses.entry(a).or_insert(0) += 1;
            *uses.entry(b).or_insert(0) += 1;
        }
        assert!(uses.values().all(|n| *n == 2), "閉じた輪郭: {uses:?}");
    }
}

/// 確かめること: 端を一致の拘束で結んだ輪郭を角を丸めてずらし、元の 1 本を消しても、残りの写しは
/// 元に付いたまま動かない(端の点を共有する輪郭と同じ)。
#[test]
fn removing_one_source_line_keeps_the_other_copies_in_place() {
    let (mut s, ids) = loose_rectangle(true);
    let (made, _) = s.offset_corners_why(&ids, 2.0, "2 mm", true, true);
    assert_eq!(made.len(), 8, "線 4 本と角の円弧 4 つ");
    let before = solved(&s);
    s.adopt_solution(&before);
    s.remove_entities(&[ids[1]]);
    let after = solved(&s);
    for id in &made {
        let (a, b) = ends(&s, *id);
        for p in [a, b] {
            assert!(near(before.points[&p], after.points[&p]), "{p} が動いた");
        }
    }
}

/// 確かめること: 離れた 2 本は交わる所まで延ばして丸める。押した所によらない。
#[test]
fn two_lines_apart_are_extended_to_their_corner_and_filleted() {
    let mut s = Sketch::default();
    let l1 = line(&mut s, [0.0, 0.0], [8.0, 0.0]);
    let l2 = line(&mut s, [10.0, 3.0], [10.0, 20.0]);
    let corner = s.corner_of_lines([(l1, [1.0, 0.0]), (l2, [10.0, 19.0])]);
    assert!(near(s.pos(corner.unwrap()).unwrap(), [10.0, 0.0]));
    assert!(s.fillet_corner(corner.unwrap(), 2.0, "2 mm").is_some());
    assert!(
        spans(&s, l1, [0.0, 0.0], [8.0, 0.0]),
        "{:?}",
        segment(&s, l1)
    );
    assert!(
        spans(&s, l2, [10.0, 2.0], [10.0, 20.0]),
        "{:?}",
        segment(&s, l2)
    );
    let arcs = s
        .entities
        .iter()
        .filter(|e| matches!(e, Entity::Arc { .. }));
    assert_eq!(arcs.count(), 1);
}

/// 確かめること: 交差した 2 本は、押した側を残して切ってから丸める・面取りする。
#[test]
fn two_crossing_lines_keep_the_clicked_sides() {
    for (at1, at2, far1, far2) in [
        ([9.0, 0.0], [0.0, 9.0], [10.0, 0.0], [0.0, 10.0]),
        ([-9.0, 0.0], [0.0, 9.0], [-10.0, 0.0], [0.0, 10.0]),
        ([-9.0, 0.0], [0.0, -9.0], [-10.0, 0.0], [0.0, -10.0]),
    ] {
        let mut s = Sketch::default();
        let l1 = line(&mut s, [-10.0, 0.0], [10.0, 0.0]);
        let l2 = line(&mut s, [0.0, -10.0], [0.0, 10.0]);
        let corner = s.corner_of_lines([(l1, at1), (l2, at2)]).unwrap();
        let mut t = s.clone();
        assert!(s.fillet_corner(corner, 3.0, "3 mm").is_some());
        assert!(spans(&s, l1, scale(far1, 0.3), far1));
        assert!(spans(&s, l2, scale(far2, 0.3), far2));
        let chamfer = crate::Chamfer::Equal {
            d: 3.0,
            value: "3 mm".into(),
        };
        assert!(t.chamfer_corner_with(corner, Some(l1), &chamfer).is_some());
        assert!(spans(&t, l1, scale(far1, 0.3), far1));
    }
}

/// 確かめること: 端がもう 1 本の途中に乗っている 2 本(T 字)は、乗せた端を角にする。端を線の上に
/// 乗せる拘束があっても余分な拘束を残さない。
#[test]
fn a_line_resting_on_another_becomes_the_corner() {
    let mut s = Sketch::default();
    let bar = line(&mut s, [-10.0, 0.0], [10.0, 0.0]);
    let post = line(&mut s, [2.0, 0.0], [2.0, 10.0]);
    let foot = ends(&s, post).0;
    s.add_constraint(K::PointOnLine {
        point: foot,
        line: bar,
    });
    let corner = s.corner_of_lines([(bar, [9.0, 0.0]), (post, [2.0, 9.0])]);
    assert_eq!(corner, Ok(foot));
    assert!(spans(&s, bar, [2.0, 0.0], [10.0, 0.0]));
    assert!(s.constraints.is_empty(), "{:?}", s.constraints);
}

/// 確かめること: 延ばす端をほかの線と共有し、固定していても、その点と相手の線は動かず、延ばした線は
/// そこを通り続ける。
#[test]
fn the_old_end_stays_for_what_uses_it() {
    let mut s = Sketch::default();
    let l1 = line(&mut s, [0.0, 0.0], [6.0, 0.0]);
    let old = ends(&s, l1).1;
    let top = s.add_point(6.0, 9.0);
    let other = s.add_line(old, top);
    s.add_constraint(K::Fix { point: old });
    let l2 = line(&mut s, [10.0, 3.0], [10.0, 20.0]);
    s.corner_of_lines([(l1, [1.0, 0.0]), (l2, [10.0, 9.0])])
        .unwrap();
    assert!(spans(&s, l1, [0.0, 0.0], [10.0, 0.0]));
    assert!(spans(&s, other, [6.0, 0.0], [6.0, 9.0]));
    assert!(
        s.constraints
            .iter()
            .any(|c| c.kind == K::Fix { point: old })
    );
    assert!(s.constraints.iter().any(|c| c.kind
        == K::PointOnLine {
            point: old,
            line: l1
        }));
}

/// 確かめること: 平行な 2 本と、長さか両端の間の寸法・中点・等しい長さで決まった線は、理由を分けて
/// 断り、スケッチを変えない。延ばさない側の線の長さは断る理由にしない。
#[test]
fn parallel_and_held_lines_are_refused_without_changes() {
    let mut s = Sketch::default();
    let l1 = line(&mut s, [0.0, 0.0], [8.0, 0.0]);
    let l2 = line(&mut s, [0.0, 5.0], [8.0, 5.0]);
    let before = s.clone();
    let made = s.corner_of_lines([(l1, [1.0, 0.0]), (l2, [1.0, 5.0])]);
    assert_eq!(made, Err(CornerRefusal::Parallel));
    assert_eq!(s, before);

    let (a, b) = ends(&s, l1);
    let middle = s.add_point(4.0, 0.0);
    let l3 = line(&mut s, [10.0, 3.0], [10.0, 11.0]);
    let value = || "8 mm".to_string();
    for kind in [
        K::Length {
            line: l1,
            value: value(),
        },
        K::Distance {
            a,
            b,
            value: value(),
        },
        K::HorizontalDistance {
            a,
            b,
            value: value(),
        },
        K::Midpoint {
            point: middle,
            line: l1,
        },
        K::Equal { a: l1, b: l3 },
    ] {
        let mut t = s.clone();
        t.add_constraint(kind.clone());
        let before = t.clone();
        let made = t.corner_of_lines([(l1, [1.0, 0.0]), (l3, [10.0, 9.0])]);
        assert_eq!(made, Err(CornerRefusal::Held), "{kind:?}");
        assert_eq!(t, before);
    }
    // 端がもう角にある線は、長さが決まっていても相手だけを延ばす
    let l4 = line(&mut s, [8.0, 2.0], [8.0, 9.0]);
    s.add_constraint(K::Length {
        line: l1,
        value: value(),
    });
    assert_eq!(
        s.corner_of_lines([(l1, [1.0, 0.0]), (l4, [8.0, 8.0])]),
        Ok(b)
    );
    assert!(spans(&s, l4, [8.0, 0.0], [8.0, 9.0]));
}

/// 確かめること: 間の点を通して一致で結ばれた端も 1 つの角として丸められ、上限の半径も出る。
/// つなぎ替えた端に付いた寸法は、角の位置を決め続ける。
#[test]
fn ends_tied_through_another_point_make_a_corner() {
    let mut s = Sketch::default();
    let l1 = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let l2 = line(&mut s, [10.0, 0.0], [10.0, 10.0]);
    let (start, p) = ends(&s, l1);
    let q = ends(&s, l2).0;
    let hub = s.add_point(10.0, 0.0);
    s.add_constraint(K::Coincident { a: p, b: hub });
    s.add_constraint(K::Coincident { a: hub, b: q });
    s.add_constraint(K::HorizontalDistance {
        a: start,
        b: q,
        value: "10 mm".into(),
    });
    let sol = solved(&s);
    assert_eq!(s.lines_meeting_at(&sol, hub), vec![l1, l2]);
    let limit = s.corner_limits(p).expect("角").0;
    assert!((limit - 10.0).abs() < 1e-9);
    assert!(s.fillet_corner(p, 2.0, "2 mm").is_some());
    assert!(spans(&s, l1, [0.0, 0.0], [8.0, 0.0]));
    assert!(spans(&s, l2, [10.0, 2.0], [10.0, 10.0]));
    assert!(
        s.constraints
            .iter()
            .any(|c| matches!(c.kind, K::HorizontalDistance { .. })),
        "寸法が残る"
    );
}
