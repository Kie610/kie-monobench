//! 確かめること: 解き方のわずかな狂いや式の持ち方で、後の形が崩れない。
//! 横線に直角の線は傾かず、パターンの数を 1 にして戻しても間隔の式が残り、中心の長方形を
//! 中心で破断しても中心の点は 1 つのまま。

use crate::ConstraintKind as K;
use crate::*;
use kmb_core::Quantity;
use std::collections::HashMap;

/// 横線に直角の線(回転の軸に使う)が、上下にまっすぐ解ける。原点の近くと遠く、傾けて描いた線、
/// 端が横線の途中に乗る線で見る。
///
/// 許す傾きは、直角の式(向きの内積を長さで割った値、つまり傾きの rad)を解き終わりとみなす
/// 大きさ 1e-10 と、座標の丸め(座標の大きさ × 2.2e-16 を線の長さで割った値)の 4 倍の和。
/// 長さ 1 m の軸の端で 1e-7 mm なので、形状カーネルの許容差(1e-6 mm)より小さい。
#[test]
fn a_line_perpendicular_to_a_horizontal_line_is_not_tilted() {
    for at in [0.0, 1000.0, 100_000.0] {
        for lean in [0.0, 1e-7, 1e-3, 0.7, -4.0, 25.0] {
            for on_line in [false, true] {
                let mut s = Sketch::default();
                let a = s.add_point(at, at);
                let b = s.add_point(at + 40.0, at + 0.3);
                let base = s.add_line(a, b);
                let c = s.add_point(at + 12.0, at + if on_line { 0.2 } else { 5.0 });
                let d = s.add_point(at + 12.0 + lean, at + 30.0);
                let axis = s.add_line(c, d);
                s.add_constraint(K::Fix { point: a });
                s.add_constraint(K::Horizontal { line: base });
                s.add_constraint(K::Perpendicular { a: base, b: axis });
                if on_line {
                    s.add_constraint(K::PointOnLine {
                        point: c,
                        line: base,
                    });
                }
                s.add_constraint(K::Length {
                    line: axis,
                    value: "30 mm".into(),
                });
                let sol = solve(&s, &dimension_values(&s, &|_| None).unwrap()).unwrap();
                assert!(matches!(sol.status, SolveStatus::UnderConstrained { .. }));
                let (p, q) = (sol.points[&c], sol.points[&d]);
                let tilt = ((q[0] - p[0]) / (q[1] - p[1])).abs();
                let allow = 1e-10 + 4.0 * at * f64::EPSILON / 30.0;
                assert!(
                    tilt <= allow,
                    "位置 {at}・始めの傾き {lean}・線上 {on_line}: {tilt:e} > {allow:e}"
                );
            }
        }
    }
}

/// 矩形のパターンの数を 1 にし、写しの無い形のまま保存して読み直してから戻しても、間隔の式と
/// 向きの式が残り、写しは元の位置に並ぶ。数はパラメータと、欄に直接打つ場合の両方で見る。
#[test]
fn a_pattern_count_of_one_and_back_keeps_the_spacing_expression() {
    let params = |n: f64| {
        move |name: &str| match name {
            "n" => Some(Quantity::scalar(n)),
            "pitch" => Some(Quantity::mm(7.0)),
            _ => None,
        }
    };
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    s.add_constraint(K::Fix { point: a });
    let direction = |axis, count| PatternDirection {
        axis: PatternAxis::Angle(axis),
        count,
        distance: 10.0,
        distance_type: DistanceType::Spacing,
        symmetric: false,
    };
    s.add_rectangular_pattern(RectangularPattern {
        entities: vec![a],
        suppressed: vec![],
        directions: [direction(0.0, 3), direction(std::f64::consts::FRAC_PI_2, 1)],
    })
    .unwrap();
    let with_count = |s: &Sketch, count: &str| {
        let mut s = s.clone();
        let Some(PatternExpressions::Rectangular { directions }) = &mut s.patterns[0].expressions
        else {
            unreachable!()
        };
        directions[0].count = count.into();
        directions[0].distance = "pitch * 2".into();
        directions[0].angle = Some("30 deg".into());
        s
    };
    // 値を当てはめて解き、写しの減った形をそのまま保存して読み直す
    let saved = |s: &Sketch, n: f64| -> (Sketch, Solution) {
        let values = dimension_values(s, &params(n)).unwrap();
        let mut s = s.evaluated_patterns(&values).unwrap();
        let sol = solve(&s, &values).unwrap();
        s.adopt_solution(&sol);
        let text = serde_json::to_string(&s).unwrap();
        (serde_json::from_str(&text).unwrap(), sol)
    };
    for (name, one, back) in [
        ("パラメータ", with_count(&s, "n"), "n"),
        ("欄に打つ", with_count(&s, "1"), "3"),
    ] {
        let (one, _) = saved(&one, 1.0);
        assert!(one.patterns[0].copies.is_empty(), "{name}: 写しが無い");
        let mut again = one.clone();
        let Some(PatternExpressions::Rectangular { directions }) =
            &mut again.patterns[0].expressions
        else {
            unreachable!()
        };
        assert_eq!(directions[0].distance, "pitch * 2", "{name}");
        assert_eq!(directions[0].angle.as_deref(), Some("30 deg"), "{name}");
        directions[0].count = back.into();
        let (three, sol) = saved(&again, 3.0);
        assert_eq!(three.patterns[0].copies.len(), 2, "{name}");
        for (k, copy) in three.patterns[0].copies.iter().enumerate() {
            let r = 14.0 * (k + 1) as f64;
            let want = [r * 30f64.to_radians().cos(), r * 0.5];
            let got = sol.points[&copy.entities[0]];
            assert!(crate::tests::close(got, want), "{name}: {got:?} {want:?}");
        }
    }
}

/// 中心の長方形の対角線を、中心を通る別の線の所で破断しても、中心の位置の点は元の中心の 1 つだけで、
/// 2 本の片がその点を共有する。幅を変えても中心は長方形の中心に付いてくる。
#[test]
fn breaking_the_diagonal_at_the_center_keeps_one_center_point() {
    // 交わる線: もう 1 本の対角線と、中心を通る関係の無い線
    for crossing in ["対角線", "中心に端の無い線"] {
        let mut s = Sketch::default();
        let l = s
            .add_center_rectangle((None, [0.0, 0.0]), (None, [20.0, 10.0]))
            .expect("中心の長方形");
        let (diag, center) = s
            .constraints
            .iter()
            .find_map(|c| match c.kind {
                K::Midpoint { point, line } => Some((line, point)),
                _ => None,
            })
            .expect("中心は対角線の中点");
        let p = l.map(|line| s.entity(line).unwrap().points()[0]);
        if crossing == "対角線" {
            let other = s.add_line(p[1], p[3]);
            s.set_construction(other, true);
        } else {
            let (u, v) = (s.add_point(0.0, -30.0), s.add_point(0.0, 30.0));
            s.add_line(u, v);
        }
        let pieces = s.break_at(diag, [-10.0, -5.0]);
        assert_eq!(pieces.len(), 2, "{crossing}");
        let at_center: Vec<EntityId> = s
            .entities
            .iter()
            .filter_map(|e| match e {
                Entity::Point { id, x, y } if x.hypot(*y) < 1e-6 => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(at_center, [center], "{crossing}: 中心の点は 1 つ");
        for piece in &pieces {
            assert!(
                s.entity(*piece).unwrap().points().contains(&center),
                "{crossing}: 片 {piece} が中心の点を使う"
            );
        }
        s.add_constraint(K::Fix { point: p[0] });
        let w = s.add_constraint(K::Length {
            line: l[0],
            value: "30 mm".into(),
        });
        let h = s.add_constraint(K::Length {
            line: l[1],
            value: "16 mm".into(),
        });
        let sol = solve(&s, &HashMap::from([(w, 30.0), (h, 16.0)])).unwrap();
        let (a, c, m) = (sol.points[&p[0]], sol.points[&p[2]], sol.points[&center]);
        let mid = [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0];
        assert!(
            (m[0] - mid[0]).hypot(m[1] - mid[1]) < 1e-6,
            "{crossing}: 中心 {m:?} 長方形の中心 {mid:?} {:?}",
            sol.status
        );
    }
}
