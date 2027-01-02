//! 台・丸めのある箱・ドームのシェルの壁が打った厚さどおりになるか、理由つきで止まること。
//! 黙って違う形を返さず、形状カーネルごと落ちないことも確かめる。

use super::edge_hard_tests::{block, cylinder, integral};
use super::kept_shape_tests::segment;
use super::shell_wall_tests::{faces_of, insert, outcome, plane_face, shell_of};
use super::tests::{TestKernel, close};
use super::*;
use kmb_core::{FeatureId, Ref};
use kmb_samples::sample::DocBuilder;
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::f64::consts::PI;

/// 壁の厚さ
const T: f64 = 2.0;

/// 立体を厚さ 2 のシェルにする。`open` なら下の面(z = 0)を開け、でなければボディを選んで中に閉じた
/// 空洞を作る。`void(z)` は、高さ `z` から上の空所の体積(下を開けると 0 から、閉じると 2 から)。
/// `loose` でない形は、必ず計算どおりにできること。`loose` なら、止まるか、空所のへこんだ角が丸くなって
/// 空所がその体積だけ広がってもよい。
fn check(
    name: &str,
    k: &TestKernel,
    build: &dyn Fn(&mut DocBuilder) -> FeatureId,
    open: bool,
    loose: Option<f64>,
    void: &dyn Fn(f64) -> f64,
) {
    let mut b = DocBuilder::new();
    let id = build(&mut b);
    let mut doc = b.finish(name);
    let before = outcome(&mut doc, id, k).unwrap();
    let pick = if open {
        let faces = faces_of(&mut doc, id, k);
        Ref::Face {
            feature: id,
            face: plane_face(&faces, [0.0, 0.0, -1.0], [0.0; 3]),
        }
    } else {
        Ref::Body(id)
    };
    let sh = insert(&mut doc, SHELL, shell_of(vec![pick], T));
    let want = before - void(if open { 0.0 } else { T });
    match outcome(&mut doc, sh, k) {
        Ok(v) => {
            let ok = close(v, want, 5e-3) || loose.is_some_and(|more| close(v, want - more, 1e-4));
            assert!(ok, "{name} open={open}: {v} vs {want} ゆるめ {loose:?}");
        }
        Err(m) => assert!(
            loose.is_some() && m.contains("シェルを作れません"),
            "{name} open={open}: {m}"
        ),
    }
}

/// 20×20×10 の箱の上に台を足す。
fn on_box(
    b: &mut DocBuilder,
    boss: impl Fn(&mut DocBuilder, super::edge_hard_tests::On) -> FeatureId,
) -> FeatureId {
    let p = block(b, None, [0.0, 0.0], [20.0, 20.0], 0.0, 10.0);
    boss(b, Some((p, Operation::Join)))
}

/// 箱の上に、四角い台(幅 × 奥 × 高さ)を載せる。壁の 2 倍(4)より広い台の中には、台から壁を除いた
/// 空所ができる。ちょうど 2 倍と、それより細い台は、中の詰まった台のまま残る。
#[test]
fn shell_of_a_box_with_a_block_boss_keeps_the_wall() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    for [w, d, h] in [
        [4.4, 4.4, 4.0],
        [8.0, 8.0, 4.0],
        [4.0, 4.0, 4.0],
        [4.0, 8.0, 4.0],
        [3.6, 3.6, 4.0],
        [3.0, 3.0, 4.0],
        [3.0, 12.0, 6.0],
    ] {
        for open in [true, false] {
            check(
                &format!("台 {w}×{d}×{h}"),
                &k,
                &|b| {
                    on_box(b, |b, on| {
                        let (x, y) = (10.0 - w / 2.0, 10.0 - d / 2.0);
                        block(b, on, [x, y], [x + w, y + d], 10.0, h)
                    })
                },
                open,
                None,
                &|z| 256.0 * (8.0 - z) + (w - 2.0 * T).max(0.0) * (d - 2.0 * T).max(0.0) * h,
            );
        }
    }
}

/// 壁の 2 倍より細い台(3.6・3)の載った箱を、続けて何度もシェルにする。台の向かい合う内側の面が
/// 入れ替わり、つぶれた面の縁の曲線を作れない。その失敗の後に消えた曲線を読むと、メモリの
/// 置かれ方によってアプリごと落ちる(third_party/README.md の SmSurface.cpp の直し)。
#[test]
fn shell_of_a_box_with_a_thin_boss_does_not_crash() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    for w in [3.6, 3.0].repeat(15) {
        check(
            &format!("台 {w}"),
            &k,
            &|b| {
                on_box(b, |b, on| {
                    let x = 10.0 - w / 2.0;
                    block(b, on, [x, x], [x + w, x + w], 10.0, 4.0)
                })
            },
            true,
            None,
            &|z| 256.0 * (8.0 - z),
        );
    }
}

/// 箱の上に、丸い台(高さ 5)を載せる。上の面の縁に触れる台(半径 4、中心が前の縁から 4)は、中の空所が
/// 箱の空所の壁に 1 本の線で触れるので、計算どおりか止まる。できる時、台の根元の内側は厚さ 2 の丸めに
/// なる。縁から離れた台は計算どおりにできる。
#[test]
fn shell_of_a_box_with_a_round_boss_at_the_rim_is_exact_or_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    // 台の根元の丸みの体積。箱の壁の内側(台の中心から 2)より外は数えない
    let foot = integral(T, |d| {
        let r = 4.0 - (T * T - d * d).sqrt();
        PI * (r * r - (4.0 - T).powi(2)) - segment(r, 2.0)
    });
    for y in [4.0, 4.1, 5.0] {
        for open in [true, false] {
            check(
                &format!("丸い台 y={y}"),
                &k,
                &|b| on_box(b, |b, on| cylinder(b, on, [10.0, y], 4.0, 10.0, 5.0)),
                open,
                (y == 4.0).then_some(foot),
                &|z| 256.0 * (8.0 - z) + PI * (4.0 - T).powi(2) * 5.0,
            );
        }
    }
}

/// 20×20×10 の箱の上の 4 つの縁か縦の 4 つの辺を、半径 1・2・3 で丸めてからシェルにする。壁より大きい
/// 丸め(3)の内側は半径 1 の丸めになる。壁以下の丸めの内側は角のまま。
#[test]
fn shell_of_a_rounded_box_keeps_the_wall() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    // 丸めの半径 r で欠ける断面積
    let corner = |r: f64| (1.0 - PI / 4.0) * r * r;
    for r in [1.0, 2.0, 3.0] {
        for upper in [true, false] {
            for open in [true, false] {
                check(
                    &format!("丸め{r} 上の縁={upper}"),
                    &k,
                    &|b| {
                        let p = block(b, None, [0.0, 0.0], [20.0, 20.0], 0.0, 10.0);
                        let side = |i: u32| format!("f{}:side:e{i}", p.0);
                        let edges: Vec<_> = (0..4)
                            .map(|i| {
                                let next = if upper {
                                    format!("f{}:end", p.0)
                                } else {
                                    side(5 + (i + 1) % 4)
                                };
                                [side(5 + i), next]
                            })
                            .collect();
                        b.feature(
                            FILLET,
                            "丸め",
                            json!({"target": p.0, "edges": edges, "radius": format!("{r} mm"), "method": "blend"}),
                        )
                    },
                    open,
                    None,
                    &|z| {
                        let ri = (r - T).max(0.0);
                        if upper {
                            // 4 本の丸めが角で重なる分を 1 度だけ引く
                            let twice = 4.0 * ri.powi(3) * (5.0 / 3.0 - PI / 2.0);
                            256.0 * (8.0 - z) - 64.0 * corner(ri) + twice
                        } else {
                            (256.0 - 4.0 * corner(ri)) * (8.0 - z)
                        }
                    },
                );
            }
        }
    }
}

/// 20×20×10 の箱の上の 4 つの縁と縦の 4 つの辺を、壁と同じ半径(2)と小さい半径(1)でまとめて丸めてから
/// シェルにする。角は球の面になり、内側は角のままの箱になる。
#[test]
fn shell_of_a_box_rounded_all_around_keeps_the_wall() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    for r in [1.0, 2.0] {
        for open in [true, false] {
            check(
                &format!("上と縦の丸め{r}"),
                &k,
                &|b| {
                    let p = block(b, None, [0.0, 0.0], [20.0, 20.0], 0.0, 10.0);
                    let side = |i: u32| format!("f{}:side:e{}", p.0, 5 + i % 4);
                    let edges: Vec<_> = (0..4)
                        .flat_map(|i| [[side(i), format!("f{}:end", p.0)], [side(i), side(i + 1)]])
                        .collect();
                    b.feature(
                        FILLET,
                        "丸め",
                        json!({"target": p.0, "edges": edges, "radius": format!("{r} mm"), "method": "blend"}),
                    )
                },
                open,
                None,
                &|z| 256.0 * (8.0 - z),
            );
        }
    }
}

/// 半径 10 の半球のドームと、同じ半径の円柱(高さ 10・1)に載せたドーム。中の空所は半径 8 の半球
/// (下を閉じた時は、底の壁の上だけ)と円柱。円柱の高さ 1 は底の壁より低く、閉じると止まってもよい。
#[test]
fn shell_of_a_dome_keeps_the_wall() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let (r, ri) = (10.0, 10.0 - T);
    for h in [0.0, 10.0, 1.0] {
        for open in [true, false] {
            check(
                &format!("ドーム h={h}"),
                &k,
                &|b| {
                    let mut s = kmb_sketch::Sketch {
                        plane: SketchPlane::Yz,
                        ..Default::default()
                    };
                    let o = s.add_point(0.0, 0.0);
                    let c = if h > 0.0 { s.add_point(0.0, h) } else { o };
                    let (side, tip) = (s.add_point(r, h), s.add_point(0.0, h + r));
                    s.add_arc(c, side, tip);
                    s.add_line(tip, o);
                    if h > 0.0 {
                        let foot = s.add_point(r, 0.0);
                        s.add_line(o, foot);
                        s.add_line(foot, side);
                    } else {
                        s.add_line(o, side);
                    }
                    let sketch = b.feature(kmb_sketch::SKETCH, "断面", s);
                    b.feature(
                        REVOLVE,
                        "ドーム",
                        Revolve {
                            profile: Some(sketch),
                            axis: Axis::SketchY,
                            angle: "360 deg".into(),
                            ..Default::default()
                        },
                    )
                },
                open,
                (!open && h == 1.0).then_some(0.0),
                &|z| {
                    // 半球の中心より z − h だけ上から先の、半径 8 の球の体積
                    let up = (z - h).max(0.0);
                    let cap = PI * (2.0 / 3.0 * ri.powi(3) - ri * ri * up + up.powi(3) / 3.0);
                    cap + PI * ri * ri * (h - z).max(0.0)
                },
            );
        }
    }
}
