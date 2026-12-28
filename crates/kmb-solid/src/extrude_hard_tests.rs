//! 押し出しの「対象まで」と結合・切り取りが、難しい相手でも正しい形になるか、理由つきで止まること。
//! 確かめること:
//! - 曲がった辺の丸めで終わる面までの押し出し
//! - 相手の面にちょうど揃った壁(縁の外へ張り出す・相手より高い・段の壁に揃う)
//! - 円すいの継ぎ目に 0.00001 mm だけかかる切り欠き
//! - ほぼ一周の円弧を含む輪郭
//!
//! どれも、寸法から手で求めた体積と比べる。

use super::edge_hard_tests::{block, cylinder, extrude, integral};
use super::swept_hard_tests::{Table, Want, lines};
use super::tests::TestKernel;
use super::*;
use Want::{Either, Volume};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::f64::consts::PI;

/// 確かめること: 上の縁を丸めた円柱(半径 10・高さ 20・丸め 2)の上の面まで、丸めを横切る帯を
/// 押し出すと、結合も切り取りも丸めの形のとおりになる。
#[test]
fn extruding_to_a_face_that_ends_in_a_round_follows_the_round() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は丸めに対応していない");
    }
    // 高さ z での円の半径と、その円の x が 0 以上で |y| が w 以下の部分の面積
    let radius = |z: f64| match z - 18.0 {
        up if up < 0.0 => 10.0,
        up => 8.0 + (4.0 - up * up).max(0.0).sqrt(),
    };
    let strip = |r: f64, w: f64| w * (r * r - w * w).sqrt() + r * r * (w / r).asin();
    let post = PI * integral(20.0, |z| radius(z).powi(2));
    let mut t = Table::default();
    for w in [7.5, 5.0] {
        let common = integral(20.0, |z| strip(radius(z), w));
        let outline = [[0.0, -w], [30.0, -w], [30.0, w], [0.0, w]];
        for (op, want) in [
            (Operation::Join, post + 30.0 * 2.0 * w * 20.0 - common),
            (Operation::Cut, post - common),
        ] {
            t.body(&k, &format!("{op:?} 幅 {w}"), Volume(want), &|b| {
                let c = cylinder(b, None, [0.0; 2], 10.0, 0.0, 20.0);
                let top = format!("f{}:end", c.0);
                let rounded = b.feature(
                    FILLET,
                    "丸め",
                    json!({"target": c.0, "edges": [[top, format!("f{}:side:e2", c.0)]], "radius": "2 mm"}),
                );
                let s = lines(b, SketchPlane::Xy, 0.0, &outline, true);
                b.feature(
                    EXTRUDE,
                    "上の面まで",
                    Extrude {
                        profile: Some(s),
                        distance: "1 mm".into(),
                        extent: Extent::ToFace,
                        to_face: Some(ToFace {
                            feature: rounded,
                            face: top,
                            vertex: None,
                            datum: false,
                        }),
                        operation: op,
                        target: Some(rounded),
                        ..Default::default()
                    },
                )
            });
        }
    }
    t.done();
}

/// 確かめること: 相手の面に揃った壁は、寸法どおりの形になる。揃った面を道具だけ少しはみ出させて
/// カーネルの失敗を避けているので、はみ出した分が形に残ったり、余分に削ったりしないこと。
#[test]
fn walls_flush_with_the_target_keep_their_exact_size() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は縁の外へ張り出して同じ平面で接するブーリアンに失敗する");
    }
    let mut t = Table::default();
    // 30 × 20 × 10 の板に、(角・角・高さ・厚み)の箱
    let plate = 6000.0;
    for (name, p, q, z, h, op, want) in [
        (
            "側面に付けた高い壁",
            [30.0, 0.0],
            [32.0, 20.0],
            0.0,
            15.0,
            Operation::Join,
            plate + 600.0,
        ),
        (
            "側面に付けた長い壁",
            [30.0, -5.0],
            [32.0, 25.0],
            0.0,
            10.0,
            Operation::Join,
            plate + 600.0,
        ),
        (
            "上の面から張り出す箱",
            [20.0, 5.0],
            [35.0, 15.0],
            10.0,
            5.0,
            Operation::Join,
            plate + 750.0,
        ),
        (
            "縁に揃えて載せた壁",
            [0.0, 0.0],
            [30.0, 2.0],
            10.0,
            10.0,
            Operation::Join,
            plate + 600.0,
        ),
        (
            "縁に揃えた切り欠き",
            [0.0, 0.0],
            [30.0, 2.0],
            5.0,
            5.0,
            Operation::Cut,
            plate - 300.0,
        ),
        (
            "角に揃えた切り欠き",
            [0.0, 0.0],
            [2.0, 2.0],
            0.0,
            10.0,
            Operation::Cut,
            plate - 40.0,
        ),
    ] {
        t.body(&k, name, Volume(want), &|b| {
            let base = block(b, None, [0.0, 0.0], [30.0, 20.0], 0.0, 10.0);
            block(b, Some((base, op)), p, q, z, h)
        });
    }
    // L 字の段(断面積 400、厚さ 10)。段の壁か段の面に揃えて、その先に材料がある所を切り取る
    let step = [
        [0.0, 0.0],
        [30.0, 0.0],
        [30.0, 10.0],
        [10.0, 10.0],
        [10.0, 20.0],
        [0.0, 20.0],
    ];
    for (name, plane, p, q, want) in [
        (
            "段の壁に揃えた切り取り",
            SketchPlane::Xy,
            [5.0, 5.0],
            [10.0, 20.0],
            4000.0 - 750.0,
        ),
        (
            "段の面に揃えた切り取り",
            SketchPlane::Zx,
            [5.0, 0.0],
            [15.0, 10.0],
            4000.0 - 1000.0,
        ),
    ] {
        t.body(&k, name, Volume(want), &|b| {
            let s = lines(b, plane.clone(), 0.0, &step, true);
            let base = extrude(b, None, s, 0.0, 10.0);
            block(b, Some((base, Operation::Cut)), p, q, 0.0, 10.0)
        });
    }
    t.done();
}

/// 確かめること: 円すい台の継ぎ目(輪郭を回し始めた所)に 0.00001 mm だけかかる・届かない切り欠きは、
/// 寸法どおりの体積になるか、直し方の分かる理由で止まる。
#[test]
fn a_notch_just_over_the_seam_of_a_cone_is_exact_or_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は円すいを切った体積が 0.5% ほど小さく出る");
    }
    // 高さ z での半径が 10 - z/2 の円すい台(高さ 12)に、x が 5 以上・z が 3〜6 の切り欠き
    let whole = PI * 12.0 * (100.0 + 40.0 + 16.0) / 3.0;
    let notch = whole
        - integral(3.0, |z| {
            let r = 10.0 - (3.0 + z) / 2.0;
            (3.0 * (r * r - 9.0f64).sqrt() + r * r * (3.0 / r).asin()) / 2.0 - 15.0
        });
    let d = 1e-5;
    let mut t = Table::default();
    for (y0, y1) in [(-d, 3.0), (d, 3.0), (-3.0, d), (-3.0, -d)] {
        t.body(
            &k,
            &format!("切り欠き y {y0}〜{y1}"),
            Either(notch, "ほぼ接している所"),
            &|b| {
                let outline = [[0.0, 0.0], [12.0, 0.0], [12.0, 4.0], [0.0, 10.0]];
                let s = lines(b, SketchPlane::Zx, 0.0, &outline, true);
                let cone = b.feature(
                    REVOLVE,
                    "円すい",
                    Revolve {
                        profile: Some(s),
                        axis: Axis::SketchX,
                        angle: "360 deg".into(),
                        ..Default::default()
                    },
                );
                block(
                    b,
                    Some((cone, Operation::Cut)),
                    [5.0, y0],
                    [20.0, y1],
                    3.0,
                    3.0,
                )
            },
        );
    }
    t.done();
}

/// 確かめること: ほぼ一周の円弧と短い線で閉じた輪郭、細い切れ目のある輪は、切れ目が 0.01 mm なら
/// 作る・切り取る・結合するのどれも寸法どおり。0.001 mm では、寸法どおりか、切れ目の幅を言って止まる。
#[test]
fn an_almost_full_arc_is_exact_or_tells_the_gap() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は細い切れ目のある輪郭の計算が終わらない");
    }
    let mut t = Table::default();
    let r = 10.0f64;
    for gap in [0.01, 0.001] {
        let half = (gap / 2.0 / r).asin();
        let sweep = 2.0 * (PI - half);
        for ring in [false, true] {
            let area = if ring {
                (r * r - 25.0) / 2.0 * sweep
            } else {
                r * r / 2.0 * (sweep + (2.0 * half).sin())
            };
            let outline = |b: &mut DocBuilder| {
                let mut s = SketchBuilder::new(SketchPlane::Xy);
                let o = s.fixed_point(0.0, 0.0);
                let arc = |s: &mut SketchBuilder, r: f64| {
                    let p = s.fixed_point(r * half.cos(), r * half.sin());
                    let q = s.fixed_point(r * half.cos(), -r * half.sin());
                    s.arc(o, p, q);
                    (p, q)
                };
                let (p, q) = arc(&mut s, r);
                if ring {
                    let (p2, q2) = arc(&mut s, 5.0);
                    s.line(p, p2);
                    s.line(q, q2);
                } else {
                    s.line(q, p);
                }
                b.feature(kmb_sketch::SKETCH, "ほぼ一周", s.build())
            };
            for (op, z, base) in [
                (None, 0.0, 0.0),
                (Some(Operation::Cut), 5.0, 9000.0),
                (Some(Operation::Join), 10.0, 9000.0),
            ] {
                let sign = if op == Some(Operation::Cut) {
                    -1.0
                } else {
                    1.0
                };
                let want = base + sign * area * 5.0;
                let want = if gap < 0.01 {
                    Either(want, "しか離れていない所があります")
                } else {
                    Volume(want)
                };
                t.body(
                    &k,
                    &format!("切れ目 {gap} 輪 {ring} {op:?}"),
                    want,
                    &|b| {
                        let on =
                            op.map(|op| (block(b, None, [-15.0; 2], [15.0; 2], 0.0, 10.0), op));
                        let s = outline(b);
                        extrude(b, on, s, z, 5.0)
                    },
                );
            }
        }
    }
    t.done();
}
