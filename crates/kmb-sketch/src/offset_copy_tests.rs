//! 確かめること: 楕円・スプライン・円錐曲線のオフセットの写しは、元の形と距離の寸法を変えると
//! 付いて来て、いつも元から同じ距離にある。写しの端に付けた拘束は残り、作れない距離では理由を
//! 付けて止まり、写しの途中の点には拘束を付けられない。前の文書の固定の写しは動かない。

use super::*;
use crate::{ConstraintKind, solve, solve_dragging};

type Values = HashMap<ConstraintId, f64>;

fn values(s: &Sketch, set: &[(ConstraintId, f64)]) -> Values {
    // 寸法はどれも「数 mm」で置く
    let mut v: Values = s
        .constraints
        .iter()
        .filter_map(|c| {
            let text = c.kind.value()?.trim().trim_end_matches("mm").trim();
            Some((c.id, text.parse().expect("数")))
        })
        .collect();
    v.extend(set.iter().copied());
    v
}

fn solved(s: &Sketch, set: &[(ConstraintId, f64)]) -> Solution {
    solve(s, &values(s, set)).expect("解ける")
}

fn stopped(sol: &Solution) -> bool {
    matches!(sol.status, SolveStatus::Inconsistent { .. })
}

/// 写しのどこも、解いた位置で元から `d` だけ離れている。
fn apart(s: &Sketch, sol: &Solution, from: EntityId, to: EntityId, d: f64, case: &str) {
    assert!(!stopped(sol), "{case}: {:?}", sol.offset_fault);
    let (a, b) = (
        s.solved_shape(sol, from).unwrap(),
        s.solved_shape(sol, to).unwrap(),
    );
    let (lo, hi) = b.domain();
    let tol = 2e-3_f64.max(2e-5 * a.size());
    for i in 0..=200 {
        let gap = a.closest(b.at(lo + (hi - lo) * i as f64 / 200.0)).1;
        assert!((gap - d).abs() < tol, "{case}: {i} の所は {gap} mm");
    }
}

fn dim(s: &Sketch) -> ConstraintId {
    let dims: Vec<_> = s
        .constraints
        .iter()
        .filter(|c| matches!(c.kind, ConstraintKind::CurveDistance { .. }))
        .collect();
    assert_eq!(dims.len(), 1, "距離の寸法は 1 つ");
    dims[0].id
}

/// 長径 40・短径 20 の楕円(中心、長軸の端、楕円)。
fn ellipse(s: &mut Sketch) -> [EntityId; 3] {
    let id = s
        .add_ellipse((None, [0.0, 0.0]), (None, [20.0, 0.0]), [0.0, 10.0])
        .unwrap();
    let p = s.entity(id).unwrap().points();
    [p[0], p[1], id]
}

fn spline(s: &mut Sketch, pts: &[P2]) -> EntityId {
    let pts: Vec<_> = pts.iter().map(|p| (None, *p)).collect();
    s.add_spline(&pts, false, false).unwrap()
}

const WAVE: [P2; 5] = [
    [0.0, 0.0],
    [10.0, 5.0],
    [20.0, 0.0],
    [30.0, -5.0],
    [40.0, 0.0],
];

fn offset(s: &mut Sketch, id: EntityId, d: f64, out: bool) -> EntityId {
    let (made, why) = s.offset_corners_why(&[id], d, &format!("{d} mm"), out, false);
    assert_eq!((made.len(), why), (1, None));
    made[0]
}

#[test]
fn the_copy_of_an_ellipse_follows_its_axes_and_the_distance() {
    for out in [true, false] {
        let case = format!("外 {out}");
        let mut s = Sketch::default();
        let [c, a, e] = ellipse(&mut s);
        s.add_constraint(ConstraintKind::Fix { point: c });
        let long = s.add_constraint(ConstraintKind::Distance {
            a: c,
            b: a,
            value: "20 mm".into(),
        });
        let copy = offset(&mut s, e, 2.0, out);
        let d = dim(&s);
        apart(&s, &solved(&s, &[]), e, copy, 2.0, &case);
        for r in [15.0, 30.0, 60.0] {
            let sol = solved(&s, &[(long, r)]);
            assert!((sol.points[&a][0].hypot(sol.points[&a][1]) - r).abs() < 1e-6);
            if stopped(&sol) {
                // 細長くすると、内への距離が端の曲がりの半径(短径の 2 乗 ÷ 長径)を超える
                assert!(!out && r > 40.0, "{case} {r}");
                continue;
            }
            apart(&s, &sol, e, copy, 2.0, &format!("{case}・長径 {r}"));
        }
        for gap in [0.5, 3.5] {
            let sol = solved(&s, &[(d, gap)]);
            apart(&s, &sol, e, copy, gap, &format!("{case}・距離 {gap}"));
        }
    }
}

#[test]
fn the_copy_of_a_spline_follows_a_dragged_point_and_keeps_its_distance() {
    let mut s = Sketch::default();
    let id = spline(&mut s, &WAVE);
    let copy = offset(&mut s, id, 2.0, true);
    let points = s.entity(id).unwrap().points();
    // 座標を書き換えて解く
    let mut t = s.clone();
    t.set_point(points[1], 9.0, 9.0);
    let sol = solved(&t, &[]);
    assert_eq!(sol.points[&points[1]], [9.0, 9.0]);
    apart(&t, &sol, id, copy, 2.0, "座標を書き換える");
    // 引いている途中(前のコマの解から続ける)
    let held = BTreeSet::from([points[1]]);
    let mut last: Option<Solution> = None;
    for k in 1..=4 {
        let mut to = s.clone();
        to.set_point(points[1], 10.0, 5.0 + k as f64);
        let sol = solve_dragging(&s, &to, &values(&s, &[]), &held, last.as_ref()).unwrap();
        assert!((sol.points[&points[1]][1] - 5.0 - k as f64).abs() < 1e-6);
        apart(&s, &sol, id, copy, 2.0, "引く途中");
        last = Some(sol);
    }
    // 引いた形を保存し、もう一度解いても同じ所にある
    let sol = last.unwrap();
    s.adopt_solution(&sol);
    let again = solved(&s, &[]);
    apart(&s, &again, id, copy, 2.0, "保存した後");
    for p in s.entity(copy).unwrap().points() {
        let (a, b) = (s.pos(p).unwrap(), again.points[&p]);
        assert!(len(sub(a, b)) < 1e-6, "{p}: {a:?} {b:?}");
    }
}

#[test]
fn the_ends_of_a_copy_keep_their_points_and_what_is_joined_to_them() {
    let mut s = Sketch::default();
    let id = spline(&mut s, &WAVE);
    let copy = offset(&mut s, id, 2.0, true);
    let (first, last) = s.entity(copy).and_then(Entity::ends).unwrap();
    // 始めの端には一致の拘束で、終わりの端には点を共有して、線をつなぐ
    let p = s.pos(first).unwrap();
    let (a, b) = (s.add_point(p[0], p[1]), s.add_point(-10.0, 0.0));
    s.add_line(a, b);
    s.add_constraint(ConstraintKind::Coincident { a, b: first });
    s.add_constraint(ConstraintKind::Fix { point: b });
    let far = s.add_point(60.0, 0.0);
    let line = s.add_line(last, far);
    s.add_constraint(ConstraintKind::Length {
        line,
        value: "15 mm".into(),
    });
    let sources = s.entity(id).unwrap().points();
    let mut t = s.clone();
    t.set_point(sources[0], -2.0, 3.0);
    t.set_point(sources[4], 43.0, 6.0);
    let sol = solved(&t, &[]);
    apart(&t, &sol, id, copy, 2.0, "端につないだ線");
    assert_eq!(sol.points[&sources[0]], [-2.0, 3.0], "元は引き戻されない");
    assert!(len(sub(sol.points[&a], sol.points[&first])) < 1e-6);
    assert!((len(sub(sol.points[&far], sol.points[&last])) - 15.0).abs() < 1e-6);
    t.adopt_solution(&sol);
    assert_eq!(
        t.entity(copy).and_then(Entity::ends),
        Some((first, last)),
        "端の点の番号は変わらない"
    );
    // つないだ線の先を引いても、写しは動かない
    let mut to = t.clone();
    to.set_point(far, 50.0, 25.0);
    let sol = solve_dragging(&t, &to, &values(&t, &[]), &BTreeSet::from([far]), None).unwrap();
    apart(&t, &sol, id, copy, 2.0, "先を引く");
    assert!((len(sub(sol.points[&far], sol.points[&last])) - 15.0).abs() < 1e-6);
}

#[test]
fn points_are_added_when_the_shape_needs_them_and_kept_after_saving() {
    let mut s = Sketch::default();
    let [_, a, e] = ellipse(&mut s);
    let copy = offset(&mut s, e, 1.0, true);
    let before = s.entity(copy).unwrap().points().len();
    // 短径 20 のまま長径を大きく伸ばすと、端のきつい曲がりに点が足りなくなる
    s.set_point(a, 90.0, 0.0);
    let sol = solved(&s, &[]);
    apart(&s, &sol, e, copy, 1.0, "伸ばす");
    let all = sol.copies[&copy].points.len();
    assert!(all > before, "{all} > {before}");
    let shown = s.solved_shape(&sol, copy).unwrap();
    s.adopt_solution(&sol);
    assert_eq!(s.entity(copy).unwrap().points().len(), all);
    let (kept, again) = (s.shape(copy).unwrap(), solved(&s, &[]));
    for i in 0..=50 {
        let p = shown.at(i as f64 / 50.0);
        assert!(kept.closest(p).1 < 1e-6);
    }
    assert!(again.copies[&copy].points.is_empty(), "もう足さない");
    // 保存して読み直しても付いて来る
    let text = serde_json::to_string(&s).unwrap();
    let mut read: Sketch = serde_json::from_str(&text).unwrap();
    read.set_point(a, 70.0, 0.0);
    apart(&read, &solved(&read, &[]), e, copy, 1.0, "読み直した後");
}

#[test]
fn a_distance_that_folds_or_crosses_the_copy_stops_with_the_reason() {
    let mut s = Sketch::default();
    let id = spline(&mut s, &[[0.0, 0.0], [5.0, 8.0], [10.0, 0.0], [15.0, 8.0]]);
    let copy = offset(&mut s, id, 0.5, true);
    let d = dim(&s);
    let sol = solved(&s, &[(d, 6.0)]);
    assert!(stopped(&sol));
    let text = crate::inconsistency_reason(&s, &sol).unwrap();
    assert!(
        text.contains("内へずらしすぎて曲線が折り返します"),
        "{text}"
    );
    for p in s.entity(copy).unwrap().points() {
        assert_eq!(sol.points[&p], s.pos(p).unwrap(), "写しは元の所に残る");
    }
    // くびれた輪郭は、両側が近づいて交差する距離で止まる
    let half: Vec<P2> = vec![
        [24.0, 0.0],
        [21.0, 6.5],
        [14.0, 8.0],
        [7.0, 4.5],
        [0.0, 2.0],
        [-7.0, 4.5],
        [-14.0, 8.0],
        [-21.0, 6.5],
    ];
    let ring: Vec<_> = half
        .iter()
        .copied()
        .chain(half.iter().map(|p| [-p[0], -p[1]]))
        .map(|p| (None, p))
        .collect();
    let mut s = Sketch::default();
    let id = s.add_spline(&ring, false, true).unwrap();
    let copy = offset(&mut s, id, 1.0, false);
    let d = dim(&s);
    apart(&s, &solved(&s, &[(d, 1.5)]), id, copy, 1.5, "くびれ");
    let sol = solved(&s, &[(d, 2.5)]);
    assert!(stopped(&sol));
    assert!(sol.offset_fault.unwrap().contains("自分自身と交差します"));
}

#[test]
fn a_constraint_on_a_middle_point_of_a_copy_is_refused_with_the_reason() {
    let mut s = Sketch::default();
    let id = spline(&mut s, &WAVE);
    let copy = offset(&mut s, id, 2.0, true);
    let middle = s.entity(copy).unwrap().points()[2];
    assert!(s.copy_inner_points().contains(&middle));
    let at = s.pos(middle).unwrap();
    let near = s
        .nearest_point(&solved(&s, &[]), at[0], at[1], 1e-6)
        .map(|h| h.entity);
    assert_eq!(near, None, "画面で選ぶ候補にも出ない");
    s.add_constraint(ConstraintKind::Fix { point: middle });
    let e = solve(&s, &values(&s, &[])).unwrap_err().to_string();
    assert!(e.contains("オフセットの写しの途中の点"), "{e}");
}

#[test]
fn removing_the_distance_keeps_the_copy_beside_the_source() {
    let mut s = Sketch::default();
    let [_, a, e] = ellipse(&mut s);
    let copy = offset(&mut s, e, 2.0, true);
    let with = solved(&s, &[]);
    s.remove_constraint(dim(&s));
    let sol = solved(&s, &[]);
    assert_eq!(sol.dof, with.dof + 1, "距離が決まらない分だけ自由になる");
    assert!(!sol.fixed.contains(&copy));
    s.set_point(a, 25.0, 3.0);
    apart(&s, &solved(&s, &[]), e, copy, 2.0, "寸法を消した後");
}

#[test]
fn a_copy_is_fixed_only_when_its_source_and_distance_are() {
    let mut s = Sketch::default();
    let [_, _, e] = ellipse(&mut s);
    let copy = offset(&mut s, e, 2.0, true);
    let free = solved(&s, &[]);
    assert_eq!(free.dof, 5, "写しは楕円の自由度を増やさず減らさない");
    assert!(!free.fixed.contains(&copy));
    for p in s.entity(e).unwrap().points() {
        s.add_constraint(ConstraintKind::Fix { point: p });
    }
    assert!(solved(&s, &[]).fixed.contains(&copy));
}

#[test]
fn a_copy_of_a_copy_and_a_copy_with_a_line_follow_together() {
    let mut s = Sketch::default();
    let id = spline(&mut s, &WAVE);
    let one = offset(&mut s, id, 1.0, true);
    let two = offset(&mut s, one, 1.0, true);
    let points = s.entity(id).unwrap().points();
    s.set_point(points[2], 20.0, 3.0);
    let sol = solved(&s, &[]);
    apart(&s, &sol, id, one, 1.0, "写し");
    apart(&s, &sol, one, two, 1.0, "写しの写し");

    // 線分と一緒にずらした時は、線分の距離の寸法 1 つで両方が動く
    let mut s = Sketch::default();
    let [_, _, e] = ellipse(&mut s);
    let (p, q) = (s.add_point(-30.0, -20.0), s.add_point(30.0, -20.0));
    let line = s.add_line(p, q);
    let made = s.offset(&[e, line], 2.0, "2 mm", true);
    assert_eq!(made.len(), 2);
    let d = s
        .constraints
        .iter()
        .find(|c| c.kind.value().is_some())
        .unwrap()
        .id;
    apart(&s, &solved(&s, &[(d, 4.0)]), e, made[0], 4.0, "線分と一緒");
}

#[test]
fn a_seam_with_a_corner_keeps_the_copied_outline_closed() {
    for (round, out) in [(false, true), (true, true), (false, false)] {
        let case = format!("丸め {round}・外 {out}");
        let mut s = Sketch::default();
        let p0 = s.add_point(0.0, 0.0);
        let pts = [
            (Some(p0), [0.0, 0.0]),
            (None, [20.0, -10.0]),
            (None, [30.0, 0.0]),
            (None, [20.0, 10.0]),
            (Some(p0), [0.0, 0.0]),
        ];
        let id = s.add_spline(&pts, true, false).unwrap();
        let made = s.offset_corners(&[id], 2.0, "2 mm", out, round);
        let far = s.entity(id).unwrap().points()[2];
        let free = solved(&s, &[]).dof;
        assert_eq!(free, 8, "{case}: 元の 4 点だけが動ける");
        s.set_point(far, 36.0, 2.0);
        let sol = solved(&s, &[(dim(&s), 2.5)]);
        apart_from_corner(&s, &sol, id, made[0], 2.5, &case);
        s.adopt_solution(&sol);
        assert_eq!(s.pos(p0), Some([0.0, 0.0]), "{case}: 継ぎ目は動かない");
        let open = crate::open_ends_of(&s, &sol);
        assert!(open.is_empty(), "{case}: 閉じたまま {open:?}");
    }
}

/// 角の近く(元の継ぎ目から近い所)を除いて、写しが元から `d` だけ離れている。
fn apart_from_corner(s: &Sketch, sol: &Solution, from: EntityId, to: EntityId, d: f64, case: &str) {
    assert!(!stopped(sol), "{case}: {:?}", sol.offset_fault);
    let (a, b) = (
        s.solved_shape(sol, from).unwrap(),
        s.solved_shape(sol, to).unwrap(),
    );
    for i in 0..=100 {
        let q = b.at(i as f64 / 100.0);
        let gap = a.closest(q).1;
        assert!(gap > d - 3e-3, "{case}: {gap}");
        if q[0] > 8.0 {
            assert!((gap - d).abs() < 3e-3, "{case}: {gap}");
        }
    }
}

#[test]
fn a_mirrored_copy_and_a_removed_source_stay_whole() {
    let mut s = Sketch::default();
    let id = spline(&mut s, &WAVE);
    let copy = offset(&mut s, id, 2.0, true);
    let (p, q) = (s.add_point(50.0, -20.0), s.add_point(50.0, 20.0));
    let axis = s.add_line(p, q);
    for x in [p, q] {
        s.add_constraint(ConstraintKind::Fix { point: x });
    }
    let image = s
        .mirror(&[copy], axis)
        .into_iter()
        .find(|e| s.entity(*e).is_some_and(Entity::is_curve))
        .unwrap();
    let points = s.entity(id).unwrap().points();
    s.set_point(points[1], 10.0, 6.0);
    let sol = solved(&s, &[]);
    apart(&s, &sol, id, copy, 2.0, "鏡像の元");
    for (a, b) in s
        .entity(copy)
        .unwrap()
        .points()
        .iter()
        .zip(s.entity(image).unwrap().points())
    {
        let (a, b) = (sol.points[a], sol.points[&b]);
        assert!(len(sub([100.0 - a[0], a[1]], b)) < 1e-6);
    }
    // 元を消すと、写しは今の所に普通のスプラインとして残る
    s.adopt_solution(&sol);
    let held = s.spline_positions(copy);
    s.remove_entities(&[id]);
    assert_eq!(s.spline_positions(copy), held);
    assert!(s.free_copies().is_empty());
    assert!(!stopped(&solved(&s, &[])));
}

#[test]
fn copies_that_lose_the_relation_lose_its_distance_too() {
    // まとまりの拘束を外す
    let mut s = Sketch::default();
    let (e, other) = (ellipse(&mut s)[2], spline(&mut s, &WAVE));
    let made = s.offset(&[e, other], 2.0, "2 mm", true);
    assert_eq!(made.len(), 2);
    let group = s.free_copies()[0].group;
    let mut t = s.clone();
    t.remove_constraint(group);
    assert!(t.constraints.is_empty(), "{:?}", t.constraints);
    // 1 本の写しを消すと、距離の寸法は残る写しへ移る
    let mut t = s.clone();
    t.remove_entities(&made[..1]);
    let d = dim(&t);
    apart(
        &t,
        &solved(&t, &[(d, 3.0)]),
        other,
        made[1],
        3.0,
        "残る写し",
    );
    // 元と写しを一緒に貼り付けると、貼った方も付いて来る。片方の組だけなら関係の無い線になる
    let mut t = s.clone();
    let clip = t.copy_entities(&[e, other, made[0], made[1]]).unwrap();
    t.paste(&clip, [100.0, 0.0]);
    assert_eq!(t.free_copies().len(), 4);
    assert!(!stopped(&solved(&t, &[])));
    let clip = s.copy_entities(&[e, made[0]]).unwrap();
    s.paste(&clip, [100.0, 0.0]);
    assert_eq!(s.free_copies().len(), 2);
    assert!(!stopped(&solved(&s, &[])));
}

#[test]
fn a_copy_from_an_older_document_stays_where_it_was() {
    // 前の版は、写しをただのスプラインとして残していた
    let mut s = Sketch::default();
    let [_, a, e] = ellipse(&mut s);
    let copy = offset(&mut s, e, 2.0, true);
    s.constraints.clear();
    let text = serde_json::to_string(&s).unwrap();
    assert!(!text.contains("\"rel\""));
    let mut old: Sketch = serde_json::from_str(&text).unwrap();
    let held = old.spline_positions(copy);
    old.set_point(a, 25.0, 0.0);
    let sol = solved(&old, &[]);
    assert!(sol.copies.is_empty());
    for (p, was) in old.entity(copy).unwrap().points().iter().zip(held) {
        assert_eq!(sol.points[p], was);
    }
}
