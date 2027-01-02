//! 断られたり、計算が長く終わらなかったりしやすい形。確かめること:
//! - ネジ穴のある箱の厚いシェル: 1 つの穴は厚さの入る範囲で作れ、四隅の穴は作れるか理由つきで止まる
//! - 狭い角度で枝分かれする丸棒のシェル: 内側の面を切り違えた形を返さず、作れるか理由つきで止まる
//! - 止まり穴の底を越える円錐の面の移動: 底の下に余分な溝を作らない
//! - 板を 1 周する面取りの削除、穴とほぼ同じ太さのピンの切り取り
//! - 50 回ねじるスイープの体積(速さは形の核の側の試験が比で見る)
//! - 上の形への勾配と薄い板の足し
//!
//! 体積を寸法から求めた値と比べる。

use super::edge_hard_tests::{Plane, block, cylinder, integral};
use super::shell_wall_tests::shell_of;
use super::swept_hard_tests::{circle, lines, rect};
use super::tests::close;
use super::unasked_change_tests::{Made, Model};
use super::*;
use kmb_cad_modify::DELETE_FACES;
use kmb_cad_sweep::{PathRef, SWEEP, Sweep};
use kmb_core::kernel::{cross, dot};
use kmb_core::{FeatureId, PointId, Ref};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

/// ネジ穴のある箱の大きさ
const SIZE: [f64; 3] = [60.0, 40.0, 20.0];
const TOP: Plane = ([0.0, 0.0, 1.0], [0.0, 0.0, 20.0]);
const BOTTOM: Plane = ([0.0, 0.0, -1.0], [0.0; 3]);
const LEFT: Plane = ([-1.0, 0.0, 0.0], [0.0; 3]);
/// M8 の下穴の半径
const TAP: f64 = 3.4;
const CORNERS: [[f64; 2]; 4] = [[8.0, 8.0], [52.0, 8.0], [52.0, 32.0], [8.0, 32.0]];

pub(super) fn is_truck() -> bool {
    super::tests::TestKernel::new().is_truck()
}

/// 作れて、離れた塊が `lumps` 個、体積が相対 `rel` で合うこと。
pub(super) fn exact(name: &str, got: Result<Made, String>, want: f64, lumps: usize, rel: f64) {
    let m = got.unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(
        close(m.volume, want, rel) && m.lumps == lumps,
        "{name}: {m:?} 期待 {want}"
    );
}

/// 作れるなら [`exact`] のとおりで、作れないなら止まり、理由に `why` のどれかを含むこと。
pub(super) fn exact_or_refused(
    name: &str,
    got: Result<Made, String>,
    want: f64,
    lumps: usize,
    why: &[&str],
) {
    match got {
        Err(e) => assert!(why.iter().any(|w| e.contains(w)), "{name}: {e}"),
        got => exact(name, got, want, lumps, 1e-5),
    }
}

/// 箱の上の面から、点 `at` に M8 のネジ穴
fn tapped(b: &mut DocBuilder, body: FeatureId, at: &[[f64; 2]], depth: Option<f64>) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::face(body, format!("f{}:end", body.0)));
    let o = s.fixed_point(0.0, 0.0);
    let ids: Vec<PointId> = at
        .iter()
        .map(|p| {
            let c = s.point_from(o, &format!("{} mm", p[0]), &format!("{} mm", p[1]), *p);
            PointId(c.0)
        })
        .collect();
    let hs = b.feature(kmb_sketch::SKETCH, "穴の位置", s.build());
    b.feature(
        HOLE,
        "穴",
        Hole {
            points: ids,
            tap: Tap::Tapped,
            size: Some("M8".into()),
            depth: depth.map(|d| format!("{d} mm")),
            ..Hole::new(body, hs)
        },
    )
}

fn tapped_box(at: &[[f64; 2]], depth: Option<f64>) -> Model {
    Model::new(|b| {
        let p = block(b, None, [0.0; 2], [SIZE[0], SIZE[1]], 0.0, SIZE[2]);
        tapped(b, p, at, depth)
    })
}

/// 内側の長方形から、穴の中心から r の円の和を引いた面積
fn void_area(at: &[[f64; 2]], t: f64, r: f64) -> f64 {
    let n = 200_000;
    let (w, h) = (SIZE[0] - 2.0 * t, SIZE[1] - 2.0 * t);
    (0..n)
        .map(|i| {
            let x = t + w * (i as f64 + 0.5) / n as f64;
            let mut cuts: Vec<(f64, f64)> = at
                .iter()
                .filter_map(|c| {
                    let d = r * r - (x - c[0]).powi(2);
                    (d > 0.0).then(|| {
                        (
                            (c[1] - d.sqrt()).clamp(t, t + h),
                            (c[1] + d.sqrt()).clamp(t, t + h),
                        )
                    })
                })
                .collect();
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut free = h;
            let mut e = t;
            for (a, b) in cuts {
                let a = a.max(e);
                if b > a {
                    free -= b - a;
                    e = b;
                }
            }
            free
        })
        .sum::<f64>()
        * w
        / n as f64
}

/// ネジ穴のある箱を、上の面を開けて(`open`)か開けずに、厚さ `t` のシェルにする。体積の計算値も返す。
fn shelled(at: &[[f64; 2]], depth: Option<f64>, t: f64, open: bool) -> (Model, f64) {
    let mut m = tapped_box(at, depth);
    let before = m.made().unwrap().volume;
    let pick = if open {
        serde_json::from_value::<Ref>(m.face(TOP)).unwrap()
    } else {
        Ref::Body(m.last)
    };
    let top = if open { SIZE[2] } else { SIZE[2] - t };
    // 止まり穴の底の下にも壁の厚さが残る
    let floor = depth.map_or(t, |d| (SIZE[2] - d - t).clamp(t, top));
    let void = void_area(at, t, TAP + t) * (top - floor) + void_area(&[], t, 0.0) * (floor - t);
    m.add(SHELL, shell_of(vec![pick], t));
    (m, before - void)
}

#[test]
fn a_tapped_box_takes_a_thick_shell() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let middle = [[30.0, 20.0]];
    for (depth, t, open) in [
        (None, 2.0, true),
        (None, 7.0, true),
        (None, 7.0, false),
        (Some(10.0), 5.0, true),
    ] {
        let (mut m, want) = shelled(&middle, depth, t, open);
        let lumps = if open { 1 } else { 2 };
        let name = format!("深さ {depth:?} 厚さ {t} 上を開ける {open}");
        exact(&name, m.made(), want, lumps, 1e-6);
    }
    let (mut m, want) = shelled(&CORNERS, None, 2.0, true);
    exact("四隅 厚さ 2", m.made(), want, 1, 1e-6);
    // 壁と穴のまわりの柱が重なる厚さ
    let (mut m, want) = shelled(&CORNERS, None, 5.0, true);
    exact_or_refused("四隅 厚さ 5", m.made(), want, 1, &["重なる所があります"]);
}

/// Zx 平面で、点 `p` から向き `deg`(z 軸から)へ長さ `l` の丸棒(軸のまわりに半分の長方形を回す)
fn rod(
    b: &mut DocBuilder,
    on: Option<FeatureId>,
    p: [f64; 2],
    deg: f64,
    l: f64,
    r: f64,
) -> FeatureId {
    let (s, c) = deg.to_radians().sin_cos();
    let at = |u: f64, v: f64| [p[0] + u * c - v * s, p[1] + u * s + v * c];
    let q = [at(0.0, 0.0), at(l, 0.0), at(l, r), at(0.0, r)];
    let mut k = SketchBuilder::new(SketchPlane::Zx);
    let ids = q.map(|p| k.fixed_point(p[0], p[1]));
    for i in 0..4 {
        k.line(ids[i], ids[(i + 1) % 4]);
    }
    let profile = b.feature(kmb_sketch::SKETCH, "断面", k.build());
    b.feature(
        REVOLVE,
        "丸棒",
        Revolve {
            profile: Some(profile),
            axis: Axis::Points {
                sketch: None,
                a: Some(PointId(ids[0].0)),
                b: Some(PointId(ids[1].0)),
            },
            angle: "360 deg".into(),
            operation: if on.is_some() {
                Operation::Join
            } else {
                Operation::New
            },
            target: on,
            ..Default::default()
        },
    )
}
/// 丸棒の (始まり, 角度, 長さ, 半径)。軸はどれも Zx 平面の上
type Rod = ([f64; 2], f64, f64, f64);

fn rods_model(rods: [Rod; 2]) -> Model {
    let [(p, a, l, r), (p2, a2, l2, r2)] = rods;
    Model::new(|b| {
        let body = rod(b, None, p, a, l, r);
        rod(b, Some(body), p2, a2, l2, r2)
    })
}

/// 2 つの凸の四角形(点は反時計まわり)が重なる所の面積。
pub(super) fn overlap(quads: [[[f64; 2]; 4]; 2]) -> f64 {
    let mut both = quads[0].to_vec();
    for i in 0..4 {
        let (p, q) = (quads[1][i], quads[1][(i + 1) % 4]);
        let side = |x: [f64; 2]| (q[0] - p[0]) * (x[1] - p[1]) - (q[1] - p[1]) * (x[0] - p[0]);
        let mut inside = vec![];
        for j in 0..both.len() {
            let (x, y) = (both[j], both[(j + 1) % both.len()]);
            let (sx, sy) = (side(x), side(y));
            if sx >= 0.0 {
                inside.push(x);
            }
            if (sx >= 0.0) != (sy >= 0.0) {
                let f = sx / (sx - sy);
                inside.push([x[0] + f * (y[0] - x[0]), x[1] + f * (y[1] - x[1])]);
            }
        }
        both = inside;
    }
    let twice = |i: usize| {
        let (a, b) = (both[i], both[(i + 1) % both.len()]);
        a[0] * b[1] - a[1] * b[0]
    };
    (0..both.len()).map(twice).sum::<f64>() / 2.0
}

/// 2 本の丸棒の和の体積。
fn rods_volume(rods: [Rod; 2]) -> f64 {
    // 軸の平面から高さ h で切った断面は、2 つの長方形の和
    let slice = |h: f64| {
        let widths = rods.map(|(_, _, _, r)| (r * r - h * h).max(0.0).sqrt());
        let quads = [0, 1].map(|i| {
            let ((p, deg, l, _), w) = (rods[i], widths[i]);
            let (s, c) = deg.to_radians().sin_cos();
            [[0.0, -w], [l, -w], [l, w], [0.0, w]]
                .map(|[u, v]| [p[0] + u * c - v * s, p[1] + u * s + v * c])
        });
        let area = |i: usize| 2.0 * widths[i] * rods[i].2;
        area(0) + area(1) - overlap(quads)
    };
    let r = rods[0].3.max(rods[1].3);
    2.0 * integral(PI / 2.0, |a| slice(r * a.sin()) * r * a.cos())
}

/// 長さ 60・半径 4 の棒の途中から、半径 `r` の棒が角度 `deg` で枝分かれした形の、両方の先を開けて
/// 厚さ `t` のシェルにする。体積の計算値も返す。
fn branched(deg: f64, r: f64, t: f64) -> (Model, f64) {
    let rods: [Rod; 2] = [([0.0; 2], 0.0, 60.0, 4.0), ([10.0, 0.0], deg, 50.0, r)];
    let mut m = rods_model(rods);
    let before = rods_volume(rods);
    exact("丸棒", m.made(), before, 1, 1e-6);
    let (s, c) = deg.to_radians().sin_cos();
    let far = ([s, 0.0, c], [50.0 * s, 0.0, 10.0 + 50.0 * c]);
    let open = [([0.0, 0.0, 1.0], [0.0, 0.0, 60.0]), far]
        .map(|p| serde_json::from_value(m.face(p)).unwrap());
    m.add(SHELL, shell_of(open.into(), t));
    // 中は、根元の側だけ厚さの分短い、細い棒の和
    let [(p, a, l, r1), (p2, a2, l2, r2)] = rods;
    let hollow = rods_volume([([p[0] + t, p[1]], a, l - t, r1 - t), (p2, a2, l2, r2 - t)]);
    (m, before - hollow)
}

#[test]
fn a_shell_of_rods_meeting_at_a_narrow_angle_is_exact_or_refused() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    // 太さが同じだと、内側の面の交わりの線が 1 点で枝分かれする
    for (deg, r, t) in [(10.0, 4.0, 1.0), (10.0, 3.5, 1.0)] {
        let (mut m, want) = branched(deg, r, t);
        let why = ["正しく切れません", "重なる所があります"];
        let name = format!("{deg}° 半径 {r} 厚さ {t}");
        exact_or_refused(&name, m.made(), want, 1, &why);
    }
}

/// 40×40×20 の板に、上から、半径 `r1` から深さ `step` で `r2` まで細くなり、そこから深さ `floor` まで
/// まっすぐな止まり穴を空ける。
fn stepped_hole(r1: f64, r2: f64, step: f64, floor: f64) -> Model {
    Model::new(|b| {
        let p = block(b, None, [-20.0; 2], [20.0; 2], 0.0, 20.0);
        let mut k = SketchBuilder::new(SketchPlane::Zx);
        let pts = [
            [20.0, 0.0],
            [20.0, r1],
            [20.0 - step, r2],
            [20.0 - floor, r2],
            [20.0 - floor, 0.0],
        ]
        .map(|p| k.fixed_point(p[0], p[1]));
        for i in 0..pts.len() {
            k.line(pts[i], pts[(i + 1) % pts.len()]);
        }
        let profile = b.feature(kmb_sketch::SKETCH, "断面", k.build());
        b.feature(
            REVOLVE,
            "穴",
            Revolve {
                profile: Some(profile),
                axis: Axis::OriginZ,
                angle: "360 deg".into(),
                operation: Operation::Cut,
                target: Some(p),
                ..Default::default()
            },
        )
    })
}

#[test]
fn moving_a_cone_past_the_floor_of_its_hole_cuts_no_groove() {
    if is_truck() {
        kmb_contract::skip!("truck は面のオフセットを作れない");
    }
    // 最後の 1 つのほかは、延ばした円錐が底より下へ出る
    for (step, floor, d) in [
        (4.0, 6.0, -4.0),
        (8.0, 12.0, -4.0),
        (4.0, 6.0, -2.0),
        (4.0, 10.0, 2.0),
    ] {
        let mut m = stepped_hole(8.0, 4.0, step, floor);
        let cone = cones(&mut m);
        m.offset(&cone, d);
        let slope: f64 = 4.0 / step;
        let top = 8.0 - d * slope.hypot(1.0);
        let hole = integral(floor, |z| PI * (top - slope * z).max(4.0).powi(2));
        let name = format!("円錐 {step}/{floor} を {d}");
        exact(&name, m.made(), 32_000.0 - hole, 1, 2e-6);
        // 体積が合っても網が崩れていないこと
        let kmb_core::Value::Shape(h) = m.outputs().unwrap()["body"] else {
            panic!("形が無い")
        };
        let mesh = m.k.mesh(h, 0.01).unwrap();
        let at = |v: u32| mesh.positions[v as usize].map(f64::from);
        let volume: f64 = mesh
            .triangles
            .iter()
            .map(|t| dot(at(t[0]), cross(at(t[1]), at(t[2]))) / 6.0)
            .sum();
        assert!(close(volume, 32_000.0 - hole, 1e-3), "{name}: 網 {volume}");
    }
    // 円錐が穴の中へ出て、上の縁が残る段より細くなる量
    let mut m = stepped_hole(8.0, 4.0, 4.0, 10.0);
    let cone = cones(&mut m);
    let e = m.offset(&cone, 4.0).made().unwrap_err();
    assert!(e.contains("動かす量が大きすぎる"), "{e}");
}

/// z 軸まわりの円錐の面(上と下の縁の半径が違う面)。
fn cones(m: &mut Model) -> Vec<Json> {
    let kmb_core::Value::Shape(h) = m.outputs().unwrap()["body"] else {
        panic!("形が無い")
    };
    let flat: Vec<String> = (m.faces().into_iter())
        .filter(|f| f.planar.is_some())
        .map(|f| f.name)
        .collect();
    let mesh = m.k.mesh(h, 0.05).unwrap();
    let radii = |i: usize| {
        (mesh.triangles.iter().zip(&mesh.triangle_faces))
            .filter(move |(_, f)| **f as usize == i)
            .flat_map(|(t, _)| t.map(|v| mesh.positions[v as usize]))
            .map(|p| p[0].hypot(p[1]))
    };
    (mesh.face_names.iter().enumerate())
        .filter(|(i, name)| {
            let (low, high) = (
                radii(*i).fold(f32::MAX, f32::min),
                radii(*i).fold(0.0, f32::max),
            );
            !flat.contains(name) && high - low > 0.1
        })
        .map(|(_, name)| json!({"kind": "face", "feature": m.last.0, "face": name}))
        .collect()
}

#[test]
fn deleting_a_chamfer_around_a_plate_brings_the_edges_back() {
    if is_truck() {
        kmb_contract::skip!("truck は面の削除を作れない");
    }
    let chamfer = |m: &mut Model, faces: &[Plane]| {
        let (id, before) = (m.last.0, m.faces());
        let faces: Vec<Json> = faces.iter().map(|p| m.face(*p)["face"].clone()).collect();
        m.add(
            CHAMFER,
            json!({"target": id, "faces": faces, "arcs": true, "distance": "2 mm"}),
        );
        let old: Vec<String> = before.into_iter().map(|f| f.name).collect();
        (m.faces().into_iter())
            .filter(|f| !old.contains(&f.name))
            .map(|f| json!({"kind": "face", "feature": m.last.0, "face": f.name}))
            .collect::<Vec<_>>()
    };
    for sides in [&[TOP][..], &[TOP, BOTTOM]] {
        let mut m = Model::new(|b| block(b, None, [0.0; 2], [40.0, 30.0], 0.0, 20.0));
        let slants = chamfer(&mut m, sides);
        assert_eq!(slants.len(), 4 * sides.len());
        assert!(m.made().unwrap().volume < 23_900.0);
        m.add(DELETE_FACES, json!({"faces": slants}));
        exact("板", m.made(), 24_000.0, 1, 1e-6);
    }
    // 円く回る面取りは円錐の面 1 枚になる。作れないなら理由を言う
    let mut m = Model::new(|b| cylinder(b, None, [0.0; 2], 15.0, 0.0, 20.0));
    chamfer(&mut m, &[TOP]);
    let cone = cones(&mut m);
    assert_eq!(cone.len(), 1);
    m.add(DELETE_FACES, json!({"faces": cone}));
    let want = PI * 225.0 * 20.0;
    exact_or_refused("円板", m.made(), want, 1, &["交わらせられません"]);
}

#[test]
fn cutting_a_pin_almost_the_size_of_its_hole_leaves_the_exact_volume() {
    if is_truck() {
        kmb_contract::skip!("truck は太さの近い円柱のブーリアンが安定しない");
    }
    let plate = 40.0 * 30.0 * 10.0;
    // ピンは板を突き抜ける物と、深さの途中から始まる物
    for (e, z, h) in [
        (1e-1, -5.0, 20.0),
        (1e-4, -5.0, 20.0),
        (1e-6, 0.0, 10.0),
        (0.0, -5.0, 20.0),
        (-1e-4, -5.0, 20.0),
        (1e-4, 4.0, 6.0),
        (-1e-6, 4.0, 6.0),
    ] {
        let pin = |x: f64| {
            Model::new(|b| {
                let p = block(b, None, [0.0; 2], [40.0, 30.0], 0.0, 10.0);
                let p = cylinder(b, Some((p, Operation::Cut)), [20.0, 15.0], 5.0, 0.0, 10.0);
                cylinder(
                    b,
                    Some((p, Operation::Cut)),
                    [20.0 + x, 15.0],
                    5.0 + e,
                    z,
                    h,
                )
            })
        };
        let inside = h.min(10.0);
        let hole = PI * (25.0 * (10.0 - inside) + (5.0 + e.max(0.0)).powi(2) * inside);
        let name = format!("太さの差 {e:e} 深さ {h}");
        exact(&name, pin(0.0).made(), plate - hole, 1, 1e-6);
        // 中心が 0.005 ずれると、2 つの円は縁のすぐ近くで交わる。三日月の面積は幅 0.005 × 直径 10
        if e.abs() < 1e-3 {
            let want = plate - hole - 0.05 * inside;
            match pin(0.005).made() {
                Ok(m) => assert!(close(m.volume, want, 1e-6), "{name} ずれ: {m:?} {want}"),
                Err(e) => assert!(e.contains("つながりません"), "{name} ずれ: {e}"),
            }
        }
    }
}

fn twisted(shape: &str, turns: f64) -> Model {
    Model::new(|b| {
        let profile = match shape {
            "四角" => lines(b, SketchPlane::Xy, 0.0, &rect([-2.0, -2.0], 4.0, 4.0), true),
            _ => circle(b, SketchPlane::Xy, 0.0, [3.0, 0.0], 1.0),
        };
        let path = lines(b, SketchPlane::Zx, 0.0, &[[0.0, 0.0], [100.0, 0.0]], false);
        b.feature(
            SWEEP,
            "スイープ",
            Sweep {
                profile,
                regions: vec![],
                path: Some(PathRef {
                    sketch: path,
                    entity: None,
                }),
                operation: Operation::New,
                target: None,
                twist: Some(format!("{} deg", 360.0 * turns)),
                scale: None,
            },
        )
    })
}

#[test]
fn a_sweep_twisted_fifty_times_keeps_its_volume() {
    if is_truck() {
        kmb_contract::skip!("truck はスイープを作れない");
    }
    // ねじっても断面積は変わらない。面は 10° ごとの断面を通る近似なので、その分だけずれる
    exact("四角", twisted("四角", 50.0).made(), 1600.0, 1, 2e-3);
    exact("円", twisted("円", 50.0).made(), PI * 100.0, 1, 2e-3);
}

/// 多角形 `corners` を高さ `z` から `h` だけ押し出した板を足す。
fn add_plate(m: &mut Model, plane: SketchPlane, corners: &[[f64; 2]], z: f64, h: f64) {
    let target = m.last;
    let mut s = SketchBuilder::new(plane);
    let ids: Vec<_> = (corners.iter())
        .map(|p| s.fixed_point(p[0], p[1]))
        .collect();
    for i in 0..ids.len() {
        s.line(ids[i], ids[(i + 1) % ids.len()]);
    }
    m.add(kmb_sketch::SKETCH, serde_json::to_value(s.build()).unwrap());
    let plate = Extrude {
        profile: Some(m.last),
        distance: format!("{h} mm"),
        start: Start::Offset,
        start_offset: Some(format!("{z} mm")),
        operation: Operation::Join,
        target: Some(target),
        ..Default::default()
    };
    m.add(EXTRUDE, serde_json::to_value(plate).unwrap());
}

#[test]
fn a_draft_and_a_rib_go_onto_these_shapes() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let middle = [[30.0, 20.0]];
    // 左の面を傾き 0.2 で内へ倒す。高さ h で 0.2 h だけ減る
    let drafted = 0.5 * 0.2 * 20.0 * 20.0 * 40.0;
    let mut m = tapped_box(&middle, None);
    let want = m.made().unwrap().volume - drafted;
    let side = [m.face(LEFT)];
    exact(
        "ネジ穴の箱の勾配",
        m.draft(&side, 0.2).made(),
        want,
        1,
        1e-6,
    );
    let (mut m, want) = shelled(&middle, None, 5.0, true);
    let side = [m.face(LEFT)];
    exact(
        "シェルの勾配",
        m.draft(&side, 0.2).made(),
        want - drafted,
        1,
        1e-6,
    );

    // 中の空所(5〜55)を渡る、厚さ 2 の薄い板。端は壁に 1 mm 入る
    let (mut m, want) = shelled(&middle, None, 5.0, true);
    let rib = [[4.0, 8.0], [56.0, 8.0], [56.0, 10.0], [4.0, 10.0]];
    add_plate(&mut m, SketchPlane::Xy, &rib, 4.0, 14.0);
    exact("シェルのリブ", m.made(), want + 50.0 * 2.0 * 13.0, 1, 1e-6);

    // 30° で枝分かれする丸棒の股を、軸から軸へ渡る厚さ 1 の三角の板で埋める
    let rods: [Rod; 2] = [([0.0; 2], 0.0, 60.0, 4.0), ([10.0, 0.0], 30.0, 50.0, 4.0)];
    let mut m = rods_model(rods);
    let (s, c) = 30f64.to_radians().sin_cos();
    let rib = [[10.0, 0.0], [40.0, 0.0], [10.0 + 30.0 * c, 30.0 * s]];
    add_plate(&mut m, SketchPlane::Zx, &rib, -0.5, 1.0);
    // 軸の平面から h の高さでは、棒の外に出る所も頂角 30° の二等辺三角形
    let half = 15f64.to_radians();
    let out = |h: f64| {
        let height = 30.0 * half.cos() - (16.0 - h * h).sqrt() / half.sin();
        half.tan() * height * height
    };
    let want = rods_volume(rods) + 2.0 * integral(0.5, out);
    exact("丸棒のリブ", m.made(), want, 1, 1e-6);
}
