//! 難しい所にある辺のフィレットと面取りが、黙って違う形を返さないこと: 短い切り欠き・穴の縁に 1 点で
//! 触れる辺・細い丸めで終わる辺・離れた 2 本・段の角。どれも、できた形の体積を寸法から求めた値と
//! 比べるか、理由と作れる大きさつきで止まることを確かめる。案内された大きさは、その大きさで作り直し、
//! 体積も合うことまで見る。

use super::shell_wall_tests::{faces_of, insert, outcome};
use super::tests::TestKernel;
use super::*;
use kmb_core::kernel as k;
use kmb_core::{FaceInfo, FeatureId};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::f64::consts::PI;

/// 前からある立体へ足すか、そこから引くか(新しい立体なら `None`)。
pub(super) type On = Option<(FeatureId, Operation)>;

pub(super) fn extrude(b: &mut DocBuilder, on: On, sketch: FeatureId, z: f64, h: f64) -> FeatureId {
    let (target, operation) = on.map_or((None, Operation::New), |(t, o)| (Some(t), o));
    b.feature(
        EXTRUDE,
        "押し出し",
        Extrude {
            profile: Some(sketch),
            distance: format!("{h} mm"),
            start: Start::Offset,
            start_offset: Some(format!("{z} mm")),
            operation,
            target,
            ..Default::default()
        },
    )
}

/// XY の長方形(角 `p` から `q`)を、高さ `z` から `h` だけ押し出す。
pub(super) fn block(
    b: &mut DocBuilder,
    on: On,
    p: [f64; 2],
    q: [f64; 2],
    z: f64,
    h: f64,
) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let c = [p, [q[0], p[1]], q, [p[0], q[1]]].map(|c| s.fixed_point(c[0], c[1]));
    for i in 0..4 {
        s.line(c[i], c[(i + 1) % 4]);
    }
    let sketch = b.feature(kmb_sketch::SKETCH, "長方形", s.build());
    extrude(b, on, sketch, z, h)
}

/// 中心 `c`・半径 `r` の円を、高さ `z` から `h` だけ押し出す。
pub(super) fn cylinder(
    b: &mut DocBuilder,
    on: On,
    c: [f64; 2],
    r: f64,
    z: f64,
    h: f64,
) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(c[0], c[1]);
    s.circle(o, &format!("{} mm", 2.0 * r), r);
    let sketch = b.feature(kmb_sketch::SKETCH, "円", s.build());
    extrude(b, on, sketch, z, h)
}

/// 平らな面の選び方(外向きの法線と、面を含む平面の上の点)。
pub(super) type Plane = ([f64; 3], [f64; 3]);
const NX: [f64; 3] = [-1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const NZ: [f64; 3] = [0.0, 0.0, -1.0];
/// 前の面(y = 0)
const FRONT: Plane = ([0.0, -1.0, 0.0], [0.0; 3]);
/// 高さ `z` の上向きの面
const fn top(z: f64) -> Plane {
    ([0.0, 0.0, 1.0], [0.0, 0.0, z])
}

/// 2 つの平面の間の辺の参照(切り欠きで分かれた面は、それぞれ 1 本)。
pub(super) fn edges_of(
    faces: &[FaceInfo],
    id: FeatureId,
    pair: [Plane; 2],
) -> Vec<serde_json::Value> {
    let on = |(n, p): Plane| {
        faces
            .iter()
            .filter(move |f| {
                f.planar.is_some_and(|q| {
                    k::dot(q.normal, n) > 1.0 - 1e-9 && k::dot(k::sub(p, q.point), n).abs() < 1e-6
                })
            })
            .map(|f| f.name.clone())
            .collect::<Vec<_>>()
    };
    let (a, b) = (on(pair[0]), on(pair[1]));
    assert!(!a.is_empty() && !b.is_empty(), "{pair:?} の面が無い");
    a.iter()
        .flat_map(|x| b.iter().map(move |y| [x, y]))
        .map(|f| json!({"kind": "edge", "feature": id.0, "faces": f}))
        .collect()
}

/// 丸め(`round`)か面取りの、辺の片側の面を `u` だけ入った所での深さ(大きさ `r`、直角の辺)。
pub(super) fn depth(round: bool, r: f64, u: f64) -> f64 {
    match (u < r, round) {
        (false, _) => 0.0,
        (true, true) => r - (r * r - (r - u).powi(2)).sqrt(),
        (true, false) => r - u,
    }
}

/// 辺 1 mm あたりに削る(足す)断面積。
fn section(round: bool, r: f64) -> f64 {
    if round {
        (1.0 - PI / 4.0) * r * r
    } else {
        r * r / 2.0
    }
}

/// 0 から `r` までの積分(中点則)。
pub(super) fn integral(r: f64, f: impl Fn(f64) -> f64) -> f64 {
    let n = 20_000;
    let h = r / f64::from(n);
    (0..n).map(|i| f((f64::from(i) + 0.5) * h)).sum::<f64>() * h
}

/// 立体 `build` の辺 `pairs` を、大きさ `r` のフィレットと面取りの両方で確かめる。`change(round, r)` は
/// 体積の変わる量。`refusable` なら止まってもよいが、案内された大きさで作れて体積も合うこと。
fn check(
    name: &str,
    build: &dyn Fn(&mut DocBuilder) -> FeatureId,
    pairs: &[[Plane; 2]],
    r: f64,
    refusable: bool,
    change: &dyn Fn(bool, f64) -> f64,
) {
    let k = TestKernel::new();
    for round in [true, false] {
        let (kind, key) = if round {
            (FILLET, "radius")
        } else {
            (CHAMFER, "distance")
        };
        // 体積の変わった量か、止まった理由
        let run = |r: f64| {
            let mut b = DocBuilder::new();
            let id = build(&mut b);
            let mut doc = b.finish(name);
            let before = outcome(&mut doc, id, &k).unwrap();
            let faces = faces_of(&mut doc, id, &k);
            let edges: Vec<_> = pairs
                .iter()
                .flat_map(|p| edges_of(&faces, id, *p))
                .collect();
            let f = insert(
                &mut doc,
                kind,
                json!({
                    "target": id.0,
                    "rows": [{"edges": edges, key: format!("{r} mm")}],
                    "chain": false,
                    "method": "blend",
                }),
            );
            outcome(&mut doc, f, &k).map(|v| v - before)
        };
        let good = |v: f64, r: f64| {
            let want = change(round, r);
            assert!(
                (v - want).abs() < 1e-3,
                "{name} {key}={r}: 体積の変わり {v} vs {want}"
            );
        };
        match run(r) {
            Ok(v) => good(v, r),
            Err(m) => {
                assert!(refusable, "{name} {key}={r}: {m}");
                // 「… なら作れます」か「収まる最大は … です」の値
                let at = m
                    .split(" mm なら作れます")
                    .next()
                    .filter(|h| *h != m)
                    .or_else(|| {
                        m.split("収まる最大は ")
                            .nth(1)
                            .and_then(|t| t.split(" mm").next())
                    })
                    .and_then(|h| h.rsplit(' ').next())
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or_else(|| panic!("{name} {key}={r}: 作れる大きさが無い: {m}"));
                assert!(at > 0.0 && at < r, "{name} {key}={r}: {m}");
                let v = run(at).unwrap_or_else(|e| panic!("{name}: 案内の {at}: {e}"));
                good(v, at);
            }
        }
    }
}

/// 40×20×10 の板の上の前の縁に、短い切り欠き(幅・奥・上からの深さ)を入れて、分かれた 2 本を
/// 大きさ 2 で丸める・面取りする。切り欠きが大きさより奥にも深くもある時は、切り欠きの幅を除いた
/// 長さの分だけ削れる。浅い時は止まり、切り欠きの深さまでの大きさを案内する。
#[test]
fn an_edge_with_a_short_notch_is_rounded_or_tells_the_size_that_works() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    for ([w, d, deep], refusable) in [
        ([4.0, 3.0, 10.0], false),
        ([0.2, 3.0, 3.0], false),
        ([4.0, 3.0, 1.0], true),
        ([0.2, 1.0, 3.0], true),
    ] {
        check(
            &format!("切り欠き 幅{w} 奥{d} 深さ{deep}"),
            &|b| {
                let p = block(b, None, [0.0, 0.0], [40.0, 20.0], 0.0, 10.0);
                let cut = Some((p, Operation::Cut));
                let (x0, x1) = (20.0 - w / 2.0, 20.0 + w / 2.0);
                block(b, cut, [x0, -1.0], [x1, d], 10.0 - deep, deep + 1.0)
            },
            &[[top(10.0), FRONT]],
            2.0,
            refusable,
            &|round, r| -(40.0 - w) * section(round, r),
        );
    }
}

/// 箱の縦の辺を先に細く(0.3)丸め、そこで終わる上の前の縁を大きさ 2 で丸める・面取りする。細い丸めの
/// 中には収まらないので止まり、0.3 より小さい大きさを案内する。その大きさでは丸めの端まで通る。
#[test]
fn an_edge_ending_at_a_thin_round_tells_the_size_that_works() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    let r0 = 0.3;
    check(
        "細い丸めで終わる辺",
        &|b| {
            let p = block(b, None, [0.0, 0.0], [20.0, 20.0], 0.0, 10.0);
            let faces = [5, 6].map(|i| format!("f{}:side:e{i}", p.0));
            b.feature(
                FILLET,
                "細い丸め",
                json!({"target": p.0, "edges": [faces], "radius": format!("{r0} mm")}),
            )
        },
        &[[top(10.0), FRONT]],
        2.0,
        true,
        // 前の面から u 入った所では、細い丸めの円までの長さ
        &|round, r| {
            -integral(r, |u| {
                let end = 20.0 - r0 + (r0 * r0 - (r0 - u).max(0.0).powi(2)).sqrt();
                depth(round, r, u) * end
            })
        },
    );
}

/// 40×20×10 の箱の、面を共有しない 2 本(上の前・下の後)と、上の面を共有する 2 本(前・後)を
/// 1 つの機能で丸める・面取りする。収まらない大きさ(12)は、収まる最大を案内して止まる。
#[test]
fn two_edges_apart_are_rounded_in_one_feature() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    let back: Plane = (Y, [0.0, 20.0, 0.0]);
    let cube = |b: &mut DocBuilder| block(b, None, [0.0, 0.0], [40.0, 20.0], 0.0, 10.0);
    for other in [[(NZ, [0.0; 3]), back], [top(10.0), back]] {
        for r in [6.0, 12.0] {
            check(
                "離れた 2 本",
                &cube,
                &[[top(10.0), FRONT], other],
                r,
                r > 10.0,
                &|round, r| -80.0 * section(round, r),
            );
        }
    }
}

/// 高さ 5 と 10 の段(20×20、段の壁は x = 10)。
fn step(b: &mut DocBuilder) -> FeatureId {
    let p = block(b, None, [0.0, 0.0], [20.0, 20.0], 0.0, 5.0);
    let on = Some((p, Operation::Join));
    block(b, on, [10.0, 0.0], [20.0, 20.0], 5.0, 5.0)
}
const LOW: [Plane; 2] = [top(5.0), FRONT];
const HIGH: [Plane; 2] = [top(10.0), FRONT];
const WALL: Plane = (NX, [10.0, 0.0, 0.0]);

/// 段の角に集まる辺(低い縁・高い縁・段の壁の縦の縁・段の根元)を、1 本ずつと組で丸める・面取りする。
/// 低い縁だけなら段の壁の所で止まり、壁の下へは削り込まない。
#[test]
fn edges_meeting_at_a_step_stop_at_the_wall() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    let r = 2.0;
    // 組み合わせと、足し引きする長さ
    let cases: [(&[[Plane; 2]], f64); 5] = [
        (&[LOW], -10.0),
        (&[HIGH], -10.0),
        (&[[WALL, FRONT]], -5.0),
        (&[LOW, HIGH], -20.0),
        (&[[WALL, top(5.0)]], 20.0),
    ];
    for (pairs, length) in cases {
        check("段", &step, pairs, r, false, &|round, r| {
            length * section(round, r)
        });
    }
}

/// 段の角の辺を、両側で幅の違う面取り(2 つの距離)にする。選んだ辺だけを端から端まで削り、
/// 選んでいない隣の辺の下(段の壁の下・低い面の先)へ斜めに削り込まない。
#[test]
fn an_uneven_chamfer_at_a_step_stops_at_the_wall() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はこの段の角の柱のブーリアンを確かめていない");
    }
    // 低い縁・段の壁の縦の縁・その両方。両方なら、へこんだ角で 2 本の柱が二等分の面まで延びて出会う
    let both = 1.0 * 1.0 * 2.0 / 3.0;
    for (pairs, want) in [
        (vec![LOW], -10.0),
        (vec![[WALL, FRONT]], -5.0),
        (vec![LOW, [WALL, FRONT]], -15.0 - both),
    ] {
        let mut b = DocBuilder::new();
        let id = step(&mut b);
        let mut doc = b.finish("段");
        let before = outcome(&mut doc, id, &k).unwrap();
        let faces = faces_of(&mut doc, id, &k);
        let edges: Vec<_> = pairs
            .iter()
            .flat_map(|p| edges_of(&faces, id, *p))
            .collect();
        let f = insert(
            &mut doc,
            CHAMFER,
            json!({
                "target": id.0,
                "kind": "two_distances",
                "rows": [{"edges": edges, "distance": "2 mm", "distance2": "1 mm"}],
                "chain": false,
                "method": "blend",
            }),
        );
        let v = outcome(&mut doc, f, &k).unwrap() - before;
        assert!((v - want).abs() < 0.03, "{pairs:?}: {v} vs {want}");
    }
}

/// 板(厚さ 10)に立つ壁の根元の辺に、縁が 1 点で触れる丸い穴(半径 3)がある。
/// - 触れた穴は面の幅を狭めない。2 つの距離の面取りは、穴の上を埋めずに作れる
/// - フィレットは形状カーネルが作れない。使えない「収まる最大」を案内せず、触れていることを伝える
#[test]
fn a_hole_touching_the_edge_at_one_point_does_not_limit_the_size() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は丸めの柱と穴の円柱のブーリアンが閉じた殻にならない");
    }
    // 根元の辺に機能 `kind`(欄は `row` と `data`)を付けた時の、体積の変わった量か止まった理由
    let run = |kind: &str, mut row: serde_json::Value, mut data: serde_json::Value| {
        let mut b = DocBuilder::new();
        let p = block(&mut b, None, [0.0, 0.0], [40.0, 20.0], 0.0, 10.0);
        let on = Some((p, Operation::Join));
        let p = block(&mut b, on, [0.0, 10.0], [40.0, 20.0], 10.0, 10.0);
        let on = Some((p, Operation::Cut));
        let id = cylinder(&mut b, on, [20.0, 7.0], 3.0, -1.0, 11.0);
        let mut doc = b.finish("穴の縁に触れる根元");
        let before = outcome(&mut doc, id, &k).unwrap();
        let wall: Plane = ([0.0, -1.0, 0.0], [0.0, 10.0, 0.0]);
        let faces = faces_of(&mut doc, id, &k);
        row["edges"] = json!(edges_of(&faces, id, [top(10.0), wall]));
        data["target"] = json!(id.0);
        data["rows"] = json!([row]);
        data["chain"] = json!(false);
        let f = insert(&mut doc, kind, data);
        outcome(&mut doc, f, &k).map(|v| v - before)
    };
    // 壁から u の所の高さ 2(1 − u) から、穴の弦の長さを除く
    let want = integral(1.0, |u| {
        2.0 * (1.0 - u) * (40.0 - 2.0 * (6.0 * u - u * u).sqrt())
    });
    let v = run(
        CHAMFER,
        json!({"distance": "1 mm", "distance2": "2 mm"}),
        json!({"kind": "two_distances"}),
    )
    .unwrap();
    assert!((v - want).abs() < 0.1, "{v} vs {want}");
    if let Err(m) = run(
        FILLET,
        json!({"radius": "1 mm"}),
        json!({"method": "blend"}),
    ) {
        assert!(!m.contains("収まる最大") && m.contains("触れて"), "{m}");
    }
}
