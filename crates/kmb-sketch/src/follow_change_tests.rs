//! 確かめること: 寸法や元の形を変えても、なめらかにつながる線が折り返さず、180° を越える角度の線が反対側へ
//! 回らず、オフセットの写しが元に付いて来る。オフセットの距離を変えると写しだけが動く。

use crate::ConstraintKind as K;
use crate::*;

type P2 = [f64; 2];

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn unit(a: P2) -> P2 {
    let l = a[0].hypot(a[1]);
    [a[0] / l, a[1] / l]
}

fn gap(a: P2, b: P2) -> f64 {
    let d = sub(a, b);
    d[0].hypot(d[1])
}

fn ends(s: &Sketch, id: EntityId) -> [EntityId; 2] {
    let (a, b) = s.entity(id).unwrap().ends().unwrap();
    [a, b]
}

/// 寸法 `set` の値(長さは mm、角度は rad)だけを変え、ほかは今の形で測った値で解く。
#[track_caller]
fn solved(s: &Sketch, set: &[(ConstraintId, f64)], what: &str) -> Solution {
    let mut values = s.measured_values(0.0);
    values.extend(set.iter().copied());
    let sol = solve(s, &values).unwrap();
    let fits = !matches!(sol.status, SolveStatus::Inconsistent { .. });
    assert!(fits, "{what}: {:?}", sol.status);
    sol
}

/// 線分か円弧 `id` を、端 `from` から出ていく向き。
fn heading(s: &Sketch, sol: &Solution, id: EntityId, from: EntityId) -> P2 {
    let [a, b] = ends(s, id);
    let p = sol.points[&from];
    match s.entity(id).unwrap() {
        Entity::Arc { center, start, .. } => {
            let r = unit(sub(p, sol.points[center]));
            if *start == from {
                [-r[1], r[0]]
            } else {
                [r[1], -r[0]]
            }
        }
        _ => unit(sub(sol.points[if a == from { &b } else { &a }], p)),
    }
}

/// 点 `p` の、線分 `line` を延ばした直線の左(正)か右(負)への距離。
fn beside(s: &Sketch, sol: &Solution, line: EntityId, p: EntityId) -> f64 {
    let [a, b] = ends(s, line).map(|p| sol.points[&p]);
    let (d, w) = (unit(sub(b, a)), sub(sol.points[&p], a));
    d[0] * w[1] - d[1] * w[0]
}

fn lines(s: &Sketch, ids: &[EntityId]) -> Vec<EntityId> {
    let line = |id: &&EntityId| matches!(s.entity(**id), Some(Entity::Line { .. }));
    ids.iter().filter(line).copied().collect()
}

/// 横の線・左へ曲がる円弧・斜めの線・右へ曲がる円弧・線を、接してつないだ形。
struct Chain {
    s: Sketch,
    curves: [EntityId; 5],
    joints: [EntityId; 4],
    first: EntityId,
    last: EntityId,
}

fn chain() -> Chain {
    let mut s = Sketch::default();
    let t = 50f64.to_radians();
    let along = |p: P2, x: f64, y: f64| {
        [
            p[0] + x * t.cos() - y * t.sin(),
            p[1] + x * t.sin() + y * t.cos(),
        ]
    };
    let (a, c1) = ([30.0, 0.0], [30.0, 10.0]);
    let b = along(c1, 0.0, -10.0);
    let c = along(b, 20.0, 0.0);
    let c2 = along(c, 0.0, -8.0);
    let d = [c2[0], c2[1] + 8.0];
    let [o, a, c1, b, c, c2, d, e] =
        [[0.0, 0.0], a, c1, b, c, c2, d, [d[0] + 25.0, d[1]]].map(|p| s.add_point(p[0], p[1]));
    let curves = [
        s.add_line(o, a),
        s.add_arc(c1, a, b),
        s.add_line(b, c),
        s.add_arc(c2, d, c),
        s.add_line(d, e),
    ];
    s.add_constraint(K::Fix { point: o });
    s.add_constraint(K::Horizontal { line: curves[0] });
    for (line, circle) in [(0, 1), (2, 1), (2, 3), (4, 3)] {
        s.add_constraint(K::Tangent {
            line: curves[line],
            circle: curves[circle],
        });
    }
    Chain {
        s,
        curves,
        joints: [a, b, c, d],
        first: o,
        last: e,
    }
}

#[test]
fn smooth_lines_do_not_fold_back_when_a_dimension_changes() {
    let c = chain();
    let [l1, a1, l2, a2, l3] = c.curves;
    let value = String::new;
    let length = |line| K::Length {
        line,
        value: value(),
    };
    let radius = |circle| K::Radius {
        circle,
        value: value(),
    };
    let width = |a, b| K::HorizontalDistance {
        a,
        b,
        value: value(),
    };
    let angle = |b| K::Angle {
        a: l1,
        b,
        value: value(),
    };
    let deg = f64::to_radians;
    let cases = [
        ("初めの線", length(l1), vec![1.0, 80.0, 300.0]),
        ("間の線", length(l2), vec![0.5, 80.0, 300.0]),
        ("終わりの線", length(l3), vec![0.5, 300.0]),
        ("初めの円弧", radius(a1), vec![0.5, 100.0]),
        ("次の円弧", radius(a2), vec![0.5, 30.0, 100.0]),
        ("間の線の角度", angle(l2), vec![deg(5.0), deg(120.0)]),
        ("終わりの線の角度", angle(l3), vec![deg(90.0), deg(150.0)]),
        ("全体の幅", width(c.first, c.last), vec![5.0, 40.0, 500.0]),
        (
            "途中までの幅",
            width(c.first, c.joints[2]),
            vec![5.0, 200.0],
        ),
    ];
    for (name, kind, values) in cases {
        let mut s = c.s.clone();
        let id = s.add_constraint(kind);
        for v in values {
            let what = format!("{name}を {v:.3} にする");
            let sol = solved(&s, &[(id, v)], &what);
            for (i, p) in c.joints.iter().enumerate() {
                let (u, w) = (
                    heading(&s, &sol, c.curves[i], *p),
                    heading(&s, &sol, c.curves[i + 1], *p),
                );
                let dot = u[0] * w[0] + u[1] * w[1];
                assert!(dot < -0.999, "{what}と、継ぎ目 {i} で折り返す({dot})");
            }
        }
    }
}

#[test]
fn collinear_lines_do_not_fold_back_when_a_dimension_changes() {
    let mut s = Sketch::default();
    let p = [[0.0, 0.0], [20.0, 5.0], [40.0, 10.0]].map(|p| s.add_point(p[0], p[1]));
    let (a, b) = (s.add_line(p[0], p[1]), s.add_line(p[1], p[2]));
    s.add_constraint(K::Collinear { a, b });
    let value = String::new;
    let total = K::Distance {
        a: p[0],
        b: p[2],
        value: value(),
    };
    let first = K::Length {
        line: a,
        value: value(),
    };
    for (name, kind, values) in [
        ("全長", total, [5.0, 200.0]),
        ("手前", first, [45.0, 200.0]),
    ] {
        let mut s = s.clone();
        let id = s.add_constraint(kind);
        for v in values {
            let what = format!("{name}を {v} にする");
            let sol = solved(&s, &[(id, v)], &what);
            let (u, w) = (heading(&s, &sol, a, p[1]), heading(&s, &sol, b, p[1]));
            assert!(u[0] * w[0] + u[1] * w[1] < 0.0, "{what}と 2 本が重なる");
        }
    }
}

/// 端を共有する横の線と、`deg` 度の線。`offset` なら 3 mm 離した写しも作る。角度の寸法を返す。
struct Angled {
    s: Sketch,
    source: [EntityId; 2],
    copy: Vec<EntityId>,
    corner: EntityId,
    angle: ConstraintId,
}

fn angled(deg: f64, offset: Option<bool>) -> Angled {
    let mut s = Sketch::default();
    let t = deg.to_radians();
    let [v, a, b] = [[0.0, 0.0], [30.0, 0.0], [25.0 * t.cos(), 25.0 * t.sin()]]
        .map(|p| s.add_point(p[0], p[1]));
    let source = [s.add_line(v, a), s.add_line(v, b)];
    s.add_constraint(K::Fix { point: v });
    s.add_constraint(K::Horizontal { line: source[0] });
    let copy = offset.map_or(vec![], |out| s.offset(&source, 3.0, "3 mm", out));
    let angle = s.add_constraint(K::Angle {
        a: source[0],
        b: source[1],
        value: String::new(),
    });
    Angled {
        s,
        source,
        copy,
        corner: v,
        angle,
    }
}

impl Angled {
    /// 角度を `deg` 度にして、解いた形を保存する。後の線の向き(0〜360 度)を返す。
    #[track_caller]
    fn turn(&mut self, deg: f64) -> f64 {
        let sol = solved(
            &self.s,
            &[(self.angle, deg.to_radians())],
            &format!("{deg} 度"),
        );
        let base = solved(&self.s, &[], "前の形");
        for (from, to) in self.source.iter().zip(&self.copy) {
            for p in ends(&self.s, *to) {
                let [was, now] = [&base, &sol].map(|sol| beside(&self.s, sol, *from, p));
                assert!(
                    (was - now).abs() < 1e-5,
                    "{deg} 度: 写しが {was} から {now} へ"
                );
            }
        }
        let u = heading(&self.s, &sol, self.source[1], self.corner);
        self.s.adopt_solution(&sol);
        u[1].atan2(u[0]).to_degrees().rem_euclid(360.0)
    }
}

#[test]
fn an_angle_past_a_half_turn_stays_on_the_drawn_side() {
    let steps: [&[f64]; 5] = [
        &[200.0, 220.0, 170.0],
        &[180.0, 170.0],
        &[200.0, 270.0, 330.0, 190.0],
        &[270.0],
        &[330.0, 60.0],
    ];
    for offset in [None, Some(true), Some(false)] {
        for start in [30.0, 170.0] {
            for path in steps {
                let mut a = angled(start, offset);
                for &deg in path {
                    let got = a.turn(deg);
                    let what = format!("{start} 度から {path:?}(写し {offset:?})");
                    assert!((got - deg).abs() < 1e-3, "{what}: {deg} 度で {got} 度");
                }
            }
        }
    }
}

/// 保存した文書を開き直しても、180° を越える角度の線は続きから回る。
#[test]
fn an_angle_past_a_half_turn_is_remembered_in_the_document() {
    let mut a = angled(30.0, None);
    a.turn(200.0);
    let text = serde_json::to_string(&a.s).unwrap();
    a.s = serde_json::from_str(&text).unwrap();
    assert!((a.turn(170.0) - 170.0).abs() < 1e-3);
    let text = serde_json::to_string(&a.s).unwrap();
    assert!(!text.contains("beyond_half"), "180° 以下では書かない");
}

/// 同じ 2 本の線は 40 度とも 220 度とも測れる。値に合っている形は、開いただけでは動かさない。
#[test]
fn an_angle_already_satisfied_the_other_way_round_does_not_move() {
    let mut a = angled(40.0, None);
    assert!((a.turn(220.0) - 40.0).abs() < 1e-3);
    // 反対の向きに描いた 2 本は、値を変えた分だけ回る(裏返らない)
    let mut a = angled(200.0, None);
    assert!((a.turn(20.0) - 200.0).abs() < 1e-3);
    assert!((a.turn(50.0) - 230.0).abs() < 1e-3);
}

/// ちょうど半周ずれた値に変えると、線がその向きへ回る(寸法を直した時も、パラメータで変わった時も、解く値が
/// 変わるだけで同じ)。
#[test]
fn an_angle_changed_by_exactly_a_half_turn_turns_the_line() {
    for offset in [None, Some(true), Some(false)] {
        for path in [
            [150.0, 330.0, 150.0],
            [330.0, 150.0, 330.0],
            [40.0, 220.0, 40.0],
        ] {
            let mut a = angled(100.0, offset);
            for deg in path {
                let got = a.turn(deg);
                assert!(
                    (got - deg).abs() < 1e-3,
                    "{path:?}(写し {offset:?}): {deg} 度で {got} 度"
                );
            }
        }
    }
}

/// 値を控えていない前の文書は、180° を越える値が半周ずれた形で合っていても、開いただけでは動かない。直す時は、
/// 直す前の値を控えてから値を変えるので回る。
#[test]
fn an_older_document_turns_only_when_its_value_is_edited() {
    let old = angled(150.0, None);
    let text = serde_json::to_string(&old.s).unwrap();
    assert!(!text.contains("solved_angle") && !text.contains("beyond_half"));
    let deg = |v: f64| std::collections::HashMap::from([(old.angle, f64::to_radians(v))]);
    let read = |s: &Sketch, sol: &Solution| {
        let u = heading(s, sol, old.source[1], old.corner);
        u[1].atan2(u[0]).to_degrees().rem_euclid(360.0)
    };
    let sol = solve(&old.s, &deg(330.0)).unwrap();
    assert!((read(&old.s, &sol) - 150.0).abs() < 1e-3, "開いただけ");
    // 直す前の値が 330° でも、線は 150° を向いている。150° へ直す時は動かさない
    for (was, now) in [(150.0, 330.0), (330.0, 150.0), (330.0, 340.0)] {
        let mut s = old.s.clone();
        s.remember_angles(&old.s, &deg(was), &deg(now));
        let sol = solve(&s, &deg(now)).unwrap();
        let got = read(&s, &sol);
        assert!((got - now).abs() < 1e-3, "{was} → {now}: {got}");
    }
    // 新しく付けた寸法は、付けた値で合っている
    let mut none = old.s.clone();
    none.constraints.retain(|c| c.id != old.angle);
    let mut s = old.s.clone();
    s.remember_angles(&none, &Default::default(), &deg(150.0));
    let sol = solve(&s, &deg(330.0)).unwrap();
    assert!((read(&s, &sol) - 330.0).abs() < 1e-3);
}

/// 満たせない角度は、保存する印も、合っていた値も変えない。拘束を外せば続きから回る。
#[test]
fn an_angle_that_cannot_be_reached_is_not_remembered() {
    let mut a = angled(100.0, None);
    a.turn(150.0);
    let fixes = a.source.map(|line| {
        let [_, tip] = ends(&a.s, line);
        a.s.add_constraint(K::Fix { point: tip })
    });
    let values = std::collections::HashMap::from([(a.angle, 330f64.to_radians())]);
    let sol = solve(&a.s, &values).unwrap();
    assert!(matches!(sol.status, SolveStatus::Inconsistent { .. }));
    assert!(sol.angles.is_empty() && sol.beyond_half.is_empty());
    a.s.constraints.retain(|c| !fixes.contains(&c.id));
    assert!((a.turn(330.0) - 330.0).abs() < 1e-3);
}

/// 寸法の名前で値を直す入口(CLI・MCP・パラメータの表)でも、直す前の値を控える。
#[test]
fn an_angle_edited_by_its_name_turns_the_line() {
    let mut a = angled(150.0, None);
    let c = a.s.constraints.iter_mut().find(|c| c.id == a.angle);
    *c.unwrap().kind.value_mut().unwrap() = "150 deg".into();
    a.s.dim_names.insert(a.angle, "d1".into());
    let s = a.s.with_dim_value("d1", "330 deg").unwrap();
    let sol = solve(&s, &dimension_values(&s, &|_| None).unwrap()).unwrap();
    let u = heading(&s, &sol, a.source[1], a.corner);
    let got = u[1].atan2(u[0]).to_degrees().rem_euclid(360.0);
    assert!((got - 330.0).abs() < 1e-3, "{got}");
}

#[test]
fn the_copy_follows_after_a_corner_is_added_to_the_source() {
    for outward in [true, false] {
        for round in [false, true] {
            for chamfer in [false, true] {
                // 写しの距離 3 mm より小さい角と大きい角
                for size in [1.0, 5.0] {
                    let mut s = Sketch::default();
                    let source = s
                        .add_rectangle((None, [0.0, 0.0]), (None, [40.0, 24.0]))
                        .unwrap();
                    let [width, height] = [0, 1].map(|i| {
                        s.add_constraint(K::Length {
                            line: source[i],
                            value: String::new(),
                        })
                    });
                    let copy = s.offset_corners(&source, 3.0, "3 mm", outward, round);
                    let copy = lines(&s, &copy);
                    let corner = ends(&s, source[0])[1];
                    let value = format!("{size} mm");
                    if chamfer {
                        let cut = Chamfer::Equal { d: size, value };
                        s.chamfer_corner_with(corner, None, &cut).unwrap();
                    } else {
                        s.fillet_corner(corner, size, &value).unwrap();
                    }
                    for (w, h) in [(80.0, 24.0), (25.0, 60.0)] {
                        let what = format!(
                            "外 {outward} 丸め {round} 面取り {chamfer} {size} mm: {w} × {h}"
                        );
                        let sol = solved(&s, &[(width, w), (height, h)], &what);
                        for (from, to) in source.iter().zip(&copy) {
                            for p in ends(&s, *to) {
                                let d = beside(&s, &sol, *from, p).abs();
                                assert!((d - 3.0).abs() < 1e-6, "{what}: 距離 {d}");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_end_of_an_open_copy_goes_where_it_is_dragged() {
    for outward in [true, false] {
        for round in [false, true] {
            let mut s = Sketch::default();
            let p = [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0]].map(|p| s.add_point(p[0], p[1]));
            let source = [s.add_line(p[0], p[1]), s.add_line(p[1], p[2])];
            let copy = s.offset_corners(&source, 3.0, "3 mm", outward, round);
            let copy = lines(&s, &copy);
            // 写しの線の端を、線に沿って延ばす・縮める
            for (end, axis, to) in [
                (ends(&s, copy[0])[0], 0, -12.0),
                (ends(&s, copy[0])[0], 0, 9.0),
                (ends(&s, copy[1])[1], 1, 37.0),
                (ends(&s, copy[1])[1], 1, 11.0),
            ] {
                let mut goal = s.pos(end).unwrap();
                goal[axis] = to;
                let mut held = s.clone();
                held.set_point(end, goal[0], goal[1]);
                let values = s.measured_values(0.0);
                let sol = solve_dragging(&s, &held, &values, &[end].into(), None).unwrap();
                let what = format!("外 {outward} 丸め {round}: {goal:?}");
                assert!(gap(sol.points[&end], goal) < 1e-6, "{what}: 付いて来ない");
                for q in p {
                    assert!(gap(sol.points[&q], s.pos(q).unwrap()) < 1e-6, "{what}: 元");
                }
            }
        }
    }
}

/// 距離の寸法。
fn distance_of(s: &Sketch) -> ConstraintId {
    s.constraints
        .iter()
        .rev()
        .find(|c| {
            matches!(
                c.kind,
                K::PointLineDistance { .. } | K::CircleDistance { .. }
            )
        })
        .expect("距離の寸法")
        .id
}

/// `source` の点と円の半径が、保存された形から動いた量の最大。
fn moved(s: &Sketch, sol: &Solution, source: &[EntityId]) -> f64 {
    let curves = || source.iter().map(|id| s.entity(*id).unwrap());
    let points = curves()
        .flat_map(Entity::points)
        .map(|p| gap(sol.points[&p], s.pos(p).unwrap()));
    let radii = curves().filter_map(|e| match e {
        Entity::Circle { id, radius, .. } => Some((sol.radii[id] - radius).abs()),
        _ => None,
    });
    points.chain(radii).fold(0.0, f64::max)
}

type Draw = fn(&mut Sketch) -> Vec<EntityId>;

#[test]
fn changing_the_distance_moves_only_the_copy() {
    let shapes: [(&str, Draw); 5] = [
        ("長方形", |s| {
            let [a, b] = [[5.0, 5.0], [55.0, 35.0]].map(|p| (None, p));
            s.add_rectangle(a, b).unwrap().to_vec()
        }),
        ("長穴", |s| {
            let [a, b] = [[0.0, 0.0], [40.0, 10.0]].map(|p| (None, p));
            s.add_slot(a, b, 24.0).unwrap().to_vec()
        }),
        ("円", |s| {
            let c = s.add_point(3.0, 4.0);
            vec![s.add_circle(c, 20.0)]
        }),
        ("円弧", |s| {
            let [c, a, b] = [[0.0, 0.0], [20.0, 0.0], [0.0, 20.0]].map(|p| s.add_point(p[0], p[1]));
            vec![s.add_arc(c, a, b)]
        }),
        ("開いた線", |s| {
            let [a, b, c] =
                [[0.0, 0.0], [30.0, 5.0], [35.0, 40.0]].map(|p| s.add_point(p[0], p[1]));
            vec![s.add_line(a, b), s.add_line(b, c)]
        }),
    ];
    for (name, draw) in shapes {
        for outward in [true, false] {
            for round in [false, true] {
                let mut s = Sketch::default();
                let source = draw(&mut s);
                assert!(
                    !s.offset_corners(&source, 3.0, "3 mm", outward, round)
                        .is_empty()
                );
                for d in [1.0, 11.0] {
                    let what = format!("{name} 外 {outward} 丸め {round} {d} mm");
                    let sol = solved(&s, &[(distance_of(&s), d)], &what);
                    let off = moved(&s, &sol, &source);
                    assert!(off < 1e-9, "{what}: 元が {off} 動く");
                }
            }
        }
    }
}

/// 写しの大きさを寸法で決めてあれば、距離を変えると元の方が動く。
#[test]
fn a_dimensioned_copy_lets_the_source_move() {
    let mut s = Sketch::default();
    let source = s
        .add_rectangle((None, [0.0, 0.0]), (None, [40.0, 24.0]))
        .unwrap();
    let copy = s.offset(&source, 3.0, "3 mm", true);
    let distance = distance_of(&s);
    let width = s.add_constraint(K::Length {
        line: copy[0],
        value: String::new(),
    });
    let sol = solved(&s, &[(distance, 5.0), (width, 46.0)], "写しの幅を決める");
    let [a, b] = ends(&s, source[0]).map(|p| sol.points[&p]);
    assert!((gap(a, b) - 36.0).abs() < 1e-6, "{}", gap(a, b));
}

/// 線が 150 本のオフセットでも、距離を変えた時に解き直す回数が増えない。
#[test]
fn the_distance_of_a_long_outline_is_solved_in_a_few_steps() {
    let n = 150;
    let mut s = Sketch::default();
    let points: Vec<_> = (0..n)
        .map(|i| {
            let t = i as f64 / n as f64 * std::f64::consts::TAU;
            let r = if i % 2 == 0 { 100.0 } else { 92.0 };
            s.add_point(r * t.cos(), r * t.sin())
        })
        .collect();
    let source: Vec<_> = (0..n)
        .map(|i| s.add_line(points[i], points[(i + 1) % n]))
        .collect();
    assert_eq!(s.offset(&source, 2.0, "2 mm", true).len(), n);
    for d in [1.0, 3.5] {
        let sol = solved(&s, &[(distance_of(&s), d)], &format!("{d} mm"));
        assert!(sol.iterations <= 3, "{d} mm: {} 回", sol.iterations);
        assert!(moved(&s, &sol, &source) < 1e-9);
    }
}

/// 境の線を 2 度描いても、左右の領域は 1 つにならない。
#[test]
fn a_border_drawn_twice_keeps_the_neighbours_apart() {
    // 右の長方形の下と上、境に重ねてもう 1 本描く線の下と上
    for (low, high, extra) in [
        (0.0, 10.0, None),
        (0.0, 10.0, Some([10.0, 0.0])),
        (2.0, 7.0, None),
        (0.0, 10.0, Some([-3.0, 13.0])),
    ] {
        let mut s = Sketch::default();
        let mut rectangle = |x0: f64, x1: f64, y0: f64, y1: f64| {
            let p = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| s.add_point(p[0], p[1]));
            for i in 0..4 {
                s.add_line(p[i], p[(i + 1) % 4]);
            }
        };
        rectangle(0.0, 20.0, 0.0, 10.0);
        rectangle(20.0, 35.0, low, high);
        if let Some([from, to]) = extra {
            let [a, b] = [from, to].map(|y| s.add_point(20.0, y));
            s.add_line(a, b);
        }
        let sol = solved(&s, &[], "2 度描いた境");
        let mut areas: Vec<f64> = faces_of(&s, &sol, kmb_core::Plane::XY)
            .faces
            .iter()
            .map(|f| f.region.outer.signed_area().abs())
            .collect();
        areas.sort_by(f64::total_cmp);
        let want = [15.0 * (high - low), 200.0];
        assert_eq!(areas.len(), 2, "{low}〜{high} {extra:?}: {areas:?}");
        for (got, want) in areas.iter().zip(want) {
            assert!(
                (got - want).abs() < 1e-6,
                "{low}〜{high} {extra:?}: {areas:?}"
            );
        }
    }
}
