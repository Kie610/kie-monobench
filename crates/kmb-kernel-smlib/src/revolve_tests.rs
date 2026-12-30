//! 回転の端の場合: ほぼ 0 度・ほぼ一周の角度、中に別の領域を持つ穴、軸に 1 点で触れる輪郭。
//! 角度どおりの体積の閉じた立体になるか、理由を出して止まることを確かめる。
use kmb_contract::kernel::rect_loop;
use kmb_core::kernel::*;

use crate::SmlibKernel;

fn region(outer: ProfileLoop, holes: Vec<ProfileLoop>) -> Region {
    let holes = holes
        .into_iter()
        .map(|mut h| {
            h.reverse();
            h
        })
        .collect();
    Region { outer, holes }
}

fn circle(x: f64, radius: f64) -> ProfileLoop {
    let segment = Segment::Circle {
        center: [x, 0.0],
        radius,
    };
    ProfileLoop {
        edges: vec![ProfileEdge::new("c1", segment, false)],
    }
}

/// XY 平面の領域を Y 軸のまわりに `degrees` 回す。
fn turn(k: &SmlibKernel, regions: Vec<Region>, degrees: f64) -> Result<ShapeHandle, KernelError> {
    let plane = Plane::XY;
    k.revolve(
        &Profile { plane, regions },
        [0.0; 3],
        [0.0, 1.0, 0.0],
        degrees.to_radians(),
        "f1",
    )
}

/// 1 つの輪郭と、1 ラジアンあたりの体積、必ず作れる角度(度)、作れるか理由を出すかのどちらかの角度(度)。
/// 端の角度で閉じた形ができるかは、計算の丸めの違いで環境によって変わる。
struct Case {
    profile: Region,
    per_radian: f64,
    made: &'static [f64],
    edge: &'static [f64],
}

#[test]
fn a_revolve_near_zero_or_a_full_turn_is_exact_or_gives_a_reason() {
    let k = SmlibKernel::new();
    let pi = std::f64::consts::PI;
    let square = |x, w, h| region(rect_loop(x, 0.0, w, h, 1), vec![]);
    let cases = [
        Case {
            profile: square(10.0, 10.0, 5.0),
            per_radian: 750.0,
            made: &[0.001, 0.01, 359.99],
            edge: &[0.0001, 359.999, 359.9999],
        },
        Case {
            profile: square(1.0, 1.0, 1.0),
            per_radian: 1.5,
            made: &[0.01, 359.99],
            edge: &[0.001, 359.9999],
        },
        Case {
            profile: region(circle(15.0, 5.0), vec![circle(15.0, 3.0)]),
            per_radian: 15.0 * pi * 16.0,
            made: &[0.1, 359.9],
            edge: &[0.01, 359.9999],
        },
        Case {
            profile: square(1000.0, 1000.0, 5.0),
            per_radian: 7.5e6,
            made: &[0.01, 359.99],
            edge: &[0.001, 359.997],
        },
    ];
    for (i, c) in cases.iter().enumerate() {
        for &degrees in c.made {
            let h = turn(&k, vec![c.profile.clone()], degrees).unwrap();
            let v = k.mass(h).unwrap().volume;
            let want = c.per_radian * degrees.to_radians();
            assert!(
                (v - want).abs() < 1e-5 * want,
                "{i}: {degrees} 度の体積 {v} 正しくは {want}"
            );
            let names: Vec<String> = k.faces(h).unwrap().into_iter().map(|f| f.name).collect();
            for end in ["f1:start", "f1:end"] {
                let n = names.iter().filter(|n| *n == end).count();
                assert_eq!(n, 1, "{i}: {degrees} 度の {end}: {names:?}");
            }
        }
        for &degrees in c.edge {
            let want = c.per_radian * degrees.to_radians();
            match turn(&k, vec![c.profile.clone()], degrees) {
                Ok(h) => {
                    let v = k.mass(h).unwrap().volume;
                    assert!(
                        (v - want).abs() < 1e-3 * want,
                        "{i}: {degrees} 度の体積 {v} 正しくは {want}"
                    );
                }
                Err(e) => assert!(
                    e.to_string().contains("閉じた立体になりません"),
                    "{i}: {degrees} 度: {e}"
                ),
            }
        }
    }
}

/// 穴のある輪郭は、始まりと終わりの面がほとんど重なる角度では、足し引きをせずに理由を出す
/// (足し引きに渡すとカーネルが無効な指し先を読んで、アプリごと落ちる)。
#[test]
fn a_nearly_closed_revolve_with_a_hole_is_refused_without_crashing() {
    let k = SmlibKernel::new();
    let pipe = |r: f64| region(circle(r * 1.5, r * 0.5), vec![circle(r * 1.5, r * 0.3)]);
    for (r, degrees) in [
        (1.0, 0.000763889782686379),
        (1.0, 359.999808119562),
        (200.0, 359.99236110217316),
    ] {
        let err = turn(&k, vec![pipe(r)], degrees).unwrap_err().to_string();
        assert!(
            err.contains("閉じた立体になりません"),
            "{r} {degrees}: {err}"
        );
    }
}

/// 軸から離れた小さい輪郭も、数度だけ回せる。
#[test]
fn a_small_profile_far_from_the_axis_turns_a_few_degrees() {
    let k = SmlibKernel::new();
    for degrees in [0.5, 1.0, 3.0, 5.0] {
        let square = region(rect_loop(10.0, 0.0, 1.0, 1.0, 1), vec![]);
        let v = k
            .mass(turn(&k, vec![square], degrees).unwrap())
            .unwrap()
            .volume;
        let want = 10.5 * f64::to_radians(degrees);
        assert!(
            (v - want).abs() < 1e-5 * want,
            "{degrees}: {v} 正しくは {want}"
        );
    }
}

/// 穴の中に別の領域がある輪郭は、領域の並びによらず、中の領域を残す。
#[test]
fn a_region_inside_a_hole_survives_the_revolve_in_any_order() {
    let k = SmlibKernel::new();
    let ring = || {
        region(
            rect_loop(10.0, 0.0, 10.0, 10.0, 1),
            vec![rect_loop(12.0, 2.0, 6.0, 6.0, 5)],
        )
    };
    let island = || region(rect_loop(14.0, 4.0, 2.0, 2.0, 9), vec![]);
    for degrees in [90.0, 360.0] {
        for regions in [vec![ring(), island()], vec![island(), ring()]] {
            let v = k.mass(turn(&k, regions, degrees).unwrap()).unwrap().volume;
            let want = 15.0 * (100.0 - 36.0 + 4.0) * f64::to_radians(degrees);
            assert!(
                (v - want).abs() < 1e-5 * want,
                "{degrees}: {v} 正しくは {want}"
            );
        }
    }
}

/// 半円の輪を直径の軸で一周しない角度だけ回しても、内側の空洞が埋まらない。
#[test]
fn a_half_ring_keeps_its_void_at_a_partial_angle() {
    let k = SmlibKernel::new();
    let half = std::f64::consts::FRAC_PI_2;
    let arc = |radius| Segment::Arc {
        center: [0.0, 0.0],
        radius,
        start: -half,
        end: half,
    };
    let line = |a: f64, b: f64| Segment::Line {
        a: [0.0, a],
        b: [0.0, b],
    };
    let edges = [
        (arc(10.0), false),
        (line(10.0, 6.0), false),
        (arc(6.0), true),
        (line(-6.0, -10.0), false),
    ];
    let outer = ProfileLoop {
        edges: edges
            .into_iter()
            .enumerate()
            .map(|(i, (s, reversed))| ProfileEdge::new(format!("e{}", i + 1), s, reversed))
            .collect(),
    };
    let h = turn(&k, vec![region(outer, vec![])], 90.0).unwrap();
    let want = std::f64::consts::PI / 3.0 * (1000.0 - 216.0);
    let v = k.mass(h).unwrap().volume;
    assert!((v - want).abs() < 1e-5 * want, "{v} 正しくは {want}");
}

/// 軸に 1 点で触れる円は一周なら回せ、一周しない角度では理由を出す。少し離せば回せる。
#[test]
fn a_circle_touching_the_axis_gives_a_reason_at_a_partial_angle() {
    let k = SmlibKernel::new();
    let at = |x: f64| vec![region(circle(x, 5.0), vec![])];
    assert!(turn(&k, at(5.0), 360.0).is_ok());
    let err = turn(&k, at(5.0), 90.0).unwrap_err().to_string();
    assert!(err.contains("1 点で触れている"), "{err}");
    assert!(turn(&k, at(5.001), 90.0).is_ok());
}

fn arc(center: [f64; 2], radius: f64, from: f64, to: f64) -> Segment {
    Segment::Arc {
        center,
        radius,
        start: from.to_radians(),
        end: to.to_radians(),
    }
}

fn line(a: [f64; 2], b: [f64; 2]) -> Segment {
    Segment::Line { a, b }
}

/// Y 軸のまわりに一周する輪郭を、平面の中で軸ごと `quarter` × 90 度回した物。形の継ぎ目と円の始まりは
/// 平面の向きで決まるので、軸に接する点が円の右・上・左・下のどこにあっても同じ形になるかを見られる。
fn full_turn(k: &SmlibKernel, segments: &[Segment], quarter: usize) -> (ShapeHandle, Plane) {
    let (sin, cos) = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][quarter];
    let turned = |p: P2| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos];
    let more = quarter as f64 * std::f64::consts::FRAC_PI_2;
    let edges = segments.iter().enumerate().map(|(i, s)| {
        let segment = match *s {
            Segment::Line { a, b } => line(turned(a), turned(b)),
            Segment::Arc {
                center,
                radius,
                start,
                end,
            } => Segment::Arc {
                center: turned(center),
                radius,
                start: start + more,
                end: end + more,
            },
            Segment::Circle { center, radius } => Segment::Circle {
                center: turned(center),
                radius,
            },
        };
        ProfileEdge::new(format!("e{}", i + 1), segment, false)
    });
    let outer = ProfileLoop {
        edges: edges.collect(),
    };
    let lift = |p: P2| [p[0], p[1], 0.0];
    let (side, axis) = (lift(turned([1.0, 0.0])), lift(turned([0.0, 1.0])));
    let profile = Profile {
        plane: Plane::XY,
        regions: vec![region(outer, vec![])],
    };
    let turn = std::f64::consts::TAU;
    let h = k.revolve(&profile, [0.0; 3], axis, turn, "f1").unwrap();
    let plane = Plane {
        origin: [0.0; 3],
        x_axis: side,
        y_axis: axis,
    };
    (h, plane)
}

/// 網の三角形の辺のうち、隣の三角形と向きを逆にして対にならない物の数(閉じた形なら 0)。
fn open_edges(mesh: &Mesh) -> usize {
    let at = |i: u32| mesh.positions[i as usize].map(|v| (f64::from(v) * 1e4).round() as i64);
    let mut uses: std::collections::HashMap<_, i32> = Default::default();
    for t in &mesh.triangles {
        for i in 0..3 {
            let (a, b) = (at(t[i]), at(t[(i + 1) % 3]));
            if a < b {
                *uses.entry((a, b)).or_default() += 1;
            } else if b < a {
                *uses.entry((b, a)).or_default() -= 1;
            }
        }
    }
    uses.values().filter(|n| **n != 0).count()
}

/// 一周した形の体積が式どおりで閉じていて、軸を通る平面で半分に切れる。`with_post` なら、軸の上の
/// 柱も足せる。
fn assert_whole_and_usable(
    k: &SmlibKernel,
    what: &str,
    (h, axis): (ShapeHandle, Plane),
    want: f64,
    with_post: bool,
) {
    let volume = |h| k.mass(h).unwrap().volume;
    let near = |got: f64, want: f64| (got - want).abs() < 1e-5 * want;
    let v = volume(h);
    assert!(near(v, want), "{what}: 体積 {v} 正しくは {want}");
    assert_eq!(open_edges(&k.mesh(h, 0.05).unwrap()), 0, "{what}: 網が開く");
    let block = |x: f64, w: f64, from: f64, to: f64| {
        let regions = vec![region(rect_loop(x, -20.0, w, 40.0, 1), vec![])];
        let profile = Profile {
            plane: axis,
            regions,
        };
        k.extrude(&profile, from, to, "f2").unwrap()
    };
    let half = k
        .boolean(BooleanOp::Subtract, h, block(-20.0, 40.0, 0.0, 20.0))
        .unwrap_or_else(|e| panic!("{what}: 半分に切れない: {e}"));
    let v = volume(half);
    assert!(near(v, want / 2.0), "{what}: 半分の体積 {v}");
    if !with_post {
        return;
    }
    let post = block(-1.0, 2.0, -1.0, 1.0);
    let joined = k
        .boolean(BooleanOp::Union, h, post)
        .unwrap_or_else(|e| panic!("{what}: 柱を足せない: {e}"));
    let common = k.boolean(BooleanOp::Intersect, h, post).unwrap();
    let v = volume(joined) + volume(common);
    assert!(near(v, want + 160.0), "{what}: 柱を足した体積 {v}");
}

/// 軸に 1 点で接する円の一周(穴の無い輪)は、円の始まりがどこにあっても使える立体になる。
#[test]
fn a_circle_touching_the_axis_makes_a_usable_solid_wherever_it_starts() {
    let k = SmlibKernel::new();
    let want = 2.0 * std::f64::consts::PI.powi(2) * 5.0 * 25.0;
    let c = [5.0, 0.0];
    for quarter in 0..4 {
        let circle = Segment::Circle {
            center: c,
            radius: 5.0,
        };
        let made = full_turn(&k, &[circle], quarter);
        assert_whole_and_usable(&k, &format!("円 向き {quarter}"), made, want, quarter == 0);
    }
    for start in [0.0, 45.0, 90.0, 180.0] {
        let halves = [
            arc(c, 5.0, start, start + 180.0),
            arc(c, 5.0, start + 180.0, start + 360.0),
        ];
        let made = full_turn(&k, &halves, 0);
        assert_whole_and_usable(&k, &format!("半円 2 つ 始まり {start}"), made, want, false);
    }
}

/// 軸に接する弧と線の輪郭・直径が軸の上の半円・軸の上の点で終わる弧の一周も同じ。
#[test]
fn arcs_touching_or_ending_on_the_axis_make_usable_solids() {
    use std::f64::consts::PI;
    let k = SmlibKernel::new();
    // 半円の膨らみが軸に接し、反対側は四角
    let bulge = vec![
        arc([5.0, 0.0], 5.0, 90.0, 270.0),
        line([5.0, -5.0], [10.0, -5.0]),
        line([10.0, -5.0], [10.0, 5.0]),
        line([10.0, 5.0], [5.0, 5.0]),
    ];
    let ball = vec![
        arc([0.0; 2], 5.0, -90.0, 90.0),
        line([0.0, 5.0], [0.0, -5.0]),
    ];
    // 中心 (1, 0)・半径 4 の弧が、頂を越えて軸の上の (0, √15) で終わる
    let top = 15f64.sqrt();
    let cap = vec![
        arc([1.0, 0.0], 4.0, 0.0, f64::atan2(top, -1.0).to_degrees()),
        line([0.0, top], [0.0; 2]),
        line([0.0; 2], [5.0, 0.0]),
    ];
    // 弧の下(外側)から、頂と端の間の内側のくぼみを引く。√(16 - y²) の 0〜√15 の積分が under
    let under = (top + 16.0 * (top / 4.0).asin()) / 2.0;
    let outside = 68.0 - 64.0 / 3.0 + 8.0 * PI;
    let dimple = 17.0 * (4.0 - top) - (64.0 - top.powi(3)) / 3.0 - 2.0 * (4.0 * PI - under);
    for (what, segments, want) in [
        (
            "接する半円と線",
            bulge,
            2.0 * PI * (375.0 + 62.5 * PI - 250.0 / 3.0),
        ),
        ("半円", ball, 500.0 / 3.0 * PI),
        ("軸の上で終わる弧", cap, PI * (outside - dimple)),
    ] {
        for quarter in 0..4 {
            let made = full_turn(&k, &segments, quarter);
            assert_whole_and_usable(
                &k,
                &format!("{what} 向き {quarter}"),
                made,
                want,
                quarter == 0,
            );
        }
    }
}
