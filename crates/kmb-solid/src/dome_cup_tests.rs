//! 穴や切り欠きのそばのドーム・割ったドーム・横穴のあるコップ・溝のある旋盤の形のシェルと、わずかに
//! ずれた形の切り取りと結合。確かめること:
//! - シェルの壁が打った厚さどおりになるか、理由つきで止まる。へこんだ辺(穴や溝の底の角、台の根元)の
//!   内側は、面を延ばした角か、辺から壁の厚さだけ離れた丸みのどちらかになる
//! - 曲がるスイープの足元の丸めの削除: 元の体積に戻るか、理由つきで止まる
//! - 床の高さがごくわずかに違う 2 本の溝と、0.15° 傾いた箱の足し引きは、体積が計算どおりになる
//! - 丸い穴の壁は「対象まで」の相手にできず、理由を言う。壁の中まで押し出せば同じ形になる

use super::edge_hard_tests::{On, Plane, block, cylinder, extrude};
use super::shell_wall_tests::shell_of;
use super::stubborn_shape_tests::{exact, exact_or_refused, is_truck, overlap};
use super::swept_hard_tests::{circle, lines, rect};
use super::tests::close;
use super::unasked_change_tests::{Made, Model};
use super::*;
use kmb_cad_modify::DELETE_FACES;
use kmb_cad_sweep::{PathRef, SWEEP, Sweep};
use kmb_core::{FeatureId, PointId, Ref};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

const UP: [f64; 3] = [0.0, 0.0, 1.0];
const BOTTOM: Plane = ([0.0, 0.0, -1.0], [0.0; 3]);

/// 体積が、内側の角を延ばした形か丸くつないだ形の計算値(`want(丸いか)`)に合うこと。
fn either(name: &str, got: Result<Made, String>, lumps: usize, want: impl Fn(bool) -> f64) {
    let m = got.unwrap_or_else(|e| panic!("{name}: {e}"));
    let want = [false, true].map(want);
    assert!(
        m.lumps == lumps && want.iter().any(|w| close(m.volume, *w, 1e-4)),
        "{name}: {m:?} 期待 {want:?}"
    );
}

/// 点 `at` で区切った間ごとの積分の和。端で曲がりのきつい関数も測れるように、端ほど細かく分ける。
fn pieces(at: &[f64], f: impl Fn(f64) -> f64) -> f64 {
    let n = 200;
    let mut at = at.to_vec();
    at.sort_by(f64::total_cmp);
    at.windows(2)
        .filter(|w| w[1] - w[0] > 1e-9)
        .map(|w| {
            let (mid, half) = ((w[0] + w[1]) / 2.0, (w[1] - w[0]) / 2.0);
            let to = |i: f64| mid - half * (PI * i / f64::from(n)).cos();
            let slice = |i| {
                let i = f64::from(i);
                f(to(i + 0.5)) * (to(i + 1.0) - to(i))
            };
            (0..n).map(slice).sum::<f64>()
        })
        .sum()
}

/// y について対称な空所の体積。`half(z, x)` は高さ z・位置 x での y の半分の長さ、`cuts(z)` は高さ z で
/// 長さの式が変わる x。
fn void(
    z: [f64; 2],
    z_cuts: &[f64],
    x: [f64; 2],
    cuts: impl Fn(f64) -> Vec<f64>,
    half: impl Fn(f64, f64) -> f64,
) -> f64 {
    let split = |ends: [f64; 2], inside: &[f64]| -> Vec<f64> {
        let inside = inside.iter().map(|c| c.clamp(ends[0], ends[1]));
        inside.chain(ends).collect()
    };
    2.0 * pieces(&split(z, z_cuts), |z| {
        pieces(&split(x, &cuts(z)), |x| half(z, x).max(0.0))
    })
}

/// 半径 `r` の円の、中心から `d` の所の弦の長さの半分。
fn chord(r: f64, d: f64) -> f64 {
    (r * r - d * d).max(0.0).sqrt()
}

/// 中心 (`x`, 0, `z`)・半径 `r` の上半分の球。
fn dome(b: &mut DocBuilder, on: Option<FeatureId>, x: f64, z: f64, r: f64) -> FeatureId {
    let mut k = SketchBuilder::new(SketchPlane::Zx);
    let [o, tip, side] = [[z, x], [z + r, x], [z, x + r]].map(|p| k.fixed_point(p[0], p[1]));
    k.line(o, tip);
    k.arc(o, tip, side);
    k.line(side, o);
    let profile = b.feature(kmb_sketch::SKETCH, "断面", k.build());
    let axis = Axis::Points {
        sketch: None,
        a: Some(PointId(o.0)),
        b: Some(PointId(tip.0)),
    };
    turn(b, profile, axis, on.map(|t| (t, Operation::Join)))
}

fn turn(b: &mut DocBuilder, profile: FeatureId, axis: Axis, on: On) -> FeatureId {
    let (target, operation) = on.map_or((None, Operation::New), |(t, o)| (Some(t), o));
    b.feature(
        REVOLVE,
        "回転",
        Revolve {
            profile: Some(profile),
            axis,
            angle: "360 deg".into(),
            operation,
            target,
            ..Default::default()
        },
    )
}

fn cut(p: FeatureId) -> On {
    Some((p, Operation::Cut))
}

/// 面 `open` を開けて(無ければ閉じたまま)、厚さ `t` のシェルにする。元の体積も返す。
fn shelled(
    open: &[Plane],
    t: f64,
    build: impl FnOnce(&mut DocBuilder) -> FeatureId,
) -> (f64, Result<Made, String>) {
    let mut m = Model::new(build);
    let before = m.made().unwrap().volume;
    let pick = match open {
        [] => vec![Ref::Body(m.last)],
        _ => (open.iter())
            .map(|p| serde_json::from_value(m.face(*p)).unwrap())
            .collect(),
    };
    m.add(SHELL, shell_of(pick, t));
    (before, m.made())
}

/// 50×40×10 の板に半径 10 のドームを載せ、根元から `gap` 離れた所(負なら根元に掛かる所)を半径 3 の穴か
/// 幅 8 の切り欠きで貫いた形。
#[test]
fn a_dome_on_a_plate_beside_a_hole_or_a_notch_takes_a_shell() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    for (hole, gap, t, open) in [
        (true, 0.2, 1.0, false),
        (true, -2.0, 2.0, true),
        (false, -2.0, 2.0, true),
    ] {
        let faces = [BOTTOM];
        let (before, got) = shelled(if open { &faces } else { &[] }, t, |b| {
            let p = block(b, None, [-25.0, -20.0], [25.0, 20.0], 0.0, 10.0);
            let p = dome(b, Some(p), -5.0, 10.0, 10.0);
            if hole {
                cylinder(b, cut(p), [8.0 + gap, 0.0], 3.0, -1.0, 40.0)
            } else {
                block(b, cut(p), [5.0 + gap, -4.0], [30.0, 4.0], -1.0, 40.0)
            }
        });
        let want = |round: bool| {
            // 板の中まで延びたドームの内側の半径と、穴か切り欠きのまわりの壁の半分の幅
            let ball = |z: f64| match z - 10.0 {
                d if d >= 0.0 => chord(10.0 - t, d),
                d if round => 10.0 - chord(t, d),
                _ => 10.0 - t,
            };
            let near = 5.0 + gap;
            let wall = |x: f64| match near - x {
                _ if hole => chord(3.0 + t, x - near - 3.0),
                d if d >= t => 0.0,
                d if round && d > 0.0 => 4.0 + chord(t, d),
                _ => 4.0 + t,
            };
            let sides = [near - t, near, near + 6.0 + t];
            let plate = void(
                [if open { 0.0 } else { t }, 10.0 - t],
                &[],
                [-25.0 + t, 25.0 - t],
                |_| sides.into(),
                |_, x| 20.0 - t - wall(x),
            );
            let inside = void(
                [10.0 - t, 20.0 - t],
                &[10.0],
                [-15.0, 5.0],
                |z| {
                    let r = ball(z);
                    [&sides[..], &[-5.0 - r, -5.0 + r, -5.0 + chord(r, 4.0 + t)]].concat()
                },
                |z, x| chord(ball(z), x + 5.0) - wall(x),
            );
            before - plate - inside
        };
        let name = format!("穴 {hole} すき間 {gap} 厚さ {t} 下を開ける {open}");
        either(&name, got, if open { 1 } else { 2 }, want);
    }
}

/// 半径 10・高さ 10 の円柱にドームを載せ、境のそばを横穴・縦穴・切り欠きで削った形。
#[test]
fn a_dome_on_a_post_beside_a_hole_or_a_notch_takes_a_shell() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Gone {
        /// 高さ z を x の向きに抜ける、半径 2 の穴
        Cross(f64),
        /// x から外・高さの間・半分の幅
        Notch(f64, [f64; 2], f64),
    }
    use Gone::*;
    for (gone, t, open) in [
        (Cross(7.0), 2.0, false),
        (Notch(7.0, [8.0, 13.0], 3.0), 2.0, true),
    ] {
        let faces = [BOTTOM];
        let (before, got) = shelled(if open { &faces } else { &[] }, t, |b| {
            let p = cylinder(b, None, [0.0; 2], 10.0, 0.0, 10.0);
            let p = dome(b, Some(p), 0.0, 10.0, 10.0);
            match gone {
                Cross(z) => {
                    let s = circle(b, SketchPlane::Yz, 0.0, [0.0, z], 2.0);
                    extrude(b, cut(p), s, -20.0, 40.0)
                }
                Notch(x, [lo, hi], w) => block(b, cut(p), [x, -w], [20.0, w], lo, hi - lo),
            }
        });
        let want = |round: bool| {
            let r = 10.0 - t;
            let ball = |z: f64| chord(r, (z - 10.0).max(0.0));
            let wall = |z: f64, x: f64| match gone {
                Cross(at) => chord(2.0 + t, z - at),
                Notch(at, [lo, hi], w) => {
                    let (dx, dz) = ((at - x).max(0.0), (lo - z).max(z - hi).max(0.0));
                    match round {
                        true if dx.hypot(dz) < t => w + chord(t, dx.hypot(dz)),
                        false if dx.max(dz) < t => w + t,
                        _ => 0.0,
                    }
                }
            };
            let z_cuts = match gone {
                Cross(z) => vec![10.0, z - 2.0 - t, z + 2.0 + t],
                Notch(_, [lo, hi], _) => vec![10.0, lo - t, lo, hi, hi + t],
            };
            let x_cuts = |z: f64| {
                let (at, w) = match gone {
                    Cross(_) => (vec![], wall(z, 0.0)),
                    Notch(x, _, w) => (vec![x - t, x], w + t),
                };
                let end = chord(ball(z), w);
                [&at[..], &[-ball(z), ball(z), -end, end]].concat()
            };
            let half = |z: f64, x: f64| chord(ball(z), x) - wall(z, x);
            let low = if open { 0.0 } else { t };
            before - void([low, 20.0 - t], &z_cuts, [-r, r], x_cuts, half)
        };
        let name = format!("{gone:?} 厚さ {t} 下を開ける {open}");
        either(&name, got, if open { 1 } else { 2 }, want);
    }
}

/// 半径 10 のドーム(`h` があれば円柱に載せる)を、平面 x = `at` で割った形。
#[test]
fn a_dome_cut_by_a_plane_takes_a_shell() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let side = |at: f64| -> Plane { ([-1.0, 0.0, 0.0], [at, 0.0, 0.0]) };
    for (h, at, t, open) in [
        (0.0, 0.0, 1.0, vec![BOTTOM]),
        (0.0, 0.0, 1.0, vec![BOTTOM, side(0.0)]),
        (0.0, 0.0, 2.0, vec![]),
        (0.0, 3.0, 1.0, vec![side(3.0)]),
        (0.0, -4.0, 2.0, vec![BOTTOM]),
        (6.0, 3.0, 1.0, vec![]),
        // 球が割った面の外へふくらむ側を開けると、内側の球を割った面まで延ばす
        (0.0, -4.0, 1.0, vec![side(-4.0)]),
    ] {
        let (before, got) = shelled(&open, t, |b| {
            let p = (h > 0.0).then(|| cylinder(b, None, [0.0; 2], 10.0, 0.0, h));
            let p = dome(b, p, 0.0, h, 10.0);
            block(b, cut(p), [-20.0, -20.0], [at, 20.0], -1.0, 40.0)
        });
        let r = 10.0 - t;
        let ball = |z: f64| chord(r, (z - h).max(0.0));
        let low = if open.contains(&BOTTOM) { 0.0 } else { t };
        let left = if open.contains(&side(at)) { at } else { at + t };
        let space = void(
            [low, h + r],
            &[h, h + chord(r, left)],
            [left, r],
            |z| vec![-ball(z), ball(z)],
            |z, x| chord(ball(z), x),
        );
        let name = format!("円柱 {h} 割る所 {at} 厚さ {t} 開ける {open:?}");
        let lumps = if open.is_empty() { 2 } else { 1 };
        if at < 0.0 && open.contains(&side(at)) {
            let why = ["シェルを作れません"];
            exact_or_refused(&name, got, before - space, lumps, &why);
        } else {
            exact(&name, got, before - space, lumps, 1e-4);
        }
    }
}

/// 半径 15・高さ 30 の丸い棒に、高さ 16 の横穴(貫くか、中心で止まる)を空け、上を開けてコップにする。
#[test]
fn a_round_cup_with_a_cross_hole_takes_a_thick_shell() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    for (from, r, t) in [
        (-20.0, 3.0, 5.0),
        (0.0, 5.0, 5.0),
        // 穴のまわりの壁が中を 2 つに分ける厚さ
        (-20.0, 3.0, 7.0),
    ] {
        let (before, got) = shelled(&[(UP, [0.0, 0.0, 30.0])], t, |b| {
            let p = cylinder(b, None, [0.0; 2], 15.0, 0.0, 30.0);
            let s = circle(b, SketchPlane::Yz, 0.0, [0.0, 16.0], r);
            extrude(b, cut(p), s, from, 20.0 - from)
        });
        let inner = 15.0 - t;
        let tube = |z: f64| chord(r + t, z - 16.0);
        let want = |round: bool| {
            let wall = |z: f64, x: f64| match from - x {
                d if d >= t => 0.0,
                d if round && d > 0.0 => chord(r + chord(t, d), z - 16.0),
                _ => tube(z),
            };
            let space = void(
                [t, 30.0],
                &[16.0 - r - t, 16.0 + r + t],
                [-inner, inner],
                |z| {
                    let end = chord(inner, tube(z));
                    vec![from - t, from, -end, end]
                },
                |z, x| chord(inner, x) - wall(z, x),
            );
            before - space
        };
        let name = format!("穴の始まり {from} 半径 {r} 厚さ {t}");
        if t < 7.0 {
            either(&name, got, 1, want);
        } else {
            exact_or_refused(&name, got, want(false), 1, &["シェルを作れません"]);
        }
    }
}

/// 外形 `outline`((z, 半径) の折れ線)から `t` だけ離れた所の、高さ `z` での半径。
fn inner_radius(outline: &[[f64; 2]], z: f64, t: f64) -> f64 {
    let mut least = f64::INFINITY;
    for w in outline.windows(2) {
        let ([a, p], [b, q]) = (w[0], w[1]);
        let (lo, hi) = (a.max(z - t), b.min(z + t));
        for i in 0..=100 {
            let u = lo + (hi - lo) * f64::from(i) / 100.0;
            if lo <= hi {
                let r = if b > a {
                    p + (q - p) * (u - a) / (b - a)
                } else {
                    p.min(q)
                };
                least = least.min(r - chord(t, u - z));
            }
        }
    }
    least
}

/// 溝のある、旋盤で削ったような形の端を開けたシェル。
#[test]
fn a_turned_wall_beside_a_groove_takes_a_shell() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    // 半径 20 の所を、高さ a から b まで半径 15 に削った溝
    let groove = |a: f64, b: f64| {
        vec![
            [0.0, 20.0],
            [a, 20.0],
            [a, 15.0],
            [b, 15.0],
            [b, 20.0],
            [40.0, 20.0],
        ]
    };
    let step = vec![
        [0.0, 20.0],
        [30.0, 20.0],
        [30.0, 10.0],
        [33.0, 10.0],
        [33.0, 12.0],
        [60.0, 12.0],
    ];
    let cone = vec![
        [0.0, 20.0],
        [30.0, 12.0],
        [30.0, 9.0],
        [34.0, 9.0],
        [34.0, 12.0],
        [50.0, 12.0],
    ];
    for (name, outline, t, made) in [
        ("段の根元の溝", step.clone(), 2.0, true),
        ("段の根元の溝", step, 5.0, true),
        ("円錐の端の溝", cone.clone(), 2.0, true),
        ("円錐の端の溝", cone, 4.0, true),
        ("口のそばの溝", groove(30.0, 34.0), 4.0, true),
        ("口のそばの溝", groove(30.0, 34.0), 7.0, true),
        ("底のそばの溝", groove(6.0, 10.0), 2.0, true),
        ("底のそばの溝", groove(6.0, 10.0), 3.0, true),
        ("底のそばの溝", groove(6.0, 10.0), 5.0, false),
    ] {
        let top = outline[outline.len() - 1][0];
        let (before, got) = shelled(&[(UP, [0.0, 0.0, top])], t, |b| {
            let mut pts = vec![[0.0, 0.0]];
            pts.extend(&outline);
            pts.push([top, 0.0]);
            let s = lines(b, SketchPlane::Zx, 0.0, &pts, true);
            turn(b, s, Axis::OriginZ, None)
        });
        let want = |round: bool| {
            // 角を延ばした形は、それぞれの線を t だけ内へ動かした所のうち、いちばん内側
            let sharp = |z: f64| {
                (outline.windows(2))
                    .filter(|w| w[1][0] > w[0][0] && z > w[0][0] - t && z < w[1][0] + t)
                    .map(|w| {
                        let slope = (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]);
                        w[0][1] + slope * (z - w[0][0]) - t * slope.hypot(1.0)
                    })
                    .fold(f64::INFINITY, f64::min)
            };
            let mut at: Vec<f64> = (outline.iter())
                .flat_map(|p| [p[0] - t, p[0], p[0] + t])
                .filter(|z| (t..=top).contains(z))
                .collect();
            at.extend([t, top]);
            let radius = |z| {
                if round {
                    inner_radius(&outline, z, t)
                } else {
                    sharp(z)
                }
            };
            before - pieces(&at, |z| PI * radius(z).powi(2))
        };
        let name = format!("{name} 厚さ {t}");
        if made {
            either(&name, got, 1, want);
        } else {
            exact_or_refused(&name, got, want(true), 1, &["シェルを作れません"]);
        }
    }
}

/// 板から円弧に沿って曲がって立ち上がるスイープの、足元の丸めを面の削除で消す。
#[test]
fn deleting_the_round_at_the_foot_of_a_bent_sweep_is_exact_or_refused() {
    if is_truck() {
        kmb_contract::skip!("truck はスイープを作れない");
    }
    for round in [true, false] {
        let mut m = Model::new(|b| {
            let p = block(b, None, [-30.0, -20.0], [40.0, 20.0], 0.0, 10.0);
            let profile = if round {
                circle(b, SketchPlane::Xy, 10.0, [0.0; 2], 4.0)
            } else {
                lines(
                    b,
                    SketchPlane::Xy,
                    10.0,
                    &rect([-4.0, -4.0], 8.0, 8.0),
                    true,
                )
            };
            let mut k = SketchBuilder::new(SketchPlane::Zx);
            let (s, c) = 60f64.to_radians().sin_cos();
            let [from, to, center] = [
                [10.0, 0.0],
                [10.0 + 20.0 * s, 20.0 * (1.0 - c)],
                [10.0, 20.0],
            ]
            .map(|p| k.fixed_point(p[0], p[1]));
            k.arc(center, from, to);
            let sketch = b.feature(kmb_sketch::SKETCH, "経路", k.build());
            b.feature(
                SWEEP,
                "スイープ",
                Sweep {
                    profile,
                    regions: vec![],
                    path: Some(PathRef {
                        sketch,
                        entity: None,
                    }),
                    operation: Operation::Join,
                    target: Some(p),
                    twist: None,
                    scale: None,
                },
            )
        });
        let name = format!("丸い断面 {round}");
        let area = if round { PI * 16.0 } else { 64.0 };
        let want = 28_000.0 + area * 20.0 * 60f64.to_radians();
        exact(&name, m.made(), want, 1, 1e-6);
        let old: Vec<String> = m.faces().into_iter().map(|f| f.name).collect();
        let top = m.face((UP, [0.0, 0.0, 10.0]))["face"].clone();
        let id = m.last.0;
        let edges: Vec<Json> = (old.iter())
            .filter(|f| f.starts_with(&format!("f{id}:side")))
            .map(|f| json!({"kind": "edge", "feature": id, "faces": [top, f]}))
            .collect();
        m.finish_edges(super::unasked_change_tests::How::Round, &[(edges, 2.0)]);
        assert!(m.made().unwrap().volume > want + 10.0);
        let rounds: Vec<Json> = (m.faces().into_iter())
            .filter(|f| !old.contains(&f.name))
            .map(|f| json!({"kind": "face", "feature": m.last.0, "face": f.name}))
            .collect();
        m.add(DELETE_FACES, json!({"faces": rounds}));
        exact_or_refused(&name, m.made(), want, 1, &["交わらせられません"]);
    }
}

/// 60×40×10 の板に、幅 8・深さ 5 の溝と、床の高さが `e` だけ違う 2 本目の溝を切る。
#[test]
fn two_slots_with_almost_the_same_floor_are_cut_exactly() {
    if is_truck() {
        kmb_contract::skip!("truck はほぼ同じ平面の面のブーリアンが安定しない");
    }
    for e in [1e-2, 1e-4, -1e-4, 1e-6, -1e-6] {
        // 2 本目の溝の範囲と、1 本目と重なる面積
        for (name, [p, q], both) in [
            ("直角に交わる", [[-4.0, -20.0], [4.0, 20.0]], 64.0),
            ("側面で触れる", [[-30.0, 4.0], [30.0, 12.0]], 0.0),
            ("並んで重なる", [[-30.0, 0.0], [30.0, 12.0]], 240.0),
            ("半分だけ同じ", [[0.0, -4.0], [30.0, 4.0]], 240.0),
        ] {
            let mut m = Model::new(|b| {
                let body = block(b, None, [-30.0, -20.0], [30.0, 20.0], 0.0, 10.0);
                let body = block(b, cut(body), [-30.0, -4.0], [30.0, 4.0], 5.0, 6.0);
                block(b, cut(body), p, q, 5.0 + e, 6.0)
            });
            let area = (q[0] - p[0]) * (q[1] - p[1]);
            let want = 24_000.0 - 2400.0 - area * (5.0 - e) + both * (5.0 - e.max(0.0));
            exact(&format!("{name} {e:e}"), m.made(), want, 1, 2e-7);
        }
    }
}

/// 20×40×30 の箱に、0.15° 傾いた箱を足し引きする。どちらも (z, x) の長方形を y に押し出した形。
#[test]
fn a_box_tilted_by_a_hair_is_joined_and_cut_exactly() {
    if is_truck() {
        kmb_contract::skip!("truck はほぼ同じ平面の面のブーリアンが安定しない");
    }
    let base = [[0.0, 0.0], [20.0, 0.0], [20.0, 40.0], [0.0, 40.0]];
    for deg in [0.15f64, -0.15] {
        let (s, c) = deg.to_radians().sin_cos();
        // 傾ける角の位置と、z・x の長さ
        for (name, p, l, w) in [
            ("角だけ沈めて載せる", [20.0, 0.0], 15.0, 40.0),
            ("浅く沈める", [19.95, 0.0], 15.0, 40.0),
            ("貫く", [5.0, -10.0], 10.0, 60.0),
            ("同じ大きさ", [0.0, 0.0], 20.0, 40.0),
        ] {
            let tilted = [[0.0, 0.0], [l, 0.0], [l, w], [0.0, w]]
                .map(|[u, v]| [p[0] + u * c - v * s, p[1] + u * s + v * c]);
            let both = overlap([base, tilted]);
            // y の向きの側面がそろう箱と、内に収まる箱
            for (y, d) in [(0.0, 30.0), (5.0, 20.0)] {
                for (op, want) in [
                    (Operation::Join, 24_000.0 + (l * w - both) * d),
                    (Operation::Cut, 24_000.0 - both * d),
                ] {
                    let mut m = Model::new(|b| {
                        let a = lines(b, SketchPlane::Zx, 0.0, &base, true);
                        let a = extrude(b, None, a, 0.0, 30.0);
                        let t = lines(b, SketchPlane::Zx, 0.0, &tilted, true);
                        extrude(b, Some((a, op)), t, y, d)
                    });
                    let m = m
                        .made()
                        .unwrap_or_else(|e| panic!("{name} {deg} {op:?}: {e}"));
                    assert!(
                        close(m.volume, want, 1e-7),
                        "{name} {deg} {op:?}: {m:?} {want}"
                    );
                }
            }
        }
    }
}

/// 60×40×10 の板の半径 10 の穴の壁へ、穴の中からはリブを、板の外からは溝を届かせる。
#[test]
fn a_round_wall_is_refused_as_the_end_and_going_past_it_works() {
    if is_truck() {
        kmb_contract::skip!("truck は薄い壁を穴の壁まで足せない");
    }
    // 幅 6・高さ 6 の帯の、穴の中にある体積
    let inside = 6.0 * 2.0 * pieces(&[0.0, 3.0], |y| chord(10.0, y));
    let holed = 24_000.0 - 1000.0 * PI;
    for (op, from, to, want) in [
        (Operation::Join, 0.0, 15.0, holed + inside),
        (Operation::Cut, -30.0, -5.0, holed - 36.0 * 30.0 + inside),
    ] {
        for to_wall in [true, false] {
            let mut m = Model::new(|b| {
                let p = block(b, None, [-30.0, -20.0], [30.0, 20.0], 0.0, 10.0);
                cylinder(b, cut(p), [0.0; 2], 10.0, 0.0, 10.0)
            });
            let body = m.last;
            let curved = m.faces().into_iter().find(|f| f.planar.is_none());
            let wall = curved.unwrap().name;
            let mut s = SketchBuilder::new(SketchPlane::Yz);
            let p = rect([-3.0, 2.0], 6.0, 6.0).map(|p| s.fixed_point(p[0], p[1]));
            for i in 0..4 {
                s.line(p[i], p[(i + 1) % 4]);
            }
            let mut s = s.build();
            s.offset = Some(format!("{from} mm"));
            m.add(kmb_sketch::SKETCH, serde_json::to_value(s).unwrap());
            let mut e = Extrude {
                profile: Some(m.last),
                distance: format!("{} mm", to - from),
                operation: op,
                target: Some(body),
                ..Default::default()
            };
            if to_wall {
                e.extent = kmb_cad::Extent::ToFace;
                e.to_face = Some(ToFace {
                    feature: body,
                    face: wall,
                    vertex: None,
                    datum: false,
                });
            }
            m.add(EXTRUDE, serde_json::to_value(e).unwrap());
            if to_wall {
                let e = m.made().unwrap_err();
                assert!(e.contains("平らではありません"), "{op:?}: {e}");
            } else {
                exact(&format!("{op:?}"), m.made(), want, 1, 1e-6);
            }
        }
    }
}
