//! 確かめること: オフセットした線(写し)を破断で切っても、写しは今の所から動かず、どの片も元の線から
//! 同じ距離に付いて来る。距離の寸法と、元の線の端を動かして確かめる。

use super::*;

/// 切った後の片が、置いた所にあり、距離の寸法と元の線の動きに付いて来る。
fn pieces_follow(s: &mut Sketch, from: EntityId, pieces: &[EntityId], side: f64, case: &str) {
    let drawn: Vec<_> = pieces.iter().map(|id| ends(s, *id)).collect();
    assert!(ok(&settle(s, &[])), "{case}: 切った後に解ける");
    for (id, was) in pieces.iter().zip(&drawn) {
        for (a, b) in ends(s, *id).iter().zip(was) {
            assert!(
                (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6,
                "{case}: {id:?} が動いた"
            );
        }
        assert_beside(s, *id, from, 2.0, case);
    }
    let dims = distances(s);
    assert_eq!(dims.len(), 1, "{case}: 距離の寸法");
    assert!(ok(&settle(s, &[(dims[0], 3.0)])), "{case}: 距離を変える");
    for id in pieces {
        assert_beside(s, *id, from, 3.0, case);
    }
    // 元の線の端を上げると、片も一緒に傾く
    s.constraints
        .retain(|c| c.kind != ConstraintKind::Horizontal { line: from });
    let [_, right] = end_ids(s, from);
    let [x, y] = s.pos(right).unwrap();
    s.set_point(right, x, y + side);
    assert!(ok(&settle(s, &[(dims[0], 3.0)])), "{case}: 元の線を動かす");
    for id in pieces {
        assert_beside(s, *id, from, 3.0, case);
    }
}

#[test]
fn breaking_a_copied_line_keeps_every_piece_beside_the_source() {
    for (out, round) in [(true, false), (true, true), (false, false)] {
        let case = format!("外 {out}・丸め {round}");
        let (mut s, l, new) = rectangle(out, round);
        let y = if out { -2.0 } else { 2.0 };
        cross_line(&mut s, [8.0, y - 1.0], [8.0, y + 1.0]);
        let copy = *new
            .iter()
            .find(|id| {
                s.segment_like(**id)
                    .is_some_and(|[a, b]| (a[1] - y).abs() < 1e-9 && (b[1] - y).abs() < 1e-9)
            })
            .expect("下の辺の写し");
        let pieces = s.break_at(copy, [5.0, y]);
        assert_eq!(pieces.len(), 2, "{case}");
        pieces_follow(&mut s, l[0], &pieces, 0.5, &case);
    }
}

#[test]
fn breaking_a_slot_copy_keeps_every_piece_beside_the_source() {
    let mut s = Sketch::default();
    let slot = s
        .add_slot((None, [0.0, 0.0]), (None, [20.0, 0.0]), 10.0)
        .unwrap();
    let new = s.offset(&slot, 2.0, "2 mm", true);
    let lower = |s: &Sketch, ids: &[EntityId], y: f64| {
        *ids.iter()
            .find(|id| {
                s.segment_like(**id)
                    .is_some_and(|[a, b]| (a[1] - y).abs() < 1e-9 && (b[1] - y).abs() < 1e-9)
            })
            .expect("下の線")
    };
    let (from, copy) = (lower(&s, &slot, -10.0), lower(&s, &new, -12.0));
    cross_line(&mut s, [8.0, -13.0], [8.0, -11.0]);
    let pieces = s.break_at(copy, [5.0, -12.0]);
    assert_eq!(pieces.len(), 2);
    pieces_follow(&mut s, from, &pieces, 0.0, "長穴");
}

#[test]
fn breaking_a_copied_circle_keeps_both_arcs_at_the_distance() {
    let mut s = Sketch::default();
    let o = s.add_point(0.0, 0.0);
    let c = s.add_circle(o, 10.0);
    let new = s.offset(&[c], 2.0, "2 mm", true);
    cross_line(&mut s, [0.0, -20.0], [0.0, 20.0]);
    let pieces = s.break_at(new[0], [12.0, 0.0]);
    assert_eq!(pieces.len(), 2);
    let dims = distances(&s);
    assert_eq!(dims.len(), 1);
    assert!(ok(&settle(&mut s, &[(dims[0], 3.0)])));
    for id in &pieces {
        let gap = radius(&s, *id) - radius(&s, c);
        assert!((gap - 3.0).abs() < 1e-6, "{id:?} は {gap} mm");
    }
}
