//! オフセットで作った輪郭の角の丸めと面取り。
//! 確かめること: 断られず、オフセットの距離を保ち、その後も元を動かす・回す・寸法を変えると付いて来る。

use crate::*;
use std::collections::HashMap;

type P2 = [f64; 2];

/// 寸法の式(`12 mm`)の値で解く。
#[track_caller]
fn solved(s: &Sketch) -> Solution {
    let values: HashMap<ConstraintId, f64> = s
        .constraints
        .iter()
        .filter_map(|c| {
            let v = c.kind.value()?.strip_suffix(" mm")?.parse().ok()?;
            Some((c.id, v))
        })
        .collect();
    let sol = solve(s, &values).expect("解ける");
    assert!(
        !matches!(sol.status, SolveStatus::OverConstrained { .. }),
        "余分な拘束が無い: {:?}",
        sol.status
    );
    sol
}

fn ends(s: &Sketch, id: EntityId) -> [EntityId; 2] {
    let (a, b) = s.entity(id).unwrap().ends().unwrap();
    [a, b]
}

/// 線分と円弧の輪郭: 下・右・上の線分と、左の内へへこむ円弧。どれも角で交わる。
struct Outline {
    s: Sketch,
    source: Vec<EntityId>,
    copy: Vec<EntityId>,
    width: ConstraintId,
}

fn outline(outward: bool) -> Outline {
    let mut s = Sketch::default();
    let p = [[0.0, 0.0], [40.0, 0.0], [40.0, 24.0], [0.0, 24.0]].map(|p| s.add_point(p[0], p[1]));
    let c = s.add_point(-16.0, 12.0);
    let source = vec![
        s.add_line(p[0], p[1]),
        s.add_line(p[1], p[2]),
        s.add_line(p[2], p[3]),
        s.add_arc(c, p[0], p[3]),
    ];
    s.add_constraint(ConstraintKind::Horizontal { line: source[0] });
    s.add_constraint(ConstraintKind::Vertical { line: source[1] });
    s.add_constraint(ConstraintKind::Horizontal { line: source[2] });
    let width = s.add_constraint(ConstraintKind::Length {
        line: source[0],
        value: "40 mm".into(),
    });
    let copy = s.offset(&source, 3.0, "3 mm", outward);
    assert_eq!(copy.len(), 4, "角の円弧を足さずにずらす");
    Outline {
        s,
        source,
        copy,
        width,
    }
}

/// 写しの線が、元の線から 3 mm の所にある。
#[track_caller]
fn keeps_distance(o: &Outline, sol: &Solution) {
    for (from, to) in o.source.iter().zip(&o.copy) {
        for p in ends(&o.s, *to) {
            let source = match o.s.entity(*from) {
                // 角の外へ出る所があるので、線分は延ばした直線で測る
                Some(Entity::Line { a, b, .. }) => {
                    let (a, b, p) = (sol.points[a], sol.points[b], sol.points[&p]);
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let l = d[0].hypot(d[1]);
                    ((p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0]).abs() / l
                }
                Some(Entity::Arc { center, start, .. }) => {
                    let r = |q: P2| {
                        let c = sol.points[center];
                        (q[0] - c[0]).hypot(q[1] - c[1])
                    };
                    (r(sol.points[&p]) - r(sol.points[start])).abs()
                }
                _ => panic!("線分か円弧"),
            };
            assert!((source - 3.0).abs() < 1e-6, "{to} が元から {source}");
        }
    }
    let (profile, bad) = profile_of(&o.s, sol, kmb_core::Plane::XY);
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(profile.regions.len(), 1, "元と写しの間の帯が 1 つ");
    assert_eq!(profile.regions[0].holes.len(), 1);
}

/// 写しの角 `k`(線 `k` と次の線の間)の点。
fn copy_corner(o: &Outline, k: usize) -> EntityId {
    let (a, b) = (ends(&o.s, o.copy[k]), ends(&o.s, o.copy[(k + 1) % 4]));
    *a.iter().find(|p| b.contains(p)).expect("角を共有する")
}

/// 角を処理した後に、元の寸法を変える・元を回す・元を動かす。
#[track_caller]
fn still_follows(o: Outline) {
    keeps_distance(&o, &solved(&o.s));
    let mut wide = Outline {
        s: o.s.clone(),
        source: o.source.clone(),
        copy: o.copy.clone(),
        width: o.width,
    };
    for c in &mut wide.s.constraints {
        if c.id == o.width {
            *c.kind.value_mut().unwrap() = "47 mm".into();
        }
    }
    keeps_distance(&wide, &solved(&wide.s));
    for xf in [
        Transform::Rotate {
            center: [0.0, 0.0],
            angle: 0.4,
        },
        Transform::Translate([9.0, -4.0]),
    ] {
        // 写しも選んで動かす時と、元だけを動かして写しを付いて来させる時
        for ids in [[&o.source[..], &o.copy[..]].concat(), o.source.clone()] {
            let mut turned = Outline {
                s: o.s.clone(),
                source: o.source.clone(),
                copy: o.copy.clone(),
                width: o.width,
            };
            let sol = solved(&turned.s);
            turned.s.adopt_solution(&sol);
            let before = turned.s.clone();
            turned.s.move_with(&ids, xf, Links::Follow);
            let sol = solved(&turned.s);
            keeps_distance(&turned, &sol);
            for id in &turned.source {
                for p in ends(&turned.s, *id) {
                    let (got, want) = (sol.points[&p], xf.apply(before.pos(p).unwrap()));
                    let off = (got[0] - want[0]).hypot(got[1] - want[1]);
                    assert!(
                        ids.len() < 8 || off < 1e-6,
                        "{xf:?}: 元の点 {p} が {off} ずれた"
                    );
                }
            }
        }
    }
}

#[test]
fn moving_only_the_source_brings_the_offset_copy() {
    for outward in [true, false] {
        still_follows(outline(outward));
    }
}

#[test]
fn every_corner_of_an_offset_outline_can_be_rounded() {
    for outward in [true, false] {
        for k in 0..4 {
            let mut o = outline(outward);
            let corner = copy_corner(&o, k);
            o.s.fillet_corner(corner, 1.0, "1 mm")
                .unwrap_or_else(|| panic!("角 {k} を丸められる"));
            still_follows(o);
        }
        let mut o = outline(outward);
        for k in 0..4 {
            let corner = copy_corner(&o, k);
            o.s.fillet_corner(corner, 1.0, "1 mm").unwrap();
        }
        still_follows(o);
    }
}

#[test]
fn line_corners_of_an_offset_outline_can_be_chamfered() {
    for outward in [true, false] {
        for k in 0..2 {
            for chamfer in [
                Chamfer::Equal {
                    d: 2.0,
                    value: "2 mm".into(),
                },
                Chamfer::TwoDistances {
                    d1: 2.0,
                    d2: 1.0,
                    value1: "2 mm".into(),
                    value2: "1 mm".into(),
                },
            ] {
                let mut o = outline(outward);
                let corner = copy_corner(&o, k);
                o.s.chamfer_corner_with(corner, None, &chamfer)
                    .unwrap_or_else(|| panic!("角 {k} を面取りできる"));
                still_follows(o);
            }
        }
    }
}

#[test]
fn a_corner_of_the_source_can_be_worked_after_the_offset() {
    for outward in [true, false] {
        for k in 0..4 {
            let mut o = outline(outward);
            let (a, b) = (ends(&o.s, o.source[k]), ends(&o.s, o.source[(k + 1) % 4]));
            let corner = *a.iter().find(|p| b.contains(p)).unwrap();
            o.s.fillet_corner(corner, 1.0, "1 mm")
                .unwrap_or_else(|| panic!("元の角 {k} を丸められる"));
            keeps_distance(&o, &solved(&o.s));
        }
    }
}
