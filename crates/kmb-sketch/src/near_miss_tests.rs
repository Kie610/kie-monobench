//! 確かめること: わずかな位置のずれや、触れるだけの形があっても、図を押し出せて崩れない。線の端の小さな
//! はみ出し、線をかすめる円、大きさを式で決めた楕円、オフセットと原点の拘束、裏から穴が触れる面、
//! たくさんの穴の壁の投影。

use crate::ConstraintKind as K;
use crate::*;
use kmb_core::{
    Document, FacePick, FeatureEntry, FeatureId, FeatureStatus, Modules, Op, Outcome, Outputs,
    Plane, ProfileFaces, Quantity, Region, Transaction, Value,
};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};

type P2 = [f64; 2];

fn gap(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 原点のまわりに `deg` 度回して `by` だけずらす。
fn turned(p: P2, deg: f64, by: P2) -> P2 {
    let (s, c) = deg.to_radians().sin_cos();
    [by[0] + p[0] * c - p[1] * s, by[1] + p[0] * s + p[1] * c]
}

fn rectangle(s: &mut Sketch, size: P2) -> [EntityId; 4] {
    let p = [[0.0, 0.0], [size[0], 0.0], size, [0.0, size[1]]].map(|q| s.add_point(q[0], q[1]));
    [0, 1, 2, 3].map(|i| s.add_line(p[i], p[(i + 1) % 4]))
}

fn area(r: &Region) -> f64 {
    let holes: f64 = r.holes.iter().map(|h| h.signed_area().abs()).sum();
    r.outer.signed_area().abs() - holes
}

struct Model {
    doc: Document,
    m: Modules,
}

impl Model {
    fn new() -> Model {
        Model {
            doc: Document::new(),
            m: kmb_bundle::modules(),
        }
    }

    fn add(&mut self, type_id: &str, data: serde_json::Value) -> FeatureId {
        let id = self.doc.alloc_feature_id();
        let entry = FeatureEntry {
            id,
            type_id: type_id.into(),
            name: format!("形{}", id.0),
            data,
            suppressed: false,
            pin_bodies: false,
        };
        let op = Op::InsertFeature { index: None, entry };
        self.doc.apply(Transaction::new("足す", vec![op])).unwrap();
        id
    }

    fn sketch(&mut self, s: &Sketch) -> FeatureId {
        self.add(SKETCH, serde_json::to_value(s).unwrap())
    }

    fn extrude(&mut self, profile: FeatureId, mm: f64) -> FeatureId {
        let data = json!({"profile": profile.0, "distance": format!("{mm} mm")});
        self.add("solid.extrude@1", data)
    }

    /// `profile` を `mm` 押し出して `target` から切り取る。
    fn cut(&mut self, target: FeatureId, profile: FeatureId, mm: f64) -> FeatureId {
        let data = json!({"profile": profile.0, "distance": format!("{mm} mm"), "operation": "cut", "target": target.0});
        self.add("solid.extrude@1", data)
    }

    fn outputs(&mut self, id: FeatureId, what: &str) -> Outputs {
        let report = self.doc.recompute(&self.m.registry, self.m.kernel.as_ref());
        match report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => outputs.clone(),
            other => panic!("{what}: {other:?}"),
        }
    }

    fn body(&mut self, id: FeatureId, what: &str) -> kmb_core::ShapeHandle {
        let Value::Shape(h) = self.outputs(id, what)["body"] else {
            panic!("{what}: ボディが無い")
        };
        h
    }

    fn volume(&mut self, id: FeatureId, what: &str) -> f64 {
        let h = self.body(id, what);
        self.m.kernel.mass(h).unwrap().volume
    }
}

/// 輪郭の角で、線の端が相手の線の端のほんの少し手前に乗る(相手が `over` だけはみ出す)。どれも 1 つの
/// 領域になり、はみ出しの無い形と同じ体積で押し出せる。
#[test]
fn an_outline_whose_line_ends_just_short_of_another_end_extrudes() {
    for over in [1e-9, 9e-7, 2e-6, 9e-6, 1.1e-5, 1e-4, 1e-2] {
        for (deg, by) in [(0.0, [0.0, 0.0]), (17.0, [500.0, -300.0])] {
            for side in ["下の線", "右の線", "両方"] {
                let what = format!("{side} が {over} はみ出す、{deg} 度");
                let mut s = Sketch::default();
                let mut p = |q: P2| {
                    let q = turned(q, deg, by);
                    s.add_point(q[0], q[1])
                };
                let (a, c, d) = (p([0.0, 0.0]), p([20.0, 10.0]), p([0.0, 10.0]));
                let along = if side == "右の線" { 0.0 } else { over };
                let down = if side == "下の線" { 0.0 } else { over };
                let (b, e) = (p([20.0 + along, 0.0]), p([20.0, -down]));
                for (m, n) in [(a, b), (e, c), (c, d), (d, a)] {
                    s.add_line(m, n);
                }
                let sol = solve(&s, &HashMap::new()).unwrap();
                assert_eq!(faces_of(&s, &sol, Plane::XY).faces.len(), 1, "{what}");
                let mut m = Model::new();
                let sketch = m.sketch(&s);
                let body = m.extrude(sketch, 5.0);
                let volume = m.volume(body, &what);
                assert!((volume - 1000.0).abs() < 1e-2, "{what}: {volume}");
            }
        }
    }
}

/// 長方形の辺を円がかすめる(ちょうど接する・丸めの分だけ離れる・食い込む)。領域は円と長方形の残りの
/// 2 つだけで、どちらも中身がある。
#[test]
fn a_circle_grazing_a_line_adds_no_empty_region() {
    for deep in [0.0, 1e-13, 1e-8, 9.9e-7, 1.01e-6, 5e-6, -1e-8, -5e-7, -2e-6] {
        for (deg, by) in [
            (0.0, [0.0, 0.0]),
            (17.0, [500.0, -300.0]),
            (133.0, [0.0, 0.0]),
        ] {
            for r in [0.5, 3.0, 12.0] {
                for inside in [true, false] {
                    let what = format!("食い込み {deep}・半径 {r}・中 {inside}・{deg} 度");
                    let mut s = Sketch::default();
                    let p = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]].map(|q| {
                        let q = turned(q, deg, by);
                        s.add_point(q[0], q[1])
                    });
                    for i in 0..4 {
                        s.add_line(p[i], p[(i + 1) % 4]);
                    }
                    let y = if inside { r - deep } else { deep - r };
                    let at = turned([13.7, y], deg, by);
                    let center = s.add_point(at[0], at[1]);
                    s.add_circle(center, r);
                    let sol = solve(&s, &HashMap::new()).unwrap();
                    let mut got: Vec<f64> = faces_of(&s, &sol, Plane::XY)
                        .faces
                        .iter()
                        .map(|f| area(&f.region))
                        .collect();
                    got.sort_by(f64::total_cmp);
                    let disk = std::f64::consts::PI * r * r;
                    let rest = 1200.0 - if inside { disk } else { 0.0 };
                    assert_eq!(got.len(), 2, "{what}: {got:?}");
                    // 円は折れ線の面積で測るので、円の面積の 1% まで違う
                    for (g, w) in got.iter().zip([disk, rest]) {
                        assert!((g - w).abs() < 0.01 * disk, "{what}: {got:?}");
                    }
                }
            }
        }
    }
}

/// 楕円の半径 2 つを式で決め、値を変える。中心は動かず、長い方の向きも変わらない。
/// 許す動きは、先に作った点を据える重みの分(寸法の変化の 100 万分の 1 ほど)。
#[test]
fn the_center_of_an_ellipse_sized_by_expressions_stays() {
    for deg in [0.0, 30.0, 200.0] {
        for both in [true, false] {
            let mut s = Sketch::default();
            let c0 = [12.0, -7.0];
            let id = s
                .add_ellipse(
                    (None, c0),
                    (None, turned([10.0, 0.0], deg, c0)),
                    turned([0.0, 6.0], deg, c0),
                )
                .unwrap();
            let Some(&Entity::Ellipse {
                center,
                major,
                minor,
                ..
            }) = s.entity(id)
            else {
                panic!("楕円")
            };
            for (b, value) in [(major, "w"), (minor, "w * 0.6")]
                .into_iter()
                .take(if both { 2 } else { 1 })
            {
                let value = value.into();
                s.add_constraint(K::Distance {
                    a: center,
                    b,
                    value,
                });
            }
            for w in [10.0, 25.0, 4.0, 60.0] {
                let what = format!("{deg} 度・両方 {both}・{w}");
                let lookup = |name: &str| (name == "w").then(|| Quantity::mm(w));
                let sol = solve(&s, &dimension_values(&s, &lookup).unwrap()).unwrap();
                let (c, m) = (sol.points[&center], sol.points[&major]);
                assert!(gap(c, c0) < 1e-4, "{what}: 中心 {c:?}");
                assert!(gap(m, turned([w, 0.0], deg, c0)) < 2e-4, "{what}: {m:?}");
            }
        }
    }
}

/// オフセットした線と角に、原点との拘束と寸法を付けられる。付けた後に元の形の大きさとオフセットの距離を
/// 変えても解け、間の距離は値のまま。
#[test]
fn an_offset_line_and_corner_take_constraints_to_the_origin() {
    for outward in [true, false] {
        for round in [false, true] {
            for kind in ["角に一致", "辺の上", "辺の中点", "辺から距離", "角から距離"]
            {
                let what = format!("外へ {outward}・丸め {round}・{kind}");
                let mut s = Sketch::default();
                let origin = s.add_projection(&origin_ref(&Plane::XY));
                let p = [[13.0, 7.0], [43.0, 7.0], [43.0, 27.0], [13.0, 27.0]]
                    .map(|q| s.add_point(q[0], q[1]));
                let l = [0, 1, 2, 3].map(|i| s.add_line(p[i], p[(i + 1) % 4]));
                for (i, line) in l.into_iter().enumerate() {
                    s.add_constraint(if i % 2 == 0 {
                        K::Horizontal { line }
                    } else {
                        K::Vertical { line }
                    });
                }
                let width = s.add_constraint(K::Length {
                    line: l[0],
                    value: "30 mm".into(),
                });
                let made = s.offset_corners(&l, 2.0, "2 mm", outward, round);
                let apart = s
                    .constraints
                    .iter()
                    .filter(|c| c.id != width)
                    .find_map(|c| c.kind.value().map(|_| c.id))
                    .expect("オフセットの寸法");
                let (line, a) = made
                    .iter()
                    .find_map(|id| match s.entity(*id) {
                        Some(Entity::Line { a, .. }) => Some((*id, *a)),
                        _ => None,
                    })
                    .unwrap();
                let value = "9 mm".to_string();
                let k = match kind {
                    "角に一致" => K::Coincident { a, b: origin },
                    "辺の上" => K::PointOnLine {
                        point: origin,
                        line,
                    },
                    "辺の中点" => K::Midpoint {
                        point: origin,
                        line,
                    },
                    "辺から距離" => K::PointLineDistance {
                        point: origin,
                        line,
                        value,
                    },
                    _ => K::Distance {
                        a: origin,
                        b: a,
                        value,
                    },
                };
                let values = dimension_values(&s, &|_| None).unwrap();
                assert_eq!(redundant_with(&s, &values, &k), None, "{what}");
                s.add_constraint(k.clone());
                let mut values = dimension_values(&s, &|_| None).unwrap();
                for (w, d) in [(30.0, 2.0), (50.0, 2.0), (50.0, 4.0), (30.0, 0.5)] {
                    values.insert(width, w);
                    values.insert(apart, d);
                    let sol = solve(&s, &values).unwrap();
                    let bad = matches!(sol.status, SolveStatus::Inconsistent { .. });
                    assert!(!bad, "{what} {w} {d}: {:?}", sol.status);
                    // 写した線と、平行で近い方の元の線の間
                    let Some(Entity::Line { a: m, b: n, .. }) = s.entity(line) else {
                        unreachable!()
                    };
                    let (m, n) = (sol.points[m], sol.points[n]);
                    let len = gap(m, n);
                    let off = |q: P2| {
                        ((n[0] - m[0]) * (q[1] - m[1]) - (n[1] - m[1]) * (q[0] - m[0])).abs() / len
                    };
                    let near = l
                        .iter()
                        .filter_map(|id| match s.entity(*id) {
                            Some(Entity::Line { a, b, .. }) => {
                                let (x, y) = (off(sol.points[a]), off(sol.points[b]));
                                ((x - y).abs() < 1e-6).then_some(x)
                            }
                            _ => None,
                        })
                        .fold(f64::INFINITY, f64::min);
                    assert!((near - d).abs() < 1e-6, "{what} {w} {d}: 間 {near}");
                    assert!(gap(sol.points[&origin], [0.0, 0.0]) < 1e-9, "{what}");
                    s.adopt_solution(&sol);
                }
            }
        }
    }
}

/// 板の下から、先が上の面に触れるだけの穴(円すい・球・寝かせた円柱)を開け、上の面にスケッチを置いて、
/// 面の縁を押し出す。寝かせた円柱は上の面を 2 つに分けるので、それぞれに置く。
#[test]
fn a_sketch_goes_on_a_face_that_holes_only_touch_from_behind() {
    for tip in [
        "円すい",
        "円すいを 2 つ",
        "辺の上の円すい",
        "球",
        "寝かせた円柱",
    ] {
        let mut m = Model::new();
        let mut s = Sketch::default();
        rectangle(&mut s, [40.0, 30.0]);
        let base = m.sketch(&s);
        let plate = m.extrude(base, 10.0);
        let mut last = plate;
        let at: &[f64] = match tip {
            "円すいを 2 つ" => &[10.0, 25.0],
            "辺の上の円すい" => &[0.0],
            _ => &[20.0],
        };
        for &x in at {
            // ZX の平面は横が高さ、縦が X。板の奥行きの真ん中に置く
            let mut s = Sketch {
                plane: SketchPlane::Zx,
                offset: Some("15 mm".into()),
                ..Sketch::default()
            };
            match tip {
                "寝かせた円柱" => {
                    s.plane = SketchPlane::Yz;
                    s.offset = None;
                    let c = s.add_point(15.0, 6.0);
                    s.add_circle(c, 4.0);
                }
                "球" => {
                    let (a, b) = (s.add_point(2.0, x), s.add_point(10.0, x));
                    let c = s.add_point(6.0, x);
                    s.add_line(a, b);
                    s.add_arc(c, b, a);
                }
                _ => {
                    let (a, b) = (s.add_point(0.0, x), s.add_point(10.0, x));
                    let c = s.add_point(0.0, x + 4.0);
                    for (p, q) in [(a, b), (b, c), (c, a)] {
                        s.add_line(p, q);
                    }
                }
            }
            let hole = m.sketch(&s);
            last = if tip == "寝かせた円柱" {
                m.cut(last, hole, 40.0)
            } else {
                let axis = json!({"kind": "points", "a": 1, "b": 2});
                let data =
                    json!({"profile": hole.0, "axis": axis, "operation": "cut", "target": last.0});
                m.add("solid.revolve@1", data)
            };
        }
        let h = m.body(last, tip);
        let top = format!("f{}:end", plate.0);
        // 上の面の名前(分かれていれば切れ端の名前)
        let mesh = m.m.kernel.mesh(h, BODY_MESH_TOL).unwrap();
        let faces: BTreeSet<String> = mesh
            .triangle_faces
            .iter()
            .map(|f| crate::section::face_name(&mesh, *f))
            .filter(|f| f.starts_with(&top))
            .collect();
        let pieces = if tip == "寝かせた円柱" { 2 } else { 1 };
        assert_eq!(faces.len(), pieces, "{tip}: {faces:?}");
        let mut total = 0.0;
        for face in &faces {
            let report = m.doc.recompute(&m.m.registry, m.m.kernel.as_ref());
            let pick = FacePick {
                feature: last,
                face: face.clone(),
            };
            let mut cx = kmb_core::Context::new(m.doc.data(), &report, &m.m.registry, &m.m.kernel);
            cx.selected = Some(last);
            cx.picked = Some(&pick);
            let Ok(Outcome::Change { label, edits }) = m.m.extensions.run(SKETCH_ON_FACE, &cx)
            else {
                panic!("{tip}: 面 {face} にスケッチを置けない")
            };
            let sketch = m.doc.apply_edits(&label, edits).unwrap()[0];
            if tip == "寝かせた円柱" {
                // 円柱に触れて面が分かれた所の線は写らないので、開いた端どうしを線で結ぶ
                let data = m.doc.data().feature(sketch).unwrap().data.clone();
                let mut s: Sketch = serde_json::from_value(data).unwrap();
                let ends = open_ends_of(&s, &solve(&s, &HashMap::new()).unwrap());
                let [a, b] = ends[..] else {
                    panic!("{face}: 開いた端 {ends:?}")
                };
                let (a, b) = (s.add_point(a[0], a[1]), s.add_point(b[0], b[1]));
                s.add_line(a, b);
                let data = serde_json::to_value(&s).unwrap();
                let op = Op::SetFeatureData { id: sketch, data };
                m.doc.apply(Transaction::new("直す", vec![op])).unwrap();
            }
            // 線を足したスケッチの既定の輪郭は面の縁を含まないので、面の縁の領域を選んで押し出す
            let out = m.outputs(sketch, tip);
            let regions = ProfileFaces::from_value(&out["faces"]).unwrap().faces;
            assert_eq!(regions.len(), 1, "{tip} {face}");
            let block = m.add(
                "solid.extrude@1",
                json!({"profile": sketch.0, "regions": [regions[0].key], "distance": "3 mm"}),
            );
            total += m.volume(block, &format!("{tip} {face}"));
        }
        assert!((total - 3600.0).abs() < 1e-3, "{tip}: {faces:?} {total}");
    }
}

/// 板の穴の壁を全部写すと、壁ごとに 1 つの円になる。穴の位置と大きさを変えても、それぞれ元の穴に付いて行く。
#[test]
fn projected_walls_of_many_holes_each_follow_their_own_hole() {
    let n = 5;
    let holes = |x0: f64, r: f64| {
        let mut s = Sketch::default();
        for i in 0..n * n {
            let c = s.add_point(x0 + 10.0 * (i % n) as f64, 5.0 + 10.0 * (i / n) as f64);
            s.add_circle(c, r);
        }
        s
    };
    let mut m = Model::new();
    let mut s = Sketch::default();
    rectangle(&mut s, [50.0, 50.0]);
    let base = m.sketch(&s);
    let plate = m.extrude(base, 5.0);
    let spots = m.sketch(&holes(5.0, 2.0));
    let cut = m.cut(plate, spots, 5.0);
    let h = m.body(cut, "穴");
    let mesh = m.m.kernel.mesh(h, BODY_MESH_TOL).unwrap();
    let edges = body_edge_refs(m.m.kernel.as_ref(), cut, h, &Plane::XY);
    let mut s = Sketch::default();
    let mut walls: Vec<(EntityId, EntityId, P2)> = vec![];
    for r in face_trace_refs(&mesh, &Plane::XY, cut, &edges) {
        let id = s.add_projection_as(&r, false);
        if let (Some(Entity::Circle { center, .. }), RefShape::Circle { center: at, .. }) =
            (s.entity(id), r.shape)
        {
            walls.push((id, *center, at));
        }
    }
    assert_eq!(walls.len(), n * n);
    let later = m.sketch(&s);
    let data = serde_json::to_value(holes(6.5, 3.0)).unwrap();
    let op = Op::SetFeatureData { id: spots, data };
    m.doc.apply(Transaction::new("直す", vec![op])).unwrap();
    let out = m.outputs(later, "壁の投影");
    assert!(kmb_core::warnings_of(&out).is_empty());
    let sol = solution_of(&out["sketch"]).unwrap();
    for (circle, center, was) in &walls {
        let want = [was[0] + 1.5, was[1]];
        assert!(gap(sol.points[center], want) < 1e-6, "{was:?}");
        assert!((sol.radii[circle] - 3.0).abs() < 1e-6, "{was:?}");
    }
}
