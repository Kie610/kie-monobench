//! 頼んだ形の一部が、何も言われずに欠けないこと。確かめること:
//! - フィレットと面取り: 選んだ辺が角のまま残らない、幅の中のピンや穴が消えない、軸が切れない、リブの
//!   後ろに切れ目が入らない
//! - 円錐とトーラスの切り取りで、残すはずの側が残る
//! - シェルの、穴のまわりの壁の厚さ。リブ(薄い壁を面まで押し出す)とロフトの体積
//!
//! 体積を寸法から求めた値と比べ、離れた塊の数と、選んだ辺が残っていないかも見る。

use super::edge_hard_tests::{Plane, block, cylinder, extrude, integral};
use super::shell_wall_tests::shell_of;
use super::swept_hard_tests::{circle, lines, rect};
use super::tests::TestKernel;
use super::unasked_change_tests::{BOTTOM, How, Made, Model, TOP, hint};
use super::*;
use kmb_cad_sweep::LOFT;
use kmb_core::kernel::EdgeInfo;
use kmb_core::{FeatureId, Ref};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

type Build<'a> = &'a dyn Fn(&mut DocBuilder) -> FeatureId;
type Pick<'a> = &'a dyn Fn(&EdgeInfo) -> bool;
type On = Option<(FeatureId, Operation)>;

/// 合わない物を集め、最後にまとめて示す。
#[derive(Default)]
struct Table(Vec<String>);

impl Table {
    fn note(&mut self, ok: bool, line: String) {
        if !ok {
            self.0.push(line);
        }
    }

    fn done(self) {
        assert!(self.0.is_empty(), "\n{}", self.0.join("\n"));
    }

    fn body(&mut self, name: &str, want: f64, lumps: usize, got: Result<Made, String>) {
        let ok = matches!(&got, Ok(m) if near(m.volume, want) && m.lumps == lumps);
        self.note(ok, format!("{name}: 期待 {want} 結果 {got:?}"));
    }

    /// 体積 `solid` の立体から `void` を空けたシェル。壁の体積は外と内の面の積分の差なので、環境で変わる
    /// 量は、壁ではなく外と内の大きさで決まる。`tight` なら、厚さが合わない理由で止まってもよい。
    fn shell(
        &mut self,
        name: &str,
        [solid, void]: [f64; 2],
        (lumps, tight): (usize, bool),
        got: Result<Made, String>,
    ) {
        let want = solid - void;
        let ok = match &got {
            Ok(m) => (m.volume - want).abs() < slack(solid + void) && m.lumps == lumps,
            Err(e) => tight && e.contains("厚み"),
        };
        self.note(ok, format!("{name}: 期待 {want} 結果 {got:?}"));
    }

    /// 辺を大きさ `r` で仕上げる。できれば体積が範囲 `want(r)` に入り、塊は 1 つで、選んだ辺が残らない。
    /// 止まったら `refusable` で、案内された大きさで同じことを確かめる。
    fn finish(
        &mut self,
        name: &str,
        (how, r, refusable): (How, f64, bool),
        build: Build,
        rows: &[(Pick, f64)],
        want: &dyn Fn(How, f64) -> (f64, f64),
    ) {
        // 2 つの距離は、比を保って下げる
        let scaled = |to: f64| match how {
            How::Uneven(other) => How::Uneven(other * to / r),
            how => how,
        };
        let show = |r: f64| want(scaled(r), r);
        let good = |r: f64, (m, left): &(Made, usize)| {
            let (lo, hi) = show(r);
            let inside =
                (m.volume > lo && m.volume < hi) || near(m.volume, lo) || near(m.volume, hi);
            inside && m.lumps == 1 && *left == 0
        };
        let got = finished(build, how, rows, r);
        let name = format!("{name} {how:?} {r}");
        match &got {
            Ok(m) => self.note(good(r, m), format!("{name}: 期待 {:?} 結果 {m:?}", show(r))),
            Err(e) => match told(e, r) {
                Some(at) if at > 0.0 && at < r => {
                    let again = finished(build, scaled(at), rows, at);
                    let ok = refusable && matches!(&again, Ok(m) if good(at, m));
                    self.note(
                        ok,
                        format!(
                            "{name}: {e}\n      → {at}: 期待 {:?} 結果 {again:?}",
                            show(at)
                        ),
                    );
                }
                // どの大きさでも作れない形は、原因の辺を言う
                _ => self.note(
                    refusable && e.contains("原因は面"),
                    format!("{name}: 案内が無い: {e}"),
                ),
            },
        }
    }
}

/// 大きさ `r` を断った文が案内する大きさ。
fn told(message: &str, r: f64) -> Option<f64> {
    let share = || {
        let percent = message.split_once("大きさをどれも ")?.1;
        Some(r * percent.split(' ').next()?.parse::<f64>().ok()? / 100.0)
    };
    hint(message).or_else(share)
}

/// 体積が合うか。曲がった面のある立体の体積は、全体の 1e-6 ほど環境で変わる。
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < slack(b)
}

/// 体積 `v` を測る時に許す差。
fn slack(v: f64) -> f64 {
    1e-3 + 3e-6 * v.abs()
}

/// 形の辺(まっすぐ・円・曲線)。
fn edges(m: &mut Model) -> Result<Vec<EdgeInfo>, String> {
    let kmb_core::Value::Shape(h) = m.outputs()?["body"] else {
        panic!("形が無い")
    };
    let mut all = m.k.edges(h).unwrap();
    all.extend(m.k.arc_edges(h).unwrap());
    all.extend(m.k.curve_edges(h).unwrap());
    Ok(all)
}

/// 2 点の距離。
fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (b[i] - a[i]).powi(2)).sum::<f64>().sqrt()
}

/// 点から折れ線までの距離。
fn away(line: &[[f64; 3]], p: [f64; 3]) -> f64 {
    line.windows(2)
        .map(|w| {
            let (d, v): ([f64; 3], [f64; 3]) = (
                std::array::from_fn(|i| w[1][i] - w[0][i]),
                std::array::from_fn(|i| p[i] - w[0][i]),
            );
            let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
            let t = (dot(v, d) / dot(d, d).max(1e-300)).clamp(0.0, 1.0);
            let q: [f64; 3] = std::array::from_fn(|i| v[i] - t * d[i]);
            dot(q, q).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// 行ごとに `pick` で選んだ辺を仕上げた形と、角のまま残った辺の数。行の大きさは `r` の何倍か。
fn finished(build: Build, how: How, rows: &[(Pick, f64)], r: f64) -> Result<(Made, usize), String> {
    let mut m = Model::new(build);
    let all = edges(&mut m).unwrap();
    let feature = m.last.0;
    let mut chosen = vec![];
    let rows: Vec<(Vec<Json>, f64)> = rows
        .iter()
        .map(|(pick, times)| {
            let picked: Vec<_> = all.iter().filter(|e| pick(e)).collect();
            assert!(!picked.is_empty(), "辺が無い");
            chosen.extend(picked.iter().map(|e| e.polyline(64)));
            let json = picked
                .iter()
                .map(|e| json!({"kind": "edge", "feature": feature, "faces": e.faces}))
                .collect();
            (json, r * times)
        })
        .collect();
    let made = m.finish_edges(how, &rows).made()?;
    let after: Vec<_> = edges(&mut m)?.iter().map(|e| e.polyline(64)).collect();
    let left = chosen
        .iter()
        .filter(|line| {
            let n = line.len() - 1;
            let mid: [f64; 3] =
                std::array::from_fn(|i| (line[n / 2][i] + line[n.div_ceil(2)][i]) / 2.0);
            after.iter().any(|a| away(a, mid) < 1e-3)
        })
        .count();
    Ok((made, left))
}

/// 両端の座標 `i` が `v`、座標 `j` が `w` の辺。
fn at(e: &EdgeInfo, i: usize, v: f64, j: usize, w: f64) -> bool {
    [e.a, e.b]
        .iter()
        .all(|p| (p[i] - v).abs() < 1e-6 && (p[j] - w).abs() < 1e-6)
}

/// Z 軸の高さと半径の多角形を、軸のまわりに回した立体。
fn turned(b: &mut DocBuilder, on: On, points: &[[f64; 2]]) -> FeatureId {
    let s = lines(b, SketchPlane::Zx, 0.0, points, true);
    revolve(b, on, s)
}

fn revolve(b: &mut DocBuilder, on: On, profile: FeatureId) -> FeatureId {
    let (target, operation) = on.map_or((None, Operation::New), |(t, o)| (Some(t), o));
    b.feature(
        REVOLVE,
        "回転",
        Revolve {
            profile: Some(profile),
            axis: Axis::SketchX,
            angle: "360 deg".into(),
            operation,
            target,
            ..Default::default()
        },
    )
}

/// 半径 `r` の円の、中心から `d` 離れた弦で切った小さい側の面積。
pub(super) fn segment(r: f64, d: f64) -> f64 {
    if d >= r {
        0.0
    } else {
        r * r * (d / r).acos() - d * (r * r - d * d).sqrt()
    }
}

/// 中心が縁から `c`、半径 `r` の円の中で `g(縁からの距離)` を積分する。
fn over_disc(c: f64, r: f64, g: impl Fn(f64) -> f64) -> f64 {
    integral(2.0 * r, |t| {
        let u = c - r + t;
        if u < 0.0 {
            0.0
        } else {
            2.0 * (r * r - (t - r).powi(2)).max(0.0).sqrt() * g(u)
        }
    })
}

const SMOOTH: [How; 2] = [How::Round, How::Flat];

/// 40×30×10 の板に、左の幅 10・高さ 20 の壁
fn wall(b: &mut DocBuilder) -> FeatureId {
    let p = block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, 10.0);
    block(
        b,
        Some((p, Operation::Join)),
        [0.0, 0.0],
        [10.0, 30.0],
        10.0,
        20.0,
    )
}

/// [`wall`] の体積
const WALL: f64 = 12_000.0 + 6_000.0;

/// 壁の足元と板の縁を大きさ 4 で仕上げる。幅の中にあるピンと穴は、足す(削る)分と重なる所だけが変わる。
#[test]
fn a_pin_or_hole_inside_the_width_of_a_foot_or_rim_stays() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!(
            "truck は辺の丸めを柱で削る形で作るので、幅の中のピンと穴を確かめられない"
        );
    }
    let mut t = Table::default();
    let foot: Pick = &|e| at(e, 0, 10.0, 2, 10.0);
    let rim: Pick = &|e| at(e, 0, 40.0, 2, 10.0);
    for how in SMOOTH {
        for (c, r) in [(2.0, 1.0), (4.0, 1.0)] {
            if c == 4.0 && how == How::Flat {
                continue;
            }
            for (what, z, h, op) in [
                ("ピン", 10.0, 8.0, Operation::Join),
                ("低いピン", 10.0, 2.0, Operation::Join),
                // 足した分に丸ごと埋もれる。消えてよい
                ("埋もれるピン", 10.0, 0.1, Operation::Join),
                ("通し穴", 0.0, 10.0, Operation::Cut),
                ("止まり穴", 5.0, 5.0, Operation::Cut),
            ] {
                let area = PI * r * r;
                let sign = if op == Operation::Join { 1.0 } else { -1.0 };
                let v = WALL + sign * area * h;
                let high = move |d: f64| if what == "ピン" { d } else { d.min(h) };
                let buried = what == "埋もれるピン";
                if buried && c == 4.0 {
                    continue;
                }
                t.finish(
                    &format!("壁の足元 {what} {c} 半径 {r}"),
                    (how, 4.0, !buried),
                    &|b| {
                        let on = Some((wall(b), op));
                        cylinder(b, on, [10.0 + c, 15.0], r, z, h)
                    },
                    &[(foot, 1.0)],
                    &|how, s| {
                        let v =
                            v + 30.0 * how.section(s) - over_disc(c, r, |u| high(how.depth(s, u)));
                        (v, v)
                    },
                );
                if op == Operation::Join {
                    continue;
                }
                t.finish(
                    &format!("板の縁 {what} {c} 半径 {r}"),
                    (how, 4.0, true),
                    &|b| {
                        let on = Some((wall(b), op));
                        cylinder(b, on, [40.0 - c, 15.0], r, z, h)
                    },
                    &[(rim, 1.0)],
                    &|how, s| {
                        let v = v - 30.0 * how.section(s) + over_disc(c, r, |u| how.depth(s, u));
                        (v, v)
                    },
                );
            }
        }
    }
    // 丸いボス(半径 6)の足元のフィレットと、縁から 2 の所に立つピン
    for how in SMOOTH {
        t.finish(
            "ボスの足元のピン",
            (how, 4.0, true),
            &|b| {
                let p = block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, 10.0);
                let boss = cylinder(b, Some((p, Operation::Join)), [15.0; 2], 6.0, 10.0, 10.0);
                cylinder(
                    b,
                    Some((boss, Operation::Join)),
                    [23.0, 15.0],
                    1.0,
                    10.0,
                    8.0,
                )
            },
            &[(
                &|e| (e.a[2] - 10.0).abs() < 1e-6 && (e.a[0] - 15.0).hypot(e.a[1] - 15.0) < 6.1,
                1.0,
            )],
            &|how, s| {
                let ring = integral(s, |u| 2.0 * PI * (6.0 + u) * how.depth(s, u));
                // ピンの中で、ボスの中心から `q` 離れた弧の長さ
                let arc = |q: f64| 2.0 * q * ((q * q + 63.0) / (16.0 * q)).min(1.0).acos();
                let pin = integral(2.0, |t| arc(7.0 + t) * how.depth(s, 1.0 + t));
                let v = 12_000.0 + 360.0 * PI + 8.0 * PI + ring - pin;
                (v, v)
            },
        );
    }
    t.done();
}

/// 厚さ 4 のリブの両側の足元を仕上げる。足元の近くでリブを抜ける穴は、両側に開いたまま。
#[test]
fn a_hole_through_a_rib_stays_open_between_two_finished_feet() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck はリブを抜ける穴を開けられない");
    }
    let mut t = Table::default();
    for how in SMOOTH {
        for (c, r) in [(2.0, 1.0), (8.0, 2.0)] {
            let build: Build = &|b| {
                let p = block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, 10.0);
                let rib = block(
                    b,
                    Some((p, Operation::Join)),
                    [18.0, 0.0],
                    [22.0, 30.0],
                    10.0,
                    20.0,
                );
                let s = circle(b, SketchPlane::Yz, 0.0, [15.0, 10.0 + c], r);
                extrude(b, Some((rib, Operation::Cut)), s, 10.0, 20.0)
            };
            let v = 12_000.0 + 2_400.0 - PI * r * r * 4.0;
            t.finish(
                &format!("リブの穴 {c} 半径 {r}"),
                (how, 4.0, true),
                build,
                &[(&|e| at(e, 0, 18.0, 2, 10.0) || at(e, 0, 22.0, 2, 10.0), 1.0)],
                &|how, s| {
                    let v =
                        v + 2.0 * (30.0 * how.section(s) - over_disc(c, r, |u| how.depth(s, u)));
                    (v, v)
                },
            );
        }
    }
    t.done();
}

/// 板の角に集まる 3 本の辺。1 本だけが大きさよりわずかに長い時も、大きさがどれも違う時も、全部を仕上げる。
#[test]
fn every_picked_edge_of_a_corner_is_finished() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は大きさの違う辺が集まる角を作れない");
    }
    let mut t = Table::default();
    let (x, y, z): (Pick, Pick, Pick) = (
        &|e| at(e, 1, 0.0, 2, 30.0),
        &|e| at(e, 0, 0.0, 2, 30.0),
        &|e| at(e, 0, 0.0, 1, 0.0),
    );
    // 縦の辺が、大きさより `hair` だけ長い
    for how in SMOOTH {
        for hair in [0.0005, 0.05] {
            let h = 5.0 + hair;
            let build: Build = &|b| block(b, None, [0.0, 0.0], [40.0, 30.0], 30.0 - h, h);
            let want = |how: How, s: f64| {
                let long = 70.0 + h;
                let cut = if how == How::Round {
                    how.section(s) * (long - 3.0 * s) + s.powi(3) * (1.0 - PI / 6.0)
                } else {
                    how.section(s) * long - 2.0 / 3.0 * s.powi(3)
                };
                (1200.0 * h - cut, 1200.0 * h - cut)
            };
            t.finish(
                &format!("残り {hair}"),
                (how, 5.0, true),
                build,
                &[(z, 1.0), (y, 1.0), (x, 1.0)],
                &want,
            );
        }
        let h = 5.5;
        for sizes in [[1.0, 1.0, 0.2], [0.04, 1.0, 1.0], [0.3, 0.6, 1.0]] {
            t.finish(
                &format!("大きさの違う 3 本 {sizes:?}"),
                (how, 5.0, true),
                &|b| block(b, None, [0.0, 0.0], [40.0, 30.0], 30.0 - h, h),
                &[(x, sizes[0]), (y, sizes[1]), (z, sizes[2])],
                &|how, s| {
                    let each = [(40.0, 0), (30.0, 1), (h, 2)]
                        .map(|(l, i): (f64, usize)| how.section(s * sizes[i]) * l);
                    let all: f64 = each.iter().sum();
                    (1200.0 * h - all, 1200.0 * h - 0.75 * all)
                },
            );
        }
    }
    t.done();
}

/// 切り欠きで 2 つに分かれた縁と、幅 10 の板の向かい合う縁を、別々の大きさで仕上げる。
#[test]
fn edges_cut_in_two_or_facing_each_other_keep_their_own_sizes() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は切り欠きで分かれた縁の体積が合わない");
    }
    let mut t = Table::default();
    for how in SMOOTH {
        for deep in [5.0, 1.0] {
            let v = 12_000.0 - 4.0 * 30.0 * deep;
            t.finish(
                &format!("切り欠き {deep}"),
                (how, 3.0, true),
                &|b| {
                    let p = block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, 10.0);
                    block(
                        b,
                        Some((p, Operation::Cut)),
                        [18.0, 0.0],
                        [22.0, 30.0],
                        10.0 - deep,
                        deep,
                    )
                },
                &[
                    (&|e| at(e, 1, 0.0, 2, 10.0) && e.a[0] < 20.0, 1.0),
                    (&|e| at(e, 1, 0.0, 2, 10.0) && e.a[0] > 20.0, 0.6),
                ],
                &|how, s| {
                    let v = v - 18.0 * (how.section(s) + how.section(0.6 * s));
                    (v, v)
                },
            );
        }
        for (r, other, over) in [(5.0, 1.0, false), (7.0, 1.0, true), (7.0, 0.5, true)] {
            t.finish(
                &format!("向かい合う辺 {other}"),
                (how, r, over),
                &|b| block(b, None, [0.0, 0.0], [40.0, 10.0], 0.0, 20.0),
                &[
                    (&|e| at(e, 1, 0.0, 2, 20.0), 1.0),
                    (&|e| at(e, 1, 10.0, 2, 20.0), other),
                ],
                &|how, s| {
                    let v = 8_000.0 - 40.0 * (how.section(s) + how.section(other * s));
                    (v, v)
                },
            );
        }
        // 半円柱の上の縁。弧は頂点で 2 本に分かれている
        t.finish(
            "分かれた弧と直線",
            (how, 3.0, true),
            &|b| {
                let mut s = SketchBuilder::new(SketchPlane::Xy);
                let c = s.fixed_point(0.0, 0.0);
                let [p, q, r] =
                    [[10.0, 0.0], [6.0, 8.0], [-10.0, 0.0]].map(|p| s.fixed_point(p[0], p[1]));
                s.arc(c, p, q);
                s.arc(c, q, r);
                s.line(r, p);
                let s = b.feature(kmb_sketch::SKETCH, "半円", s.build());
                extrude(b, None, s, 0.0, 10.0)
            },
            &[(&|e| e.a[2] > 9.0 && e.b[2] > 9.0, 1.0)],
            &|how, r| {
                let cut = integral(r, |u| {
                    let s = how.depth(r, u);
                    50.0 * PI - segment(10.0 - s, s)
                });
                (500.0 * PI - cut, 500.0 * PI - cut)
            },
        );
    }
    t.done();
}

/// 軸の端・段付きの軸の肩・斜めに切った軸の端を、半径や段より大きく仕上げる。
#[test]
fn a_large_chamfer_does_not_cut_a_shaft_in_two() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円の縁の辺を返さない");
    }
    let mut t = Table::default();
    let rim = |big: f64, d: f64| {
        PI * d * (big * big - (big * big + big * (big - d) + (big - d).powi(2)) / 3.0)
    };
    for (d, over) in [(4.99, false), (8.0, true)] {
        t.finish(
            "まっすぐな軸",
            (How::Flat, d, over),
            &|b| cylinder(b, None, [0.0; 2], 5.0, 0.0, 20.0),
            &[(&|e| e.a[2] > 19.0 && e.b[2] > 19.0, 1.0)],
            &|_, d| (500.0 * PI - rim(5.0, d), 500.0 * PI - rim(5.0, d)),
        );
    }
    for (d, over) in [(5.99, false), (6.01, true), (12.0, true)] {
        t.finish(
            "段付きの軸",
            (How::Flat, d, over),
            &|b| {
                turned(
                    b,
                    None,
                    &[
                        [0.0, 0.0],
                        [0.0, 10.0],
                        [15.0, 10.0],
                        [15.0, 4.0],
                        [35.0, 4.0],
                        [35.0, 0.0],
                    ],
                )
            },
            &[(
                &|e| (e.a[2] - 15.0).abs() < 1e-6 && e.a[0].hypot(e.a[1]) > 9.0,
                1.0,
            )],
            &|_, d| (1820.0 * PI - rim(10.0, d), 1820.0 * PI - rim(10.0, d)),
        );
    }
    // 45° に切った端。辺の長さは楕円の周
    let round = integral(2.0 * PI, |a| 5.0 * (1.0 + a.sin().powi(2)).sqrt());
    for how in [How::Flat, How::Round] {
        for d in [3.0, 5.2] {
            let v = 25.0 * PI * 30.0;
            t.finish(
                "斜めの端",
                (how, d, true),
                &|b| {
                    let c = cylinder(b, None, [0.0; 2], 5.0, 0.0, 60.0);
                    let above = [[15.0, -15.0], [45.0, 15.0], [90.0, 15.0], [90.0, -15.0]];
                    super::edge_corner_tests::slab(
                        b,
                        SketchPlane::Zx,
                        Some((c, Operation::Cut)),
                        &above,
                    )
                },
                &[(&|e| e.a[2] > 10.0 && e.b[2] > 10.0, 1.0)],
                &|_, d| (v - 1.3 * round * d * d / 2.0, v - 0.1 * round * d * d / 2.0),
            );
        }
    }
    t.done();
}

/// 壁の上の縁を仕上げる。幅の途中から下にリブが付く所は、リブの上の面を壁の中へ延ばした所で止まる。
#[test]
fn a_finished_edge_above_a_rib_stops_on_the_rib() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck はリブの上の縁を仕上げられない");
    }
    let mut t = Table::default();
    for how in [How::Round, How::Flat, How::Uneven(3.0)] {
        for top in [18.0, 15.0, 20.0] {
            let flush = top == 20.0;
            t.finish(
                &format!("リブの高さ {top}"),
                (how, 4.0, true),
                &|b| {
                    let p = block(b, None, [0.0, 0.0], [40.0, 10.0], 0.0, 20.0);
                    block(
                        b,
                        Some((p, Operation::Join)),
                        [18.0, -10.0],
                        [22.0, 0.0],
                        0.0,
                        top,
                    )
                },
                &[(&|e| at(e, 1, 0.0, 2, 20.0), 1.0)],
                &|how, s| {
                    // 上の面から `u` 下がった所の、削る奥行
                    let behind = integral(s.max(3.0), |u| {
                        let d = match how {
                            How::Uneven(o) => {
                                if u < o {
                                    s * (1.0 - u / o)
                                } else {
                                    0.0
                                }
                            }
                            _ => how.depth(s, u),
                        };
                        if u > 20.0 - top { d } else { 0.0 }
                    });
                    let cut = if flush {
                        36.0 * how.section(s)
                    } else {
                        40.0 * how.section(s) - 4.0 * behind
                    };
                    let v = 8_000.0 + 40.0 * top - cut;
                    // 幅の違う面取りは、リブの両側の壁へ 0.005 mm ほど食い込む
                    let bite = if matches!(how, How::Uneven(_)) {
                        0.1
                    } else {
                        0.0
                    };
                    (v - bite, v)
                },
            );
        }
    }
    t.done();
}

/// 高さ 20、半径 10 から 6 の円錐台を、x = `at` の平面で切り、`left` なら左を残す。
fn cone_with_flat(b: &mut DocBuilder, at: f64, left: bool) -> FeatureId {
    let c = turned(
        b,
        None,
        &[[0.0, 0.0], [0.0, 10.0], [20.0, 6.0], [20.0, 0.0]],
    );
    let (p, q) = if left { (at, 30.0) } else { (-30.0, at) };
    block(
        b,
        Some((c, Operation::Cut)),
        [p, -30.0],
        [q, 30.0],
        -5.0,
        30.0,
    )
}

/// 円錐台を平面で切ると、頼んだ側だけが残る。切った縁の仕上げも、円錐の側を残す。
#[test]
fn a_flat_on_a_cone_keeps_the_side_that_was_asked() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円錐を平面で切れない");
    }
    let mut t = Table::default();
    for x in [0.0, 5.0, 6.1, 9.0] {
        for left in [true, false] {
            let part = |x: f64, left: bool| {
                integral(20.0, |z| {
                    let r = 10.0 - 0.2 * z;
                    let small = segment(r, x.abs());
                    if left == (x >= 0.0) {
                        PI * r * r - small
                    } else {
                        small
                    }
                })
            };
            let want = part(x, left);
            t.body(
                &format!("円錐 x={x} 左 {left}"),
                want,
                1,
                Model::new(|b| cone_with_flat(b, x, left)).made(),
            );
        }
    }
    // 平面と円錐の間の縁と、半分に割った円錐の細い端の角に集まる 3 本(カーネルが作れない形で、途中まで
    // 作った線を読むと、アプリごと落ちる)
    let corner: Pick =
        &|e| at(e, 0, 0.0, 2, 20.0) || (at(e, 0, 0.0, 0, 0.0) && e.a[1] > 0.0 && e.b[1] > 0.0);
    let side: Pick = &|e| at(e, 0, 5.0, 0, 5.0) && (e.a[2] - e.b[2]).abs() > 1.0;
    for (x, pick, how, d) in [
        (5.0, side, How::Round, 1.5),
        (5.0, side, How::Flat, 0.5),
        (0.0, corner, How::Flat, 0.5),
    ] {
        let build: Build = &|b| cone_with_flat(b, x, true);
        let mut m = Model::new(build);
        let whole = m.made().unwrap().volume;
        let picked = edges(&mut m).unwrap().into_iter().filter(|e| pick(e));
        let length: f64 = picked
            .map(|e| {
                let line = e.polyline(64);
                line.windows(2).map(|w| gap(w[0], w[1])).sum::<f64>()
            })
            .sum();
        t.finish(
            &format!("円錐の縁 x={x}"),
            (how, d, true),
            build,
            &[(pick, 1.0)],
            &|_, d| (whole - 1.05 * length * d * d, whole - 0.01 * length * d * d),
        );
    }
    t.done();
}

/// トーラスの上を薄く切る。角を丸めた箱 2 つの足し引きは、どちらを対象にしても合う。
#[test]
fn booleans_of_round_shapes_keep_the_asked_side() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck はトーラスを平面で切れない");
    }
    let mut t = Table::default();
    for (h, op) in [
        (0.00002, Operation::Cut),
        (0.5, Operation::Cut),
        (0.5, Operation::Intersect),
    ] {
        let all = 2.0 * PI * PI * 30.0 * 100.0;
        let ring = 2.0 * PI * 30.0 * segment(10.0, 10.0 - h);
        let want = if op == Operation::Cut {
            all - ring
        } else {
            ring
        };
        let got = Model::new(|b| {
            let s = circle(b, SketchPlane::Zx, 0.0, [0.0, 30.0], 10.0);
            let torus = revolve(b, None, s);
            block(b, Some((torus, op)), [-50.0; 2], [50.0; 2], 10.0 - h, 20.0)
        })
        .made();
        t.body(&format!("トーラス {h} {op:?}"), want, 1, got);
    }
    // 角をすべて丸めた箱 2 つ。共通と合体の体積の和は、箱 2 つの体積の和
    let box3 = 14f64.powi(3) + 6.0 * 14.0 * 14.0 * 3.0 + 12.0 * 14.0 * PI * 9.0 / 4.0 + 36.0 * PI;
    for shift in [[18.0, 18.0, 0.0]] {
        let mut v = vec![];
        for (op, swap) in [
            ("join", false),
            ("join", true),
            ("intersect", false),
            ("intersect", true),
            ("cut", false),
            ("cut", true),
        ] {
            let mut ids = vec![];
            let mut m = Model::new(|b| {
                for s in [[0.0; 3], shift] {
                    let c = block(
                        b,
                        None,
                        [s[0], s[1]],
                        [s[0] + 20.0, s[1] + 20.0],
                        s[2],
                        20.0,
                    );
                    ids.push(c);
                }
                ids[0]
            });
            let mut bodies = vec![];
            for id in ids {
                m.last = id;
                let all: Vec<Json> = edges(&mut m)
                    .unwrap()
                    .iter()
                    .map(|e| json!({"kind": "edge", "feature": id.0, "faces": e.faces}))
                    .collect();
                m.finish_edges(How::Round, &[(all, 3.0)]);
                bodies.push(m.last);
            }
            if swap {
                bodies.reverse();
            }
            m.add(
                BOOLEAN,
                json!({"target": bodies[0].0, "tool": bodies[1].0, "operation": op}),
            );
            v.push(m.made().map(|m| (m.volume, m.lumps)));
        }
        let ok = v.iter().all(|r| r.as_ref().is_ok_and(|m| m.1 == 1)) && {
            let v: Vec<f64> = v.iter().map(|r| r.as_ref().unwrap().0).collect();
            near(v[0], v[1])
                && near(v[2], v[3])
                && near(v[4], v[5])
                && near(v[0] + v[2], 2.0 * box3)
                && near(v[4] + v[2], box3)
        };
        t.note(ok, format!("丸めた箱 {shift:?} 1 つ {box3}: {v:?}"));
    }
    t.done();
}

fn shelled(build: Build, open: &[Plane], thick: f64) -> Result<Made, String> {
    let mut m = Model::new(build);
    let faces = if open.is_empty() {
        vec![Ref::Body(m.last)]
    } else {
        open.iter()
            .map(|p| serde_json::from_value(m.face(*p)).unwrap())
            .collect()
    };
    m.add(SHELL, shell_of(faces, thick)).made()
}

/// 厚さ 2 のシェル。穴のまわりの壁も厚さ 2 で、外の壁とつながる所は作れない理由を言う。
#[test]
fn a_shell_keeps_the_asked_wall_round_a_hole() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck はシェルを作れない");
    }
    let mut t = Table::default();
    let high: Plane = (TOP.0, [0.0, 0.0, 20.0]);
    // 穴の中心の x。8 では、穴のまわりの壁が外の壁とつながる
    for x in [20.0, 8.0] {
        // 壁を足した円(半径 7)のうち、内側の壁(x = 2)より中にある面積
        let disc = 49.0 * PI - segment(7.0, x - 2.0);
        for (name, deep) in [("通し穴", 20.0), ("止まり穴", 12.0)] {
            let solid = 24_000.0 - 25.0 * PI * deep;
            for (side, open) in [("上", vec![high]), ("下", vec![BOTTOM]), ("無し", vec![])] {
                let (lo, hi): (f64, f64) = (
                    if side == "下" { 0.0 } else { 2.0 },
                    if side == "上" { 20.0 } else { 18.0 },
                );
                let from = if deep == 20.0 { lo } else { 6.0 };
                let void = 36.0 * 26.0 * (hi - lo) - disc * (hi - from);
                let got = shelled(
                    &|b| {
                        let on = block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, 20.0);
                        cylinder(
                            b,
                            Some((on, Operation::Cut)),
                            [x, 15.0],
                            5.0,
                            20.0 - deep,
                            deep,
                        )
                    },
                    &open,
                    2.0,
                );
                // 上を開けると、止まり穴のまわりの壁は箱から離れる
                let apart = side == "上" && name == "止まり穴";
                if let Ok(m) = &got {
                    t.note(m.warned == apart, format!("注意 {}", m.warned));
                }
                let name = format!("{name} x={x} 開口 {side}");
                let lumps = if open.is_empty() || apart { 2 } else { 1 };
                t.shell(&name, [solid, void], (lumps, x != 20.0), got);
            }
        }
    }
    // 半球(面が緯度 45°で分かれる物も)に、縦の穴
    for split in [false, true] {
        let r = 4.0;
        let build: Build = &|b| {
            let mut s = SketchBuilder::new(SketchPlane::Zx);
            let c = s.fixed_point(0.0, 0.0);
            let e = 20.0 * 0.5f64.sqrt();
            let [p, m, q] = [[20.0, 0.0], [e, e], [0.0, 20.0]].map(|p| s.fixed_point(p[0], p[1]));
            if split {
                s.arc(c, p, m);
                s.arc(c, m, q);
            } else {
                s.arc(c, p, q);
            }
            s.line(q, c);
            s.line(c, p);
            let s = b.feature(kmb_sketch::SKETCH, "四分円", s.build());
            let dome = revolve(b, None, s);
            cylinder(b, Some((dome, Operation::Cut)), [0.0; 2], r, -5.0, 40.0)
        };
        let part = |big: f64, r: f64| 2.0 * PI / 3.0 * (big * big - r * r).powf(1.5);
        let volumes = [part(20.0, r), part(18.0, r + 2.0)];
        t.shell(
            &format!("半球 分けた {split} 穴 {r}"),
            volumes,
            (1, false),
            shelled(build, &[BOTTOM], 2.0),
        );
    }
    // くぼみの角に重なる穴。壁どうしが、穴の角でつながる。空所のへこんだ角は、くぼみと穴から壁の厚さだけ
    // 離れた丸みになる
    for (r, shift) in [(4.0, 0.0), (3.0, -1.0)] {
        // 半径 `r` の円のうち、中心から -a より右かつ上の面積
        let inside = |r: f64, a: f64| {
            integral(2.0 * r, |t| {
                let x = t - r;
                if x < -a {
                    return 0.0;
                }
                let y = (r * r - x * x).max(0.0).sqrt();
                (y - (-y).max(-a)).max(0.0)
            })
        };
        let p = 10.0 + shift;
        let disc = PI * r * r;
        let solid = 32_000.0 - 400.0 * 8.0 - disc * 20.0 + inside(r, shift) * 8.0;
        // 空所の幅の中で、くぼみを `w` だけ丸くふくらませた形と、壁を足した穴を合わせた面積
        let blocked = |w: f64| {
            integral(36.0, |u| {
                let x = u + 2.0;
                let dx = (10.0 - x).max(x - 30.0).max(0.0);
                let half = ((r + 2.0) * (r + 2.0) - (x - p) * (x - p)).max(0.0).sqrt();
                if dx >= w {
                    return 2.0 * half;
                }
                let dy = (w * w - dx * dx).sqrt();
                let both = (30.0 + dy).min(p + half) - (10.0 - dy).max(p - half);
                2.0 * half + 20.0 + 2.0 * dy - both.max(0.0)
            })
        };
        let big = PI * (r + 2.0) * (r + 2.0);
        // くぼみの底の下 2 mm から底までは、底の縁のまわりの丸みの分だけ広がる
        let under: f64 = (0..200)
            .map(|i| (f64::from(i) + 0.5) / 200.0 * PI / 2.0)
            .map(|turn| blocked(2.0 * turn.cos()) * 2.0 * turn.cos() * PI / 400.0)
            .sum();
        let void = 36.0 * 36.0 * 18.0 - big * 10.0 - under - blocked(2.0) * 6.0;
        let got = shelled(
            &|b| {
                let c = block(b, None, [0.0; 2], [40.0; 2], 0.0, 20.0);
                let c = block(
                    b,
                    Some((c, Operation::Cut)),
                    [10.0; 2],
                    [30.0; 2],
                    12.0,
                    8.0,
                );
                cylinder(b, Some((c, Operation::Cut)), [p; 2], r, 0.0, 20.0)
            },
            &[BOTTOM],
            2.0,
        );
        t.shell(
            &format!("くぼみの角の穴 半径 {r} ずれ {shift}"),
            [solid, void],
            (1, true),
            got,
        );
    }
    t.done();
}

/// 開いた線を厚さ 3 の壁にして、板まで・横に置いた円柱の中まで押し出すリブ。
#[test]
fn a_rib_pushed_to_a_face_has_the_asked_volume() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は薄い壁を板まで足せない");
    }
    let mut t = Table::default();
    let rib = |m: &mut Model, line: [[f64; 2]; 2], thin: &str, to: Json| {
        let target = m.last.0;
        let sketch = {
            let mut s = SketchBuilder::new(SketchPlane::Xy);
            let [a, b] = line.map(|p| s.fixed_point(p[0], p[1]));
            s.line(a, b);
            let mut s = s.build();
            s.offset = Some("25 mm".into());
            m.add(kmb_sketch::SKETCH, serde_json::to_value(s).unwrap());
            m.last.0
        };
        m.add(
            EXTRUDE,
            json!({
                "profile": sketch, "distance": "22 mm", "direction": "reverse",
                "extent": if to.is_null() { "distance" } else { "to_face" }, "to_face": to,
                "thin": thin, "thickness": "3 mm", "operation": "join", "target": target,
            }),
        );
        m.made()
    };
    for (y, thin) in [(15.0, "center"), (0.0, "inside"), (30.0, "outside")] {
        let mut m = Model::new(wall);
        let to = m.face(TOP);
        let to = json!({"feature": to["feature"], "face": to["face"]});
        let got = rib(&mut m, [[10.0, y], [35.0, y]], thin, to);
        t.body(
            &format!("板までのリブ y={y} {thin}"),
            WALL + 25.0 * 3.0 * 15.0,
            1,
            got,
        );
    }
    // 横に置いた半径 10 の円柱まで
    for (y, thin, lo) in [
        (0.0, "center", -1.5),
        (4.0, "inside", 4.0),
        (4.0, "outside", 1.0),
    ] {
        let mut m = Model::new(|b| {
            let s = circle(b, SketchPlane::Yz, 0.0, [0.0; 2], 10.0);
            extrude(b, None, s, 0.0, 40.0)
        });
        let got = rib(&mut m, [[5.0, y], [35.0, y]], thin, Json::Null);
        let want = 4000.0 * PI + 30.0 * integral(3.0, |u| 25.0 - (100.0 - (lo + u).powi(2)).sqrt());
        t.body(&format!("円柱までのリブ y={y} {thin}"), want, 1, got);
    }
    t.done();
}

/// 横へずれた断面のロフトと、上で水平になる案内線のロフト。
#[test]
fn lofts_have_the_volume_of_their_sections() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck はロフトを作れない");
    }
    let mut t = Table::default();
    let loft = |b: &mut DocBuilder, sections: &[FeatureId], rails: &[FeatureId]| {
        let sections: Vec<Json> = sections.iter().map(|s| json!({"profile": s.0})).collect();
        let rails: Vec<Json> = rails.iter().map(|s| json!({"sketch": s.0})).collect();
        b.feature(
            LOFT,
            "ロフト",
            json!({"sections": sections, "rails": rails, "operation": "new"}),
        )
    };
    for shift in [5.0, 30.0] {
        for top in [2.0, 9.0] {
            let want = PI * 20.0 / 3.0 * (25.0 + 5.0 * top + top * top);
            t.body(
                &format!("ずれた円 {shift} {top}"),
                want,
                1,
                Model::new(|b| {
                    let s = [
                        circle(b, SketchPlane::Xy, 0.0, [0.0; 2], 5.0),
                        circle(b, SketchPlane::Xy, 20.0, [shift, 0.0], top),
                    ];
                    loft(b, &s, &[])
                })
                .made(),
            );
            let want = 20.0 / 3.0 * 4.0 * (25.0 + 5.0 * top + top * top);
            t.body(
                &format!("ずれた四角 {shift} {top}"),
                want,
                1,
                Model::new(|b| {
                    let s = [
                        lines(b, SketchPlane::Xy, 0.0, &rect([-5.0; 2], 10.0, 10.0), true),
                        lines(
                            b,
                            SketchPlane::Xy,
                            20.0,
                            &rect([shift - top, -top], 2.0 * top, 2.0 * top),
                            true,
                        ),
                    ];
                    loft(b, &s, &[])
                })
                .made(),
            );
        }
    }
    // 両側の案内線が、下ではまっすぐ立ち、上では水平になる四分の一の円弧
    let h = 5.0;
    for deg in [90.0f64, 60.0] {
        let (sn, cs) = deg.to_radians().sin_cos();
        let r = h / sn;
        let end = 10.0 - r * (1.0 - cs);
        let mut m = Model::new(|b| {
            let s = [
                lines(b, SketchPlane::Xy, 0.0, &rect([-10.0; 2], 20.0, 20.0), true),
                lines(
                    b,
                    SketchPlane::Xy,
                    h,
                    &rect([-end, -end], 2.0 * end, 2.0 * end),
                    true,
                ),
            ];
            let mut rails = vec![];
            for side in [1.0, -1.0] {
                let mut s = SketchBuilder::new(SketchPlane::Zx);
                let [c, p, q] = [[0.0, 10.0 - r], [0.0, 10.0], [h, end]]
                    .map(|p| s.fixed_point(p[0], side * p[1]));
                if side > 0.0 {
                    s.arc(c, q, p);
                } else {
                    s.arc(c, p, q);
                }
                rails.push(b.feature(kmb_sketch::SKETCH, "案内線", s.build()));
            }
            loft(b, &s, &rails)
        });
        let got = m.made();
        let prism =
            |w: &dyn Fn(f64) -> f64, v: &dyn Fn(f64) -> f64| integral(h, |z| 4.0 * w(z) * v(z));
        let arc = |z: f64| 10.0 - r + (r * r - z * z).max(0.0).sqrt();
        let line = |z: f64| 10.0 - (10.0 - end) * z / h;
        let (lo, hi) = (prism(&arc, &line), prism(&arc, &arc));
        let ok = match &got {
            Ok(m) => m.lumps == 1 && m.volume > lo * 0.999 && m.volume < hi * 1.001,
            Err(_) => true,
        };
        t.note(ok, format!("弧の案内線 {deg} 高さ {h}: {lo}〜{hi} {got:?}"));
    }
    t.done();
}
