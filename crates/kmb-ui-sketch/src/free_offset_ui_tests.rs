//! 確かめること: スプライン・楕円のオフセットを断った時と、一部だけ作れた時に、その理由が画面の
//! 知らせに出る。作れた曲線は元に付いて来ないことも知らせる。

use crate::tests::*;
use crate::{Tool, menu, project_tests::later_sketch};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kmb_sketch::{Entity, Sketch};
use kmb_ui::Workspace;

/// 板の外の楕円(長半径 20・短半径 5。端の曲がりの半径 1.25 mm)と、その上の線分。
fn ellipse_and_line() -> Harness<'static, Workspace> {
    later_sketch(|s: &mut Sketch, _| {
        s.add_ellipse((None, [-90.0, 0.0]), (None, [-70.0, 0.0]), [-90.0, 5.0])
            .unwrap();
        let a = s.add_point(-110.0, 30.0);
        let b = s.add_point(-70.0, 30.0);
        s.add_line(a, b);
    })
}

fn counts(h: &Harness<'static, Workspace>) -> (usize, usize) {
    let s = current_sketch(h.state());
    (
        count_of(&s, is_line),
        count_of(&s, |e| matches!(e, Entity::Spline { .. })),
    )
}

/// 楕円(`line` なら線分も)を選び、距離 `d` でパネルのボタン `button` を押す。出た知らせを返す。
fn offset(h: &mut Harness<'static, Workspace>, line: bool, d: &str, button: &str) -> String {
    editor(h.state_mut()).set_tool(Tool::Select);
    editor(h.state_mut()).editor.clear_selection();
    h.run();
    let k = std::f64::consts::FRAC_1_SQRT_2;
    click_at(h, [-90.0 + 20.0 * k, 5.0 * k]);
    if line {
        menu::tests::click_with(h, [-80.0, 30.0], egui::Modifiers::SHIFT);
    }
    let selected = editor(h.state_mut()).editor.selection.len();
    assert_eq!(selected, 1 + usize::from(line));
    editor(h.state_mut()).editor.dim_text = d.into();
    h.run();
    h.get_by_label(button).click();
    h.run();
    editor(h.state_mut())
        .editor
        .notice
        .clone()
        .unwrap_or_default()
}

#[test]
fn a_refused_curve_changes_nothing_and_a_made_curve_follows_the_source() {
    let mut h = ellipse_and_line();
    let before = current_sketch(h.state());
    let undo = h.state().document().undo_labels().len();
    let notice = offset(&mut h, false, "3 mm", "内へオフセット");
    assert!(
        notice.starts_with("オフセットできませんでした(内へずらしすぎて曲線が折り返します"),
        "{notice}"
    );
    assert_eq!(current_sketch(h.state()), before);
    assert_eq!(h.state().document().undo_labels().len(), undo);
    let notice = offset(&mut h, false, "3 mm", "外へオフセット");
    assert_eq!(notice, "", "作れた時は知らせない");
    assert_eq!(counts(&h).1, 1);
    // 長軸の端を動かすと、写しも楕円から 3 mm のまま付いて来る
    let mut s = current_sketch(h.state());
    let (major, copy) = s.entities.iter().fold((None, None), |(m, c), e| match e {
        Entity::Ellipse { major, .. } => (Some(*major), c),
        Entity::Spline { id, .. } => (m, Some(*id)),
        _ => (m, c),
    });
    let (major, copy) = (major.unwrap(), copy.unwrap());
    let Some(Entity::Point { x, y, .. }) = s.entity(major).cloned() else {
        panic!("長軸の端は点");
    };
    s.set_point(major, x + 5.0, y);
    let dims = s
        .constraints
        .iter()
        .filter(|c| c.kind.value().is_some())
        .map(|c| (c.id, 3.0))
        .collect();
    let sol = kmb_sketch::solve(&s, &dims).unwrap();
    let ellipse = s
        .entities
        .iter()
        .find(|e| matches!(e, Entity::Ellipse { .. }))
        .unwrap()
        .id();
    for p in s.curve_polyline(&sol, copy, 0.1).unwrap() {
        let gap = s.curve_closest(&sol, ellipse, p).unwrap().2;
        assert!((gap - 3.0).abs() < 2e-3, "{gap}");
    }
}

#[test]
fn a_curve_refused_next_to_a_line_is_reported_as_a_part_that_was_not_made() {
    let mut h = ellipse_and_line();
    let (lines, _) = counts(&h);
    let notice = offset(&mut h, true, "3 mm", "内へオフセット");
    assert!(
        notice.starts_with("一部を作れませんでした(内へずらしすぎて曲線が折り返します"),
        "{notice}"
    );
    assert_eq!(counts(&h), (lines + 1, 0), "線分だけ作る");
}

#[test]
fn both_sides_report_the_side_that_was_not_made() {
    let mut h = ellipse_and_line();
    let notice = offset(&mut h, false, "3 mm", "両側へオフセット");
    assert!(
        notice.starts_with("内側は作れませんでした(内へずらしすぎて曲線が折り返します"),
        "{notice}"
    );
    assert!(notice.ends_with("外側だけ作りました"), "{notice}");
    assert_eq!(counts(&h).1, 1);
}

/// 外側だけが断られる形(すき間 4 mm の C 字を外へ 2.5 mm)でも、外側の理由が出る。
#[test]
fn the_reason_of_the_outer_side_is_reported_too() {
    let mut s = Sketch::default();
    let at = |r: f64, a: f64| (None, [r * a.cos(), r * a.sin()]);
    // 太さ 12 mm の輪の右が開いた形。端は半径 6 の丸で、すき間の真ん中が X 軸
    let open = (8.0f64 / 20.0).asin();
    let turn = |i: usize| open + (std::f64::consts::TAU - 2.0 * open) * i as f64 / 12.0;
    let tip = |a: f64, side: f64| {
        let c = [20.0 * a.cos(), 20.0 * a.sin()];
        (
            None,
            [c[0] + side * 6.0 * a.sin(), c[1] - side * 6.0 * a.cos()],
        )
    };
    let mut pts: Vec<_> = (0..=12).map(|i| at(26.0, turn(i))).collect();
    pts.push(tip(turn(12), -1.0));
    pts.extend((0..=12).rev().map(|i| at(14.0, turn(i))));
    pts.push(tip(turn(0), 1.0));
    let id = s.add_spline(&pts, false, true).unwrap();
    let (new, notice) =
        crate::offset_tool::offset_sides(&mut s, &[id], 2.5, "2.5 mm", &[true, false], false);
    let notice = notice.unwrap();
    assert_eq!(new.len(), 1, "{notice}");
    assert!(
        notice.starts_with("外側は作れませんでした(ずらした曲線が自分自身と交差します"),
        "{notice}"
    );
    assert!(notice.contains("内側だけ作りました"), "{notice}");
}

/// オフセットした線を破断で切り、取り消し 1 回で切る前に戻る。
#[test]
fn breaking_a_copied_line_is_undone_in_one_step() {
    let mut h = later_sketch(|s: &mut Sketch, _| {
        let (a, b) = (s.add_point(-110.0, 30.0), s.add_point(-70.0, 30.0));
        let line = s.add_line(a, b);
        assert_eq!(s.offset(&[line], 5.0, "5 mm", true).len(), 1);
        let (p, q) = (s.add_point(-90.0, 32.0), s.add_point(-90.0, 40.0));
        s.add_line(p, q);
    });
    let before = current_sketch(h.state());
    let (lines, _) = counts(&h);
    editor(h.state_mut()).set_tool(Tool::Break);
    h.run();
    click_at(&mut h, [-100.0, 35.0]);
    assert_eq!(counts(&h).0, lines + 1, "写しが 2 本に分かれる");
    assert_eq!(h.state().report().error_count(), 0);
    h.state_mut().undo();
    h.run();
    assert_eq!(current_sketch(h.state()), before);
}
