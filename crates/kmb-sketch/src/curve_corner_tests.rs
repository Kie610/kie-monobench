use super::*;
use crate::{Solution, SolveStatus, profile_of};
use std::collections::HashMap;

/// 寸法の式(`3 mm`)の値で解く。
fn solved(s: &Sketch) -> Solution {
    let values: HashMap<_, _> = s
        .constraints
        .iter()
        .filter_map(|c| {
            let v = c.kind.value()?.strip_suffix(" mm")?.parse().ok()?;
            Some((c.id, v))
        })
        .collect();
    let sol = crate::solve(s, &values).expect("解ける");
    assert!(
        !matches!(sol.status, SolveStatus::OverConstrained { .. }),
        "余分な拘束が無い: {:?}",
        sol.status
    );
    sol
}

/// 角の点と、そこに来る 2 本目の曲線の反対の端を、線でつないで閉じた輪郭にする。
struct Case {
    name: &'static str,
    s: Sketch,
    corner: EntityId,
    curves: [EntityId; 2],
}

/// 原点の角から右へ伸びる線分と、上へ伸びる曲線 `make`(始点の点から終点の点へ)と、閉じる線。
fn case(
    name: &'static str,
    top: P2,
    make: impl Fn(&mut Sketch, EntityId, EntityId) -> EntityId,
) -> Case {
    let mut s = Sketch::default();
    let corner = s.add_point(0.0, 0.0);
    let right = s.add_point(30.0, 0.0);
    let top = s.add_point(top[0], top[1]);
    let line = s.add_line(corner, right);
    let curve = make(&mut s, corner, top);
    s.add_line(top, right);
    Case {
        name,
        s,
        corner,
        curves: [line, curve],
    }
}

fn cases() -> Vec<Case> {
    let mut out = vec![
        case("外へふくらむ円弧", [0.0, 20.0], |s, a, b| {
            let c = s.add_point(5.0, 10.0);
            s.add_arc(c, b, a)
        }),
        case("内へへこむ円弧", [0.0, 20.0], |s, a, b| {
            let c = s.add_point(-15.0, 10.0);
            s.add_arc(c, a, b)
        }),
        case("楕円弧", [0.0, 20.0], |s, a, b| {
            // 長半径 12、中心 (4, 10)。角が軸の端に来ない(軸の端では線分と滑らかにつながる)
            let short = 4.0 / (1.0 - (10.0_f64 / 12.0).powi(2)).sqrt();
            let c = s.add_point(4.0, 10.0);
            let (major, minor) = (s.add_point(4.0, 22.0), s.add_point(4.0 - short, 10.0));
            s.ellipse_arc(c, major, minor, b, a, false)
        }),
        case("通る点のスプライン", [2.0, 20.0], |s, a, b| {
            let spots = [
                (Some(a), [0.0, 0.0]),
                (None, [-3.0, 7.0]),
                (None, [3.0, 14.0]),
                (Some(b), [2.0, 20.0]),
            ];
            s.add_spline(&spots, false, false).unwrap()
        }),
        case(
            "角の近くで大きく曲がるスプライン",
            [0.0, 11.4],
            |s, a, b| {
                let spots = [
                    (Some(a), [0.0, 0.0]),
                    (None, [-2.1, 3.4]),
                    (None, [2.1, 7.2]),
                    (Some(b), [0.0, 11.4]),
                ];
                s.add_spline(&spots, false, false).unwrap()
            },
        ),
        case(
            "逆にたどる制御点のスプライン",
            [2.0, 20.0],
            |s, a, b| {
                let spots = [
                    (Some(b), [2.0, 20.0]),
                    (None, [6.0, 14.0]),
                    (None, [-4.0, 7.0]),
                    (Some(a), [0.0, 0.0]),
                ];
                s.add_spline(&spots, true, false).unwrap()
            },
        ),
        case("円錐曲線", [0.0, 20.0], |s, a, b| {
            s.add_conic(
                (Some(a), [0.0, 0.0]),
                (Some(b), [0.0, 20.0]),
                (None, [-8.0, 9.0]),
                0.5,
            )
            .unwrap()
        }),
    ];
    // 円弧どうしの角
    let mut s = Sketch::default();
    let corner = s.add_point(0.0, 0.0);
    let (right, top) = (s.add_point(24.0, 0.0), s.add_point(0.0, 20.0));
    let (c1, c2) = (s.add_point(12.0, 9.0), s.add_point(-15.0, 10.0));
    let (a, b) = (s.add_arc(c1, corner, right), s.add_arc(c2, corner, top));
    s.add_line(top, right);
    out.push(Case {
        name: "円弧どうし",
        s,
        corner,
        curves: [a, b],
    });
    out
}

/// 丸めの円弧が両方の曲線と端を共有して接し、輪郭が 1 つに閉じている。
#[track_caller]
fn is_rounded(name: &str, s: &Sketch, arc: EntityId, r: f64) {
    let sol = solved(s);
    let shape = |id| s.solved_shape(&sol, id).unwrap();
    let round = shape(arc);
    let Some((p, q)) = s.entity(arc).unwrap().ends() else {
        panic!("円弧")
    };
    assert!(
        (1.0 / round.curvature(round.domain().0) - r).abs() < 1e-6,
        "{name}: 半径 {r}"
    );
    for end in [p, q] {
        let next: Vec<_> = s
            .entities
            .iter()
            .filter(|e| e.id() != arc && e.ends().is_some_and(|(a, b)| a == end || b == end))
            .collect();
        assert_eq!(next.len(), 1, "{name}: 丸めの端に来る曲線は 1 本");
        let other = shape(next[0].id());
        let dir = |s: &Shape| {
            let (t, d) = s.closest(sol.points[&end]);
            assert!(d < 1e-6, "{name}: 端が曲線の上にある: {d}");
            s.tangent(t)
        };
        let sin = cross(dir(&round), dir(&other));
        assert!(sin.abs() < 1e-5, "{name}: 接していない: {sin}");
    }
    let (profile, bad) = profile_of(s, &sol, kmb_core::Plane::XY);
    assert!(bad.is_empty(), "{name}: {bad:?}");
    assert_eq!(profile.regions.len(), 1, "{name}: 輪郭は 1 つ");
}

#[test]
fn a_corner_with_any_curve_is_rounded_tangentially() {
    for c in cases() {
        let mut s = c.s;
        let before = s.clone();
        assert!(s.is_curve_corner(&solved(&s), c.corner), "{}", c.name);
        let arc = s
            .fillet_corner(c.corner, 2.0, "2 mm")
            .unwrap_or_else(|| panic!("{}: 丸められる", c.name));
        assert!(s.entity(c.corner).is_none(), "{}: 角の点は消える", c.name);
        is_rounded(c.name, &s, arc, 2.0);
        // 残った曲線は元の曲線の上にある
        let old = c.curves.map(|id| before.shape(id).unwrap());
        for e in s.entities.iter().filter(|e| e.is_curve() && e.id() != arc) {
            let sh = s.shape(e.id()).unwrap();
            let (lo, hi) = sh.domain();
            let mid = sh.at((lo + hi) / 2.0);
            let line = before.shape(before.entities.last().unwrap().id()).unwrap();
            let off = old
                .iter()
                .chain([&line])
                .map(|o| o.closest(mid).1)
                .fold(f64::INFINITY, f64::min);
            assert!(off < 1e-6, "{}: 元の曲線から {off} 離れた", c.name);
        }
    }
}

#[test]
fn the_radius_can_be_changed_after_rounding() {
    for c in cases() {
        let mut s = c.s;
        let arc = s.fillet_corner(c.corner, 2.0, "2 mm").unwrap();
        for k in &mut s.constraints {
            if let K::Radius { value, .. } = &mut k.kind {
                *value = "2.5 mm".into();
            }
        }
        is_rounded(c.name, &s, arc, 2.5);
    }
}

#[test]
fn a_radius_that_does_not_fit_is_refused_and_the_limit_fits() {
    for c in cases() {
        let mut s = c.s;
        let max = s
            .fillet_limit(c.corner)
            .unwrap_or_else(|| panic!("{}: 上限が分かる", c.name));
        let before = s.clone();
        assert!(
            s.fillet_corner(c.corner, max * 1.01, "9 mm").is_none(),
            "{}: 上限 {max} を超えたら断る",
            c.name
        );
        assert_eq!(s, before, "{}: 断ったら変えない", c.name);
        assert!(
            s.fillet_corner(c.corner, max * 0.99, "9 mm").is_some(),
            "{}: 上限 {max} までは作れる",
            c.name
        );
    }
}

#[test]
fn every_radius_up_to_the_limit_fits() {
    for c in cases() {
        let max = c.s.fillet_limit(c.corner).unwrap();
        for k in 1..40 {
            let r = max * k as f64 / 40.0;
            assert!(
                c.s.clone().fillet_corner(c.corner, r, "9 mm").is_some(),
                "{}: 上限 {max} より小さい {r} も作れる",
                c.name
            );
        }
    }
}

#[test]
fn a_smooth_joint_is_not_a_corner() {
    let mut s = Sketch::default();
    let (a, b) = (s.add_point(-10.0, 0.0), s.add_point(0.0, 0.0));
    s.add_line(a, b);
    let (c, d) = (s.add_point(0.0, 5.0), s.add_point(5.0, 5.0));
    s.add_arc(c, b, d);
    assert!(!s.is_curve_corner(&solved(&s), b));
    let before = s.clone();
    assert!(s.fillet_corner(b, 1.0, "1 mm").is_none());
    assert_eq!(s, before);
}

#[test]
fn curves_drawn_with_separate_ends_are_rounded_too() {
    // 端の点が別々で、一致の拘束か、同じ位置にあるだけの角
    for tied in [true, false] {
        let mut s = Sketch::default();
        let (p, q) = (s.add_point(0.0, 0.0), s.add_point(0.0, 0.0));
        let (right, top) = (s.add_point(30.0, 0.0), s.add_point(0.0, 20.0));
        let line = s.add_line(p, right);
        let c = s.add_point(-15.0, 10.0);
        let curve = s.add_arc(c, q, top);
        s.add_line(top, right);
        if tied {
            s.add_constraint(K::Coincident { a: p, b: q });
        }
        assert!(
            s.joint_of(line, curve, [1.0, 1.0]).is_some(),
            "端がつながっている"
        );
        let arc = s.fillet_corner(q, 2.0, "2 mm").expect("丸められる");
        assert!(s.entity(p).is_none() && s.entity(q).is_none());
        is_rounded("別々の端", &s, arc, 2.0);
    }
}

#[test]
fn a_dimension_to_the_corner_still_drives_the_rounded_outline() {
    let c = cases().remove(1);
    let mut s = c.s;
    let Some(Entity::Line { b: right, .. }) = s.entity(c.curves[0]).cloned() else {
        panic!("線分")
    };
    s.add_constraint(K::Fix { point: right });
    s.add_constraint(K::Horizontal { line: c.curves[0] });
    let width = s.add_constraint(K::Distance {
        a: c.corner,
        b: right,
        value: "30 mm".into(),
    });
    let arc = s.fillet_corner(c.corner, 2.0, "2 mm").unwrap();
    for k in &mut s.constraints {
        if k.id == width {
            *k.kind.value_mut().unwrap() = "33 mm".into();
        }
    }
    is_rounded("寸法の付いた角", &s, arc, 2.0);
    let sol = solved(&s);
    let at = sol.points[&c.corner];
    assert!(
        (at[0] + 3.0).hypot(at[1]) < 1e-6,
        "角が寸法に付いて行く: {at:?}"
    );
}
