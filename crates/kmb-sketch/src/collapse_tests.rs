//! 確かめること: 線が点ほどに潰れる寸法・拘束と、誤った選び方は付ける前に理由つきで断り、
//! 正常な組は通る。引く操作でも線は潰れず、点は遠くへ飛ばない。前から潰れていた図は止めない。

use super::*;
use crate::model::ConstraintKind as K;
use crate::solver::solve_dragging;
use std::collections::BTreeSet;

fn no_values() -> HashMap<ConstraintId, f64> {
    HashMap::new()
}

/// 原点に固定した端 `a` から (10, 0) mm の端 `b` への線分。
fn fixed_line() -> (Sketch, EntityId, EntityId, EntityId) {
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(10.0, 0.0);
    let l = s.add_line(a, b);
    s.add_constraint(K::Fix { point: a });
    (s, a, b, l)
}

fn values(s: &Sketch) -> HashMap<ConstraintId, f64> {
    crate::dimension_values(s, &|_| None).expect("寸法の値")
}

#[test]
fn zero_length_and_radius_dimensions_are_refused_with_the_reason() {
    let (mut s, _, _, l) = fixed_line();
    let err = s
        .add_dimension(
            K::Length {
                line: l,
                value: "0 mm".into(),
            },
            &no_values(),
        )
        .unwrap_err();
    assert_eq!(err, format!("線 {l} が点になるので付けません"));
    assert!(s.constraints.iter().all(|c| c.kind.value().is_none()));

    let mut c = Sketch::default();
    let o = c.add_point(0.0, 0.0);
    let circle = c.add_circle(o, 10.0);
    let err = c
        .add_dimension(
            K::Radius {
                circle,
                value: "0".into(),
            },
            &no_values(),
        )
        .unwrap_err();
    assert_eq!(err, format!("円 {circle} が点になるので付けません"));
}

#[test]
fn ordinary_dimensions_and_constraints_still_pass() {
    let (mut s, a, b, l) = fixed_line();
    s.add_dimension(
        K::Length {
            line: l,
            value: "5 mm".into(),
        },
        &no_values(),
    )
    .expect("5 mm は付く");
    let c = s.add_point(20.0, 5.0);
    let m = s.add_line(b, c);
    let v = values(&s);
    assert!(refusal(&s, &v, &K::Perpendicular { a: l, b: m }, None).is_none());
    assert!(refusal(&s, &v, &K::Coincident { a, b: c }, None).is_none());
    // 点どうしの距離 0 は一致として支持する(潰れに数えない)
    let p = s.add_point(30.0, 0.0);
    let q = s.add_point(31.0, 0.0);
    assert!(
        s.dimension_refusal(
            &K::Distance {
                a: p,
                b: q,
                value: "0 mm".into()
            },
            &values(&s)
        )
        .is_none()
    );
}

#[test]
fn choosing_the_same_line_twice_or_its_own_ends_is_refused() {
    let (s, a, b, l) = fixed_line();
    for k in [
        K::Parallel { a: l, b: l },
        K::Perpendicular { a: l, b: l },
        K::Equal { a: l, b: l },
        K::Collinear { a: l, b: l },
        K::Angle {
            a: l,
            b: l,
            value: "30 deg".into(),
        },
    ] {
        let why = s.degenerate_why(&k).expect("同じ線 2 つは断る");
        assert_eq!(why.id, "feature-sketch-refuse-same");
        assert_eq!(
            why.fallback,
            format!("同じ線 {l} を 2 つ選んでいるので付けません")
        );
    }
    let both_ends = s.degenerate_why(&K::Coincident { a, b }).unwrap();
    assert_eq!(
        both_ends.fallback,
        format!("線 {l} が点になるので付けません")
    );
    let midpoint = s
        .degenerate_why(&K::Midpoint { point: b, line: l })
        .unwrap();
    assert_eq!(
        midpoint.fallback,
        format!("線 {l} が点になるので付けません")
    );
    let on = s
        .degenerate_why(&K::PointOnLine { point: a, line: l })
        .unwrap();
    assert_eq!(
        on.fallback,
        format!("点 {a} は線 {l} 自身の端なので付けません")
    );
    // 付ける前の確かめも同じ理由を返す
    assert_eq!(
        refusal(&s, &no_values(), &K::Coincident { a, b }, None).unwrap(),
        both_ends
    );
}

#[test]
fn a_sketch_that_was_already_collapsed_is_not_blocked() {
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(0.0, 0.0);
    let l = s.add_line(a, b);
    let sol = solve(&s, &no_values()).unwrap();
    assert_eq!(collapsed(&s, &sol), vec![l]);
    let c = s.add_point(5.0, 5.0);
    assert!(refusal(&s, &no_values(), &K::Horizontal { line: l }, None).is_none());
    assert!(refusal(&s, &no_values(), &K::Fix { point: c }, None).is_none());
    // 直す前後の比べでも、前から潰れていた線は数えない
    let mut t = s.clone();
    t.add_constraint(K::Fix { point: a });
    assert!(collapse_after(&s, &no_values(), &t, &no_values()).is_none());
}

#[test]
fn an_edit_that_newly_collapses_a_line_is_found() {
    let (s, a, b, l) = fixed_line();
    let mut t = s.clone();
    t.add_constraint(K::Coincident { a, b });
    let why = collapse_after(&s, &no_values(), &t, &no_values()).unwrap();
    assert_eq!(why.fallback, format!("線 {l} が点になるので付けません"));
}

/// 引いた点 `p` を `to` へ書き換えて解く。
fn drag(s: &Sketch, v: &HashMap<ConstraintId, f64>, p: EntityId, to: [f64; 2]) -> Solution {
    let mut m = s.clone();
    m.set_point(p, to[0], to[1]);
    let held: BTreeSet<EntityId> = [p].into();
    solve_dragging(s, &m, v, &held, None).unwrap()
}

#[test]
fn dragging_does_not_collapse_a_line_or_throw_a_point_far_away() {
    let (s, a, b, l) = fixed_line();
    let sol = drag(&s, &no_values(), b, [0.0, 0.0]);
    let len = (sol.points[&b][0] - sol.points[&a][0]).hypot(sol.points[&b][1] - sol.points[&a][1]);
    assert!(len >= COLLAPSE_MM, "線 {l} が {len} mm に潰れた");
    assert!(collapsed(&s, &sol).is_empty());

    let sol = drag(&s, &no_values(), b, [2.0e6, 0.0]);
    assert!(
        sol.points[&b][0] <= FAR_MM,
        "点が {:?} へ飛んだ",
        sol.points[&b]
    );
    assert!(sol.points[&b][0] > 10.0, "上限の手前までは付いて行く");
}

#[test]
fn dragging_a_dimensioned_angle_does_not_collapse_its_construction_line() {
    // 原点に固定した水平な線 l と、端 b を共有する補助線 m(b → c)の間に 30° の角度寸法
    let (mut s, _, b, l) = fixed_line();
    s.add_constraint(K::Horizontal { line: l });
    let c = s.add_point(
        10.0 + 8.0 * 30f64.to_radians().cos(),
        8.0 * 30f64.to_radians().sin(),
    );
    let m = s.add_line(b, c);
    if let Some(Entity::Line { construction, .. }) = s.entities.iter_mut().find(|e| e.id() == m) {
        *construction = true;
    }
    s.add_constraint(K::Angle {
        a: l,
        b: m,
        value: "30 deg".into(),
    });
    let v = values(&s);
    // 補助線の先 c を共有の端 b へ引く
    let sol = drag(&s, &v, c, [10.0, 0.0]);
    let (p, q) = (sol.points[&b], sol.points[&c]);
    assert!(
        (q[0] - p[0]).hypot(q[1] - p[1]) >= COLLAPSE_MM,
        "補助線 {m} が潰れた"
    );
}
