//! 確かめること: 平らな領域を円筒へ巻き付けた立体が、名前付きの閉じた 1 立体と式どおりの体積に
//! なり、内側の壁へ巻く左手の組でも裏返らずに作れる。
use kmb_core::kernel::*;
use kmb_kernel_smlib::SmlibKernel;
use std::f64::consts::PI;

fn polygon(name: &str, p: &[[f64; 2]]) -> ProfileLoop {
    ProfileLoop {
        edges: (0..p.len())
            .map(|i| {
                ProfileEdge::new(
                    format!("{name}{i}"),
                    Segment::Line {
                        a: p[i],
                        b: p[(i + 1) % p.len()],
                    },
                    false,
                )
            })
            .collect(),
    }
}

fn wrap(left: bool, radius: f64) -> CylinderWrap {
    CylinderWrap {
        origin: [0.0; 3],
        axis: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, if left { -1.0 } else { 1.0 }, 0.0],
        radius,
    }
}

/// 平らな面積 `area` の領域を、面の半径 `big_r` で巻いて軸から r1〜r2 の厚みにした体積。
fn volume(area: f64, big_r: f64, r1: f64, r2: f64) -> f64 {
    area / big_r * (r2 * r2 - r1 * r1) / 2.0
}

/// [`shapes`] の面積(円弧は折れ線にせず式で)。
const AREAS: [f64; 3] = [15.0, 192.0, 11.5 * PI];

/// 三角形と、穴のある四角(半周近い幅)と、円の穴のある半円。
fn shapes() -> Vec<Vec<Region>> {
    vec![
        vec![Region {
            outer: polygon("t", &[[-3.0, 0.0], [3.0, 0.0], [0.0, 5.0]]),
            holes: vec![],
        }],
        vec![Region {
            outer: polygon(
                "o",
                &[[-14.0, -2.0], [14.0, -2.0], [14.0, 6.0], [-14.0, 6.0]],
            ),
            holes: vec![polygon(
                "h",
                &[[-4.0, 0.0], [-4.0, 4.0], [4.0, 4.0], [4.0, 0.0]],
            )],
        }],
        vec![Region {
            outer: ProfileLoop {
                edges: vec![
                    ProfileEdge::new(
                        "a0",
                        Segment::Line {
                            a: [-5.0, 0.0],
                            b: [5.0, 0.0],
                        },
                        false,
                    ),
                    ProfileEdge::new(
                        "a1",
                        Segment::Arc {
                            center: [0.0, 0.0],
                            radius: 5.0,
                            start: 0.0,
                            end: PI,
                        },
                        false,
                    ),
                ],
            },
            holes: vec![ProfileLoop {
                edges: vec![ProfileEdge::new(
                    "c",
                    Segment::Circle {
                        center: [0.0, 2.0],
                        radius: 1.0,
                    },
                    true,
                )],
            }],
        }],
    ]
}

#[test]
fn wrapped_regions_are_named_closed_solids_with_the_expected_volume() {
    let kernel = SmlibKernel::new();
    for left in [false, true] {
        for (i, regions) in shapes().into_iter().enumerate() {
            let w = wrap(left, 10.0);
            let h = kernel.wrap_solid(&regions, &w, 9.5, 10.5, "w").unwrap();
            assert_eq!(kernel.check(h).unwrap(), (true, 1, 0), "{i} {left}");
            let v = kernel.volume(h).unwrap();
            let want = volume(AREAS[i], 10.0, 9.5, 10.5);
            assert!((v - want).abs() < want * 1e-4, "{i} {left}: {v} / {want}");
            let names = kernel.face_names(h).unwrap();
            // 円筒の面はカーネルが継ぎ目で分けることがあり、その時は `#0`・`#1` が付く
            assert!(names.iter().any(|n| n.starts_with("w:top")), "{names:?}");
            assert!(names.iter().any(|n| n.starts_with("w:bottom")), "{names:?}");
            assert!(names.iter().all(|n| n.starts_with("w:")), "{names:?}");
            // 角度 0 は e1(+x)の側。三角形は角度 0 のまわりの狭い範囲にある
            if i == 0 {
                let (lo, hi) = kernel.bounds(h).unwrap();
                assert!(hi[0] > 10.4 && lo[0] > 0.0, "{lo:?} {hi:?}");
            }
        }
    }
    let names = {
        let h = kernel
            .wrap_solid(&shapes()[0], &wrap(false, 10.0), 9.5, 10.5, "w")
            .unwrap();
        kernel.face_names(h).unwrap()
    };
    for e in ["w:side:t0", "w:side:t1", "w:side:t2"] {
        assert!(names.iter().any(|n| n == e), "{names:?}");
    }
}

#[test]
fn bad_thickness_and_more_than_one_turn_are_errors() {
    let kernel = SmlibKernel::new();
    let r = shapes().remove(0);
    let w = wrap(false, 10.0);
    assert!(kernel.wrap_solid(&r, &w, 10.5, 9.5, "w").is_err());
    assert!(kernel.wrap_solid(&r, &w, 0.0, 9.5, "w").is_err());
    let wide = vec![Region {
        outer: polygon("x", &[[-40.0, 0.0], [40.0, 0.0], [40.0, 2.0], [-40.0, 2.0]]),
        holes: vec![],
    }];
    let e = kernel.wrap_solid(&wide, &w, 9.5, 10.5, "w").unwrap_err();
    assert!(e.to_string().contains("一周"), "{e}");
}

/// 確かめること: 浮き彫りの道具を面の中へ沈める長さが小さくても、円柱と足して壊れない
/// (機能が使う長さ 0.01 mm と、それより小さい物)。
#[test]
fn a_shallow_sink_still_joins_the_rod() {
    let kernel = SmlibKernel::new();
    let rod = Profile {
        plane: Plane::XY,
        regions: vec![Region {
            outer: ProfileLoop {
                edges: vec![ProfileEdge::new(
                    "c",
                    Segment::Circle {
                        center: [0.0, 0.0],
                        radius: 10.0,
                    },
                    false,
                )],
            },
            holes: vec![],
        }],
    };
    let regions = shapes().remove(1);
    for sink in [0.01, 0.002] {
        let body = kernel.extrude(&rod, -5.0, 15.0, "rod").unwrap();
        let v0 = kernel.volume(body).unwrap();
        let tool = kernel
            .wrap_solid(&regions, &wrap(false, 10.0), 10.0 - sink, 10.5, "w")
            .unwrap();
        let out = kernel.boolean(BooleanOp::Union, body, tool).unwrap();
        assert_eq!(kernel.check(out).unwrap(), (true, 1, 0), "{sink}");
        let added = kernel.volume(out).unwrap() - v0;
        let want = volume(AREAS[1], 10.0, 10.0, 10.5);
        eprintln!("sink {sink}: added {added} want {want}");
        assert!(
            (added - want).abs() < want * 1e-3,
            "{sink}: {added} / {want}"
        );
    }
}
