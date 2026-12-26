//! 確かめること: 「等しい」で結んだ辺の角を丸めても落としても、等しいのは元の角から角までの長さで、
//! 決めた外形の大きさが変わらない。

use crate::{
    Chamfer, ConstraintId, ConstraintKind as K, Entity, EntityId, Sketch, Solution, SolveStatus,
    solve,
};
use std::collections::HashMap;

/// 寸法の式(`20 mm`)の値で解き、余分な拘束や満たせない拘束が無いことも確かめる。
fn solved(name: &str, s: &Sketch) -> Solution {
    let values: HashMap<_, _> = s
        .constraints
        .iter()
        .filter_map(|c| {
            let v = c.kind.value()?.strip_suffix(" mm")?.parse().ok()?;
            Some((c.id, v))
        })
        .collect();
    let sol = solve(s, &values).expect("解ける");
    assert!(
        matches!(
            sol.status,
            SolveStatus::WellConstrained | SolveStatus::UnderConstrained { .. }
        ),
        "{name}: {:?}",
        sol.status
    );
    sol
}

/// 補助線でない線分の端が占める幅と高さ。
fn assert_extent(name: &str, s: &Sketch, want: [f64; 2]) {
    let sol = solved(name, s);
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
    let got = [0, 1].map(|k| {
        let on = ends.iter().map(|p| p[k]);
        on.clone().fold(f64::NEG_INFINITY, f64::max) - on.fold(f64::INFINITY, f64::min)
    });
    assert!(
        (0..2).all(|k| (got[k] - want[k]).abs() < 1e-6),
        "{name}: 外形が {got:?}。{want:?} のはず"
    );
}

/// 左下の隅を固定した 20 × 20 の正方形。下の辺だけに長さの寸法が付き、右の辺は下の辺と等しい。
struct Square {
    s: Sketch,
    /// 左下から反時計回り
    corners: [EntityId; 4],
    size: ConstraintId,
}

fn square() -> Square {
    let mut s = Sketch::default();
    let lines = s
        .add_rectangle((None, [0.0, 0.0]), (None, [20.0, 20.0]))
        .unwrap();
    let corners = lines.map(|l| match s.entity(l) {
        Some(Entity::Line { a, .. }) => *a,
        _ => unreachable!("矩形の辺"),
    });
    s.add_constraint(K::Fix { point: corners[0] });
    s.add_constraint(K::Equal {
        a: lines[0],
        b: lines[1],
    });
    let size = s.add_constraint(K::Length {
        line: lines[0],
        value: "20 mm".into(),
    });
    Square { s, corners, size }
}

fn set_size(s: &mut Sketch, id: ConstraintId, value: &str) {
    let c = s.constraints.iter_mut().find(|c| c.id == id).unwrap();
    *c.kind.value_mut().unwrap() = value.into();
}

type Cut = fn(&mut Sketch, EntityId) -> bool;

const CUTS: [(&str, Cut); 3] = [
    ("フィレット", |s, p| {
        s.fillet_corner(p, 2.0, "2 mm").is_some()
    }),
    ("面取り", |s, p| {
        s.chamfer_corner(p, 2.0, "2 mm").is_some()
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
fn cutting_any_corners_of_an_equal_sided_square_keeps_it_square() {
    for (name, cut) in CUTS {
        for first in 0..4 {
            for count in 1..=4 {
                let Square {
                    mut s,
                    corners,
                    size,
                    ..
                } = square();
                for k in 0..count {
                    assert!(cut(&mut s, corners[(first + k) % 4]), "{name} {count}");
                }
                let name = format!("{name} {first} 番の角から {count} か所");
                assert_extent(&name, &s, [20.0, 20.0]);
                set_size(&mut s, size, "26 mm");
                assert_extent(&name, &s, [26.0, 26.0]);
            }
        }
    }
}

/// 4 辺を鎖のように「等しい」で結び、1 辺だけに寸法と向きを付けた形(ひし形の角は寸法で決まる)。
#[test]
fn a_chain_of_equal_sides_keeps_every_side() {
    for count in 1..=4 {
        let mut s = Sketch::default();
        let at = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
        let p = at.map(|q| s.add_point(q[0], q[1]));
        let l = [0, 1, 2, 3].map(|k| s.add_line(p[k], p[(k + 1) % 4]));
        s.add_constraint(K::Fix { point: p[0] });
        s.add_constraint(K::Horizontal { line: l[0] });
        s.add_constraint(K::Vertical { line: l[1] });
        for k in 0..3 {
            s.add_constraint(K::Equal {
                a: l[k],
                b: l[k + 1],
            });
        }
        let size = s.add_constraint(K::Length {
            line: l[2],
            value: "20 mm".into(),
        });
        for k in 0..count {
            assert!(s.fillet_corner(p[(k + 1) % 4], 2.0, "2 mm").is_some());
        }
        let name = format!("{count} か所");
        assert_extent(&name, &s, [20.0, 20.0]);
        set_size(&mut s, size, "26 mm");
        assert_extent(&name, &s, [26.0, 26.0]);
    }
}

/// 正六角形の角を丸めても、外接円の大きさと、残った角の位置が変わらない。
#[test]
fn rounding_a_polygon_keeps_its_size() {
    for count in [1, 2, 6] {
        let mut s = Sketch::default();
        let sides = s
            .add_polygon((None, [0.0, 0.0]), (None, [20.0, 0.0]), 6)
            .unwrap();
        assert!(!s.polygon_cut(s.polygon_of(sides[0]).unwrap()));
        let ends: Vec<EntityId> = sides
            .iter()
            .map(|l| match s.entity(*l) {
                Some(Entity::Line { a, .. }) => *a,
                _ => unreachable!("多角形の辺"),
            })
            .collect();
        for corner in &ends[..count] {
            assert!(s.fillet_corner(*corner, 2.0, "2 mm").is_some());
        }
        let name = format!("六角形 {count} か所");
        // 丸めた輪郭が残ったまま辺を作り直さない
        let id = s
            .constraints
            .iter()
            .find(|c| matches!(c.kind, K::Polygon { .. }))
            .map(|c| c.id)
            .unwrap();
        let before = s.clone();
        assert!(s.polygon_cut(id) && !s.set_polygon_sides(id, 8), "{name}");
        assert_eq!(s, before, "{name}");
        let sol = solved(&name, &s);
        for (k, p) in ends.iter().enumerate() {
            let t = std::f64::consts::TAU * k as f64 / 6.0;
            let (got, want) = (sol.points.get(p), [20.0 * t.cos(), 20.0 * t.sin()]);
            let got = got.unwrap_or_else(|| panic!("{name}: 角 {k} の点が消えた"));
            assert!(
                (0..2).all(|i| (got[i] - want[i]).abs() < 1e-6),
                "{name}: 角 {k} が {got:?}。{want:?} のはず"
            );
        }
    }
}
