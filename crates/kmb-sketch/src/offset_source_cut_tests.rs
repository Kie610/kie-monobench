//! オフセットの元の線をトリム・破断で切ったり消したりした後も、写しの形とつながりが保たれるかの試験。
//! 切った後の写しが元と同じ距離にあること、距離の寸法を変えると写しが付いて来ること、残った元の線を
//! 動かせることを、寸法の値を変えて解いて確かめる。

use crate::*;
use std::collections::HashMap;

/// 解いた結果を座標に写し、描く画面と同じく、次の編集を解けた位置から始める。
/// `set` の寸法だけ値を変え、ほかの寸法は今の形で測った値のままにする。
fn settle(s: &mut Sketch, set: &[(ConstraintId, f64)]) -> SolveStatus {
    let here = Solution {
        status: SolveStatus::WellConstrained,
        dof: 0,
        points: s
            .entities
            .iter()
            .filter_map(|e| match e {
                Entity::Point { id, x, y } => Some((*id, [*x, *y])),
                _ => None,
            })
            .collect(),
        radii: s
            .entities
            .iter()
            .filter_map(|e| match e {
                Entity::Circle { id, radius, .. } => Some((*id, *radius)),
                _ => None,
            })
            .collect(),
        fixed: Default::default(),
        lone: vec![],
        iterations: 0,
        max_residual: 0.0,
        measured: Default::default(),
        copies: Default::default(),
        offset_fault: None,
        beyond_half: Default::default(),
        angles: Default::default(),
        folded: vec![],
    };
    let mut values: HashMap<ConstraintId, f64> = s
        .constraints
        .iter()
        .filter(|c| c.kind.value().is_some())
        .map(|c| (c.id, measure(s, &here, &c.kind).expect("測れる")))
        .collect();
    values.extend(set.iter().copied());
    let sol = solve(s, &values).expect("解ける");
    s.adopt_solution(&sol);
    sol.status
}

fn ok(status: &SolveStatus) -> bool {
    matches!(
        status,
        SolveStatus::WellConstrained | SolveStatus::UnderConstrained { .. }
    )
}

fn cross_line(s: &mut Sketch, a: [f64; 2], b: [f64; 2]) -> EntityId {
    let (p, q) = (s.add_point(a[0], a[1]), s.add_point(b[0], b[1]));
    s.add_line(p, q)
}

fn ends(s: &Sketch, id: EntityId) -> [[f64; 2]; 2] {
    let (a, b) = s.entity(id).and_then(Entity::ends).expect("端のある曲線");
    [s.pos(a).unwrap(), s.pos(b).unwrap()]
}

/// 点から線分を延ばした直線までの距離。
fn to_line(s: &Sketch, p: [f64; 2], line: EntityId) -> f64 {
    let [a, b] = ends(s, line);
    let d = [b[0] - a[0], b[1] - a[1]];
    ((p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0]).abs() / d[0].hypot(d[1])
}

/// 写しの線分 `copy` の両端が、元の線分 `from` から `d` の所にある。
fn assert_beside(s: &Sketch, copy: EntityId, from: EntityId, d: f64, case: &str) {
    for p in ends(s, copy) {
        let gap = to_line(s, p, from);
        assert!((gap - d).abs() < 1e-6, "{case}: {copy:?} は {gap} mm");
    }
}

fn radius(s: &Sketch, id: EntityId) -> f64 {
    match s.entity(id) {
        Some(Entity::Circle { radius, .. }) => *radius,
        Some(Entity::Arc { center, start, .. }) => {
            let (c, p) = (s.pos(*center).unwrap(), s.pos(*start).unwrap());
            (c[0] - p[0]).hypot(c[1] - p[1])
        }
        e => panic!("円か円弧: {e:?}"),
    }
}

/// オフセットの距離の寸法(2 点の長さなど、ほかの寸法は除く)。
fn distances(s: &Sketch) -> Vec<ConstraintId> {
    s.constraints
        .iter()
        .filter(|c| {
            matches!(
                c.kind,
                ConstraintKind::PointLineDistance { .. } | ConstraintKind::CircleDistance { .. }
            )
        })
        .map(|c| c.id)
        .collect()
}

fn lines(s: &Sketch) -> Vec<EntityId> {
    s.entities
        .iter()
        .filter(|e| matches!(e, Entity::Line { .. }))
        .map(Entity::id)
        .collect()
}

/// 20×10 の矩形(下・右・上・左)と、その写し。
fn rectangle(out: bool, round: bool) -> (Sketch, [EntityId; 4], Vec<EntityId>) {
    let mut s = Sketch::default();
    let l = s
        .add_rectangle((None, [0.0, 0.0]), (None, [20.0, 10.0]))
        .unwrap();
    let new = s.offset_corners(&l, 2.0, "2 mm", out, round);
    (s, l, new)
}

impl Sketch {
    /// 線分なら両端の位置。
    fn segment_like(&self, id: EntityId) -> Option<[[f64; 2]; 2]> {
        matches!(self.entity(id), Some(Entity::Line { .. })).then(|| ends(self, id))
    }
}

/// 線分の両端の点。
fn end_ids(s: &Sketch, id: EntityId) -> [EntityId; 2] {
    let (a, b) = s.entity(id).and_then(Entity::ends).unwrap();
    [a, b]
}

#[test]
fn trimming_one_end_of_the_source_keeps_the_copies_beside_it() {
    for (out, round) in [(true, false), (true, true), (false, false)] {
        let case = format!("外 {out}・丸め {round}");
        let (mut s, l, new) = rectangle(out, round);
        cross_line(&mut s, [8.0, -1.0], [8.0, 1.0]);
        let before = lines(&s);
        let drawn: Vec<_> = new.iter().map(|id| ends(&s, *id)).collect();
        assert!(s.trim(l[0], [2.0, 0.0]));
        assert!(ok(&settle(&mut s, &[])), "{case}");
        let after: Vec<_> = new.iter().map(|id| ends(&s, *id)).collect();
        for (a, b) in drawn.iter().flatten().zip(after.iter().flatten()) {
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "{case}: 動かない");
        }
        let piece = lines(&s).into_iter().find(|i| !before.contains(i)).unwrap();
        // 残った片を傾ける(水平を外して右の端を上げる)と、写しも傾いて同じ距離のまま
        s.constraints
            .retain(|c| c.kind != ConstraintKind::Horizontal { line: piece });
        let [m, right] = end_ids(&s, piece);
        s.add_constraint(ConstraintKind::Fix { point: m });
        let [x, y] = s.pos(right).unwrap();
        s.set_point(right, x, y + 1.0);
        s.add_constraint(ConstraintKind::Fix { point: right });
        let dim = distances(&s);
        assert_eq!(dim.len(), 1, "{case}");
        assert!(ok(&settle(&mut s, &[(dim[0], 2.0)])), "{case}");
        assert!((s.pos(right).unwrap()[1] - 1.0).abs() < 1e-6, "{case}");
        assert_beside(&s, new[0], piece, 2.0, &case);
        // 距離の寸法を変えると、全部の写しが付いて来る
        assert!(ok(&settle(&mut s, &[(dim[0], 3.0)])), "{case}");
        for (copy, from) in new.iter().zip([piece, l[1], l[2], l[3]]) {
            assert_beside(&s, *copy, from, 3.0, &case);
        }
    }
}

#[test]
fn the_end_left_alone_by_a_trim_moves_without_the_rounded_copy() {
    // 左の辺の下の端は、下の辺を切ると角でなくなる。丸めた写しを引きずらずに短くできる
    let (mut s, l, new) = rectangle(true, true);
    cross_line(&mut s, [8.0, -1.0], [8.0, 1.0]);
    assert!(s.trim(l[0], [2.0, 0.0]));
    let drawn = ends(&s, new[0]);
    let right = end_ids(&s, l[1])[0];
    s.add_constraint(ConstraintKind::Fix { point: right });
    let len = s.add_constraint(ConstraintKind::Length {
        line: l[3],
        value: "10 mm".into(),
    });
    let top = s.add_constraint(ConstraintKind::Length {
        line: l[1],
        value: "10 mm".into(),
    });
    assert!(ok(&settle(&mut s, &[(len, 6.0), (top, 10.0)])));
    let [a, b] = ends(&s, l[3]);
    assert!(((a[1] - b[1]).abs() - 6.0).abs() < 1e-6);
    for (p, q) in ends(&s, new[0]).iter().zip(drawn) {
        assert!((p[1] - q[1]).abs() < 1e-6, "写しは元の高さのまま");
    }
    for arc in &new[4..] {
        assert!((radius(&s, *arc) - 2.0).abs() < 1e-6);
    }
}

#[test]
fn breaking_the_source_keeps_the_copies_beside_every_piece() {
    for round in [false, true] {
        let case = format!("丸め {round}");
        let (mut s, l, new) = rectangle(true, round);
        cross_line(&mut s, [8.0, -1.0], [8.0, 1.0]);
        let pieces = s.break_at(l[0], [2.0, 0.0]);
        assert_eq!(pieces.len(), 2, "{case}");
        let dim = distances(&s);
        assert_eq!(dim.len(), 1, "{case}");
        assert!(ok(&settle(&mut s, &[(dim[0], 3.0)])), "{case}");
        for p in &pieces {
            assert_beside(&s, new[0], *p, 3.0, &case);
        }
        // 付いている方の片を消しても、同じ直線の残りの片に付いたまま
        s.remove_entities(&pieces[..1]);
        assert!(ok(&settle(&mut s, &[(dim[0], 4.0)])), "{case}");
        for (copy, from) in new.iter().zip([pieces[1], l[1], l[2], l[3]]) {
            assert_beside(&s, *copy, from, 4.0, &case);
        }
    }
}

#[test]
fn removing_a_whole_source_line_leaves_its_copy_and_keeps_the_distance_of_the_others() {
    // 交わる線の無い辺をトリムすると、辺がまるごと消える。距離の寸法は下の辺に付いている
    for round in [false, true] {
        let case = format!("丸め {round}");
        let (mut s, l, new) = rectangle(true, round);
        let dim = distances(&s);
        let drawn = ends(&s, new[0]);
        assert!(s.trim(l[0], [10.0, 0.0]));
        assert!(ok(&settle(&mut s, &[])), "{case}");
        for (p, q) in ends(&s, new[0]).iter().zip(drawn) {
            assert!(
                (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6,
                "{case}: その場に残る"
            );
        }
        assert_eq!(distances(&s), dim, "{case}: 距離の寸法は残りの組へ移る");
        assert!(ok(&settle(&mut s, &[(dim[0], 3.0)])), "{case}");
        for (copy, from) in new[1..].iter().zip(&l[1..]) {
            assert_beside(&s, *copy, *from, 3.0, &case);
        }
    }
}

#[test]
fn trimming_a_circle_or_an_arc_keeps_the_distance_on_both_sides() {
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let circle = s.add_circle(c, 5.0);
    let outer = s.offset(&[circle], 1.0, "1 mm", true)[0];
    let inner = s.offset(&[circle], 1.0, "1 mm", false)[0];
    let dims = distances(&s);
    assert_eq!(dims.len(), 2);
    cross_line(&mut s, [0.0, -5.5], [0.0, 5.5]);
    cross_line(&mut s, [-5.5, 0.0], [-4.5, 0.0]);
    // 円を半分の円弧にし、その円弧をさらに半分にする
    for at in [[5.0, 0.0], [-3.5, 3.5]] {
        let target = s
            .entities
            .iter()
            .find(|e| {
                matches!(e, Entity::Circle { .. } | Entity::Arc { .. })
                    && ![outer, inner].contains(&e.id())
            })
            .unwrap()
            .id();
        assert!(s.trim(target, at));
        assert_eq!(distances(&s), dims, "寸法は 2 つとも残る");
        assert!(ok(&settle(&mut s, &[(dims[0], 2.0), (dims[1], 1.5)])));
        let arc = s
            .entities
            .iter()
            .find(|e| matches!(e, Entity::Arc { .. }))
            .unwrap()
            .id();
        let r = radius(&s, arc);
        assert!((radius(&s, outer) - r - 2.0).abs() < 1e-6);
        assert!((r - radius(&s, inner) - 1.5).abs() < 1e-6);
    }
}

#[test]
fn cutting_a_slot_keeps_its_straight_copies_beside_the_source() {
    // 長穴の線の写しは、接する円弧だけで位置が決まっている。元の線の端や円弧を切り落としても、
    // 残った元の線と平行で同じ距離のまま
    for arc_side in [false, true] {
        let case = format!("円弧を切る {arc_side}");
        let mut s = Sketch::default();
        let l = s
            .add_slot((None, [0.0, 0.0]), (None, [20.0, 0.0]), 2.0)
            .unwrap();
        let new = s.offset(&l, 1.0, "1 mm", true);
        let near = |s: &Sketch, ids: &[EntityId], y: f64| {
            *ids.iter()
                .find(|i| {
                    matches!(s.entity(**i), Some(Entity::Line { .. }))
                        && ends(s, **i).iter().all(|p| (p[1] - y).abs() < 1e-6)
                })
                .expect("線")
        };
        let (from, copy) = (near(&s, &l, 2.0), near(&s, &new, 3.0));
        let piece = if arc_side {
            let arc = *l
                .iter()
                .find(|i| {
                    matches!(s.entity(**i), Some(Entity::Arc { .. })) && ends(&s, **i)[0][0] > 10.0
                })
                .unwrap();
            assert!(s.trim(arc, [22.0, 0.0]));
            from
        } else {
            cross_line(&mut s, [12.0, 1.0], [12.0, 2.5]);
            let before = lines(&s);
            assert!(s.trim(from, [16.0, 2.0]));
            lines(&s).into_iter().find(|i| !before.contains(i)).unwrap()
        };
        assert!(ok(&settle(&mut s, &[])), "{case}");
        // 元の線の右の端だけを少し下げる
        let mut ids = end_ids(&s, piece);
        ids.sort_by(|a, b| s.pos(*a).unwrap()[0].total_cmp(&s.pos(*b).unwrap()[0]));
        let [x, y] = s.pos(ids[1]).unwrap();
        s.set_point(ids[1], x, y - 0.5);
        for p in ids {
            s.add_constraint(ConstraintKind::Fix { point: p });
        }
        let dim = distances(&s);
        assert_eq!(dim.len(), 1, "{case}");
        assert!(ok(&settle(&mut s, &[(dim[0], 1.0)])), "{case}");
        assert_beside(&s, copy, piece, 1.0, &case);
    }
}

#[test]
fn trimming_an_ellipse_leaves_its_offset_in_place() {
    // 楕円の写しは、ずらした点を通るスプラインで、元との拘束を持たない。元を切っても形が残る
    let mut s = Sketch::default();
    let (c, a, b) = (
        s.add_point(0.0, 0.0),
        s.add_point(10.0, 0.0),
        s.add_point(0.0, 5.0),
    );
    let e = s.add_entity(&Entity::Ellipse {
        id: EntityId(0),
        center: c,
        major: a,
        minor: b,
        ends: None,
        construction: false,
    });
    let new = s.offset(&[e], 1.0, "1 mm", true);
    assert_eq!(new.len(), 1);
    let points: Vec<_> = s.entity(new[0]).unwrap().points();
    let drawn: Vec<_> = points.iter().map(|p| s.pos(*p).unwrap()).collect();
    cross_line(&mut s, [3.0, -8.0], [3.0, 8.0]);
    assert!(s.trim(e, [9.0, 1.0]));
    assert!(ok(&settle(&mut s, &[])));
    assert_eq!(s.entity(new[0]).unwrap().points(), points);
    for (p, q) in points.iter().zip(drawn) {
        let p = s.pos(*p).unwrap();
        assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6);
    }
}

#[path = "offset_copy_break_tests.rs"]
mod copy_break;
