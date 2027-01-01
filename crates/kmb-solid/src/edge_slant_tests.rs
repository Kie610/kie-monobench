//! 斜めの面のまわりにある辺のフィレットと面取りが、寸法から求めた体積どおりにできること: 2 つの斜めの
//! 面の間で終わる辺・くぼみの深さちょうどの大きさ・斜めに切った円柱の縁・ほぼ同じ大きさの面取りと出会う
//! 縁・傾いた側面の大きな丸め。大きすぎて断る時は、案内された大きさで作れて、体積も合うことまで見る。

use super::edge_corner_tests::{On, Part, both, section, slab, touches};
use super::edge_hard_tests::{block, cylinder, depth, integral};
use super::tests::TestKernel;
use super::*;
use kmb_core::FeatureId;
use kmb_core::kernel::EdgeInfo;
use kmb_samples::sample::DocBuilder;
use kmb_sketch::SketchPlane;
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

const ROUND: bool = true;
const FLAT: bool = false;

/// 断る文が案内する大きさ(2 つの距離なら 2 つ)。
fn told(m: &str) -> Option<Vec<f64>> {
    let sizes = match m.split_once(" なら作れます") {
        Some((head, _)) => head.rsplit_once("。")?.1,
        None => m.split_once("収まる最大は ")?.1.split(" です").next()?,
    };
    let sizes: Vec<f64> = sizes
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter_map(|s| s.parse().ok())
        .collect();
    (!sizes.is_empty()).then_some(sizes)
}

/// 体積を比べる時に許す差。円錐の面のある立体の体積は、全体の 1e-6 ほど環境で揺れる。丸めの大きさが
/// 0.005 mm 違えば、これより大きく変わる。
fn slack(p: &Part) -> f64 {
    1e-3 + 3e-6 * p.volume
}

/// 大きさ `r` で作れて、体積が `want(r)` だけ変わること。`too_large` なら断られ、案内された大きさで
/// 作れて体積も合うこと。
fn sized(
    p: &mut Part,
    (name, round, r, too_large): (&str, bool, f64, bool),
    n: usize,
    pick: impl Fn(&EdgeInfo) -> bool,
    want: impl Fn(f64) -> f64,
) {
    let name = format!("{name} {} {r}", if round { "半径" } else { "距離" });
    let made = p.run(round, r, n, &pick);
    let (v, r) = match (made, too_large) {
        (Ok((v, _)), false) => (v, r),
        (Err(m), true) => {
            let at = told(&m).unwrap_or_else(|| panic!("{name}: 案内が無い: {m}"))[0];
            assert!(at < r, "{name}: {m}");
            let made = p.run(round, at, n, &pick);
            (
                made.unwrap_or_else(|e| panic!("{name}: 案内の {at}: {e}"))
                    .0,
                at,
            )
        }
        (made, _) => panic!("{name}: {made:?}"),
    };
    let want = want(r);
    assert!((v - want).abs() < slack(p), "{name}({r}): {v} vs {want}");
}

/// 幅の違う面取り `row`(2 つの距離か、距離と角度)の [`sized`]。`want` は 2 つの幅から。
fn uneven(
    p: &mut Part,
    (name, row, too_large): (&str, Json, bool),
    pick: impl Fn(&EdgeInfo) -> bool,
    want: impl Fn(f64, f64) -> f64,
) {
    let mm = |v: &Json| v.as_str()?.split(' ').next()?.parse::<f64>().ok();
    let angle = mm(&row["angle"]);
    let data = json!({"kind": if angle.is_some() { "distance_angle" } else { "two_distances" }});
    let name = format!("{name} {row}");
    let mut sizes = vec![mm(&row["distance"]).unwrap()];
    sizes.extend(mm(&row["distance2"]));
    let mut made = p.run_as(CHAMFER, &row, data.clone(), 1, &pick);
    assert_eq!(made.is_err(), too_large, "{name}: {made:?}");
    if let Err(m) = made {
        sizes = told(&m).unwrap_or_else(|| panic!("{name}: 案内が無い: {m}"));
        let mut row = row.clone();
        for (key, v) in ["distance", "distance2"].iter().zip(&sizes) {
            row[*key] = json!(format!("{v} mm"));
        }
        made = p.run_as(CHAMFER, &row, data, 1, &pick);
    }
    let v = made
        .unwrap_or_else(|m| panic!("{name}: 案内の {sizes:?}: {m}"))
        .0;
    let d2 = angle.map_or_else(|| sizes[1], |a| sizes[0] * a.to_radians().tan());
    let want = want(sizes[0], d2);
    assert!(
        (v - want).abs() < slack(p),
        "{name}({sizes:?}): {v} vs {want}"
    );
}

/// 直角の辺を大きさ `r` にした時に削る体積。辺の長さは、両側の面から u だけ入った所で `l + s·u`。
fn slanted(round: bool, r: f64, l: f64, s: f64) -> f64 {
    l * section(round, r) + s * integral(r, |u| u * depth(round, r, u))
}

/// 底の 1 辺 28、高さ 20、上の 1 辺 `2·top` の四角すい台。
fn frustum(b: &mut DocBuilder, top: f64) -> FeatureId {
    let side = [[0.0, -14.0], [20.0, -top], [20.0, top], [0.0, 14.0]];
    let p = slab(b, SketchPlane::Zx, None, &side);
    let on: On = Some((p, Operation::Intersect));
    slab(b, SketchPlane::Yz, on, &side.map(|[z, x]| [x, z]))
}

/// 辺の両端がどちらも高さ `z` か。
fn level(e: &EdgeInfo, z: f64) -> bool {
    [e.a, e.b].iter().all(|p| (p[2] - z).abs() < 1e-6)
}

/// 両端が斜めの面で切られた辺。両端がすぼむ・広がる形、三角の面、片側ずつ別の向きに傾く形、長さ 1 の
/// 辺が両側へ大きく開く形(丸めの面を、辺の長さの何倍も延ばして隣の縁につなぐ)。
#[test]
fn an_edge_between_two_slanted_faces_is_cut_to_its_ends() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    // 下の辺(y = 0)が `l`、y が 1 進むごとに両端が合わせて `s` だけ短くなる板
    let plate = |l: f64, s: f64| {
        let w = s * 10.0;
        let points = [[0.0, 0.0], [l, 0.0], [l - w, 20.0], [w, 20.0]];
        let n = if 2.0 * w == l { 3 } else { 4 };
        Part::new(move |b| slab(b, SketchPlane::Xy, None, &points[..n]))
    };
    let front = |e: &EdgeInfo| both(e, 1, 0.0, 2, 15.0);
    for (l, s) in [
        (40.0, 1.0),
        (40.0, 2.0),
        (40.0, -1.0),
        (1.0, -2.0),
        (1.0, -4.0),
    ] {
        let mut p = plate(l, s);
        for (round, r, large) in [
            (ROUND, 8.0, false),
            (FLAT, 15.0, false),
            (ROUND, 25.0, true),
        ] {
            sized(&mut p, ("斜めの端", round, r, large), 1, front, |r| {
                -slanted(round, r, l, -s)
            });
        }
    }
    // 手前の端は y へ、向こうの端は z へ傾く
    let mut p = Part::new(|b| {
        let points = [[0.0, -10.0], [40.0, -10.0], [30.0, 10.0], [0.0, 10.0]];
        let p = slab(b, SketchPlane::Xy, None, &points);
        let cut = [[20.0, -3.0], [-20.0, 21.0], [-20.0, -9.0], [20.0, -9.0]];
        slab(b, SketchPlane::Zx, Some((p, Operation::Cut)), &cut)
    });
    for round in [ROUND, FLAT] {
        sized(
            &mut p,
            ("別の向きに傾く端", round, 6.0, false),
            1,
            |e| both(e, 1, -10.0, 2, 15.0),
            |r| -slanted(round, r, 40.0, -0.5 - 0.6),
        );
    }
    // 幅の違う面取り。三角柱を斜めに切った形で、重心は辺から幅の 1/3
    let mut p = plate(40.0, 1.0);
    for (row, large) in [
        (json!({"distance": "3 mm", "distance2": "6 mm"}), false),
        (json!({"distance": "10 mm", "angle": "30 deg"}), false),
        (json!({"distance": "40 mm", "distance2": "5 mm"}), true),
    ] {
        // 距離 1 は上の面の側
        uneven(&mut p, ("斜めの端", row, large), front, |u, v| {
            -(40.0 - u / 3.0) * u * v / 2.0
        });
    }
}

/// 深さ 5 のくぼみ・溝・段の根元と縁を、深さちょうど(5)・少し小さい(4.99)・大きい(6)大きさにする。
/// 円の縁は、作れる大きさを探すのに時間がかかるので、ちょうどだけにする。
/// ちょうどでは壁が残らず、底に食い込みも縁の上へのはみ出しも無い。
#[test]
fn a_size_as_deep_as_the_pocket_uses_up_the_wall() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    let plate = |b: &mut DocBuilder, h: f64| block(b, None, [0.0, 0.0], [44.0, 34.0], 0.0, h);
    let mut pocket = Part::new(|b| {
        let on = Some((plate(b, 15.0), Operation::Cut));
        block(b, on, [10.0, 10.0], [34.0, 24.0], 10.0, 6.0)
    });
    let mut groove = Part::new(|b| {
        let on = Some((plate(b, 15.0), Operation::Cut));
        block(b, on, [-1.0, 10.0], [45.0, 24.0], 10.0, 6.0)
    });
    let mut hole = Part::new(|b| {
        let on = Some((plate(b, 15.0), Operation::Cut));
        cylinder(b, on, [20.0, 17.0], 8.0, 10.0, 6.0)
    });
    let mut boss = Part::new(|b| {
        let on = Some((plate(b, 10.0), Operation::Join));
        cylinder(b, on, [20.0, 17.0], 8.0, 10.0, 5.0)
    });
    let foot = |e: &EdgeInfo| !e.convex && both(e, 1, 10.0, 2, 10.0);
    let rim = |e: &EdgeInfo| e.convex && both(e, 1, 10.0, 2, 15.0);
    let circle = |z: f64| move |e: &EdgeInfo| e.arc.is_some_and(|a| (a.center[2] - z).abs() < 1e-6);
    for (round, r, large) in [
        (ROUND, 4.99, false),
        (ROUND, 5.0, false),
        (ROUND, 6.0, true),
        (FLAT, 5.0, false),
        (FLAT, 6.0, true),
    ] {
        let at = |name| (name, round, r, large);
        let area = |r: f64| 44.0 * section(round, r);
        sized(&mut groove, at("溝の根元"), 1, foot, area);
        sized(&mut groove, at("溝の縁"), 1, rim, |r| -area(r));
        sized(
            &mut pocket,
            at("くぼみの底の 4 本"),
            4,
            |e| level(e, 10.0),
            |r| {
                integral(r, |u| {
                    depth(round, r, u) * (76.0 - 4.0 * depth(round, r, u))
                })
            },
        );
        if r != 5.0 {
            continue;
        }
        // 半径 8 の円の縁。`s` は、u だけ入った所の円が小さくなるか大きくなるか
        let ring = |r: f64, s: f64| {
            integral(r, |u| {
                let t = depth(round, r, u);
                PI * t * (16.0 + s * t)
            })
        };
        sized(
            &mut hole,
            at("丸いくぼみの底"),
            1,
            circle(10.0),
            |r| ring(r, -1.0),
        );
        sized(
            &mut hole,
            at("丸いくぼみの縁"),
            1,
            circle(15.0),
            |r| -ring(r, 1.0),
        );
        sized(
            &mut boss,
            at("丸いボスの根元"),
            1,
            circle(10.0),
            |r| ring(r, 1.0),
        );
    }
    // 幅の違う面取り。距離 2 が壁の側
    for (d2, large) in [(5.0, false), (7.0, true)] {
        let row = || json!({"distance": "2 mm", "distance2": format!("{d2} mm")});
        uneven(&mut groove, ("溝の根元", row(), large), foot, |u, v| {
            22.0 * u * v
        });
        uneven(&mut groove, ("溝の縁", row(), large), rim, |u, v| {
            -22.0 * u * v
        });
        let ring = |u: f64, v: f64, s: f64| PI * u * v * (8.0 + s * u / 3.0);
        uneven(
            &mut hole,
            ("丸いくぼみの底", row(), large),
            circle(10.0),
            |u, v| ring(u, v, -1.0),
        );
        uneven(
            &mut hole,
            ("丸いくぼみの縁", row(), large),
            circle(15.0),
            |u, v| -ring(u, v, 1.0),
        );
        uneven(
            &mut boss,
            ("丸いボスの根元", row(), large),
            circle(10.0),
            |u, v| ring(u, v, 1.0),
        );
    }
}

/// 半径 10 の円柱を、水平から `deg` 度傾いた平面 z = x·tan(deg) で切った立体。
fn oblique(deg: f64) -> Part {
    let k = deg.to_radians().tan();
    Part::new(move |b| {
        let p = cylinder(b, None, [0.0, 0.0], 10.0, -40.0, 80.0);
        let above = [
            [-15.0 * k, -15.0],
            [15.0 * k, 15.0],
            [90.0, 15.0],
            [90.0, -15.0],
        ];
        slab(b, SketchPlane::Zx, Some((p, Operation::Cut)), &above)
    })
}

/// [`oblique`] の縁を半径 `rho` で丸めて削る体積。丸めた形は中を転がる球の集まりなので、円柱の軸に
/// 平行な線ごとに、球が届くいちばん高い所までを残す。
fn rolled(deg: f64, rho: f64) -> f64 {
    let (k, big, small) = (deg.to_radians().tan(), 10.0, 10.0 - rho);
    let (nr, na) = (150, 120);
    let long = (1.0 + k * k).sqrt();
    let inner = big - 2.0 * rho;
    let mut sum = 0.0;
    for i in 0..nr {
        let r = inner + (big - inner) * (f64::from(i) + 0.5) / f64::from(nr);
        for j in 0..na {
            let a = PI * (f64::from(j) + 0.5) / f64::from(na);
            let (x, y) = (r * a.cos(), r * a.sin());
            // 平面に接する球の中心が円柱の内側に収まれば、平面まで残る
            if (x + rho * k / long).hypot(y) <= small {
                continue;
            }
            // 中心が角 t で円柱の面にも接する球の、この線の上の高さ
            let top = |t: f64| {
                let (cx, cy) = (small * t.cos(), small * t.sin());
                let d = rho * rho - (x - cx).powi(2) - (y - cy).powi(2);
                k * cx - rho * long + d.max(0.0).sqrt() - if d < 0.0 { 1e3 } else { 0.0 }
            };
            let reach = (rho * rho - (r - small).powi(2)).max(0.0) / (4.0 * r * small);
            let w = 2.0 * reach.sqrt().min(1.0).asin();
            let (mut lo, mut hi) = (a - w, a + w);
            for _ in 0..30 {
                let (p, q) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                if top(p) < top(q) { lo = p } else { hi = q }
            }
            sum += (k * x - top((lo + hi) / 2.0)).max(0.0) * r;
        }
    }
    2.0 * sum * (big - inner) / f64::from(nr) * PI / f64::from(na)
}

/// 斜めに切った円柱の縁(両側の面の角度が、縁に沿って変わる)。フィレットは半径がどこでも同じ。等しい
/// 距離の面取りは、切った平面の上の幅がどこでも選んだ距離に近い。距離と角度の面取りは、作れない理由と
/// 代わりの選び方を言う。
#[test]
fn the_rim_of_an_obliquely_cut_cylinder_keeps_the_size_all_round() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円筒を斜めに切った縁を列挙できない");
    }
    let rim = |e: &EdgeInfo| !e.curve.is_empty();
    for deg in [30.0_f64, 45.0] {
        let mut p = oblique(deg);
        let (v, _) = p.run(ROUND, 2.0, 1, rim).unwrap();
        let want = -rolled(deg, 2.0);
        assert!(
            (v / want - 1.0).abs() < 2e-3,
            "{deg} 度 半径: {v} vs {want}"
        );
        let m = p.run(ROUND, 12.0, 1, rim).unwrap_err();
        let at = told(&m).unwrap_or_else(|| panic!("{m}"))[0];
        p.run(ROUND, at, 1, rim).unwrap();

        let d = 1.0;
        p.run(FLAT, d, 1, rim).unwrap();
        assert!(p.notes.is_empty(), "{deg} 度: {:?}", p.notes);
        let k = deg.to_radians().tan();
        // 面取りの後の縁のうち、切った平面に載る線
        let lines = p.curves();
        let line = lines
            .iter()
            .find(|l| l.iter().all(|q| (q[2] - k * q[0]).abs() < 1e-3))
            .expect("平面の上の縁");
        for q in line {
            // 元の縁までの、平面の上の距離
            let width = (0..3600)
                .map(|i| {
                    let t = f64::from(i) * PI / 1800.0;
                    let (x, y) = (10.0 * t.cos() - q[0], 10.0 * t.sin() - q[1]);
                    (x * x * (1.0 + k * k) + y * y).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            assert!((width / d - 1.0).abs() < 0.1, "{deg} 度 {q:?}: 幅 {width}");
        }
        let row = json!({"distance": "1 mm", "angle": "30 deg"});
        let m = p.run_as(CHAMFER, &row, json!({"kind": "distance_angle"}), 1, rim);
        let m = m.unwrap_err();
        assert!(m.contains("曲がった辺") && m.contains("等しい距離"), "{m}");
    }
}

/// 60 度に切った円柱の縁は、大きさによって形状カーネルが面取りの幅をそろえて作れない。その時は、面取りの
/// 面の幅を一定にして作り、幅が場所で変わることを注意で言う。
#[test]
fn the_rim_of_a_steeply_cut_cylinder_is_made_and_tells_that_the_width_varies() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円筒を斜めに切った縁を列挙できない");
    }
    let rim = |e: &EdgeInfo| !e.curve.is_empty();
    let mut p = oblique(60.0);
    p.run(FLAT, 1.3, 1, rim).unwrap();
    assert!(p.notes.is_empty(), "{:?}", p.notes);
    let (v, _) = p.run(FLAT, 1.0, 1, rim).unwrap();
    assert!(
        matches!(&p.notes[..], [n] if n.contains("幅が場所によって約 0.")),
        "{:?}",
        p.notes
    );
    // 面取りの面の幅 w を一定にした三角形を、縁(長半径 20、短半径 10 の楕円)に沿って足す。三角形の重心は
    // 縁の曲がりの内側にあるので、その分だけ短い道を通る
    let c = 60.0_f64.to_radians().cos();
    let steps = || (0..360).map(|i| f64::from(i) * PI / 180.0);
    // 両面の法線の間の角
    let phi = |a: f64| (-(1.0 - c * c).sqrt() * a.cos()).acos();
    let w = steps().map(|a| 2.0 * (phi(a) / 2.0).cos()).sum::<f64>() / 360.0;
    let want = steps()
        .map(|a| {
            let (f, speed) = (phi(a), (20.0 * a.sin()).hypot(10.0 * a.cos()));
            let bend = 200.0 / speed.powi(3);
            let side = w / 2.0 / (f / 2.0).cos();
            let inward = side * (1.0 - f.cos()) / 3.0;
            w * w * (f / 2.0).tan() / 4.0 * (1.0 - bend * inward) * speed * PI / 180.0
        })
        .sum::<f64>();
    assert!((v / -want - 1.0).abs() < 0.05, "{v} vs -{want}");
}

/// 先に付けた距離 2 の面取りと出会う縁を、ほぼ同じ大きさ(1.99・2・2.01)にする。面取りで終わる 1 本は、
/// 2 を越えると形状カーネルが作れず、作れる大きさを案内する。面取りの辺も一緒に選べば作れる。
#[test]
fn an_edge_meeting_a_chamfer_of_almost_the_same_size() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    let c = 2.0;
    let cut = |u: f64| (c - u).max(0.0);
    let bevel = move |b: &mut DocBuilder, pair: fn(u64) -> [String; 2]| {
        let p = block(b, None, [0.0, 0.0], [20.0, 20.0], 0.0, 10.0);
        let data = json!({"target": p.0, "edges": [pair(p.0)], "distance": "2 mm"});
        b.feature(CHAMFER, "先の面取り", data)
    };
    // 手前の右の縦の辺を面取りした箱と、上の手前の縁を面取りした箱
    let mut post = Part::new(|b| bevel(b, |p| [5, 6].map(|i| format!("f{p}:side:e{i}"))));
    let mut front = Part::new(|b| bevel(b, |p| [format!("f{p}:end"), format!("f{p}:side:e5")]));
    for (r, large) in [(1.99, false), (2.0, false), (2.01, true)] {
        for round in [ROUND, FLAT] {
            let at = |name| (name, round, r, large);
            let edge = |l: f64| move |r: f64| -integral(r, |u| depth(round, r, u) * (l - cut(u)));
            sized(
                &mut post,
                at("縦の面取りで終わる縁"),
                1,
                |e| both(e, 1, 0.0, 2, 10.0),
                edge(20.0),
            );
            let side = |e: &EdgeInfo| both(e, 0, 20.0, 1, 0.0);
            sized(
                &mut front,
                at("上の面取りで終わる縦の辺"),
                1,
                side,
                edge(10.0),
            );

            // 角を曲がって続く縁は、u だけ入った所の輪郭の長さ・角の数で決まる
            let turn = (PI / 8.0).tan();
            let at = |name| (name, round, r, false);
            sized(
                &mut post,
                at("面取りのまわりの 5 本"),
                5,
                |e| level(e, 10.0),
                |r| {
                    integral(r, |u| {
                        let t = depth(round, r, u);
                        -t * (76.0 + 8_f64.sqrt()) + t * t * (3.0 + 2.0 * turn)
                    })
                },
            );
            let right = |e: &EdgeInfo| {
                let x = [e.a, e.b].iter().all(|p| (p[0] - 20.0).abs() < 1e-6);
                x && (touches(e, [20.0, 0.0, 8.0]) || touches(e, [20.0, 2.0, 10.0]))
            };
            sized(
                &mut front,
                at("面取りの右の端の 3 本"),
                3,
                right,
                |r| {
                    integral(r, |u| {
                        let t = depth(round, r, u);
                        -t * (26.0 + 8_f64.sqrt()) + t * t * 2.0 * turn
                    })
                },
            );
        }
    }
}

/// 傾いた側面のある形の大きな丸め。斜面と上下の面の間の縁と、四角すい台の斜めの辺 1 本・4 本。四角すい台の
/// 側面は上へすぼむので、面の幅に収まる大きさでも作れないことがある。その時も、作れる大きさを案内する。
#[test]
fn a_large_size_beside_a_slanted_side_is_made_or_tells_one_that_works() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    // 両面の法線の間の角 φ の辺 1 mm あたりに削る断面積
    let area = |round: bool, r: f64, phi: f64| {
        if round {
            r * r * ((phi / 2.0).tan() - phi / 2.0)
        } else {
            r * r / 2.0 * phi.sin()
        }
    };
    // 底 40、高さ 20、上 20 の台形の柱(長さ 30)。上の縁は開いた角、下の縁は鋭い角
    let mut p = Part::new(|b| {
        let side = [[0.0, 0.0], [20.0, 10.0], [20.0, 30.0], [0.0, 40.0]];
        slab(b, SketchPlane::Zx, None, &side)
    });
    let lean = 0.5_f64.atan();
    for (x, z, phi, width) in [
        (10.0, 20.0, PI / 2.0 - lean, 20.0),
        (0.0, 0.0, PI / 2.0 + lean, 500_f64.sqrt()),
    ] {
        for round in [ROUND, FLAT] {
            let most = if round {
                width / (phi / 2.0).tan()
            } else {
                width
            };
            for (part, large) in [(0.97, false), (1.1, true)] {
                sized(
                    &mut p,
                    (
                        "斜面の縁",
                        round,
                        (part * most * 100.0).round() / 100.0,
                        large,
                    ),
                    1,
                    |e| both(e, 0, x, 2, z),
                    |r| -30.0 * area(round, r, phi),
                );
            }
        }
    }
    let slope = |e: &EdgeInfo| (e.a[2] - e.b[2]).abs() > 1.0;
    let first = |e: &EdgeInfo| slope(e) && e.a[0] > 0.0 && e.a[1] > 0.0;
    for top in [10.0_f64, 5.0] {
        let mut p = Part::new(|b| frustum(b, top));
        let run = 14.0 - top;
        let length = (2.0 * run * run + 400.0).sqrt();
        let phi = (run * run / (run * run + 400.0)).acos();
        for round in [ROUND, FLAT] {
            for (r, large) in [(0.8 * top, false), (3.0 * top, true)] {
                let at = ("四角すい台", round, r, large);
                let one = |r: f64| -length * area(round, r, phi);
                sized(&mut p, at, 1, first, one);
                sized(&mut p, at, 4, slope, |r| 4.0 * one(r));
            }
        }
    }
}

/// 1 つの行で選んだ辺の、収まる大きさが違う時は、どの辺にも収まる大きさを案内する。弦の長さで決める行には、
/// 半径でなく弦の長さを案内する(鋭くない角では半径の方が大きく、そのまま入れるとまた断られる)。
#[test]
fn the_told_size_fits_every_edge_of_the_row_in_its_own_kind() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    // 高さ 10 と 5 の段の、手前の縁 2 本(高い方を先に作る)
    let mut p = Part::new(|b| {
        let p = block(b, None, [10.0, 0.0], [20.0, 20.0], 0.0, 10.0);
        let on = Some((p, Operation::Join));
        block(b, on, [0.0, 0.0], [10.0, 20.0], 0.0, 5.0)
    });
    for round in [ROUND, FLAT] {
        sized(
            &mut p,
            ("段の縁 2 本", round, 12.0, true),
            2,
            |e| both(e, 1, 0.0, 2, 5.0) || both(e, 1, 0.0, 2, 10.0),
            |r| -20.0 * section(round, r),
        );
    }
    // 上の幅 2 の台形の柱。上の縁の法線の間の角は約 46 度
    let mut p = Part::new(|b| {
        let side = [[0.0, 0.0], [20.0, 19.0], [20.0, 21.0], [0.0, 40.0]];
        slab(b, SketchPlane::Zx, None, &side)
    });
    let mut run = |c: f64| {
        let row = json!({"kind": "chord", "radius": format!("{c} mm")});
        p.run_as(FILLET, &row, json!({}), 1, |e| both(e, 0, 19.0, 2, 20.0))
    };
    let m = run(10.0).unwrap_err();
    let c = told(&m).unwrap_or_else(|| panic!("{m}"))[0];
    assert!(m.contains("弦の長さ 10 mm"), "{m}");
    let half = (PI / 2.0 - (19.0_f64 / 20.0).atan()) / 2.0;
    let r = c / (2.0 * half.sin());
    let want = -30.0 * r * r * (half.tan() - half);
    let v = run(c).unwrap_or_else(|e| panic!("案内の {c}: {e}")).0;
    assert!((v - want).abs() < 1e-3, "{v} vs {want}");
}
