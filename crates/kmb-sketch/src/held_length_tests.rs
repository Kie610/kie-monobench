//! 確かめること: 長さの寸法が付いた線分の角を丸めても落としても、寸法は元の角から角までを測り
//! 続け、決めた外形の大きさが変わらない。

use crate::{
    Chamfer, ConstraintId, ConstraintKind as K, Entity, EntityId, Sketch, Solution, SolveStatus,
    solve,
};
use std::collections::HashMap;

/// 寸法の式(`20 mm`)の値で解く。
fn solve_values(s: &Sketch) -> Solution {
    let values: HashMap<_, _> = s
        .constraints
        .iter()
        .filter_map(|c| {
            let v = c.kind.value()?.strip_suffix(" mm")?.parse().ok()?;
            Some((c.id, v))
        })
        .collect();
    solve(s, &values).expect("解ける")
}

/// [`solve_values`] と同じに解き、余分な拘束や満たせない拘束が無いことも確かめる。
fn solved(s: &Sketch) -> Solution {
    let sol = solve_values(s);
    assert!(
        matches!(
            sol.status,
            SolveStatus::WellConstrained | SolveStatus::UnderConstrained { .. }
        ),
        "{:?}",
        sol.status
    );
    sol
}

/// 補助線でない線分の端が占める幅と高さ。
fn extent(s: &Sketch, sol: &Solution) -> [f64; 2] {
    let ends: Vec<[f64; 2]> = s
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Line {
                a,
                b,
                construction: false,
                ..
            } => Some([sol.points[a], sol.points[b]]),
            _ => None,
        })
        .flatten()
        .collect();
    [0, 1].map(|k| {
        let on = ends.iter().map(|p| p[k]);
        on.clone().fold(f64::NEG_INFINITY, f64::max) - on.fold(f64::INFINITY, f64::min)
    })
}

fn assert_extent(name: &str, s: &Sketch, want: [f64; 2]) {
    let got = extent(s, &solved(s));
    assert!(
        (0..2).all(|k| (got[k] - want[k]).abs() < 1e-6),
        "{name}: 外形が {got:?}。{want:?} のはず"
    );
}

fn set_value(s: &mut Sketch, id: ConstraintId, value: &str) {
    let c = s.constraints.iter_mut().find(|c| c.id == id).unwrap();
    *c.kind.value_mut().unwrap() = value.into();
}

/// 1 つの隅を固定した 20 × 10 の矩形。下の辺と右の辺に長さの寸法が付く。
struct Plate {
    s: Sketch,
    /// 左下から反時計回り
    corners: [EntityId; 4],
    lines: [EntityId; 4],
    width: ConstraintId,
    height: ConstraintId,
}

fn plate() -> Plate {
    let mut s = Sketch::default();
    let lines = s
        .add_rectangle((None, [0.0, 0.0]), (None, [20.0, 10.0]))
        .unwrap();
    let corners = lines.map(|l| match s.entity(l) {
        Some(Entity::Line { a, .. }) => *a,
        _ => unreachable!("矩形の辺"),
    });
    s.add_constraint(K::Fix { point: corners[0] });
    let mut length = |line, value: &str| {
        s.add_constraint(K::Length {
            line,
            value: value.into(),
        })
    };
    let (width, height) = (length(lines[0], "20 mm"), length(lines[1], "10 mm"));
    Plate {
        s,
        corners,
        lines,
        width,
        height,
    }
}

type Cut = fn(&mut Sketch, EntityId) -> bool;

const CUTS: [(&str, Cut); 4] = [
    ("フィレット", |s, p| {
        s.fillet_corner(p, 2.0, "2 mm").is_some()
    }),
    ("面取り", |s, p| {
        s.chamfer_corner(p, 2.0, "2 mm").is_some()
    }),
    ("面取り(等しい距離)", |s, p| {
        let equal = Chamfer::Equal {
            d: 2.0,
            value: "2 mm".into(),
        };
        s.chamfer_corner_with(p, None, &equal).is_some()
    }),
    ("面取り(距離 2 つ)", |s, p| {
        let two = Chamfer::TwoDistances {
            d1: 2.0,
            d2: 3.0,
            value1: "2 mm".into(),
            value2: "3 mm".into(),
        };
        s.chamfer_corner_with(p, None, &two).is_some()
    }),
];

#[test]
fn cutting_the_corners_keeps_the_dimensioned_size_and_the_dimensions_still_drive_it() {
    for (name, cut) in CUTS {
        for count in 1..=4 {
            let Plate {
                mut s,
                corners,
                width,
                height,
                ..
            } = plate();
            // 両方の寸法が関わる右下の角から始める
            for k in 0..count {
                assert!(cut(&mut s, corners[(k + 1) % 4]), "{name} {count}");
            }
            let name = format!("{name} {count} か所");
            assert_extent(&name, &s, [20.0, 10.0]);
            set_value(&mut s, width, "26 mm");
            set_value(&mut s, height, "14 mm");
            assert_extent(&name, &s, [26.0, 14.0]);
        }
    }
}

#[test]
fn the_dimension_keeps_its_expression_reference_flag_and_label_place() {
    let Plate {
        mut s,
        corners,
        width,
        ..
    } = plate();
    set_value(&mut s, width, "w * 2");
    let i = s.constraints.iter().position(|c| c.id == width).unwrap();
    s.constraints[i].reference = true;
    let at = |s: &Sketch| {
        let sol = solve(s, &s.measured_values(0.0)).unwrap();
        s.label_at(&s.constraints[i], &sol).unwrap()
    };
    s.constraints[i].label = Some([4.0, -5.0]);
    let before = at(&s);
    s.fillet_corner(corners[1], 2.0, "2 mm").unwrap();
    let c = &s.constraints[i];
    assert_eq!((c.id, c.reference), (width, true));
    assert_eq!(c.kind.value(), Some("w * 2"));
    let after = at(&s);
    assert!(
        (0..2).all(|k| (after[k] - before[k]).abs() < 1e-6),
        "札が {before:?} から {after:?} へ動いた"
    );
}

/// 辺を使い切る半径でも、丸めた辺に付いていた寸法は元の角から角までを測る。
#[test]
fn a_side_used_up_by_the_fillets_keeps_its_length() {
    let Plate {
        mut s,
        corners,
        lines,
        height,
        ..
    } = plate();
    for k in [1, 2] {
        s.fillet_corner(corners[k], 5.0, "5 mm").unwrap();
    }
    assert!(s.is_construction(lines[1]), "使い切った辺は補助線に残る");
    let kind = &s.constraints.iter().find(|c| c.id == height).unwrap().kind;
    // 高さと、両側に接する半径 5 mm の円弧は同じことを決めるので、余分な拘束は残る
    let sol = solve_values(&s);
    assert!((crate::measure(&s, &sol, kind).unwrap() - 10.0).abs() < 1e-6);
    let [_, top] = extent(&s, &sol);
    assert!((top - 10.0).abs() < 1e-6, "高さ {top}");
}

/// 線分と円弧の角でも、線分の長さの寸法は元の角までを測る。
#[test]
fn a_line_meeting_an_arc_keeps_its_dimensioned_length() {
    let mut s = Sketch::default();
    let (p, right, top) = (
        s.add_point(0.0, 0.0),
        s.add_point(30.0, 0.0),
        s.add_point(0.0, 20.0),
    );
    let line = s.add_line(p, right);
    let c = s.add_point(-15.0, 10.0);
    s.add_arc(c, p, top);
    for point in [p, c] {
        s.add_constraint(K::Fix { point });
    }
    s.add_constraint(K::Horizontal { line });
    let width = s.add_constraint(K::Length {
        line,
        value: "30 mm".into(),
    });
    s.fillet_corner(p, 2.0, "2 mm").expect("丸められる");
    let x = |s: &Sketch| solved(s).points[&right][0];
    assert!((x(&s) - 30.0).abs() < 1e-6, "右の端 {}", x(&s));
    set_value(&mut s, width, "33 mm");
    assert!((x(&s) - 33.0).abs() < 1e-6, "右の端 {}", x(&s));
}
