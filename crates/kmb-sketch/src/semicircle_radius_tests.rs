//! 確かめること: ちょうど半円の円弧(両端と中心が一直線に並ぶ)にも、半径の寸法を余分と
//! 言われずに付けられ、値を変えると半径が変わる。半円は円弧の両端と中心が一直線に並ぶので、
//! 「両端が中心から等しい」式と並びの拘束が重なりやすい形。

use crate::*;
use std::collections::HashMap;

fn values_of(s: &Sketch) -> HashMap<ConstraintId, f64> {
    dimension_values(s, &|_| None).unwrap()
}

/// 半径 10 の上半分の円弧(中心 (0,0)、右端 (10,0) から左端 (-10,0) へ反時計回り)と、
/// 両端を結ぶ直径の線分(端の点を共有)。(スケッチ、円弧、直径の線分、中心)。
fn semicircle() -> (Sketch, EntityId, EntityId, EntityId) {
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let p = s.add_point(10.0, 0.0);
    let q = s.add_point(-10.0, 0.0);
    let arc = s.add_arc(c, p, q);
    let chord = s.add_line(p, q);
    (s, arc, chord, c)
}

/// 半円の置き方。どれも半径の寸法だけが足りない。
fn cases() -> Vec<(&'static str, Sketch, EntityId)> {
    use ConstraintKind as K;
    let mut out = Vec::new();

    // 中心を直径の線分の中点に
    let (mut s, arc, chord, c) = semicircle();
    s.add_constraint(K::Midpoint {
        point: c,
        line: chord,
    });
    out.push(("中点", s, arc));

    // 中心を直径の線分の上に
    let (mut s, arc, chord, c) = semicircle();
    s.add_constraint(K::PointOnLine {
        point: c,
        line: chord,
    });
    out.push(("線上", s, arc));

    // 中心を固定し、直径を水平に、中心を直径の上に
    let (mut s, arc, chord, c) = semicircle();
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::Horizontal { line: chord });
    s.add_constraint(K::PointOnLine {
        point: c,
        line: chord,
    });
    out.push(("固定と水平", s, arc));

    // 中心と両端を水平に並べる(直径の線分なし)
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let p = s.add_point(10.0, 0.0);
    let q = s.add_point(-10.0, 0.0);
    let arc = s.add_arc(c, p, q);
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::HorizontalPoints { a: c, b: p });
    s.add_constraint(K::HorizontalPoints { a: c, b: q });
    out.push(("両端を水平に並べる", s, arc));

    // 長穴の端(両端の円弧は半円で、線分と接する)
    let mut s = Sketch::default();
    let [_, _, left, _] = s
        .add_slot((None, [0.0, 0.0]), (None, [30.0, 0.0]), 5.0)
        .unwrap();
    out.push(("長穴", s, left));
    out
}

#[test]
fn a_radius_dimension_fits_an_exact_semicircle() {
    use ConstraintKind as K;
    for (name, s, arc) in cases() {
        let v = values_of(&s);
        let before = solve(&s, &v).unwrap();
        assert!(
            !matches!(before.status, SolveStatus::OverConstrained { .. }),
            "{name}: 寸法の前から余分と言われる {:?}",
            before.status
        );
        let kind = K::Radius {
            circle: arc,
            value: String::new(),
        };
        let p = preview_dimension(&s, &v, &kind).unwrap();
        assert!(!p.reference, "{name}: 余分(参照寸法)と見込まれる {p:?}");

        let mut placed = s.clone();
        let (id, _) = placed.add_dimension(kind, &v).unwrap();
        let c = placed.constraints.iter().find(|c| c.id == id).unwrap();
        assert!(!c.reference, "{name}: 参照寸法になった");
        // 値を 7 にすると、半径が 7 になる(余分でも食い違いでもない)
        let c = placed.constraints.iter_mut().find(|c| c.id == id).unwrap();
        *c.kind.value_mut().unwrap() = "7 mm".into();
        let sol = solve(&placed, &values_of(&placed)).unwrap();
        assert!(
            matches!(
                sol.status,
                SolveStatus::WellConstrained | SolveStatus::UnderConstrained { .. }
            ),
            "{name}: {:?}",
            sol.status
        );
        let c = placed.constraints.iter().find(|c| c.id == id).unwrap();
        let r = measure(&placed, &sol, &c.kind).unwrap();
        assert!((r - 7.0).abs() < 1e-6, "{name}: 半径 {r}");
    }
}
