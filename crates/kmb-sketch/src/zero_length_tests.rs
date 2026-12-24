//! 確かめること: 線の長さ(両端の距離)を 0 にして、その形のまま別の編集をしてから値を戻しても、
//! 線は 0 にする前の向きと長さに戻る。

use crate::ConstraintKind as K;
use crate::*;
use std::collections::HashMap;

pub(crate) fn values_of(s: &Sketch, w: f64) -> HashMap<ConstraintId, f64> {
    dimension_values(s, &|n| (n == "w").then(|| kmb_core::Quantity::mm(w))).unwrap()
}

/// パラメータ `w` を順に変え、そのたびに編集と同じく解いた位置を保存する。
pub(crate) fn through(s: &mut Sketch, widths: &[f64]) -> Solution {
    let mut last = None;
    for w in widths {
        let sol = solve(s, &values_of(s, *w)).unwrap();
        s.adopt_solution(&sol);
        last = Some(sol);
    }
    last.unwrap()
}

pub(crate) fn assert_back(name: &str, s: &Sketch, first: &Solution, sol: &Solution) {
    assert!(
        !matches!(sol.status, SolveStatus::Inconsistent { .. }),
        "{name}: {:?} {:?}",
        sol.status,
        inconsistency_reason(s, sol)
    );
    for (id, p) in &first.points {
        let q = sol.points[id];
        assert!(
            (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6,
            "{name}: 点 {id} が {p:?} から {q:?} へ"
        );
    }
}

fn len(line: EntityId) -> K {
    K::Length {
        line,
        value: "w".into(),
    }
}

/// 長さ `w` = 10 mm の線を含む図。
fn cases() -> Vec<(&'static str, Sketch)> {
    let mut out = Vec::new();
    // 向きを決める拘束の無い斜めの線
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(-6.0, 8.0);
    let l = s.add_line(a, b);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(len(l));
    out.push(("斜めの線", s));

    // 左向きの水平な線
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(-10.0, 0.0);
    let l = s.add_line(a, b);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Horizontal { line: l });
    s.add_constraint(len(l));
    out.push(("左向きの水平な線", s));

    // 先の端(2 つ目)を固定した線
    let mut s = Sketch::default();
    let a = s.add_point(-6.0, 8.0);
    let b = s.add_point(0.0, 0.0);
    let l = s.add_line(a, b);
    s.add_constraint(K::Fix { point: b });
    s.add_constraint(len(l));
    out.push(("先の端を固定した線", s));

    // 2 点の距離
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(-6.0, 8.0);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Distance {
        a,
        b,
        value: "w".into(),
    });
    out.push(("2 点の距離", s));

    // 左へ延びる長方形の幅(下の辺の長さか、左右の辺の距離か、隅どうしの水平の距離で決める)
    for (name, by) in [
        ("長方形の幅", 0),
        ("辺の距離で決めた幅", 1),
        ("水平の距離で決めた幅", 2),
    ] {
        let mut s = Sketch::default();
        let p: Vec<_> = [[0.0, 0.0], [-10.0, 0.0], [-10.0, 5.0], [0.0, 5.0]]
            .iter()
            .map(|p| s.add_point(p[0], p[1]))
            .collect();
        let l: Vec<_> = (0..4).map(|i| s.add_line(p[i], p[(i + 1) % 4])).collect();
        s.add_constraint(K::Fix { point: p[0] });
        s.add_constraint(K::Horizontal { line: l[0] });
        s.add_constraint(K::Vertical { line: l[1] });
        s.add_constraint(K::Horizontal { line: l[2] });
        s.add_constraint(K::Vertical { line: l[3] });
        s.add_constraint(K::Length {
            line: l[1],
            value: "5 mm".into(),
        });
        s.add_constraint(match by {
            0 => len(l[0]),
            1 => K::PointLineDistance {
                point: p[1],
                line: l[3],
                value: "w".into(),
            },
            _ => K::HorizontalDistance {
                a: p[0],
                b: p[2],
                value: "w".into(),
            },
        });
        out.push((name, s));
    }

    // 向きを直角で決めた斜めの長方形
    let mut s = Sketch::default();
    let p: Vec<_> = [[0.0, 0.0], [-6.0, 8.0], [-10.0, 5.0], [-4.0, -3.0]]
        .iter()
        .map(|p| s.add_point(p[0], p[1]))
        .collect();
    let l: Vec<_> = (0..4).map(|i| s.add_line(p[i], p[(i + 1) % 4])).collect();
    s.add_constraint(K::Fix { point: p[0] });
    s.add_constraint(K::Fix { point: p[3] });
    for i in 0..3 {
        s.add_constraint(K::Perpendicular {
            a: l[i],
            b: l[i + 1],
        });
    }
    s.add_constraint(len(l[0]));
    out.push(("斜めの長方形の幅", s));

    // 等しい長さの 2 本の線
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(-6.0, 8.0);
    let l = s.add_line(a, b);
    let c = s.add_point(20.0, 0.0);
    let d = s.add_point(20.0, -10.0);
    let m = s.add_line(c, d);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Fix { point: c });
    s.add_constraint(K::Equal { a: l, b: m });
    s.add_constraint(len(l));
    out.push(("等しい長さの 2 本", s));

    // 0 にした線の先に、もう 1 本つながる
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let b = s.add_point(-6.0, 8.0);
    let c = s.add_point(-26.0, 8.0);
    let l = s.add_line(a, b);
    let m = s.add_line(b, c);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Horizontal { line: m });
    s.add_constraint(K::Length {
        line: m,
        value: "20 mm".into(),
    });
    s.add_constraint(len(l));
    out.push(("先にもう 1 本つながる線", s));

    // 角度で向きを決めた線
    let mut s = Sketch::default();
    let a = s.add_point(0.0, 0.0);
    let x = s.add_point(20.0, 0.0);
    let base = s.add_line(a, x);
    let b = s.add_point(-5.0, 75.0_f64.sqrt());
    let l = s.add_line(a, b);
    s.add_constraint(K::Fix { point: a });
    s.add_constraint(K::Fix { point: x });
    s.add_constraint(K::Angle {
        a: base,
        b: l,
        value: "120 deg".into(),
    });
    s.add_constraint(len(l));
    out.push(("角度の付いた線", s));
    out
}

#[test]
fn a_length_set_to_zero_and_back_restores_the_line() {
    for (name, mut s) in cases() {
        let first = through(&mut s, &[10.0]);
        let sol = through(&mut s, &[0.0, 0.0, 10.0]);
        assert_back(name, &s, &first, &sol);
    }
}

/// 編集を挟まずに値だけを変えて戻す(保存した位置は 0 にする前のまま)。
#[test]
fn a_length_set_to_zero_and_back_without_edits_restores_the_line() {
    for (name, s) in cases() {
        let first = solve(&s, &values_of(&s, 10.0)).unwrap();
        solve(&s, &values_of(&s, 0.0)).unwrap();
        assert_back(name, &s, &first, &solve(&s, &values_of(&s, 10.0)).unwrap());
    }
}

/// 0 のまま保存して読み直しても、別の長さへ戻しても、線は元の向きを保つ。
#[test]
fn the_direction_survives_saving_and_a_different_length() {
    let (_, mut s) = cases().swap_remove(0);
    through(&mut s, &[10.0, 0.0, 0.0]);
    let text = serde_json::to_string(&s).unwrap();
    let mut s: Sketch = serde_json::from_str(&text).unwrap();
    let sol = through(&mut s, &[20.0]);
    let b = sol.points[&EntityId(2)];
    assert!((b[0] + 12.0).hypot(b[1] - 16.0) < 1e-6, "{b:?}");
    assert!(s.zero_spans.is_empty(), "開いた線の控えは外す");
    assert!(
        !serde_json::to_string(&s).unwrap().contains("zero_spans"),
        "潰れた線が無ければ保存の形は変わらない"
    );
}

/// 長方形の幅が 0 の間に高さを変えても、幅を戻せば元の側へ開く(0 の間の形は動かさない)。
#[test]
fn editing_another_dimension_at_zero_width_keeps_the_side() {
    let (_, mut s) = cases().into_iter().find(|c| c.0 == "長方形の幅").unwrap();
    through(&mut s, &[10.0, 0.0]);
    for c in &mut s.constraints {
        if let Some(v) = c.kind.value_mut()
            && v == "5 mm"
        {
            *v = "7 mm".into();
        }
    }
    let flat = through(&mut s, &[0.0]);
    let sol = through(&mut s, &[10.0]);
    for (k, (at_zero, back)) in [
        ([0.0, 0.0], [0.0, 0.0]),
        ([0.0, 0.0], [-10.0, 0.0]),
        ([0.0, 7.0], [-10.0, 7.0]),
        ([0.0, 7.0], [0.0, 7.0]),
    ]
    .into_iter()
    .enumerate()
    {
        let id = EntityId(k as u32 + 1);
        assert!(crate::tests::close(flat.points[&id], at_zero), "{id}");
        assert!(crate::tests::close(sol.points[&id], back), "{id}");
    }
}

/// 潰れる前の向きが分からない線(重なった 2 点に後から長さを付けた図)は、丸めの向きへ勝手に開かず、
/// 線は潰れたまま、どうすれば直るかを理由に出す。ほかの拘束で両端の離れる向きが決まる線は開く。
#[test]
fn a_line_with_no_known_direction_is_refused_with_the_reason() {
    for gap in [0.0, 1e-9] {
        let mut s = Sketch::default();
        let a = s.add_point(0.0, 0.0);
        let b = s.add_point(gap, 0.0);
        let l = s.add_line(a, b);
        s.add_constraint(K::Fix { point: a });
        let c = s.add_constraint(len(l));
        let sol = solve(&s, &values_of(&s, 10.0)).unwrap();
        assert_eq!(
            sol.status,
            SolveStatus::Inconsistent {
                conflicting: vec![c]
            },
            "{gap}"
        );
        assert!(sol.points[&b][0].abs() < 1e-6, "{gap}: 勝手に開かない");
        let why = inconsistency_reason(&s, &sol).unwrap();
        assert!(why.contains("離す向きが分かりません"), "{why}");

        s.add_constraint(K::HorizontalDistance {
            a,
            b,
            value: "6 mm".into(),
        });
        s.add_constraint(K::VerticalDistance {
            a,
            b,
            value: "8 mm".into(),
        });
        let sol = solve(&s, &values_of(&s, 10.0)).unwrap();
        assert!(crate::tests::close(sol.points[&b], [6.0, 8.0]), "{gap}");
    }
}

/// 描く間に空いた番号を詰めても、0 の間に描いた線の向きの控えは付いてくる。
#[test]
fn the_direction_follows_renumbered_points() {
    let mut s = Sketch::default();
    let o = s.add_point(0.0, 0.0);
    s.add_constraint(K::Fix { point: o });
    let (entity, constraint) = s.last_ids();
    let gone = s.add_point(50.0, 50.0);
    let b = s.add_point(-6.0, 8.0);
    let l = s.add_line(o, b);
    s.add_constraint(len(l));
    s.remove_entities(&[gone]);
    through(&mut s, &[10.0, 0.0]);
    let b = s.renumber_after(entity, constraint)[&b];
    let sol = through(&mut s, &[10.0]);
    assert!(crate::tests::close(sol.points[&b], [-6.0, 8.0]));
}
