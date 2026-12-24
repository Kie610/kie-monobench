//! 確かめること: 円弧の長さ(弧長)の寸法で形が決まり、半径と組み合わせると開き角が決まる。
//! 参照寸法・式・保存・付けられない値も、ほかの寸法と同じに扱う。

use crate::ConstraintKind as K;
use crate::zero_length_tests::{through, values_of};
use crate::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// 原点を中心に、向き 0 から `sweep`(rad)まで開いた半径 `r` の円弧。中心は固定。
/// 番号は (円弧, [中心, 始点, 終点])。
fn arc(r: f64, sweep: f64) -> (Sketch, EntityId, [EntityId; 3]) {
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let p = s.add_point(r, 0.0);
    let q = s.add_point(r * sweep.cos(), r * sweep.sin());
    let arc = s.add_arc(c, p, q);
    s.add_constraint(K::Fix { point: c });
    (s, arc, [c, p, q])
}

fn length(arc: EntityId, value: &str) -> K {
    K::ArcLength {
        arc,
        value: value.into(),
    }
}

/// 解いた半径と弧長。
fn measured(s: &Sketch, sol: &Solution, arc: EntityId) -> (f64, f64) {
    (
        radius(s, sol, arc).unwrap(),
        measure(s, sol, &length(arc, "")).unwrap(),
    )
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// 弧長だけを決めると、中心と始点はそのままで、終点が円周に沿って動く。
#[test]
fn the_arc_length_moves_the_end_along_the_circle() {
    let (mut s, a, [_, p, _]) = arc(10.0, 1.0);
    s.add_constraint(length(a, "w"));
    let sol = through(&mut s, &[25.0]);
    let (r, l) = measured(&s, &sol, a);
    assert!((r - 10.0).abs() < 1e-3 && near(l, 25.0), "{r} {l}");
    let q = sol.points[&p];
    assert!((q[0] - 10.0).hypot(q[1]) < 1e-3, "始点は動かない: {q:?}");
}

/// 半径も決めると開き角が決まり、自由度は寸法 1 つにつき 1 つ減る。
#[test]
fn the_radius_and_the_arc_length_decide_the_angle() {
    let (mut s, a, [c, p, _]) = arc(10.0, 1.0);
    let free = solve(&s, &HashMap::new()).unwrap().dof;
    s.add_constraint(length(a, "w"));
    assert_eq!(solve(&s, &values_of(&s, 30.0)).unwrap().dof, free - 1);
    s.add_constraint(K::Radius {
        circle: a,
        value: "20 mm".into(),
    });
    assert_eq!(solve(&s, &values_of(&s, 30.0)).unwrap().dof, free - 2);
    s.add_constraint(K::HorizontalPoints { a: c, b: p });
    let sol = through(&mut s, &[30.0]);
    assert_eq!(sol.status, SolveStatus::WellConstrained);
    let (r, l) = measured(&s, &sol, a);
    assert!(near(r, 20.0) && near(l, 30.0), "{r} {l}");
}

/// 半径を決めた円弧の弧長を、ごく短い弧から 1 周の手前まで行き来させても、式は途切れない。
/// 解けた形をもう一度解いても動かない。
#[test]
fn the_arc_length_crosses_every_angle() {
    let turns = [0.001, 0.05, 1.0, PI, 5.0, TAU - 0.05, TAU - 0.001];
    for from in turns {
        for to in turns {
            let (mut s, a, _) = arc(10.0, from);
            s.add_constraint(K::Radius {
                circle: a,
                value: "10 mm".into(),
            });
            s.add_constraint(length(a, "w"));
            let sol = through(&mut s, &[10.0 * from, 10.0 * to]);
            let (r, l) = measured(&s, &sol, a);
            assert!(
                !matches!(sol.status, SolveStatus::Inconsistent { .. })
                    && near(r, 10.0)
                    && near(l, 10.0 * to),
                "{from} → {to}: {r} {l} {:?}",
                sol.status
            );
            let again = through(&mut s, &[10.0 * to]);
            assert_eq!(again.iterations, 0, "{from} → {to}");
        }
    }
}

/// 半径と弧長を同時に大きく変えても付いて来る。
#[test]
fn the_radius_and_the_arc_length_change_together() {
    let (mut s, a, _) = arc(10.0, 6.0);
    s.add_constraint(K::Radius {
        circle: a,
        value: "w * 0 + 40 mm".into(),
    });
    s.add_constraint(length(a, "w"));
    let sol = through(&mut s, &[60.0]);
    let (r, l) = measured(&s, &sol, a);
    assert!(near(r, 40.0) && near(l, 60.0), "{r} {l}");
}

/// 半径を決めていなければ、今の円の 1 周より長い弧長は半径を大きくして収める。
#[test]
fn a_long_arc_length_grows_a_free_radius() {
    for w in [70.0, 200.0] {
        let (mut s, a, _) = arc(10.0, 6.0);
        s.add_constraint(length(a, "w"));
        let sol = through(&mut s, &[w]);
        let (r, l) = measured(&s, &sol, a);
        assert!(near(l, w) && r > w / TAU, "{w}: {r} {l} {:?}", sol.status);
    }
}

/// 参照寸法は測った値を見せるだけで、形を動かさない。
#[test]
fn a_reference_arc_length_only_measures() {
    let (mut s, a, _) = arc(10.0, 1.5);
    let before = solve(&s, &HashMap::new()).unwrap();
    let id = s.add_constraint(length(a, "99 mm"));
    s.constraints.last_mut().unwrap().reference = true;
    let sol = solve(&s, &HashMap::new()).unwrap();
    assert_eq!(sol.points, before.points);
    assert!(near(sol.measured[&id], 15.0));
}

/// ほかの寸法で決まっている弧長は、測った値の参照寸法として置く。
#[test]
fn a_determined_arc_length_becomes_a_reference() {
    let (mut s, a, [_, p, q]) = arc(10.0, PI / 2.0);
    s.add_constraint(K::Fix { point: p });
    s.add_constraint(K::Fix { point: q });
    let (id, preview) = s
        .add_dimension(length(a, "20 mm"), &HashMap::new())
        .unwrap();
    assert!(preview.reference && near(preview.measured, 5.0 * PI));
    assert!(s.constraints.iter().any(|c| c.id == id && c.reference));
}

/// 式で結んだ値を変えると、弧長が付いて来る。
#[test]
fn the_arc_length_follows_an_expression() {
    let (mut s, a, _) = arc(10.0, 1.0);
    s.add_constraint(length(a, "w * 2 + 1 mm"));
    for w in [5.0, 12.0] {
        let sol = through(&mut s, &[w]);
        assert!(near(measured(&s, &sol, a).1, w * 2.0 + 1.0));
    }
}

/// 0 以下の弧長は、理由を出して付けない。形は変えない。
#[test]
fn an_arc_length_must_be_positive() {
    for value in ["0", "0 mm", "-5 mm", "2 mm - 3 mm"] {
        let (mut s, a, _) = arc(10.0, 1.0);
        let before = s.clone();
        let why = s
            .add_dimension(length(a, value), &HashMap::new())
            .unwrap_err();
        assert!(why.contains("0 より大きい値"), "{value}: {why}");
        assert_eq!(s, before);
    }
    // パラメータで 0 になる時は、値の誤りにする
    let (mut s, a, _) = arc(10.0, 1.0);
    s.add_constraint(length(a, "w"));
    let why = dimension_values(&s, &|_| Some(kmb_core::Quantity::mm(0.0))).unwrap_err();
    assert!(why.contains("0 より大きい値"), "{why}");
}

/// 決めた半径の 1 周以上の弧長は、1 周を重ねて数えずに「満たせない」にする。
#[test]
fn an_arc_length_longer_than_the_circle_is_refused() {
    let (mut s, a, _) = arc(10.0, 6.0);
    s.add_constraint(K::Radius {
        circle: a,
        value: "10 mm".into(),
    });
    s.add_constraint(length(a, "w"));
    for w in [10.0 * TAU, 70.0, 130.0] {
        let sol = solve(&s, &values_of(&s, w)).unwrap();
        let why = inconsistency_reason(&s, &sol).expect("満たせない");
        assert!(why.contains("弧長"), "{why}");
    }
}

/// 円弧だけを選ぶと半径、円弧とその端の点なら(選ぶ順によらず)弧長。
#[test]
fn an_arc_and_its_end_give_the_arc_length() {
    let (mut s, a, [c, p, q]) = arc(10.0, 1.0);
    let far = s.add_point(30.0, 0.0);
    let sol = solve(&s, &HashMap::new()).unwrap();
    let kind = |sel: &[EntityId]| dimension_for(&s, &sol, sel).unwrap();
    assert!(matches!(kind(&[a]), K::Radius { .. }));
    for sel in [[a, p], [p, a], [a, q], [q, a]] {
        assert_eq!(kind(&sel), length(a, ""));
    }
    assert!(matches!(kind(&[a, far]), K::Distance { .. }));
    assert!(matches!(kind(&[a, c]), K::Distance { .. }));
}

/// 保存して読み直しても同じ形に解ける。
#[test]
fn the_arc_length_survives_saving() {
    let (mut s, a, _) = arc(10.0, 1.0);
    s.add_constraint(length(a, "w"));
    let sol = through(&mut s, &[25.0]);
    let text = serde_json::to_string(&s).unwrap();
    assert!(text.contains("arc_length"), "{text}");
    let back: Sketch = serde_json::from_str(&text).unwrap();
    assert_eq!(back.constraints, s.constraints);
    // JSON の数は読み直すと最後の桁が動くことがあるので、位置は許す差で比べる
    let again = solve(&back, &values_of(&back, 25.0)).unwrap();
    for (id, p) in &sol.points {
        let q = again.points[id];
        let gap = (p[0] - q[0]).hypot(p[1] - q[1]);
        assert!(gap < 1e-9, "点 {id}: {p:?} と {q:?}");
    }
}

/// 延ばした円弧は長さが変わるので、弧長の寸法を外す(半径の寸法は残す)。
#[test]
fn extending_an_arc_drops_its_arc_length() {
    let (mut s, a, _) = arc(10.0, 1.0);
    let wall = (s.add_point(0.0, 5.0), s.add_point(0.0, 15.0));
    s.add_line(wall.0, wall.1);
    s.add_constraint(length(a, "10 mm"));
    s.add_constraint(K::Radius {
        circle: a,
        value: "10 mm".into(),
    });
    assert!(s.extend(a, [10.0 * 1.0_f64.cos(), 10.0 * 1.0_f64.sin()]));
    assert!(
        s.constraints
            .iter()
            .all(|c| !matches!(c.kind, K::ArcLength { .. }))
    );
    assert!(
        s.constraints
            .iter()
            .any(|c| matches!(c.kind, K::Radius { .. }))
    );
}
