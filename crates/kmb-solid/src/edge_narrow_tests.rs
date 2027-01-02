//! 短い辺・狭い面・溝のまわりの縁の丸めと面取り。体積は、断面を積分した値と比べる。

use super::edge_corner_tests::{On, Part, both, section, slab};
use super::edge_hard_tests::{block, cylinder, depth, extrude, integral};
use super::shell_wall_tests::prism;
use super::tests::TestKernel;
use super::*;
use kmb_core::FeatureId;
use kmb_core::kernel::EdgeInfo;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use std::f64::consts::PI;

/// 丸めと面取り
const KINDS: [bool; 2] = [true, false];

/// `pick` で選んだ `n` 本の仕上げで変わる体積が `want` になること。
fn made(
    p: &mut Part,
    name: &str,
    (round, r, n): (bool, f64, usize),
    pick: impl Fn(&EdgeInfo) -> bool,
    want: f64,
) {
    let name = format!("{name} {} {r}", if round { "半径" } else { "距離" });
    let (v, _) = p
        .run(round, r, n, pick)
        .unwrap_or_else(|m| panic!("{name}: {m}"));
    // 立体の体積の誤差(環境で相対 1e-6 ほど動く)と、変わる量の誤差
    let tol = 3e-6 * p.volume + 1e-3 * want.abs();
    assert!((v - want).abs() < tol, "{name}: {v} vs {want} ± {tol}");
}

/// 仕上げが作れず、作れる大きさを案内すること。案内の文を返す。
fn refused(
    p: &mut Part,
    name: &str,
    (round, r, n): (bool, f64, usize),
    pick: impl Fn(&EdgeInfo) -> bool,
) -> String {
    let m = p.run(round, r, n, pick).expect_err(name);
    assert!(
        m.contains(" mm なら作れます") || m.contains("収まる最大は "),
        "{name}: {m}"
    );
    m
}

/// 高さ `z` の平らな所にある縁。
fn level(z: f64) -> impl Fn(&EdgeInfo) -> bool {
    move |e| e.polyline(8).iter().all(|p| (p[2] - z).abs() < 1e-6)
}

/// 高さ `z`・半径 `r` の円の縁。
fn circle(z: f64, r: f64) -> impl Fn(&EdgeInfo) -> bool {
    move |e| {
        e.arc
            .is_some_and(|a| (a.center[2] - z).abs() < 1e-6 && (a.radius - r).abs() < 1e-6)
    }
}

/// 半径 `radius` の円の縁の仕上げの体積。断面は円の外(`side` = 1)か内(-1)へ広がる。
fn ring(round: bool, r: f64, radius: f64, side: f64) -> f64 {
    integral(r, |u| depth(round, r, u) * 2.0 * PI * (radius + side * u))
}

/// 両面の法線の間の角が 45° の、1 mm あたりの断面積。
fn slanted(round: bool, r: f64) -> f64 {
    let half = PI / 8.0;
    if round {
        r * r * (half.tan() - half)
    } else {
        r * r * (2.0 * half).sin() / 2.0
    }
}

fn plate(b: &mut DocBuilder, h: f64) -> FeatureId {
    block(b, None, [0.0, 0.0], [40.0, 20.0], 0.0, h)
}

#[test]
fn edge_next_to_a_chamfer_takes_the_same_size() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck には曲面の縁の丸めが無い");
    }
    // 厚さ 4 の板の片側に 2 mm の面取り。反対の縁には、残りの幅とちょうど同じ 2 mm まで付く
    let mut thin = Part::new(|b| plate(b, 4.0)).keep(false, 2.0, 1, |e| both(e, 1, 0.0, 2, 4.0));
    let mut disk = Part::new(|b| cylinder(b, None, [0.0, 0.0], 10.0, 0.0, 4.0)).keep(
        false,
        2.0,
        1,
        circle(4.0, 10.0),
    );
    // 縦の角の面取りと、段の上の縁の面取り
    let mut corner = Part::new(|b| plate(b, 10.0)).keep(false, 2.0, 1, |e| both(e, 0, 0.0, 1, 0.0));
    let mut step = Part::new(|b| {
        let p = plate(b, 5.0);
        block(
            b,
            Some((p, Operation::Join)),
            [10.0, 0.0],
            [40.0, 20.0],
            5.0,
            4.0,
        )
    })
    .keep(false, 2.0, 1, |e| both(e, 0, 10.0, 2, 9.0));
    for k in KINDS {
        let same = (k, 2.0, 1);
        let back = |e: &EdgeInfo| both(e, 1, 0.0, 2, 0.0);
        made(
            &mut thin,
            "板の反対の縁",
            same,
            back,
            -40.0 * section(k, 2.0),
        );
        let m = refused(&mut thin, "板の反対の縁", (k, 2.01, 1), back);
        assert!(m.contains(" 1.99 mm"), "{m}");
        let want = -ring(k, 2.0, 10.0, -1.0);
        made(&mut disk, "円板の反対の縁", same, circle(0.0, 10.0), want);
        let want = -integral(2.0, |u| depth(k, 2.0, u) * (38.0 + u));
        let front = |e: &EdgeInfo| both(e, 1, 0.0, 2, 10.0);
        made(&mut corner, "面取りで終わる縁", same, front, want);
        let root = |e: &EdgeInfo| both(e, 0, 10.0, 2, 5.0);
        made(&mut step, "段の根元", same, root, 20.0 * section(k, 2.0));
    }
}

#[test]
fn short_edge_in_a_rim_is_passed_or_named() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck には続く縁のカーネルの丸めが無い");
    }
    for e in [0.1, 0.002] {
        // まっすぐな縁の途中の短い辺は、無いのと同じ
        let pts = [
            [0.0, 0.0],
            [20.0, 0.0],
            [20.0 + e, 0.0],
            [40.0, 0.0],
            [40.0, 20.0],
            [0.0, 20.0],
        ];
        let mut p = Part::new(|b| prism(b, &pts, 10.0));
        for k in KINDS {
            let want = -integral(2.0, |z| {
                let u = depth(k, 2.0, z);
                800.0 - (40.0 - 2.0 * u) * (20.0 - 2.0 * u)
            });
            let name = format!("途中の短い辺 {e}");
            made(&mut p, &name, (k, 2.0, 6), level(10.0), want);
        }
        // 角の短い辺より大きい仕上げは作れないので、その辺を示す
        let pts = [[e, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0], [0.0, e]];
        let mut p = Part::new(|b| prism(b, &pts, 10.0));
        for k in KINDS {
            let m = p.run(k, 2.0, 5, level(10.0)).unwrap_err();
            let len = format!("長さ {:.3} mm の短い辺", e * 2f64.sqrt());
            assert!(m.contains(&len), "{m}");
        }
    }
}

/// 傾いた箱の縁が、まっすぐ下へ抜ける半径 3 の丸い溝の壁で切れる形。箱は X の軸のまわりに `deg` 度
/// 傾き、縁は X の軸の上にある。溝の中心は縁から `off` ずれる。
#[test]
fn edge_ends_at_the_wall_of_a_slanted_groove() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck には曲面の縁の丸めが無い");
    }
    for (deg, off) in [(15.0_f64, 0.0), (35.0, 1.5), (-35.0, -1.5)] {
        let (s, c) = deg.to_radians().sin_cos();
        let mut p = Part::new(|b| {
            let pts = [[0.0, 0.0], [20.0, 0.0], [20.0, -10.0], [0.0, -10.0]]
                .map(|[y, z]| [y * c - z * s, y * s + z * c]);
            let on: On = Some((slab(b, SketchPlane::Yz, None, &pts), Operation::Cut));
            cylinder(b, on, [0.0, off], 3.0, -60.0, 120.0)
        });
        let edge =
            |e: &EdgeInfo| e.curve.is_empty() && [e.a, e.b].iter().all(|p| p[1].hypot(p[2]) < 1e-6);
        for k in KINDS {
            // 断面を細かい升に分け、升ごとに溝を除いた長さを足す(縁から 2 つの面に沿って u と v)
            let n = 200;
            let at = |i: i32, size: f64| (f64::from(i) + 0.5) * size / f64::from(n);
            let row = |u: f64| {
                let d = depth(k, 1.0, u);
                let left = |v: f64| {
                    let h = 9.0 - (u * c + v * s - off).powi(2);
                    30.0 - 2.0 * h.max(0.0).sqrt()
                };
                (0..n).map(|j| left(at(j, d))).sum::<f64>() * d
            };
            let want = -(0..n).map(|i| row(at(i, 1.0))).sum::<f64>() / f64::from(n * n);
            let name = format!("{deg}° ずれ {off}");
            made(&mut p, &name, (k, 1.0, 2), edge, want);
        }
    }
}

/// 半径 10・高さ 40 の軸を、`deg` 度回した長方形 `half`(X は 7 から外、Y は ±`half`)で、高さ `z` から
/// `h` だけ切った形。円柱の面の継ぎ目は 0° にある。
fn shaft(deg: f64, half: f64, z: f64, h: f64) -> Part {
    let (s, c) = deg.to_radians().sin_cos();
    Part::new(|b| {
        let p = cylinder(b, None, [0.0, 0.0], 10.0, 0.0, 40.0);
        let mut sketch = SketchBuilder::new(SketchPlane::Xy);
        let ids = [[7.0, -half], [15.0, -half], [15.0, half], [7.0, half]]
            .map(|[x, y]| sketch.fixed_point(x * c - y * s, x * s + y * c));
        for i in 0..4 {
            sketch.line(ids[i], ids[(i + 1) % 4]);
        }
        let profile = b.feature(kmb_sketch::SKETCH, "溝", sketch.build());
        extrude(b, Some((p, Operation::Cut)), profile, z, h)
    })
}

#[test]
fn rim_of_a_shaft_cut_by_a_key_groove() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck には曲面の縁の丸めが無い");
    }
    // 幅 4 の溝が端まで通る。継ぎ目は、溝の中・溝の角のそば・縁の途中
    for (deg, n) in [(0.0, 1), (11.0, 1), (180.0, 2)] {
        let mut p = shaft(deg, 2.0, -1.0, 50.0);
        for k in KINDS {
            let want = -integral(2.0, |u| {
                let r = 10.0 - u;
                let gap = 2.0 * (2.0 / r).asin().min((7.0 / r).acos());
                depth(k, 2.0, u) * r * (2.0 * PI - gap)
            });
            let rim = |e: &EdgeInfo| e.arc.is_some() && level(40.0)(e);
            made(&mut p, &format!("溝 {deg}°"), (k, 2.0, n), rim, want);
        }
    }
}

#[test]
fn arcs_of_a_flat_cut_across_a_shaft() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck には曲面の縁の丸めが無い");
    }
    // 切った所の上下の弧は 91° ぶん。継ぎ目が、弧の真ん中・弧の途中・弧の外
    for (deg, n) in [(0.0, 4), (11.0, 4), (20.0, 4), (180.0, 2), (270.0, 2)] {
        let mut p = shaft(deg, 12.0, 15.0, 10.0);
        let arcs = |e: &EdgeInfo| e.arc.is_some() && e.convex && (level(15.0)(e) || level(25.0)(e));
        for (k, r) in [(true, 1.0), (false, 0.5), (false, 1.0)] {
            let want = -2.0
                * integral(r, |u| {
                    let rr = 10.0 - u;
                    depth(k, r, u) * 2.0 * rr * (7.0 / rr).acos()
                });
            made(&mut p, &format!("切り欠き {deg}°"), (k, r, n), arcs, want);
        }
    }
}

#[test]
fn size_over_a_narrow_face_is_refused_with_a_size_that_fits() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck には曲面の縁の丸めが無い");
    }
    let base = |b: &mut DocBuilder| block(b, None, [-20.0, -20.0], [20.0, 20.0], 0.0, 10.0);
    // 高さ 1 の段とボス、幅 2 の溝、厚さ 1 の円板、幅 0.7 の面取りの面
    let mut step = Part::new(|b| {
        let on = Some((base(b), Operation::Join));
        block(b, on, [0.0, -20.0], [20.0, 20.0], 10.0, 1.0)
    });
    let mut boss = Part::new(|b| {
        let on = Some((base(b), Operation::Join));
        cylinder(b, on, [0.0, 0.0], 8.0, 10.0, 1.0)
    });
    let mut slot = Part::new(|b| {
        let on = Some((base(b), Operation::Cut));
        block(b, on, [-1.0, -21.0], [1.0, 21.0], 5.0, 6.0)
    });
    let mut disk = Part::new(|b| cylinder(b, None, [0.0, 0.0], 20.0, 0.0, 1.0));
    let mut strip = Part::new(base).keep(false, 0.5, 1, |e| both(e, 1, -20.0, 2, 10.0));
    for k in KINDS {
        // 断る道は丸めと面取りで同じなので、丸めだけで見る
        for &r in if k { &[0.5, 3.0][..] } else { &[0.5] } {
            let go = |p: &mut Part, name: &str, n, pick: &dyn Fn(&EdgeInfo) -> bool, want| {
                if r < 1.0 {
                    made(p, name, (k, r, n), pick, want);
                } else {
                    refused(p, name, (k, r, n), pick);
                }
            };
            let root = |e: &EdgeInfo| both(e, 0, 0.0, 2, 10.0);
            go(&mut step, "段の根元", 1, &root, 40.0 * section(k, r));
            let want = ring(k, r, 8.0, 1.0);
            go(&mut boss, "ボスの根元", 1, &circle(10.0, 8.0), want);
            let bottom = |e: &EdgeInfo| both(e, 0, 1.0, 2, 5.0) || both(e, 0, -1.0, 2, 5.0);
            go(&mut slot, "溝の底", 2, &bottom, 80.0 * section(k, r));
            let want = -ring(k, r, 20.0, -1.0);
            go(&mut disk, "円板", 1, &circle(1.0, 20.0), want);
            let upper = |e: &EdgeInfo| both(e, 1, -19.5, 2, 10.0);
            go(&mut strip, "面取りの上", 1, &upper, -40.0 * slanted(k, r));
        }
    }
}

#[test]
fn pocket_floor_chamfer_keeps_the_hole_and_the_pin() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck には曲面の縁の丸めが無い");
    }
    // 24×16・深さ 5 のくぼみの底に、半径 1 の穴と、縁より高いピン。壁から穴とピンまで `gap`
    for gap in [3.0, 1.5] {
        let mut p = Part::new(|b| {
            let p = block(b, None, [0.0, 0.0], [44.0, 36.0], 0.0, 15.0);
            let cut = |p| Some((p, Operation::Cut));
            let p = block(b, cut(p), [10.0, 10.0], [34.0, 26.0], 10.0, 6.0);
            let p = cylinder(b, cut(p), [11.0 + gap, 18.0], 1.0, -1.0, 12.0);
            let on = Some((p, Operation::Join));
            cylinder(b, on, [33.0 - gap, 18.0], 1.0, 8.0, 8.0)
        });
        let floor = |e: &EdgeInfo| !e.convex && e.arc.is_none() && level(10.0)(e);
        for k in KINDS {
            if gap > 2.0 {
                let want = integral(2.0, |z| {
                    let u = depth(k, 2.0, z);
                    384.0 - (24.0 - 2.0 * u) * (16.0 - 2.0 * u)
                });
                made(&mut p, "底の一周", (k, 2.0, 4), floor, want);
            } else {
                refused(&mut p, "底の一周", (k, 2.0, 4), floor);
            }
        }
    }
}
