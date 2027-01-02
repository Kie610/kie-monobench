//! 確かめること: 写した線を延長すると、その線の方が当てた所まで延び、当てた相手は動かない。下見の端と、
//! 押した後の端は同じ所になる。元の形を変えると、延ばした線も付いて行く。

use crate::ConstraintKind as K;
use crate::*;
use kmb_core::FeatureId;
use std::collections::BTreeMap;

type P2 = [f64; 2];

fn gap(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn source(faces: [&str; 2], shape: RefShape) -> RefItem {
    RefItem {
        source: ProjectionSource::Edge {
            feature: FeatureId(7),
            faces: faces.map(String::from),
        },
        shape,
    }
}

fn line(a: P2, b: P2) -> RefItem {
    source(["top", "s0"], RefShape::Line(a, b))
}

fn polar(r: f64, deg: f64) -> P2 {
    [r * deg.to_radians().cos(), r * deg.to_radians().sin()]
}

/// 原点を中心に、0° から 90° までの円弧。
fn arc(radius: f64) -> RefItem {
    source(
        ["top", "s1"],
        RefShape::Circle {
            center: [0.0, 0.0],
            radius,
            arc: Some((polar(radius, 0.0), polar(radius, 90.0))),
        },
    )
}

fn solved(s: &Sketch, what: &str) -> Solution {
    let sol = solve(s, &s.measured_values(0.0)).unwrap();
    assert!(
        !matches!(
            sol.status,
            SolveStatus::Inconsistent { .. } | SolveStatus::OverConstrained { .. }
        ),
        "{what}: {:?}",
        sol.status
    );
    sol
}

/// 元の形を `refs` に変えて解く。
fn follow(s: &mut Sketch, refs: &[RefItem], what: &str) -> Solution {
    let values = s.measured_values(0.0);
    let r = refresh_projections_with_values(s, refs, &values).unwrap();
    assert_eq!(r, Refreshed::default(), "{what}");
    let sol = solved(s, what);
    s.adopt_solution(&sol);
    sol
}

/// 曲線の始点と終点の、解いた位置。
fn ends(s: &Sketch, sol: &Solution, curve: EntityId) -> [P2; 2] {
    let (a, b) = s.entity(curve).and_then(Entity::ends).unwrap();
    [sol.points[&a], sol.points[&b]]
}

fn assert_ends(got: [P2; 2], want: [P2; 2], what: &str) {
    assert!(
        gap(got[0], want[0]) < 1e-6 && gap(got[1], want[1]) < 1e-6,
        "{what}: {got:?} ≠ {want:?}"
    );
}

/// 点 `at` の近くの端を延長し、元の形 `refs` を変えずに計算し直す。ほかの点と円が動かないことと、
/// 下見の端を確かめる。
fn extend(s: &mut Sketch, refs: &[RefItem], curve: EntityId, at: P2, what: &str) -> Solution {
    let before = solved(s, what);
    let seen = s.extend_preview(&before, curve, at).expect(what);
    let olds: BTreeMap<EntityId, P2> = before.points.clone();
    assert!(s.extend(curve, at), "{what}");
    let sol = follow(s, refs, what);
    for (id, p) in &olds {
        if let Some(q) = sol.points.get(id) {
            assert!(
                gap(*p, *q) < 1e-6,
                "{what}: {id} が {p:?} から {q:?} へ動いた"
            );
        }
    }
    for (id, r) in &before.radii {
        assert!((sol.radii[id] - r).abs() < 1e-6, "{what}: 半径 {id}");
    }
    let tip = *seen.last().unwrap();
    let got = ends(s, &sol, curve);
    assert!(
        got.iter().any(|p| gap(*p, tip) < 1e-6),
        "{what}: 下見の端 {tip:?} と違う {got:?}"
    );
    sol
}

/// 延ばす先に置く相手。
#[derive(Debug, Clone, Copy)]
enum Partner {
    /// 線の途中に当たる
    Line(P2, P2),
    Circle(P2, f64),
}

fn place(s: &mut Sketch, partner: Partner, held: bool) -> EntityId {
    let (id, points) = match partner {
        Partner::Line(a, b) => {
            let (p, q) = (s.add_point(a[0], a[1]), s.add_point(b[0], b[1]));
            (s.add_line(p, q), vec![p, q])
        }
        Partner::Circle(c, r) => {
            let c = s.add_point(c[0], c[1]);
            (s.add_circle(c, r), vec![c])
        }
    };
    if held {
        for point in points {
            s.add_constraint(K::Fix { point });
        }
        if let Partner::Circle(_, r) = partner {
            s.add_constraint(K::Radius {
                circle: id,
                value: format!("{r} mm"),
            });
        }
    }
    id
}

/// 写した線分を、線・円・線の端の点まで延ばす。相手を留めてもいなくても動かない。
/// 元の線を上へ 5 mm ずらして長くすると、延ばした線は 5 mm 上で相手に当たる。
#[test]
fn a_projected_line_extends_to_its_target_and_follows_its_source() {
    let down = 60.0 - 75.0_f64.sqrt();
    for (partner, to, after) in [
        (Partner::Line([60.0, -10.0], [60.0, 30.0]), 60.0, 60.0),
        (Partner::Circle([60.0, 0.0], 10.0), 50.0, down),
        (Partner::Line([60.0, 0.0], [60.0, 30.0]), 60.0, 60.0),
    ] {
        for held in [false, true] {
            let what = format!("{partner:?} 留める {held}");
            let mut s = Sketch::default();
            let l = s.add_projection_as(&line([0.0, 0.0], [20.0, 0.0]), false);
            place(&mut s, partner, held);
            let sol = extend(
                &mut s,
                &[line([0.0, 0.0], [20.0, 0.0])],
                l,
                [19.0, 0.0],
                &what,
            );
            assert_ends(ends(&s, &sol, l), [[0.0, 0.0], [to, 0.0]], &what);
            let sol = follow(&mut s, &[line([-3.0, 5.0], [25.0, 5.0])], &what);
            let got = ends(&s, &sol, l);
            assert!(gap(got[0], [-3.0, 5.0]) < 1e-6, "{what}: {got:?}");
            assert!((got[1][1] - 5.0).abs() < 1e-6, "{what}: {got:?}");
            if held {
                assert_ends(got, [[-3.0, 5.0], [after, 5.0]], &what);
            }
        }
    }
}

/// 写した円弧を、線・円・線の端の点まで延ばす。元の円弧を大きくすると、延ばした円弧も大きくなる。
#[test]
fn a_projected_arc_extends_to_its_target_and_follows_its_source() {
    // 半径 r の円が、左の円(中心 (-20, 0)、半径 5)と上の側で交わる点
    let meet = |r: f64| {
        let x = -(r * r + 400.0 - 25.0) / 40.0;
        [x, (r * r - x * x).sqrt()]
    };
    for (partner, to, after) in [
        (
            Partner::Line([-40.0, 0.0], [-10.0, 0.0]),
            [-20.0, 0.0],
            [-23.0, 0.0],
        ),
        (Partner::Circle([-20.0, 0.0], 5.0), meet(20.0), meet(23.0)),
        (
            Partner::Line([-20.0, 0.0], [-40.0, 0.0]),
            [-20.0, 0.0],
            [-23.0, 0.0],
        ),
    ] {
        for held in [false, true] {
            let what = format!("{partner:?} 留める {held}");
            let mut s = Sketch::default();
            let a = s.add_projection_as(&arc(20.0), false);
            place(&mut s, partner, held);
            let sol = extend(&mut s, &[arc(20.0)], a, polar(20.0, 89.0), &what);
            assert_ends(ends(&s, &sol, a), [[20.0, 0.0], to], &what);
            let sol = follow(&mut s, &[arc(23.0)], &what);
            let got = ends(&s, &sol, a);
            assert!(gap(got[0], [23.0, 0.0]) < 1e-6, "{what}: {got:?}");
            assert!((gap(got[1], [0.0; 2]) - 23.0).abs() < 1e-6, "{what}");
            if held {
                assert_ends(got, [[23.0, 0.0], after], &what);
            }
        }
    }
}

/// 延ばした線を、反対の端からも、同じ端から次の線までも延ばせる。どちらも元の線に付いて行く。
#[test]
fn an_extended_projection_can_be_extended_again() {
    let wall = |s: &mut Sketch, x: f64| {
        place(s, Partner::Line([x, -30.0], [x, 30.0]), true);
    };
    let what = "線分";
    let mut s = Sketch::default();
    let l = s.add_projection_as(&line([0.0, 0.0], [20.0, 0.0]), false);
    for x in [-40.0, 40.0, 60.0] {
        wall(&mut s, x);
    }
    extend(
        &mut s,
        &[line([0.0, 0.0], [20.0, 0.0])],
        l,
        [19.0, 0.0],
        what,
    );
    extend(
        &mut s,
        &[line([0.0, 0.0], [20.0, 0.0])],
        l,
        [1.0, 0.0],
        what,
    );
    let sol = extend(
        &mut s,
        &[line([0.0, 0.0], [20.0, 0.0])],
        l,
        [39.0, 0.0],
        what,
    );
    assert_ends(ends(&s, &sol, l), [[-40.0, 0.0], [60.0, 0.0]], what);
    // 傾けても、元の線の延長に乗ったまま
    let sol = follow(&mut s, &[line([0.0, 1.0], [20.0, 3.0])], what);
    assert_ends(ends(&s, &sol, l), [[-40.0, -3.0], [60.0, 7.0]], what);

    let what = "円弧";
    let mut s = Sketch::default();
    let a = s.add_projection_as(&arc(20.0), false);
    let h = 20.0 / 2.0_f64.sqrt();
    // 135° と 225°、315° で当たる線
    for (x, y) in [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        let (p, q) = ([x * 5.0, y * 5.0], [x * 30.0, y * 30.0]);
        place(&mut s, Partner::Line(p, q), true);
    }
    extend(&mut s, &[arc(20.0)], a, polar(20.0, 89.0), what);
    extend(&mut s, &[arc(20.0)], a, polar(20.0, 1.0), what);
    let sol = extend(&mut s, &[arc(20.0)], a, polar(20.0, 134.0), what);
    assert_ends(ends(&s, &sol, a), [[h, -h], [-h, -h]], what);
    let sol = follow(&mut s, &[arc(25.0)], what);
    let h = 25.0 / 2.0_f64.sqrt();
    assert_ends(ends(&s, &sol, a), [[h, -h], [-h, -h]], what);
}

/// 普通の線を写した線まで延ばすと、写した線は動かず、元の線を動かすと延ばした端も付いて行く。
#[test]
fn a_drawn_line_extends_to_a_projected_line() {
    for (from, to) in [([40.0, -10.0], [40.0, 10.0]), ([40.0, 0.0], [40.0, 10.0])] {
        let what = format!("{from:?}");
        let mut s = Sketch::default();
        s.add_projection_as(&line(from, to), false);
        let (p, q) = (s.add_point(0.0, 0.0), s.add_point(20.0, 0.0));
        let l = s.add_line(p, q);
        s.add_constraint(K::Fix { point: p });
        let sol = extend(&mut s, &[line(from, to)], l, [19.0, 0.0], &what);
        assert_ends(ends(&s, &sol, l), [[0.0, 0.0], [40.0, 0.0]], &what);
        let sol = follow(
            &mut s,
            &[line([from[0] + 7.0, from[1]], [to[0] + 7.0, to[1]])],
            &what,
        );
        let got = ends(&s, &sol, l);
        assert!((got[1][0] - 47.0).abs() < 1e-6, "{what}: {got:?}");
    }
}

/// 写した線を別の線の端まで延ばすと端の点を分け合い、できた角を丸めても、丸めの大きさのまま元の線に付いて行く。
#[test]
fn a_corner_made_by_extending_a_projected_line_can_be_rounded() {
    let what = "角";
    let mut s = Sketch::default();
    let l = s.add_projection_as(&line([0.0, 0.0], [20.0, 0.0]), false);
    let up = place(&mut s, Partner::Line([40.0, 0.0], [40.0, 30.0]), false);
    let (corner, top) = s.entity(up).and_then(Entity::ends).unwrap();
    s.add_constraint(K::Fix { point: top });
    s.add_constraint(K::Vertical { line: up });
    extend(
        &mut s,
        &[line([0.0, 0.0], [20.0, 0.0])],
        l,
        [19.0, 0.0],
        what,
    );
    let (_, end) = s.entity(l).and_then(Entity::ends).unwrap();
    assert_eq!(end, corner, "端の点を分け合う");
    assert!(s.fillet_corner(corner, 5.0, "5 mm").is_some());
    let sol = follow(&mut s, &[line([0.0, 3.0], [20.0, 3.0])], what);
    assert_ends(ends(&s, &sol, l), [[0.0, 3.0], [35.0, 3.0]], what);
    assert_ends(ends(&s, &sol, up), [[40.0, 8.0], [40.0, 30.0]], what);
}

/// 写した線を別の写した線の端まで延ばすと、囲んだ所を領域として選べる。元の形のうち延ばした線の方だけを
/// 動かしても満たせない拘束にならず、相手の写した線は元の形の位置にある。
#[test]
fn a_projected_line_extends_to_the_end_of_another_projected_line() {
    let what = "写した線どうし";
    let refs = |y: f64| {
        [
            line([0.0, y], [20.0, y]),
            source(["top", "s2"], RefShape::Line([40.0, 0.0], [40.0, 30.0])),
        ]
    };
    let mut s = Sketch::default();
    let [l, up] = refs(0.0).map(|r| s.add_projection_as(&r, false));
    let (from, _) = s.entity(l).and_then(Entity::ends).unwrap();
    let (_, top) = s.entity(up).and_then(Entity::ends).unwrap();
    s.add_line(top, from);
    let sol = extend(&mut s, &refs(0.0), l, [19.0, 0.0], what);
    let areas: Vec<f64> = faces_of(&s, &sol, kmb_core::Plane::XY)
        .faces
        .iter()
        .map(|f| f.region.outer.signed_area().abs())
        .collect();
    assert!(
        areas.len() == 1 && (areas[0] - 600.0).abs() < 1e-6,
        "{areas:?}"
    );
    let sol = follow(&mut s, &refs(4.0), what);
    assert_ends(ends(&s, &sol, l), [[0.0, 4.0], [40.0, 4.0]], what);
    assert_ends(ends(&s, &sol, up), [[40.0, 0.0], [40.0, 30.0]], what);
}
