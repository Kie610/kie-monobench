//! 確かめること: 支点の距離、止まる面が支点を中心とする円弧であること、閉じた交差の無い輪、置いた
//! 位置で車とアンカーが重ならないこと、入力の拒否。

use super::*;

fn params(teeth: u32, e: Escapement) -> Params {
    Params {
        teeth,
        escapement: Some(e),
        ..Params::default()
    }
}

fn points(ring: &ProfileLoop) -> Vec<P2> {
    ring.edges.iter().flat_map(|e| e.polyline(720)).collect()
}

fn cross(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn segments_cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let (d1, d2) = (cross(a, b, c), cross(a, b, d));
    let (d3, d4) = (cross(c, d, a), cross(c, d, b));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

fn inside(poly: &[P2], p: P2) -> bool {
    let mut hit = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            hit = !hit;
        }
    }
    hit
}

fn assert_simple_closed(ring: &ProfileLoop) {
    for i in 0..ring.edges.len() {
        let a = ring.edges[i].to_point();
        let b = ring.edges[(i + 1) % ring.edges.len()].from_point();
        assert!(
            (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8,
            "{} の後が離れる",
            ring.edges[i].name
        );
    }
    assert!(ring.signed_area() > 0.0);
    let owner: Vec<&str> = ring
        .edges
        .iter()
        .flat_map(|e| vec![e.name.as_str(); e.polyline(720).len()])
        .collect();
    let v = points(ring);
    let n = v.len();
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            assert!(
                !segments_cross(v[i], v[(i + 1) % n], v[j], v[(j + 1) % n]),
                "輪が交差する({i} と {j}): {} {}",
                owner[i],
                owner[j]
            );
        }
    }
}

#[test]
fn thirty_teeth_embracing_seven_and_a_half_put_the_pivot_at_r_over_cos_45() {
    let e = Escapement::default();
    let d = dimensions(&e, 30).unwrap();
    assert!((d.embrace.to_degrees() - 90.0).abs() < 1e-12);
    assert!((d.pivot_distance - 30.0 / 45f64.to_radians().cos()).abs() < 1e-12);
    assert!((d.tangent - 30.0).abs() < 1e-12);
    assert!((d.pallet_width - d.pitch * (0.5 - DROP)).abs() < 1e-12);
}

#[test]
fn locking_faces_are_arcs_about_the_pivot_outer_for_entry_and_inner_for_exit() {
    let e = Escapement::default();
    let d = dimensions(&e, 30).unwrap();
    let a = anchor(&params(30, e)).unwrap();
    for (name, radius) in [
        ("entry:lock", d.tangent + d.pallet_width / 2.0),
        ("exit:lock", d.tangent - d.pallet_width / 2.0),
    ] {
        let edge = a.outer.edges.iter().find(|e| e.name == name).unwrap();
        let Segment::Arc {
            center, radius: r, ..
        } = edge.segment
        else {
            panic!("{name} は円弧")
        };
        assert!(center[0].abs() < 1e-12 && (center[1] - d.pivot_distance).abs() < 1e-12);
        assert!((r - radius).abs() < 1e-12);
    }
    // 入りは +X、出は −X の側。
    let x = |n: &str| {
        a.outer
            .edges
            .iter()
            .find(|e| e.name == n)
            .unwrap()
            .from_point()[0]
    };
    assert!(x("entry:impulse") > 0.0 && x("exit:impulse") < 0.0);
}

#[test]
fn wheel_and_anchor_are_simple_rings_that_do_not_overlap_where_placed() {
    for (teeth, embraced) in [(15, 3.5), (30, 7.5), (30, 5.5)] {
        let e = Escapement {
            embraced,
            ..Escapement::default()
        };
        let p = params(teeth, e);
        let wheel = ProfileLoop {
            edges: outline(&p).unwrap().edges,
        };
        assert_eq!(wheel.edges.len(), 4 * teeth as usize);
        let names: std::collections::BTreeSet<_> = wheel.edges.iter().map(|e| &e.name).collect();
        assert_eq!(names.len(), wheel.edges.len());
        assert_simple_closed(&wheel);
        let anchor = anchor(&p).unwrap_or_else(|e| panic!("{teeth} {embraced}: {e}"));
        assert_simple_closed(&anchor.outer);
        assert_eq!(anchor.holes.len(), 2);
        let w = points(&wheel);
        let a = points(&anchor.outer);
        for i in 0..w.len() {
            for j in 0..a.len() {
                assert!(
                    !segments_cross(w[i], w[(i + 1) % w.len()], a[j], a[(j + 1) % a.len()]),
                    "歯数 {teeth}・抱える歯 {embraced}: 車とアンカーが交わる"
                );
            }
        }
        assert!(a.iter().all(|q| !inside(&w, *q)));
        assert!(w.iter().all(|q| !inside(&a, *q)));
        // 1 枚目の歯の先は入りの爪の止まる面のすぐ外にある。
        let d = dimensions(&e, teeth).unwrap();
        let tip = polar(d.tip_radius, d.first_tip);
        let rho = (tip[0]).hypot(tip[1] - d.pivot_distance);
        assert!((rho - (d.tangent + d.pallet_width / 2.0)).abs() < 2e-3 * d.pitch);
    }
}

#[test]
fn the_tooth_has_front_impulse_and_back_with_the_requested_rake() {
    let e = Escapement::default();
    let o = outline(&params(20, e)).unwrap();
    let d = dimensions(&e, 20).unwrap();
    let front = o.edges.iter().find(|e| e.name == "t0:front").unwrap();
    let (a, b) = (front.from_point(), front.to_point());
    assert!((a[0].hypot(a[1]) - d.tip_radius).abs() < 1e-9);
    assert!((b[0].hypot(b[1]) - d.root_radius).abs() < 1e-9);
    let radial = [-a[0], -a[1]];
    let dir = [b[0] - a[0], b[1] - a[1]];
    let cos = (radial[0] * dir[0] + radial[1] * dir[1])
        / (radial[0].hypot(radial[1]) * dir[0].hypot(dir[1]));
    assert!((cos.acos() - e.rake).abs() < 1e-9);
    assert!(matches!(
        o.edges
            .iter()
            .find(|e| e.name == "t0:impulse")
            .unwrap()
            .segment,
        Segment::Line { .. }
    ));
    assert!(matches!(
        o.edges
            .iter()
            .find(|e| e.name == "t0:back")
            .unwrap()
            .segment,
        Segment::Arc { .. }
    ));
}

#[test]
fn bad_inputs_are_rejected() {
    let d = dimensions(&Escapement::default(), 30).unwrap();
    for e in [
        Escapement {
            pallet_width: Some(d.pitch / 2.0),
            ..Escapement::default()
        },
        Escapement {
            embraced: 0.5,
            ..Escapement::default()
        },
        Escapement {
            lift: 0.0,
            ..Escapement::default()
        },
        Escapement {
            rake: 50f64.to_radians(),
            ..Escapement::default()
        },
        Escapement {
            root_width: Some(d.pitch * 2.0),
            ..Escapement::default()
        },
    ] {
        let p = params(30, e);
        assert!(outline(&p).is_err() || anchor(&p).is_err(), "{e:?}");
    }
}
