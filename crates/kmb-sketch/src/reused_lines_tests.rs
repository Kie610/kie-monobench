//! 確かめること: オフセットした円・写した線・写した穴を、元の図を直した後も使い続けられる。
//! 描いた図に自動で付く拘束で、円弧の接線と、軸の上の円の高さが決まる。

use crate::ConstraintKind as K;
use crate::*;
use kmb_core::{Document, FeatureEntry, FeatureId, FeatureStatus, Modules, Op, Transaction, Value};
use serde_json::json;
use std::collections::HashMap;
use std::f64::consts::PI;

type P2 = [f64; 2];

fn gap(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn fits(sol: &Solution) -> bool {
    !matches!(sol.status, SolveStatus::Inconsistent { .. })
}

/// 点 `p` を順に結んだ線。`closed` なら最後を最初へつなぐ。
fn path(s: &mut Sketch, p: &[P2], closed: bool) -> Vec<EntityId> {
    let ids: Vec<EntityId> = p.iter().map(|p| s.add_point(p[0], p[1])).collect();
    let n = if closed { p.len() } else { p.len() - 1 };
    (0..n)
        .map(|i| s.add_line(ids[i], ids[(i + 1) % ids.len()]))
        .collect()
}

/// 文書と、組み込みの機能・カーネル。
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

    fn set(&mut self, id: FeatureId, data: serde_json::Value) {
        let op = Op::SetFeatureData { id, data };
        self.doc.apply(Transaction::new("直す", vec![op])).unwrap();
    }

    fn set_sketch(&mut self, id: FeatureId, s: &Sketch) {
        self.set(id, serde_json::to_value(s).unwrap());
    }

    fn outputs(&mut self, id: FeatureId) -> kmb_core::Outputs {
        let report = self.doc.recompute(&self.m.registry, self.m.kernel.as_ref());
        match report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => outputs.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn volume(&mut self, id: FeatureId) -> f64 {
        let Value::Shape(body) = self.outputs(id)["body"] else {
            panic!("ボディが無い")
        };
        self.m.kernel.mass(body).unwrap().volume
    }

    /// スケッチ `from` の線と円弧と円を全部写したスケッチ。
    fn copy_of(&mut self, from: FeatureId) -> Sketch {
        let items = SketchItems::from_value(&self.outputs(from)["items"]).unwrap();
        let mut s = Sketch::default();
        for r in sketch_refs(&items, from, &kmb_core::Plane::XY) {
            if !matches!(r.shape, RefShape::Point(_)) {
                s.add_projection_as(&r, false);
            }
        }
        s
    }
}

/// オフセットした円に付けた寸法を直すと、間の距離を保ったまま元の円ごと大きさが変わる。
#[test]
fn a_dimension_on_an_offset_circle_resizes_the_source_too() {
    for outward in [true, false] {
        for twice in [false, true] {
            let what = format!("外へ {outward}、2 回 {twice}");
            let side = if outward { 1.0 } else { -1.0 };
            let mut s = Sketch::default();
            let c = s.add_point(3.0, -2.0);
            let source = s.add_circle(c, 10.0);
            let mut last = source;
            for _ in 0..if twice { 2 } else { 1 } {
                last = s.offset(&[last], 1.5, "1.5 mm", outward)[0];
            }
            let steps = if twice { 2.0 } else { 1.0 };
            let mut values: HashMap<ConstraintId, f64> = s
                .constraints
                .iter()
                .filter(|c| c.kind.value().is_some())
                .map(|c| (c.id, 1.5))
                .collect();
            assert_eq!(values.len() as f64, steps, "{what}");
            let size = s.add_constraint(K::Diameter {
                circle: last,
                value: String::new(),
            });
            // 大きく・小さくしても付いて来る
            for d in [60.0, 24.0, 9.0, 23.0] {
                values.insert(size, d);
                let sol = solve(&s, &values).unwrap();
                assert!(fits(&sol), "{what} {d}: {:?}", sol.status);
                let want = d / 2.0 - side * 1.5 * steps;
                assert!((sol.radii[&last] - d / 2.0).abs() < 1e-6, "{what} {d}");
                let got = sol.radii[&source];
                assert!((got - want).abs() < 1e-6, "{what} {d}: 元の半径 {got}");
                assert!(gap(sol.points[&c], [3.0, -2.0]) < 1e-6, "{what} {d}");
                s.adopt_solution(&sol);
            }
        }
    }
}

/// 写した元の線・円を後で分割・トリムしても、写しは全部の長さのまま残り、元が見つからないことを知らせる。
/// 一部の片だけに黙って縮まない。
#[test]
fn a_copied_line_keeps_its_whole_length_after_its_source_is_cut() {
    for kind in ["線", "円"] {
        for how in ["分割", "トリム"] {
            let what = format!("{kind} {how}");
            let mut m = Model::new();
            let mut s = Sketch::default();
            let source = if kind == "線" {
                path(&mut s, &[[0.0, 0.0], [60.0, 0.0]], false)[0]
            } else {
                let c = s.add_point(30.0, 0.0);
                s.add_circle(c, 15.0)
            };
            let from = m.sketch(&s);
            let copy = m.copy_of(from);
            let copied = copy.projections[0].entity;
            let later = m.sketch(&copy);
            let whole = solution_of(&m.outputs(later)["sketch"]).unwrap();
            path(&mut s, &[[20.0, -30.0], [20.0, 30.0]], false);
            path(&mut s, &[[40.0, -30.0], [40.0, 30.0]], false);
            let at = [30.0, if kind == "線" { 0.0 } else { 15.0 }];
            if how == "分割" {
                assert!(!s.break_at(source, at).is_empty(), "{what}");
            } else {
                assert!(s.trim(source, at), "{what}");
            }
            m.set_sketch(from, &s);
            let out = m.outputs(later);
            let now = solution_of(&out["sketch"]).unwrap();
            assert_eq!(
                (now.points, now.radii),
                (whole.points, whole.radii),
                "{what}"
            );
            let notes = kmb_core::warnings_of(&out);
            assert!(
                notes.len() == 1 && notes[0].contains(&copied.to_string()),
                "{what}: {notes:?}"
            );
        }
    }
}

/// 写した角を丸める・落とすと、元の図の大きさを変えても、丸めの大きさを保って付いて行く。
#[test]
fn a_copied_corner_can_be_cut_and_follows_the_source() {
    let rect = |w: f64, h: f64| {
        let mut s = Sketch::default();
        path(&mut s, &[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], true);
        s
    };
    for how in ["丸め", "面取り", "距離 2 つの面取り"] {
        for corners in [1, 4] {
            let mut m = Model::new();
            let from = m.sketch(&rect(40.0, 30.0));
            let mut copy = m.copy_of(from);
            let lines: Vec<EntityId> = copy.projections.iter().map(|p| p.entity).collect();
            let points: Vec<EntityId> = copy
                .entities
                .iter()
                .filter(|e| matches!(e, Entity::Point { .. }))
                .map(Entity::id)
                .collect();
            for p in &points[..corners] {
                let made = match how {
                    "丸め" => copy.fillet_corner(*p, 5.0, "5 mm").is_some(),
                    "面取り" => copy.chamfer_corner(*p, 5.0, "5 mm").is_some(),
                    _ => {
                        let chamfer = Chamfer::TwoDistances {
                            d1: 5.0,
                            value1: "5 mm".into(),
                            d2: 2.0,
                            value2: "2 mm".into(),
                        };
                        copy.chamfer_corner_with(*p, None, &chamfer).is_some()
                    }
                };
                assert!(made, "{how} {corners}");
            }
            // 輪郭の線の番号は変わらない(選んだ領域の名前が保たれる)
            assert!(lines.iter().all(|l| !copy.is_construction(*l)));
            let later = m.sketch(&copy);
            let body = m.add(
                "solid.extrude@1",
                json!({"profile": later.0, "distance": "1 mm"}),
            );
            let cut = match how {
                "丸め" => 25.0 - 25.0 * PI / 4.0,
                "面取り" => 12.5,
                _ => 5.0,
            };
            for (w, h) in [(40.0, 30.0), (70.0, 20.0), (12.0, 90.0)] {
                let what = format!("{how} 角 {corners} 個 {w}×{h}");
                m.set_sketch(from, &rect(w, h));
                let out = m.outputs(later);
                let sol = solution_of(&out["sketch"]).unwrap();
                assert_eq!(sol.status, SolveStatus::WellConstrained, "{what}");
                let notes = kmb_core::warnings_of(&out);
                assert!(notes.is_empty(), "{what}: {notes:?}");
                let (got, want) = (m.volume(body), w * h - cut * corners as f64);
                assert!((got - want).abs() < 1e-3, "{what}: {got} ≠ {want}");
            }
        }
    }
}

/// 写した円弧と線の角も、片方の端だけでも両端でも丸められ、元の円弧の大きさに付いて行く。
#[test]
fn a_copied_corner_of_an_arc_can_be_rounded() {
    let half = |r: f64| {
        let mut s = Sketch::default();
        let c = s.add_point(0.0, 0.0);
        let (a, b) = (s.add_point(r, 0.0), s.add_point(-r, 0.0));
        s.add_arc(c, a, b);
        s.add_line(b, a);
        s
    };
    for corners in [1, 2] {
        let mut m = Model::new();
        let from = m.sketch(&half(20.0));
        let mut copy = m.copy_of(from);
        let (a, b) = copy
            .projections
            .iter()
            .find_map(|p| copy.entity(p.entity).and_then(Entity::ends))
            .unwrap();
        for p in &[a, b][..corners] {
            assert!(copy.fillet_corner(*p, 2.0, "2 mm").is_some());
        }
        let later = m.sketch(&copy);
        let body = m.add(
            "solid.extrude@1",
            json!({"profile": later.0, "distance": "1 mm"}),
        );
        for r in [20.0, 35.0, 12.0] {
            m.set_sketch(from, &half(r));
            let out = m.outputs(later);
            let sol = solution_of(&out["sketch"]).unwrap();
            let what = format!("角 {corners} 個 半径 {r}");
            assert_eq!(sol.status, SolveStatus::WellConstrained, "{what}");
            let notes = kmb_core::warnings_of(&out);
            assert!(notes.is_empty(), "{what}: {notes:?}");
            // 半円に 2 mm の丸めが内から接する: 中心は線から 2 mm、円の中心から r - 2 mm
            let x = ((r - 2.0).powi(2) - 4.0).sqrt();
            let turn = (2.0 / x).atan();
            let gone = (r * r * turn - x * 2.0 - 4.0 * (PI / 2.0 + turn)) / 2.0;
            let want = PI * r * r / 2.0 - gone * corners as f64;
            let got = m.volume(body);
            assert!((got - want).abs() < 1e-3, "{what}: {got} ≠ {want}");
        }
    }
}

/// 写した角の点から自分で引いた 2 本の線を丸めても、角の点に付いて行く。
#[test]
fn lines_drawn_from_a_copied_point_still_follow_it_after_rounding() {
    let point = |p: P2| {
        let mut s = Sketch::default();
        s.add_point(p[0], p[1]);
        s
    };
    let mut m = Model::new();
    let from = m.sketch(&point([1.0, 2.0]));
    let items = SketchItems::from_value(&m.outputs(from)["items"]).unwrap();
    let mut s = Sketch::default();
    let corner = s.add_projection(&sketch_refs(&items, from, &kmb_core::Plane::XY)[0]);
    let (p, q) = (s.add_point(31.0, 2.0), s.add_point(1.0, 22.0));
    for (line, kind) in [
        (s.add_line(corner, p), true),
        (s.add_line(corner, q), false),
    ] {
        s.add_constraint(if kind {
            K::Horizontal { line }
        } else {
            K::Vertical { line }
        });
    }
    let arc = s.fillet_corner(corner, 5.0, "5 mm").unwrap();
    let Some(Entity::Arc { center, .. }) = s.entity(arc).cloned() else {
        panic!("円弧")
    };
    let later = m.sketch(&s);
    for at in [[1.0, 2.0], [-4.0, 9.0]] {
        m.set_sketch(from, &point(at));
        let sol = solution_of(&m.outputs(later)["sketch"]).unwrap();
        assert!(fits(&sol), "{:?}", sol.status);
        let want = [at[0] + 5.0, at[1] + 5.0];
        let got = sol.points[&center];
        assert!(gap(got, want) < 1e-6, "{at:?}: {got:?}");
    }
}

/// 線と円弧が滑らかにつながる図では、つなぎ目の点を共にしても、一致で重ねても、離れた点が重なっているだけでも、
/// 接する拘束が付く。横の軸の上の円には高さ 0 の寸法が付く。
#[test]
fn drawn_arcs_and_circles_on_an_axis_get_their_constraints() {
    for tied in ["同じ点", "一致", "別の点"] {
        let mut s = Sketch::default();
        let origin = s.add_projection(&origin_ref(&kmb_core::Plane::XY));
        // 線 → 円弧 → 円弧 → 線
        let spots = [
            [-20.0, 10.0],
            [0.0, 10.0],
            [10.0, 0.0],
            [20.0, -10.0],
            [40.0, -10.0],
        ];
        let mut ends = vec![];
        for p in &spots[1..4] {
            let first = s.add_point(p[0], p[1]);
            let second = if tied == "同じ点" {
                first
            } else {
                s.add_point(p[0], p[1])
            };
            if tied == "一致" {
                s.add_constraint(K::Coincident {
                    a: first,
                    b: second,
                });
            }
            ends.push([first, second]);
        }
        let (a, b) = (
            s.add_point(spots[0][0], spots[0][1]),
            s.add_point(spots[4][0], spots[4][1]),
        );
        let (c1, c2) = (s.add_point(0.0, 0.0), s.add_point(20.0, 0.0));
        s.add_line(a, ends[0][0]);
        let first = s.add_arc(c1, ends[1][0], ends[0][1]);
        let second = s.add_arc(c2, ends[1][1], ends[2][0]);
        s.add_line(ends[2][1], b);
        let on = s.add_point(75.0, 0.0);
        let circle = s.add_circle(on, 4.0);
        let sol = solve(&s, &HashMap::new()).unwrap();
        let opts = AutoOptions {
            datum: Some(origin),
            ..AutoOptions::default()
        };
        let found = auto_constrain(&s, &sol, &HashMap::new(), &opts).unwrap();
        assert_eq!(found.dof_after, 0, "{tied}");
        let tangents = found
            .suggestions
            .iter()
            .filter(|x| x.group == AutoGroup::Tangent)
            .count();
        assert_eq!(tangents, 3, "{tied}: {:#?}", found.suggestions);
        let mut done = apply_suggestions(&s, &sol, &found.suggestions);
        let height = done.constraints.iter().find(|c| {
            matches!(&c.kind, K::VerticalDistance { a, b, value } if (*a, *b) == (origin, on) && value == "0 mm")
        });
        assert!(height.is_some(), "{tied}: 円の高さが決まらない");
        // 円弧の半径を直しても、つなぎ目は滑らかなまま
        let mut values = crate::auto_constrain::measured_values(&done, &sol);
        let radius = done
            .constraints
            .iter()
            .find(|c| matches!(c.kind, K::Radius { circle, .. } if circle == first))
            .map(|c| c.id)
            .unwrap_or_else(|| panic!("{tied}: 半径の寸法"));
        values.insert(radius, 13.0);
        let sol = solve(&done, &values).unwrap();
        assert!(fits(&sol), "{tied}: {:?}", sol.status);
        done.adopt_solution(&sol);
        let heading = |id: EntityId, at_end: bool| done.curve_end(&sol, id, at_end).unwrap().0;
        for (x, y) in [
            (heading(first, true), [-1.0, 0.0]),
            (heading(second, true), [1.0, 0.0]),
            (heading(first, false), {
                let t = heading(second, false);
                [-t[0], -t[1]]
            }),
        ] {
            assert!(gap(x, y) < 1e-6, "{tied}: つなぎ目の向き {x:?} {y:?}");
        }
        assert!(gap(sol.points[&on], [75.0, 0.0]) < 1e-6, "{tied}");
        assert!((sol.radii[&circle] - 4.0).abs() < 1e-6, "{tied}");
    }
}

/// 同じ大きさの穴が 5 つ並ぶ板。`kind` は穴の作り方。
struct Row {
    m: Model,
    kind: &'static str,
    plate: FeatureId,
    spots: FeatureId,
    cut: FeatureId,
    last: FeatureId,
}

impl Row {
    fn new(kind: &'static str) -> Row {
        let mut m = Model::new();
        let mut s = Sketch::default();
        path(
            &mut s,
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 20.0], [0.0, 20.0]],
            true,
        );
        let base = m.sketch(&s);
        let plate = m.add(
            "solid.extrude@1",
            json!({"profile": base.0, "distance": "5 mm"}),
        );
        let spots = m.sketch(&Sketch::default());
        let mut row = Row {
            m,
            kind,
            plate,
            spots,
            cut: plate,
            last: plate,
        };
        let cut = row.cut_data(2.0);
        row.cut = row.m.add(cut.0, cut.1);
        row.last = row.cut;
        if kind == "ボディのパターン" {
            let data = row.pattern(10.0);
            row.last = row.m.add("solid.linear_pattern@1", data);
        }
        row.place(10.0, 10.0, 2.0);
        row
    }

    /// 穴の位置のスケッチ。
    fn sketch(&self, x0: f64, pitch: f64, r: f64) -> Sketch {
        let mut s = Sketch::default();
        let each = matches!(self.kind, "円" | "穴");
        for i in 0..if each { 5 } else { 1 } {
            let c = s.add_point(x0 + pitch * i as f64, 10.0);
            if self.kind != "穴" {
                s.add_circle(c, r);
            }
        }
        if self.kind == "スケッチのパターン" {
            let dir = |angle, count| PatternDirection {
                axis: PatternAxis::Angle(angle),
                count,
                distance: pitch,
                distance_type: DistanceType::Spacing,
                symmetric: false,
            };
            let circle = s.entities.last().unwrap().id();
            s.add_rectangular_pattern(RectangularPattern {
                entities: vec![circle],
                suppressed: vec![],
                directions: [dir(0.0, 5), dir(PI / 2.0, 1)],
            })
            .unwrap();
        }
        s
    }

    fn cut_data(&self, r: f64) -> (&'static str, serde_json::Value) {
        let (plate, spots) = (self.plate.0, self.spots.0);
        if self.kind == "穴" {
            let d = format!("{} mm", 2.0 * r);
            let data =
                json!({"target": plate, "sketch": spots, "points": [1, 2, 3, 4, 5], "diameter": d});
            return ("solid.hole@1", data);
        }
        let data =
            json!({"profile": spots, "distance": "5 mm", "operation": "cut", "target": plate});
        ("solid.extrude@1", data)
    }

    fn pattern(&self, pitch: f64) -> serde_json::Value {
        json!({"feature": [self.cut.0], "count": "5", "spacing": format!("{pitch} mm")})
    }

    /// 最初の穴の位置・間隔・半径を変える。
    fn place(&mut self, x0: f64, pitch: f64, r: f64) {
        let s = self.sketch(x0, pitch, r);
        self.m.set_sketch(self.spots, &s);
        let cut = self.cut_data(r);
        self.m.set(self.cut, cut.1);
        if self.last != self.cut {
            let data = self.pattern(pitch);
            self.m.set(self.last, data);
        }
    }
}

/// 同じ大きさの穴が並ぶ板の面を写した後で、穴の位置・間隔・大きさを変える。写した円は、隣の穴の所まで動いても
/// それぞれ元の穴に付いて行く。
#[test]
fn each_hole_of_a_copied_face_stays_with_its_own_hole() {
    for kind in ["円", "スケッチのパターン", "穴", "ボディのパターン"] {
        let mut row = Row::new(kind);
        let last = row.last;
        let Value::Shape(shape) = row.m.outputs(last)["body"] else {
            panic!("ボディが無い")
        };
        let refs = body_edge_refs(row.m.m.kernel.as_ref(), last, shape, &kmb_core::Plane::XY);
        let mut s = Sketch::default();
        // 写した円の中心の点と、穴の順番
        let mut circles: Vec<(EntityId, EntityId, f64)> = vec![];
        for r in &refs {
            if matches!(r.shape, RefShape::Point(_)) {
                continue;
            }
            let id = s.add_projection_as(r, false);
            if let RefShape::Circle { center: c, .. } = r.shape
                && let Some(Entity::Circle { center, .. }) = s.entity(id)
            {
                circles.push((id, *center, (c[0] / 10.0 - 1.0).round()));
            }
        }
        assert_eq!(circles.len(), 10, "{kind}: 上と下の面の縁");
        let later = row.m.sketch(&s);
        for (x0, pitch, r) in [
            (10.0, 10.0, 3.0),
            (10.0, 20.0, 2.0),
            (20.0, 10.0, 2.0),
            (10.0, 5.0, 1.0),
        ] {
            row.place(x0, pitch, r);
            let what = format!("{kind} 位置 {x0} 間隔 {pitch} 半径 {r}");
            let out = row.m.outputs(later);
            let notes = kmb_core::warnings_of(&out);
            assert!(notes.is_empty(), "{what}: {notes:?}");
            let sol = solution_of(&out["sketch"]).unwrap();
            for (circle, center, i) in &circles {
                let at = sol.points[center];
                assert!(gap(at, [x0 + pitch * i, 10.0]) < 1e-6, "{what} {i}: {at:?}");
                assert!((sol.radii[circle] - r).abs() < 1e-6, "{what} {i}");
            }
        }
    }
}
