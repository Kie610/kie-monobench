//! 確かめること: 寸法や数を直しても、元の図と先に作った形が崩れない。角を丸めたオフセットの距離、
//! 寸法を付けた斜めの面取りの隣の線の長さ、遠くへ飛んだ線の端、パターンの数、写した穴の壁、
//! 細くくびれた曲線の輪の 6 つの場面。

use crate::ConstraintKind as K;
use crate::*;
use kmb_core::{
    Document, FeatureEntry, FeatureId, FeatureStatus, Modules, Op, Param, Plane, ProfileFaces,
    Transaction, Value, point_in_polygon,
};
use serde_json::json;
use std::f64::consts::PI;

type P2 = [f64; 2];

fn gap(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn ends(s: &Sketch, id: EntityId) -> [EntityId; 2] {
    let (a, b) = s.entity(id).unwrap().ends().unwrap();
    [a, b]
}

/// 寸法 `set` の値(長さは mm、角度は rad)だけを変え、ほかは今の形で測った値で解く。
fn solved(s: &Sketch, set: &[(ConstraintId, f64)]) -> Solution {
    let mut values = s.measured_values(0.0);
    values.extend(set.iter().copied());
    solve(s, &values).unwrap()
}

fn fits(sol: &Solution) -> bool {
    !matches!(sol.status, SolveStatus::Inconsistent { .. })
}

/// 点 `p` をつないだ線。
fn path(s: &mut Sketch, p: &[P2], closed: bool) -> (Vec<EntityId>, Vec<EntityId>) {
    let points: Vec<_> = p.iter().map(|p| s.add_point(p[0], p[1])).collect();
    let n = p.len();
    let lines = (0..if closed { n } else { n - 1 })
        .map(|i| s.add_line(points[i], points[(i + 1) % n]))
        .collect();
    (points, lines)
}

fn length(s: &mut Sketch, line: EntityId) -> ConstraintId {
    s.add_constraint(K::Length {
        line,
        value: String::new(),
    })
}

type Draw = fn(&mut Sketch) -> Vec<EntityId>;

/// 角を丸めたオフセットの距離を、解いた形を保存しながら何度も変える。写しの線が裏返る距離では、元を
/// 動かさずに止まる。
#[test]
fn changing_a_rounded_offset_again_and_again_never_shrinks_the_source() {
    let shapes: [(&str, Draw); 4] = [
        ("L 字", |s| {
            let p = [
                [0.0, 0.0],
                [60.0, 0.0],
                [60.0, 25.0],
                [25.0, 25.0],
                [25.0, 50.0],
                [0.0, 50.0],
            ];
            path(s, &p, true).1
        }),
        ("三角形", |s| {
            path(s, &[[0.0, 0.0], [60.0, 0.0], [20.0, 45.0]], true).1
        }),
        ("幅だけ寸法のある長方形", |s| {
            let r = s
                .add_rectangle((None, [0.0, 0.0]), (None, [50.0, 40.0]))
                .unwrap();
            length(s, r[0]);
            r.to_vec()
        }),
        ("角を 1 つ丸めた長方形", |s| {
            let r = s
                .add_rectangle((None, [0.0, 0.0]), (None, [50.0, 40.0]))
                .unwrap();
            let corner = ends(s, r[0])[1];
            let arc = s.fillet_corner(corner, 12.0, "12 mm").unwrap();
            vec![r[0], arc, r[1], r[2], r[3]]
        }),
    ];
    let mut bad = vec![];
    for (name, draw) in shapes {
        for outward in [true, false] {
            let mut s = Sketch::default();
            let source = draw(&mut s);
            let old: Vec<_> = source
                .iter()
                .flat_map(|id| s.entity(*id).unwrap().points())
                .map(|p| (p, s.pos(p).unwrap()))
                .collect();
            let copy = s.offset_corners(&source, 3.0, "3 mm", outward, true);
            assert!(!copy.is_empty(), "{name}");
            let distance = s
                .constraints
                .iter()
                .rev()
                .find(|c| {
                    matches!(
                        c.kind,
                        K::PointLineDistance { .. } | K::CircleDistance { .. }
                    )
                })
                .unwrap()
                .id;
            // 大きすぎる距離: L 字のへこんだ角を挟む線より外、輪郭の幅の半分より内
            let (steps, limit) = match (outward, name) {
                (true, "L 字") => ([0.5, 20.0, 1.0, 60.0, 3.0], 25.0),
                (true, _) => ([0.5, 20.0, 1.0, 60.0, 3.0], f64::INFINITY),
                _ => ([0.5, 7.0, 25.0, 8.0, 3.0], 10.0),
            };
            for d in steps {
                let what = format!("{name} 外 {outward} {d} mm");
                let sol = solved(&s, &[(distance, d)]);
                if d > limit {
                    if fits(&sol) || sol.folded.is_empty() {
                        bad.push(format!("{what}: 裏返る大きさなのに {:?}", sol.status));
                    }
                    continue;
                }
                if !fits(&sol) {
                    bad.push(format!("{what}: {:?}", sol.status));
                    continue;
                }
                let off = old
                    .iter()
                    .map(|(p, at)| gap(sol.points[p], *at))
                    .fold(0.0, f64::max);
                if off > 1e-9 {
                    bad.push(format!("{what}: 元が {off} 動く"));
                }
                s.adopt_solution(&sol);
                // 写しの点はどれも、元の線(延ばした直線を除く)から距離 d にある
                for p in copy.iter().flat_map(|id| ends(&s, *id)) {
                    let at = s.pos(p).unwrap();
                    let near = source
                        .iter()
                        .map(|id| to_curve(&s, *id, at))
                        .fold(f64::INFINITY, f64::min);
                    if (near - d).abs() > 1e-6 {
                        bad.push(format!("{what}: 写しの点 {at:?} の距離 {near}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 点から線分・円弧までの距離。
fn to_curve(s: &Sketch, id: EntityId, p: P2) -> f64 {
    let [a, b] = ends(s, id).map(|p| s.pos(p).unwrap());
    let to_ends = gap(p, a).min(gap(p, b));
    if let Some(Entity::Arc { center, .. }) = s.entity(id) {
        let c = s.pos(*center).unwrap();
        let turn = |q: P2| (q[1] - c[1]).atan2(q[0] - c[0]);
        let from = turn(a);
        let at = (turn(p) - from).rem_euclid(2.0 * PI);
        return if at <= (turn(b) - from).rem_euclid(2.0 * PI) {
            (gap(p, c) - gap(a, c)).abs()
        } else {
            to_ends
        };
    }
    let l = gap(a, b);
    let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    let w = [p[0] - a[0], p[1] - a[1]];
    let t = (w[0] * u[0] + w[1] * u[1]).clamp(0.0, l);
    gap(p, [a[0] + u[0] * t, a[1] + u[1] * t])
}

/// 斜めの面取りの寸法の付け方。
#[derive(Debug, Clone, Copy)]
enum Slant {
    Length,
    LengthAndAngle,
    Sides,
    AngleAndHeight,
}

/// 横の線・斜めの面取り・縦の線・横の線・縦の線の輪。面取りに寸法を付け、横の線の長さを変える。
#[test]
fn a_dimensioned_slanted_chamfer_never_flips_when_a_level_line_changes() {
    let mut bad = vec![];
    for slant in [
        Slant::Length,
        Slant::LengthAndAngle,
        Slant::Sides,
        Slant::AngleAndHeight,
    ] {
        for dx in [5.0, -5.0] {
            for top in [false, true] {
                for tall in [false, true] {
                    let mut s = Sketch::default();
                    let p = [
                        [0.0, 0.0],
                        [30.0, 0.0],
                        [30.0 + dx, 4.0],
                        [30.0 + dx, 20.0],
                        [0.0, 20.0],
                    ];
                    let (p, l) = path(&mut s, &p, true);
                    s.add_constraint(K::Fix { point: p[0] });
                    for i in [0, 3] {
                        s.add_constraint(K::Horizontal { line: l[i] });
                    }
                    for i in [2, 4] {
                        s.add_constraint(K::Vertical { line: l[i] });
                    }
                    let v = String::new;
                    let angle = K::Angle {
                        a: l[0],
                        b: l[1],
                        value: v(),
                    };
                    let up = K::VerticalDistance {
                        a: p[1],
                        b: p[2],
                        value: v(),
                    };
                    let side = K::HorizontalDistance {
                        a: p[1],
                        b: p[2],
                        value: v(),
                    };
                    let cut = K::Length {
                        line: l[1],
                        value: v(),
                    };
                    for k in match slant {
                        Slant::Length => vec![cut],
                        Slant::LengthAndAngle => vec![cut, angle],
                        Slant::Sides => vec![side, up],
                        Slant::AngleAndHeight => vec![angle, up],
                    } {
                        s.add_constraint(k);
                    }
                    if tall {
                        length(&mut s, l[4]);
                    }
                    let level = length(&mut s, l[if top { 3 } else { 0 }]);
                    for w in [31.0, 80.0, 12.0, 300.0, 30.0] {
                        let what = format!("{slant:?} dx {dx} 上 {top} 高さ {tall} {w} mm");
                        let sol = solved(&s, &[(level, w)]);
                        if !fits(&sol) {
                            bad.push(format!("{what}: {:?}", sol.status));
                            break;
                        }
                        let [a, b] = [p[1], p[2]].map(|p| sol.points[&p]);
                        let d = [b[0] - a[0], b[1] - a[1]];
                        if gap(d, [dx, 4.0]) > 1e-6 {
                            bad.push(format!("{what}: 面取りの向き {d:?}"));
                        }
                        s.adopt_solution(&sol);
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 全体の幅も決めてあれば、長さだけ決めた面取りは回るしかない。それでも反対側へは回らない。
#[test]
fn a_chamfer_between_two_fixed_widths_turns_without_flipping() {
    let mut s = Sketch::default();
    let p = [
        [0.0, 0.0],
        [30.0, 0.0],
        [35.0, 4.0],
        [35.0, 20.0],
        [0.0, 20.0],
    ];
    let (p, l) = path(&mut s, &p, true);
    s.add_constraint(K::Fix { point: p[0] });
    for i in [0, 3] {
        s.add_constraint(K::Horizontal { line: l[i] });
    }
    for i in [2, 4] {
        s.add_constraint(K::Vertical { line: l[i] });
    }
    let level = [l[1], l[3], l[0]].map(|l| length(&mut s, l))[2];
    for w in [29.0, 32.0, 34.5, 30.0] {
        let sol = solved(&s, &[(level, w)]);
        assert!(fits(&sol), "{w} mm: {:?}", sol.status);
        let [a, b] = [p[1], p[2]].map(|p| sol.points[&p]);
        assert!(
            (b[0] - 35.0).abs() < 1e-6 && b[1] > a[1],
            "{w} mm: {a:?} {b:?}"
        );
        s.adopt_solution(&sol);
    }
}

/// 線の端が遠くへ飛んだ形(解いた形も保存した形も)から、寸法を直して元の大きさへ戻す。
#[test]
fn a_line_end_thrown_far_away_comes_back_when_the_dimension_is_fixed() {
    let mut bad = vec![];
    for far in [1e4, 1e5, 1e6] {
        // 端だけが遠い線の長さ
        for dir in [[1.0, 0.0], [0.6, 0.8], [-0.28, 0.96]] {
            let mut s = Sketch::default();
            let (p, l) = path(&mut s, &[[0.0, 0.0], dir.map(|x| x * far)], false);
            s.add_constraint(K::Fix { point: p[0] });
            let len = length(&mut s, l[0]);
            let sol = solved(&s, &[(len, 30.0)]);
            let at = sol.points[&p[1]];
            if !fits(&sol) || gap(at, dir.map(|x| x * 30.0)) > 0.1 {
                bad.push(format!("線 {far} {dir:?}: {at:?} {:?}", sol.status));
            }
        }
        // 角が 1 つ遠い長方形の幅と高さ
        let mut s = Sketch::default();
        let r = s
            .add_rectangle((None, [0.0, 0.0]), (None, [far, far * 0.7]))
            .unwrap();
        s.add_constraint(K::Fix {
            point: ends(&s, r[0])[0],
        });
        let [w, h] = [r[0], r[1]].map(|l| length(&mut s, l));
        let sol = solved(&s, &[(w, 40.0), (h, 24.0)]);
        let at = sol.points[&ends(&s, r[1])[1]];
        if !fits(&sol) || gap(at, [40.0, 24.0]) > 1e-6 {
            bad.push(format!("長方形 {far}: {at:?} {:?}", sol.status));
        }
        // 底辺の両端の角度で頂点の決まる三角形。2 本がほぼ平行で、頂点が遠い
        let mut s = Sketch::default();
        let (p, l) = path(&mut s, &[[0.0, 0.0], [40.0, 0.0], [far / 2.0, far]], true);
        s.add_constraint(K::Fix { point: p[0] });
        s.add_constraint(K::Horizontal { line: l[0] });
        length(&mut s, l[0]);
        let [left, right] = [(l[2], l[0]), (l[0], l[1])].map(|(a, b)| {
            s.add_constraint(K::Angle {
                a,
                b,
                value: String::new(),
            })
        });
        // 片方ずつ直しても、両方を一度に直しても戻る
        let angles = [(left, 2.0 * PI / 3.0), (right, 2.0 * PI / 3.0)];
        let both = solved(&s, &angles);
        let first = solved(&s, &angles[1..]);
        s.adopt_solution(&first);
        let then = solved(&s, &angles[..1]);
        for (what, sol) in [("一度に", both), ("右だけ", first), ("続けて左", then)] {
            let at = sol.points[&p[2]];
            let good = what == "右だけ" || gap(at, [20.0, 20.0 * 3f64.sqrt()]) < 1e-5;
            if !fits(&sol) || !good {
                bad.push(format!("三角形 {far} {what}: 頂点 {at:?} {:?}", sol.status));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

fn insert(doc: &mut Document, type_id: &str, data: serde_json::Value) -> FeatureId {
    let id = doc.alloc_feature_id();
    let entry = FeatureEntry {
        id,
        type_id: type_id.into(),
        name: format!("形{}", id.0),
        data,
        suppressed: false,
        pin_bodies: false,
    };
    let op = Op::InsertFeature { index: None, entry };
    doc.apply(Transaction::new("試験の形", vec![op])).unwrap();
    id
}

fn insert_sketch(doc: &mut Document, s: &Sketch) -> FeatureId {
    insert(doc, SKETCH, serde_json::to_value(s).unwrap())
}

/// 再計算した機能 `id` の出力。失敗した時は誤りの文。
fn outputs(doc: &mut Document, m: &Modules, id: FeatureId) -> Result<kmb_core::Outputs, String> {
    let report = doc.recompute(&m.registry, m.kernel.as_ref());
    match report.feature(id) {
        Some(FeatureStatus::Ok { outputs, .. }) => Ok(outputs.clone()),
        other => Err(format!("{other:?}")),
    }
}

fn volume(doc: &mut Document, m: &Modules, id: FeatureId) -> Result<f64, String> {
    let Value::Shape(body) = outputs(doc, m, id)?["body"] else {
        panic!("ボディが無い")
    };
    Ok(m.kernel.mass(body).unwrap().volume)
}

/// 60 × 20 mm の板(押し出しは 5 mm)に、半径 2 mm の円を中心 `at` から並べる。数は式 `n`。
/// `round` なら `at` を通る円周に、そうでなければ 10 mm おきに x の向きへ。
fn plate_with_row(at: P2, round: bool) -> Sketch {
    let mut s = Sketch::default();
    let corners = [[0.0, 0.0], [60.0, 0.0], [60.0, 20.0], [0.0, 20.0]];
    path(&mut s, &corners, true);
    let c = s.add_point(at[0], at[1]);
    s.add_constraint(K::Fix { point: c });
    let circle = s.add_circle(c, 2.0);
    if round {
        s.add_circular_pattern(CircularPattern {
            entities: vec![circle],
            center: PatternCenter::At([30.0, 10.0]),
            count: 3,
            spacing: AngularSpacing::Total,
            angle: 2.0 * PI,
            suppressed: vec![],
        })
        .unwrap();
    } else {
        let row = |axis, count| PatternDirection {
            axis: PatternAxis::Angle(axis),
            count,
            distance: 10.0,
            distance_type: DistanceType::Spacing,
            symmetric: false,
        };
        s.add_rectangular_pattern(RectangularPattern {
            entities: vec![circle],
            suppressed: vec![],
            directions: [row(0.0, 3), row(PI / 2.0, 1)],
        })
        .unwrap();
    }
    match &mut s.patterns.last_mut().unwrap().expressions {
        Some(PatternExpressions::Rectangular { directions }) => directions[0].count = "n".into(),
        Some(PatternExpressions::Circular { count, .. }) => *count = "n".into(),
        other => panic!("{other:?}"),
    }
    s
}

/// 点 `p` を含む領域の名前。
fn region_at(doc: &mut Document, m: &Modules, sketch: FeatureId, p: P2) -> String {
    let faces = ProfileFaces::from_value(&outputs(doc, m, sketch).unwrap()["faces"]).unwrap();
    let inside = |l: &kmb_core::ProfileLoop| {
        let polygon: Vec<P2> = l.edges.iter().flat_map(|e| e.polyline(64)).collect();
        point_in_polygon(p, &polygon)
    };
    let mut found = faces
        .faces
        .iter()
        .filter(|f| inside(&f.region.outer) && !f.region.holes.iter().any(inside));
    let key = found.next().expect("領域").key.clone();
    assert!(found.next().is_none());
    key
}

fn set_count(doc: &mut Document, id: kmb_core::ParamId, count: u32) {
    let expr = count.to_string();
    let op = Op::SetParamExpr { id, expr };
    doc.apply(Transaction::new("数", vec![op])).unwrap();
}

/// 数の式 `n`(初めは 3)を持つ文書。
fn counted() -> (Document, kmb_core::ParamId) {
    let mut doc = Document::new();
    let n = doc.alloc_param_id();
    let param = Param::new(n, "n", "3");
    let op = Op::AddParam { index: None, param };
    doc.apply(Transaction::new("数", vec![op])).unwrap();
    (doc, n)
}

/// パターンの穴や切り欠きの間の板・元の円を押し出してから、パターンの数を変える。
#[test]
fn an_extrusion_survives_a_changed_pattern_count() {
    let m = kmb_bundle::modules();
    let disc = PI * 4.0;
    // (名前、並べる円の初めの中心、円周に並べるか、押し出す所、n 個の時の面積)
    type Area = fn(f64, f64) -> f64;
    let cases: [(&str, P2, bool, Option<P2>, Area); 6] = [
        (
            "穴の間の板",
            [5.0, 10.0],
            false,
            Some([1.0, 1.0]),
            |n, d| 1200.0 - n * d,
        ),
        (
            "円周の穴の間の板",
            [36.0, 10.0],
            true,
            Some([1.0, 1.0]),
            |n, d| 1200.0 - n * d,
        ),
        (
            "縁の切り欠き",
            [5.0, 20.0],
            false,
            Some([1.0, 1.0]),
            |n, d| 1200.0 - n * d / 2.0,
        ),
        ("元の円", [5.0, 10.0], false, Some([5.0, 10.0]), |_, d| d),
        (
            "円周の元の円",
            [36.0, 10.0],
            true,
            Some([36.0, 10.0]),
            |_, d| d,
        ),
        ("選ばずに全部", [5.0, 10.0], false, None, |n, d| {
            1200.0 - n * d
        }),
    ];
    let mut bad = vec![];
    for (name, at, round, pick, area) in cases {
        let (mut doc, n) = counted();
        let sketch = insert_sketch(&mut doc, &plate_with_row(at, round));
        let mut data = json!({"profile": sketch.0, "distance": "5 mm"});
        if let Some(p) = pick {
            data["regions"] = json!([region_at(&mut doc, &m, sketch, p)]);
        }
        let extrude = insert(&mut doc, "solid.extrude@1", data);
        for count in [3, 5, 2, 1, 4, 3] {
            set_count(&mut doc, n, count);
            let want = 5.0 * area(f64::from(count), disc);
            match volume(&mut doc, &m, extrude) {
                Ok(v) if (v - want).abs() < 1e-5 * want => {}
                got => bad.push(format!("{name} {count} 個: {got:?} ≠ {want}")),
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 画面でパターンの数を直すと、消えた写しを除いたスケッチが保存される。その後で増やしても、穴の間の板も
/// 選んだ写しも元のまま。
#[test]
fn an_extrusion_survives_a_pattern_saved_with_fewer_copies() {
    let m = kmb_bundle::modules();
    let disc = PI * 4.0;
    for (at, hole) in [([1.0, 1.0], true), ([25.0, 10.0], false)] {
        let (mut doc, n) = counted();
        let mut s = plate_with_row([5.0, 10.0], false);
        let sketch = insert_sketch(&mut doc, &s);
        let key = region_at(&mut doc, &m, sketch, at);
        let data = json!({"profile": sketch.0, "regions": [key], "distance": "5 mm"});
        let extrude = insert(&mut doc, "solid.extrude@1", data);
        for count in [2, 4, 1, 3, 5] {
            set_count(&mut doc, n, count);
            let scalar = kmb_core::Quantity::scalar(f64::from(count));
            let values = dimension_values(&s, &|name| (name == "n").then_some(scalar)).unwrap();
            s = s.evaluated_patterns(&values).unwrap();
            let data = serde_json::to_value(&s).unwrap();
            let op = Op::SetFeatureData { id: sketch, data };
            doc.apply(Transaction::new("数を直す", vec![op])).unwrap();
            let got = volume(&mut doc, &m, extrude);
            if !hole && count < 3 {
                let e = got.expect_err("選んだ写しは消えた");
                assert!(e.contains("選び直してください"), "{e}");
                continue;
            }
            let area = if hole {
                1200.0 - f64::from(count) * disc
            } else {
                disc
            };
            let v = got.unwrap_or_else(|e| panic!("{at:?} {count} 個: {e}"));
            assert!(
                (v - 5.0 * area).abs() < 1e-5 * 5.0 * area,
                "{at:?} {count} 個: {v}"
            );
        }
    }
}

/// 数を変えて選んだ領域が無くなる・どちらとも決められない時は、隣の領域へ付け替えない。
#[test]
fn a_changed_pattern_count_never_moves_the_extrusion_to_a_neighbour() {
    let m = kmb_bundle::modules();
    // 板を 10 mm おきの縦の線で分けた区画。線の数を減らすと、間の区画は無くなる
    let mut s = plate_with_row([5.0, 10.0], false);
    let at = s.patterns[0].def.entities()[0];
    let a = s.add_point(5.0, -5.0);
    let b = s.add_point(5.0, 25.0);
    let line = s.add_line(a, b);
    let mut data = serde_json::to_value(&s.patterns[0]).unwrap();
    let copies = s.patterns[0].copies.clone();
    data["def"]["entities"] = json!([line]);
    data["copies"] = json!([]);
    let gone: Vec<_> = copies.iter().flat_map(|c| c.entities.clone()).collect();
    s.patterns[0] = serde_json::from_value(data).unwrap();
    s.remove_entities(&gone);
    s.remove_entities(&[at]);
    for (pick, still) in [([10.0, 10.0], 2), ([20.0, 10.0], 3)] {
        let (mut doc, n) = counted();
        let sketch = insert_sketch(&mut doc, &s);
        let key = region_at(&mut doc, &m, sketch, pick);
        let data = json!({"profile": sketch.0, "regions": [key], "distance": "5 mm"});
        let extrude = insert(&mut doc, "solid.extrude@1", data);
        for count in [3, 5, 2, 1, 3] {
            set_count(&mut doc, n, count);
            let got = volume(&mut doc, &m, extrude);
            if count >= still {
                let v = got.unwrap_or_else(|e| panic!("{pick:?} {count} 本: {e}"));
                assert!((v - 1000.0).abs() < 1e-3, "{pick:?} {count} 本: {v}");
            } else {
                assert!(got.is_err(), "{pick:?} {count} 本: {got:?}");
            }
        }
    }
    // 穴の中も一緒に選んだ板は、増えた穴の中も埋まったまま
    let (mut doc, n) = counted();
    let sketch = insert_sketch(&mut doc, &plate_with_row([5.0, 10.0], false));
    let keys = [[1.0, 1.0], [5.0, 10.0], [15.0, 10.0], [25.0, 10.0]]
        .map(|p| region_at(&mut doc, &m, sketch, p));
    let data = json!({"profile": sketch.0, "regions": keys, "distance": "5 mm"});
    let extrude = insert(&mut doc, "solid.extrude@1", data);
    set_count(&mut doc, n, 5);
    let v = volume(&mut doc, &m, extrude).unwrap();
    assert!((v - 6000.0).abs() < 1e-3, "{v}");
}

/// 穴の壁を穴の軸の向きに写した円。保存して開き直しても参照が切れず、穴の大きさに付いて行く。
#[test]
fn the_wall_of_a_round_hole_projected_along_its_axis_survives_reopening() {
    let mut bad = vec![];
    for (plane, flat) in [
        (SketchPlane::Xy, Plane::XY),
        (SketchPlane::Yz, Plane::YZ),
        (SketchPlane::Zx, Plane::ZX),
    ] {
        for (at, r) in [([20.0, 12.0], 5.0), ([13.0 / 3.0, 17.7], 3.1)] {
            // 板を貫く穴・途中で溝が横切る穴・止まり穴
            for kind in ["貫通", "溝", "止まり"] {
                let what = format!("{plane:?} {at:?} {kind}");
                let m = kmb_bundle::modules();
                let mut doc = Document::new();
                let base = || Sketch {
                    plane: plane.clone(),
                    ..Sketch::default()
                };
                let hole = |r: f64| {
                    let mut s = base();
                    let c = s.add_point(at[0], at[1]);
                    s.add_circle(c, r);
                    s
                };
                let mut s = base();
                path(
                    &mut s,
                    &[[0.0, 0.0], [40.0, 0.0], [40.0, 24.0], [0.0, 24.0]],
                    true,
                );
                let s = insert_sketch(&mut doc, &s);
                let plate = json!({"profile": s.0, "distance": "10 mm"});
                let plate = insert(&mut doc, "solid.extrude@1", plate);
                let circle = insert_sketch(&mut doc, &hole(r));
                let depth = if kind == "止まり" { "6 mm" } else { "10 mm" };
                let cut = json!({"profile": circle.0, "distance": depth, "operation": "cut", "target": plate.0});
                let mut body = insert(&mut doc, "solid.extrude@1", cut);
                let wall = format!("f{}:", body.0);
                if kind == "溝" {
                    // 穴の片側だけを横切る、深さ 4 mm の溝
                    let mut s = base();
                    let (x, y) = (at[0], at[1]);
                    path(
                        &mut s,
                        &[[x, y - 1.0], [38.0, y - 1.0], [38.0, y + 1.0], [x, y + 1.0]],
                        true,
                    );
                    let s = insert_sketch(&mut doc, &s);
                    let cut = json!({"profile": s.0, "distance": "4 mm", "operation": "cut", "target": body.0});
                    body = insert(&mut doc, "solid.extrude@1", cut);
                }
                let report = doc.recompute(&m.registry, m.kernel.as_ref());
                assert_eq!(report.error_count(), 0, "{what}: {report:?}");
                let (owner, h) =
                    kmb_core::visible_bodies_before(doc.data(), &m.registry, &report, None)[0];
                assert!(owner.0 <= body.0);
                let mesh = m.kernel.mesh(h, BODY_MESH_TOL).unwrap();
                let edges = body_edge_refs(m.kernel.as_ref(), owner, h, &flat);
                let walls: Vec<_> = face_trace_refs(&mesh, &flat, owner, &edges)
                    .into_iter()
                    .filter(|t| matches!(t.shape, RefShape::Circle { .. }))
                    .collect();
                if walls.len() != 1 {
                    bad.push(format!("{what}({wall}): 壁の跡 {walls:?}"));
                    continue;
                }
                let mut s = base();
                let id = s.add_projection_as(&walls[0], false);
                let later = insert_sketch(&mut doc, &s);
                // 開き直してから、穴を大きくしてから、もう一度開き直してから
                for new in [r, r + 0.7, r + 0.7] {
                    let data = serde_json::to_value(hole(new)).unwrap();
                    doc.apply(Transaction::new(
                        "穴の大きさ",
                        vec![Op::SetFeatureData { id: circle, data }],
                    ))
                    .unwrap();
                    doc = Document::from_json(&doc.to_json()).unwrap();
                    let m = kmb_bundle::modules();
                    let out = match outputs(&mut doc, &m, later) {
                        Ok(out) => out,
                        Err(e) => {
                            bad.push(format!("{what} {new}: {e}"));
                            continue;
                        }
                    };
                    let notes = kmb_core::warnings_of(&out);
                    if !notes.is_empty() {
                        bad.push(format!("{what} {new}: {notes:?}"));
                    }
                    let got = solution_of(&out["sketch"]).unwrap().radii[&id];
                    if (got - new).abs() > 1e-6 {
                        bad.push(format!("{what} {new}: 半径 {got}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 真ん中が細くくびれた、閉じたスプラインの輪を押し出す。
#[test]
fn a_closed_curve_with_a_narrow_waist_can_be_extruded() {
    let m = kmb_bundle::modules();
    let mut bad = vec![];
    for control in [false, true] {
        for waist in [2.0, 0.5, 0.1, 0.03, 0.01] {
            for turn in [0.0f64, 0.4] {
                // 制御点の曲線は点を通らないので、くびれの幅が waist になる高さに置く
                let y = if control {
                    (3.0 * waist - 16.0) / 4.0
                } else {
                    waist / 2.0
                };
                let spots: Vec<Spot> = [
                    [-20.0, 0.0],
                    [-12.0, -8.0],
                    [0.0, -y],
                    [12.0, -8.0],
                    [20.0, 0.0],
                    [12.0, 8.0],
                    [0.0, y],
                    [-12.0, 8.0],
                ]
                .map(|[x, y]: P2| {
                    let (sin, cos) = turn.sin_cos();
                    (None, [x * cos - y * sin + 3.3, x * sin + y * cos - 1.7])
                })
                .to_vec();
                let mut s = Sketch::default();
                let id = s.add_spline(&spots, control, true).unwrap();
                let sol = solved(&s, &[]);
                let line = s.curve_polyline(&sol, id, 1e-5).unwrap();
                let area = (0..line.len())
                    .map(|i| {
                        let (a, b) = (line[i], line[(i + 1) % line.len()]);
                        a[0] * b[1] - a[1] * b[0]
                    })
                    .sum::<f64>()
                    .abs()
                    / 2.0;
                let what = format!("制御点 {control} くびれ {waist} mm 回転 {turn}");
                let (profile, _) = profile_of(&s, &sol, Plane::XY);
                if profile.regions.len() != 1 {
                    bad.push(format!("{what}: 領域 {}", profile.regions.len()));
                }
                let mut doc = Document::new();
                let sketch = insert_sketch(&mut doc, &s);
                let extrude = insert(
                    &mut doc,
                    "solid.extrude@1",
                    json!({"profile": sketch.0, "distance": "5 mm"}),
                );
                match volume(&mut doc, &m, extrude) {
                    Ok(v) if (v - 5.0 * area).abs() < 1e-3 * 5.0 * area => {}
                    got => bad.push(format!("{what}: {got:?} ≠ {}", 5.0 * area)),
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
