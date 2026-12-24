//! 確かめること: 半径・直径、点と線の距離、2 点の横と縦の距離、平行な 2 本の距離を 0 にして、
//! その形のまま別の編集をしてから値を戻しても、図形は 0 にする前の向き・側・大きさに戻る。

use crate::ConstraintKind as K;
use crate::zero_length_tests::{assert_back, through, values_of};
use crate::*;

fn w() -> String {
    "w".into()
}

/// 固定した中心のまわりの、半径 10 mm の円弧(150° から 210° まで)。
fn arc(s: &mut Sketch) -> (EntityId, [EntityId; 3]) {
    let at = |deg: f64| [10.0 * deg.to_radians().cos(), 10.0 * deg.to_radians().sin()];
    let c = s.add_point(0.0, 0.0);
    let p = s.add_point(at(150.0)[0], at(150.0)[1]);
    let q = s.add_point(at(210.0)[0], at(210.0)[1]);
    let arc = s.add_arc(c, p, q);
    s.add_constraint(K::Fix { point: c });
    (arc, [c, p, q])
}

/// 値 `w` = 10 mm の寸法を含む図。
fn cases() -> Vec<(&'static str, Sketch)> {
    let mut out = Vec::new();

    let mut s = Sketch::default();
    let c = s.add_point(3.0, 4.0);
    let circle = s.add_circle(c, 10.0);
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::Radius { circle, value: w() });
    out.push(("円の半径", s));

    // 円の右側に接する縦の線(中心の右)と左側に接する縦の線
    for (name, x) in [("右で接する線", 10.0), ("左で接する線", -10.0)] {
        let mut s = Sketch::default();
        let c = s.add_point(0.0, 0.0);
        let circle = s.add_circle(c, 10.0);
        let (a, b) = (s.add_point(x, -20.0), s.add_point(x, 20.0));
        let line = s.add_line(a, b);
        s.add_constraint(K::Fix { point: c });
        s.add_constraint(K::Vertical { line });
        s.add_constraint(K::Tangent { line, circle });
        s.add_constraint(K::Radius { circle, value: w() });
        out.push((name, s));
    }

    // 円周に乗せた点
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let circle = s.add_circle(c, 10.0);
    let point = s.add_point(-6.0, 8.0);
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::PointOnCircle { point, circle });
    s.add_constraint(K::Radius { circle, value: w() });
    out.push(("円周に乗せた点", s));

    // 大きい円の中で接する円(中心は大きい円の中心の左)
    let mut s = Sketch::default();
    let (c, d) = (s.add_point(0.0, 0.0), s.add_point(-20.0, 0.0));
    let (big, circle) = (s.add_circle(c, 30.0), s.add_circle(d, 10.0));
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::HorizontalPoints { a: c, b: d });
    s.add_constraint(K::Diameter {
        circle: big,
        value: "60 mm".into(),
    });
    s.add_constraint(K::TangentCircles { a: big, b: circle });
    s.add_constraint(K::Radius { circle, value: w() });
    out.push(("中で接する円", s));

    let mut s = Sketch::default();
    let (circle, _) = arc(&mut s);
    s.add_constraint(K::Radius { circle, value: w() });
    out.push(("円弧の半径", s));

    let mut s = Sketch::default();
    let (circle, _) = arc(&mut s);
    s.add_constraint(K::Diameter {
        circle,
        value: "w * 2".into(),
    });
    out.push(("円弧の直径", s));

    // 端から線の延びる円弧(線は円弧に付いて動く)
    let mut s = Sketch::default();
    let (circle, [_, p, _]) = arc(&mut s);
    let e = s.add_point(-30.0, 5.0);
    let line = s.add_line(p, e);
    s.add_constraint(K::Horizontal { line });
    s.add_constraint(K::Length {
        line,
        value: "15 mm".into(),
    });
    s.add_constraint(K::Radius { circle, value: w() });
    out.push(("線のつながる円弧", s));

    // 線のどちら側の点も、点と線の距離で決める
    for (name, y) in [("線の左の点", 10.0), ("線の右の点", -10.0)] {
        let mut s = Sketch::default();
        let (a, b) = (s.add_point(-20.0, 0.0), s.add_point(20.0, 0.0));
        let line = s.add_line(a, b);
        let point = s.add_point(5.0, y);
        s.add_constraint(K::Fix { point: a });
        s.add_constraint(K::Fix { point: b });
        s.add_constraint(K::PointLineDistance {
            point,
            line,
            value: w(),
        });
        out.push((name, s));
    }

    // 平行な 2 本の線
    for (name, y) in [("左の平行な線", 10.0), ("右の平行な線", -10.0)] {
        let mut s = Sketch::default();
        let (a, b) = (s.add_point(-20.0, 0.0), s.add_point(20.0, 0.0));
        let base = s.add_line(a, b);
        let (c, d) = (s.add_point(-15.0, y), s.add_point(25.0, y));
        let line = s.add_line(c, d);
        s.add_constraint(K::Fix { point: a });
        s.add_constraint(K::Fix { point: b });
        s.add_constraint(K::Parallel { a: base, b: line });
        s.add_constraint(K::PointLineDistance {
            point: c,
            line: base,
            value: w(),
        });
        out.push((name, s));
    }

    // 中心線の右にある点の直径
    let mut s = Sketch::default();
    let (a, b) = (s.add_point(-20.0, 0.0), s.add_point(20.0, 0.0));
    let line = s.add_line(a, b);
    s.toggle_centerline(line);
    let point = s.add_point(5.0, -5.0);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Fix { point: b });
    s.add_constraint(K::LinearDiameter {
        point,
        line,
        value: w(),
    });
    out.push(("中心線からの直径", s));

    // 楕円の長半径(中心と長軸の端の 2 点の距離)
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let major = s.add_point(-6.0, 8.0);
    s.add_ellipse(
        (Some(c), [0.0, 0.0]),
        (Some(major), [-6.0, 8.0]),
        [-4.0, -3.0],
    )
    .unwrap();
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::Distance {
        a: c,
        b: major,
        value: w(),
    });
    out.push(("楕円の長半径", s));

    // 円に内接する三角形
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let circle = s.add_circle(c, 10.0);
    let p: Vec<_> = [100.0_f64, 220.0, 340.0]
        .iter()
        .map(|a| s.add_point(10.0 * a.to_radians().cos(), 10.0 * a.to_radians().sin()))
        .collect();
    let sides = (0..3).map(|i| s.add_line(p[i], p[(i + 1) % 3])).collect();
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::Polygon { circle, sides });
    s.add_constraint(K::Radius { circle, value: w() });
    out.push(("ポリゴンの円の半径", s));

    // 2 点の横だけ・縦だけの距離(もう片方は 5 mm 離れたまま)
    for (name, p, along) in [
        ("左にある点の横の距離", [-10.0, 5.0], true),
        ("下にある点の縦の距離", [5.0, -10.0], false),
    ] {
        let mut s = Sketch::default();
        let a = s.add_point(0.0, 0.0);
        let b = s.add_point(p[0], p[1]);
        s.add_constraint(K::Fix { point: a });
        s.add_constraint(if along {
            K::HorizontalDistance { a, b, value: w() }
        } else {
            K::VerticalDistance { a, b, value: w() }
        });
        out.push((name, s));
    }
    out
}

/// 全部の図を確かめ、戻らなかった図の名前と理由をまとめて出す。
fn check(back: impl Fn(&str, Sketch)) {
    let bad: Vec<_> = cases()
        .into_iter()
        .filter_map(|(name, s)| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| back(name, s)))
                .err()
                .map(|e| e.downcast_ref::<String>().cloned().unwrap_or_default())
        })
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_dimension_set_to_zero_and_back_restores_the_shape() {
    check(|name, mut s| {
        let first = through(&mut s, &[10.0]);
        let sol = through(&mut s, &[0.0, 0.0, 10.0]);
        assert_back(name, &s, &first, &sol);
        for (id, r) in &first.radii {
            assert!((sol.radii[id] - r).abs() < 1e-6, "{name}: 円 {id} の半径");
        }
    });
}

/// 0 のまま保存して読み直しても、番号を詰めても戻り、戻した後の保存の形は元と同じ。
#[test]
fn the_shape_comes_back_after_saving_at_zero() {
    check(|name, mut s| {
        let first = through(&mut s, &[10.0]);
        let before = serde_json::to_value(&s.constraints).unwrap();
        through(&mut s, &[0.0, 0.0]);
        let mut s: Sketch = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        let sol = through(&mut s, &[10.0]);
        assert_back(name, &s, &first, &sol);
        assert!(s.zero_spans.is_empty(), "{name}: 開いた物の控えは外す");
        assert_eq!(
            serde_json::to_value(&s.constraints).unwrap(),
            before,
            "{name}"
        );
    });
}

/// 編集を挟まずに値だけを変えて戻す(保存した位置は 0 にする前のまま)。
#[test]
fn a_dimension_set_to_zero_and_back_without_edits_restores_the_shape() {
    check(|name, s| {
        let first = solve(&s, &values_of(&s, 10.0)).unwrap();
        solve(&s, &values_of(&s, 0.0)).unwrap();
        assert_back(name, &s, &first, &solve(&s, &values_of(&s, 10.0)).unwrap());
    });
}

/// 中心と端が初めから重なった円弧は、どちらへも開かず、どうすれば直るかを理由に出す。
#[test]
fn an_arc_with_no_known_direction_is_refused_with_the_reason() {
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let (p, q) = (s.add_point(0.0, 0.0), s.add_point(0.0, 0.0));
    let circle = s.add_arc(c, p, q);
    s.add_constraint(K::Fix { point: c });
    let id = s.add_constraint(K::Radius { circle, value: w() });
    let sol = solve(&s, &values_of(&s, 10.0)).unwrap();
    assert_eq!(
        sol.status,
        SolveStatus::Inconsistent {
            conflicting: vec![id]
        }
    );
    let why = inconsistency_reason(&s, &sol).unwrap();
    assert!(why.contains("離す向きが分かりません"), "{why}");
}
