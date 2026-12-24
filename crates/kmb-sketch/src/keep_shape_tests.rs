//! 図を動かす・回す・尺度を変えても、丸めた角や長方形の形が崩れないこと。
//! 確かめること: 解き直した後の点が、動かす前の点をそのまま写した所にあり、閉じた輪郭が 1 つのまま。

use crate::*;
use std::collections::HashMap;

type P2 = [f64; 2];

/// 寸法の式(`12 mm` か `30 deg`)の値で解く。
fn solved(s: &Sketch) -> Solution {
    let values: HashMap<ConstraintId, f64> = s
        .constraints
        .iter()
        .filter_map(|c| {
            let (n, unit) = c.kind.value()?.split_once(' ')?;
            let n: f64 = n.parse().ok()?;
            Some((c.id, if unit == "deg" { n.to_radians() } else { n }))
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

/// 図形が 1 つの閉じた輪郭だけを作る。
fn is_one_region(s: &Sketch, sol: &Solution) {
    let (profile, bad) = profile_of(s, sol, kmb_core::Plane::XY);
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(profile.regions.len(), 1, "輪郭は 1 つ");
    assert!(profile.regions[0].holes.is_empty(), "穴は無い");
}

fn curves(s: &Sketch) -> Vec<EntityId> {
    s.entities
        .iter()
        .filter(|e| e.is_curve() && !e.is_construction())
        .map(Entity::id)
        .collect()
}

fn outline_points(s: &Sketch) -> Vec<EntityId> {
    let mut out: Vec<EntityId> = curves(s)
        .iter()
        .flat_map(|id| s.entity(*id).unwrap().points())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// 輪郭の線を `ids` で選んで動かし、解き直した点がそのまま写した所にあることを確かめる。
#[track_caller]
fn moves_as_drawn(s: &Sketch, ids: &[EntityId], xf: Transform, links: Links) -> (Sketch, Moved) {
    let mut before = s.clone();
    let sol = solved(s);
    before.adopt_solution(&sol);
    let mut after = before.clone();
    let moved = after.move_with(ids, xf, links);
    let sol = solved(&after);
    // 点を分けた所は番号が変わるので、写した所に輪郭の点があるかで見る
    let there: Vec<P2> = outline_points(&after)
        .iter()
        .map(|p| sol.points[p])
        .collect();
    for p in outline_points(&before) {
        let want = xf.apply(before.pos(p).unwrap());
        let near = there
            .iter()
            .map(|q| (q[0] - want[0]).hypot(q[1] - want[1]))
            .fold(f64::INFINITY, f64::min);
        assert!(
            near < 1e-6,
            "{xf:?}: 点 {p} が {want:?} に無い(隔たり {near})"
        );
    }
    is_one_region(&after, &sol);
    (after, moved)
}

/// 角を全部丸めた長方形。`dims` なら幅と高さの寸法を付ける。
fn rounded(at: P2, dims: bool) -> Sketch {
    let mut s = Sketch::default();
    let (l, _) = s
        .add_rounded_rectangle(
            (None, at),
            (None, [at[0] + 40.0, at[1] + 24.0]),
            3.0,
            "3 mm",
        )
        .unwrap();
    if dims {
        s.rounded_rectangle_size(l, Some("40 mm"), Some("24 mm"));
    }
    s
}

/// 角を 1 つずつ丸めた、中心から描いた長方形(中心の点は補助線の中点の拘束でだけつながる)。
fn rounded_about_center() -> (Sketch, EntityId) {
    let mut s = Sketch::default();
    let center = s.add_point(10.0, 5.0);
    s.add_center_rectangle((Some(center), [10.0, 5.0]), (None, [30.0, 17.0]))
        .unwrap();
    for at in [[30.0, 17.0], [-10.0, 17.0], [-10.0, -7.0], [30.0, -7.0]] {
        let corner = s
            .entities
            .iter()
            .find_map(|e| match e {
                Entity::Point { id, x, y } if [*x, *y] == at => Some(*id),
                _ => None,
            })
            .unwrap();
        s.fillet_corner(corner, 3.0, "3 mm").unwrap();
    }
    (s, center)
}

const ALL: [Transform; 4] = [
    Transform::Translate([17.0, -9.0]),
    Transform::Rotate {
        center: [-5.0, 2.0],
        angle: 0.5,
    },
    Transform::Rotate {
        center: [50.0, 2.0],
        angle: std::f64::consts::FRAC_PI_2,
    },
    Transform::Scale {
        center: [-5.0, 2.0],
        k: 1.7,
    },
];

#[test]
fn a_rounded_outline_keeps_its_shape_and_makes_one_region() {
    for dims in [false, true] {
        for xf in ALL {
            for links in [Links::Follow, Links::Detach] {
                let s = rounded([0.0, 0.0], dims);
                moves_as_drawn(&s, &curves(&s), xf, links);
            }
        }
    }
}

#[test]
fn a_center_tied_only_by_constraints_comes_along() {
    for xf in ALL {
        let (s, center) = rounded_about_center();
        let at = s.pos(center).unwrap();
        let (after, _) = moves_as_drawn(&s, &curves(&s), xf, Links::Follow);
        let (got, want) = (solved(&after).points[&center], xf.apply(at));
        assert!(
            (got[0] - want[0]).hypot(got[1] - want[1]) < 1e-6,
            "{xf:?}: 中心 {got:?} が {want:?} に無い"
        );
    }
}

#[test]
fn moving_only_the_lines_of_a_rounded_outline_brings_the_arcs() {
    for xf in ALL {
        let s = rounded([0.0, 0.0], true);
        let lines: Vec<EntityId> = curves(&s)
            .into_iter()
            .filter(|id| matches!(s.entity(*id), Some(Entity::Line { .. })))
            .collect();
        moves_as_drawn(&s, &lines, xf, Links::Follow);
    }
}

#[test]
fn a_corner_kept_for_a_dimension_comes_along_when_scaled() {
    let mut s = Sketch::default();
    let l = s
        .add_rectangle((None, [0.0, 0.0]), (None, [20.0, 10.0]))
        .unwrap();
    let Some(Entity::Line { a, b, .. }) = s.entity(l[0]).cloned() else {
        panic!("線分")
    };
    s.add_constraint(ConstraintKind::Distance {
        a,
        b,
        value: "20 mm".into(),
    });
    s.fillet_corner(b, 2.0, "2 mm").unwrap();
    for xf in ALL {
        moves_as_drawn(&s, &curves(&s), xf, Links::Follow);
    }
}

#[test]
fn a_rotated_rectangle_keeps_its_right_angles_when_resized() {
    let mut s = Sketch::default();
    let l = s
        .add_rectangle((None, [0.0, 0.0]), (None, [20.0, 10.0]))
        .unwrap();
    let width = s.add_constraint(ConstraintKind::Length {
        line: l[0],
        value: "20 mm".into(),
    });
    let xf = Transform::Rotate {
        center: [0.0, 0.0],
        angle: 0.5,
    };
    let (mut after, _) = moves_as_drawn(&s, &l, xf, Links::Follow);
    // 寸法を変え、角を 1 つ引いても長方形のまま
    for c in &mut after.constraints {
        if c.id == width {
            *c.kind.value_mut().unwrap() = "32 mm".into();
        }
    }
    let Some(Entity::Line { a: far, .. }) = after.entity(l[2]).cloned() else {
        panic!("線分")
    };
    for e in &mut after.entities {
        if let Entity::Point { id, x, y } = e
            && *id == far
        {
            (*x, *y) = (*x + 3.0, *y + 1.0);
        }
    }
    let sol = solved(&after);
    let dir = |id: EntityId| {
        let Some(Entity::Line { a, b, .. }) = after.entity(id) else {
            panic!("線分")
        };
        let (p, q) = (sol.points[a], sol.points[b]);
        [q[0] - p[0], q[1] - p[1]]
    };
    for k in 0..4 {
        let (d, e) = (dir(l[k]), dir(l[(k + 1) % 4]));
        let cos = (d[0] * e[0] + d[1] * e[1]) / (d[0].hypot(d[1]) * e[0].hypot(e[1]));
        assert!(cos.abs() < 1e-7, "角 {k} が直角でない: {cos}");
    }
}

/// 原点から描いた長方形(隅が写した原点の点そのもの)と、隅を一致の拘束で原点につないだ長方形。
fn from_origin(shared: bool) -> (Sketch, EntityId) {
    let mut s = Sketch::default();
    let origin = s.add_projection(&origin_ref(&kmb_core::Plane::XY));
    let l = s
        .add_rectangle((shared.then_some(origin), [0.0, 0.0]), (None, [20.0, 10.0]))
        .unwrap();
    let Some(Entity::Line { a, b, .. }) = s.entity(l[0]).cloned() else {
        panic!("線分")
    };
    if !shared {
        s.add_constraint(ConstraintKind::Coincident { a: origin, b: a });
    }
    s.add_constraint(ConstraintKind::Distance {
        a,
        b,
        value: "20 mm".into(),
    });
    (s, origin)
}

#[test]
fn a_rectangle_drawn_from_the_origin_leaves_it_in_one_piece() {
    for shared in [true, false] {
        for links in [Links::Follow, Links::Detach] {
            for xf in ALL {
                let (s, origin) = from_origin(shared);
                let (after, moved) = moves_as_drawn(&s, &curves(&s), xf, links);
                assert_eq!(after.pos(origin), Some([0.0, 0.0]), "原点は動かない");
                assert_eq!(moved.released, vec![origin], "離れた所を知らせる");
                assert!(
                    after.constraints.iter().any(|c| c.kind.value() == Some("20 mm")
                        || c.kind.value() == Some("34 mm")),
                    "幅の寸法は残る: {:?}",
                    after.constraints
                );
            }
        }
    }
}

#[test]
fn turning_about_the_origin_keeps_the_corner_on_it() {
    let xf = Transform::Rotate {
        center: [0.0, 0.0],
        angle: 0.5,
    };
    for shared in [true, false] {
        let (s, origin) = from_origin(shared);
        let (after, moved) = moves_as_drawn(&s, &curves(&s), xf, Links::Follow);
        assert!(moved.released.is_empty(), "原点は回しても動かない");
        let tied = after
            .constraints
            .iter()
            .any(|c| matches!(c.kind, ConstraintKind::Coincident { a, .. } if a == origin));
        let used = curves(&after)
            .iter()
            .any(|id| after.entity(*id).unwrap().points().contains(&origin));
        assert!(tied || used, "原点につながったまま");
    }
}
