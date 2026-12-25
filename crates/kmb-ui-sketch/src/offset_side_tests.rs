//! 確かめること: オフセットの道具の「片側」で楕円・スプライン・円錐曲線だけを選んでも、写しは
//! カーソルのある側にできる。その側に作れない時は、反対の側に作らず理由を出す。押す前の見本と、
//! 押して作る写しは同じ側になる。

use super::*;
use crate::Tool;
use crate::menu::tests::hover;
use crate::project_tests::later_sketch;
use crate::tests::*;
use egui_kittest::Harness;
use kmb_ui::Workspace;

const NAMES: [&str; 3] = ["楕円", "開いたスプライン", "円錐曲線"];

/// 板の外に離して置いた、楕円(長半径 20・短半径 10。端の曲がりの半径 5 mm)・開いたスプライン・
/// 円錐曲線。
fn curves(s: &mut Sketch) -> [EntityId; 3] {
    let at = |x, y| (None, [x, y]);
    [
        s.add_ellipse(at(-90.0, 0.0), at(-70.0, 0.0), [-90.0, 10.0]),
        s.add_spline(
            &[
                at(-110.0, 30.0),
                at(-95.0, 36.0),
                at(-80.0, 30.0),
                at(-70.0, 33.0),
            ],
            false,
            false,
        ),
        s.add_conic(at(-110.0, 50.0), at(-70.0, 50.0), at(-90.0, 70.0), 0.5),
    ]
    .map(Option::unwrap)
}

/// 曲線ごとの、両側のカーソルの位置。
const CURSORS: [[[f64; 2]; 2]; 3] = [
    [[-90.0, 14.0], [-90.0, 7.0]],
    [[-93.0, 40.0], [-93.0, 32.0]],
    [[-90.0, 64.0], [-90.0, 56.0]],
];

/// 道具で曲線 `id` を押し、カーソルを `w` へ動かして押す。足したスプラインと、出た知らせ。
fn offset(
    h: &mut Harness<'static, Workspace>,
    id: EntityId,
    w: [f64; 2],
) -> (Option<EntityId>, String) {
    let before = current_sketch(h.state());
    let (on, ..) = before.curve_closest(&solved(h.state()), id, w).unwrap();
    editor(h.state_mut()).set_tool(Tool::Offset);
    h.run();
    click_at(h, on);
    assert_eq!(editor(h.state_mut()).editor.offset.chain, [id]);
    hover(h, w);
    click_at(h, w);
    let after = current_sketch(h.state());
    let made = after
        .entities
        .iter()
        .filter(|e| e.is_curve())
        .map(|e| e.id())
        .find(|e| before.entity(*e).is_none());
    let notice = editor(h.state_mut()).editor.notice.clone();
    (made, notice.unwrap_or_default())
}

#[test]
fn a_curve_alone_is_copied_to_the_side_of_the_cursor() {
    let mut h = later_sketch(|s, _| {
        curves(s);
    });
    // 同じ順に足すので、番号は開いたスケッチと同じ
    let ids = curves(&mut Sketch::default());
    for ((id, name), cursors) in ids.into_iter().zip(NAMES).zip(CURSORS) {
        for w in cursors {
            let (made, notice) = offset(&mut h, id, w);
            let made = made.unwrap_or_else(|| panic!("{name} {w:?}: 作れない({notice})"));
            let (s, sol) = (current_sketch(h.state()), solved(h.state()));
            // カーソルの側の写しは、カーソルを通る
            let gap = s.curve_closest(&sol, made, w).unwrap().2;
            assert!(gap < 0.5, "{name} {w:?}: 写しがカーソルから {gap} mm");
            h.state_mut().undo();
            h.run();
        }
    }
}

#[test]
fn a_side_that_cannot_be_made_gives_the_reason_instead_of_the_other_side() {
    let mut h = later_sketch(|s, _| {
        curves(s);
    });
    let [ellipse, ..] = curves(&mut Sketch::default());
    let before = current_sketch(h.state());
    // 内側の 9 mm は、端の曲がりの半径 5 mm を超える
    let (made, notice) = offset(&mut h, ellipse, [-90.0, 1.0]);
    assert_eq!(made, None);
    assert!(
        notice.starts_with("オフセットできませんでした(内へずらしすぎて曲線が折り返します"),
        "{notice}"
    );
    assert_eq!(current_sketch(h.state()), before);
}

fn stored(s: &Sketch) -> Solution {
    kmb_sketch::solve(s, &Default::default()).unwrap()
}

/// 側はカーソルまでの距離で作れなくても決まり、見本は打った距離で同じ側に出る。
#[test]
fn the_side_is_found_even_where_neither_copy_reaches_the_cursor() {
    let mut s = Sketch::default();
    // 山と谷の曲がりの半径が小さく、どちらの側にも遠くまでは写せない波
    let pts: Vec<_> = (0..9)
        .map(|i| (None, [5.0 * i as f64, if i % 2 == 0 { 0.0 } else { 5.0 }]))
        .collect();
    let wave = s.add_spline(&pts, false, false).unwrap();
    let sol = stored(&s);
    let bounds = |pts: &[[f64; 2]]| {
        let y = pts.iter().map(|p| p[1]);
        [
            y.clone().fold(f64::INFINITY, f64::min),
            y.fold(f64::NEG_INFINITY, f64::max),
        ]
    };
    let own = bounds(&s.curve_polyline(&sol, wave, 1e-3).unwrap());
    for (y, up) in [(40.0, true), (-40.0, false)] {
        let w = [20.0, y];
        let mut st = State {
            chain: vec![wave],
            ..State::default()
        };
        let live = nearest(&s, &sol, &st.chain, w).unwrap().0;
        for out in [true, false] {
            assert!(
                made(&s, &sol, &[wave], live, "1 mm", out, false)
                    .1
                    .is_empty()
            );
        }
        let (_, shapes) = outward_near(&mut st, &s, &sol, 0.5, live, w).expect("側が決まる");
        let [Seg::Poly(copy)] = &shapes[..] else {
            panic!("曲線の見本: {shapes:?}");
        };
        let got = bounds(copy);
        // 山の頂か谷の底が、ちょうど距離だけ外へ動く(端は斜めに動くので比べない)
        let (k, shift) = if up { (1, 0.5) } else { (0, -0.5) };
        assert!(
            (got[k] - own[k] - shift).abs() < 0.02,
            "カーソル {w:?}: 元 {own:?} 見本 {got:?}"
        );
    }
}

/// 閉じた輪郭の真ん中など、内側だけが作れない所でも、外側に作らず理由を出す。
#[test]
fn a_cursor_at_the_middle_of_a_closed_shape_stays_inside() {
    let mut s = Sketch::default();
    let c = s.add_point(0.0, 0.0);
    let circle = s.add_circle(c, 10.0);
    let mut st = State {
        chain: vec![circle],
        ..State::default()
    };
    let (out, shapes) = outward_near(&mut st, &s, &stored(&s), 10.0, 10.0, [0.0, 0.0]).unwrap();
    assert!(!out && shapes.is_empty());
}
