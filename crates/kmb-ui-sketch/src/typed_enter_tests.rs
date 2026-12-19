//! 確かめること: 描く途中に長さなどを打ち、マウスを動かさずに Enter で決めた時、
//! マウスの位置でなく打った値で形が決まる(線分・中心の円・長方形)。
//!
//! 道具は名前で押し、Enter は画面の道具の台本(`key Enter`)で押す。台本はマウスの出来事を
//! 出さないので、打つ → Enter の間にマウスは動かない。

use crate::Tool;
use crate::tests::*;
use egui_kittest::Harness;
use kmb_sketch::{ConstraintKind, Entity, Sketch};
use kmb_ui::Workspace;

/// 画面の道具の台本を流し、終わるまで画面の時刻で 1 コマずつ進める(実時間に頼らない)。
fn script(h: &mut Harness<'static, Workspace>, text: &str) {
    let batch = h.state_mut().run_script(text).unwrap();
    for _ in 0..600 {
        h.step();
        if let Some(result) = h.state_mut().script_result(batch) {
            assert!(result.ok, "{}", result.report());
            return;
        }
    }
    panic!("台本が終わらない: {text}");
}

/// 空のスケッチで、名前で道具を押して始める。
fn start(name: &str, tool: Tool) -> Harness<'static, Workspace> {
    let mut h = empty_sketch();
    script(&mut h, &format!("click \"{name}\"\nwait"));
    assert_eq!(editor(h.state_mut()).editor.tool, tool, "{name} の道具");
    h
}

/// 打つ → Enter(マウスは動かさない)。
fn type_and_enter(h: &mut Harness<'static, Workspace>, text: &str) {
    type_text(h, text);
    script(h, "key Enter\nwait");
}

fn lines(
    s: &Sketch,
) -> Vec<(
    kmb_sketch::EntityId,
    kmb_sketch::EntityId,
    kmb_sketch::EntityId,
)> {
    s.entities
        .iter()
        .filter_map(|e| match e {
            Entity::Line { id, a, b, .. } => Some((*id, *a, *b)),
            _ => None,
        })
        .collect()
}

/// その位置にある点。
fn point_at(h: &Harness<'static, Workspace>, p: [f64; 2]) -> kmb_sketch::EntityId {
    let sol = solved(h.state());
    current_sketch(h.state())
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Point { id, .. } => Some(*id),
            _ => None,
        })
        .find(|id| sol.points.get(id).is_some_and(|q| dist(*q, p) < 1e-6))
        .expect("置いた点")
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    dist(a, b) < 1e-6
}

#[test]
fn a_typed_line_length_wins_over_a_resting_cursor() {
    let mut h = start("線分", Tool::Line);
    quick_click(&mut h, [0.0, 5.0]);
    // 向きを示してからマウスを止め、カーソルまでの長さ(約 12.6)と違う長さを打つ
    move_to(&mut h, [12.0, 9.0]);
    h.run();
    type_and_enter(&mut h, "6");
    let s = current_sketch(h.state());
    let sol = solved(h.state());
    let [(_, a, b)] = lines(&s)[..] else {
        panic!("線分が 1 本: {:?}", lines(&s));
    };
    let (pa, pb) = (sol.points[&a], sol.points[&b]);
    assert!((dist(pa, pb) - 6.0).abs() < 1e-6, "{pa:?} → {pb:?}");
    assert!(
        dist(pb, [12.0, 9.0]) > 1.0,
        "カーソルの所で決まった: {pb:?}"
    );
}

#[test]
fn a_typed_line_length_wins_when_the_cursor_never_left_the_start() {
    let mut h = start("線分", Tool::Line);
    quick_click(&mut h, [0.0, 5.0]);
    // 始点を押した位置からマウスを一度も動かさずに打つ
    type_and_enter(&mut h, "6");
    let s = current_sketch(h.state());
    let sol = solved(h.state());
    let [(_, a, b)] = lines(&s)[..] else {
        panic!("線分が 1 本: {:?}", lines(&s));
    };
    assert!((dist(sol.points[&a], sol.points[&b]) - 6.0).abs() < 1e-6);
}

#[test]
fn a_chained_line_with_a_typed_length_does_not_fold_back_over_the_last_line() {
    // 右から左へ 1 本目を描き、終点を押した位置からマウスを動かさずに 2 本目の長さを打つ。
    // カーソルが始点の上なので向きが決まらない。前の線分に重ねて折り返さず、まっすぐ続ける
    let mut h = start("線分", Tool::Line);
    quick_click(&mut h, [12.0, 5.0]);
    move_to(&mut h, [0.0, 5.0]);
    h.run();
    quick_click(&mut h, [0.0, 5.0]);
    type_and_enter(&mut h, "6");
    let s = current_sketch(h.state());
    let sol = solved(h.state());
    let ls = lines(&s);
    assert_eq!(ls.len(), 2, "{ls:?}");
    let (_, a, b) = ls[1];
    let (pa, pb) = (sol.points[&a], sol.points[&b]);
    assert!((dist(pa, pb) - 6.0).abs() < 1e-6, "{pa:?} → {pb:?}");
    assert!(pb[0] < pa[0] - 1.0, "前の線分の上へ戻った: {pa:?} → {pb:?}");
}

#[test]
fn a_typed_line_length_does_not_snap_to_the_point_under_the_cursor() {
    let mut h = start("線分", Tool::Line);
    // 先に離れた点を置き、カーソルをその点の上で止めて、点までより短い長さを打つ
    editor(h.state_mut()).set_tool(Tool::Point);
    h.run();
    quick_click(&mut h, [12.0, 5.0]);
    let lone = point_at(&h, [12.0, 5.0]);
    script(&mut h, "click \"線分\"\nwait");
    quick_click(&mut h, [0.0, 5.0]);
    move_to(&mut h, [12.0, 5.0]);
    h.run();
    type_and_enter(&mut h, "6");
    let s = current_sketch(h.state());
    let sol = solved(h.state());
    let [(_, a, b)] = lines(&s)[..] else {
        panic!("線分が 1 本: {:?}", lines(&s));
    };
    assert_ne!(b, lone, "打った長さでなくカーソルの下の点で終えた");
    assert!((dist(sol.points[&a], sol.points[&b]) - 6.0).abs() < 1e-6);
    assert!(near(sol.points[&lone], [12.0, 5.0]), "置いた点が動いた");
}

#[test]
fn a_typed_circle_diameter_wins_over_a_resting_cursor_on_a_point() {
    let mut h = start("円", Tool::Circle);
    editor(h.state_mut()).set_tool(Tool::Point);
    h.run();
    quick_click(&mut h, [12.0, 5.0]);
    let lone = point_at(&h, [12.0, 5.0]);
    script(&mut h, "click \"円\"\nwait");
    quick_click(&mut h, [0.0, 5.0]);
    // カーソルは置いた点の上(半径 12)で止め、直径 8 を打つ
    move_to(&mut h, [12.0, 5.0]);
    h.run();
    type_and_enter(&mut h, "8");
    let s = current_sketch(h.state());
    let sol = solved(h.state());
    let (circle, center) = s
        .entities
        .iter()
        .find_map(|e| match e {
            Entity::Circle { id, center, .. } => Some((*id, *center)),
            _ => None,
        })
        .expect("円");
    assert!(near(sol.points[&center], [0.0, 5.0]));
    assert!((sol.radii[&circle] - 4.0).abs() < 1e-6, "{:?}", sol.radii);
    assert!(
        !s.constraints.iter().any(|c| matches!(
            c.kind,
            ConstraintKind::PointOnCircle { point, .. } if point == lone
        )),
        "打った直径でなくカーソルの下の点を通した"
    );
}

#[test]
fn a_typed_rectangle_size_wins_over_a_resting_cursor() {
    let mut h = start("長方形", Tool::Rectangle);
    quick_click(&mut h, [0.0, 5.0]);
    // カーソルは左下へ置いたまま、幅と高さを一度に打つ(向きはカーソルの側)
    move_to(&mut h, [-9.0, 2.0]);
    h.run();
    type_and_enter(&mut h, "6, 4");
    let s = current_sketch(h.state());
    let sol = solved(h.state());
    let mut xs: Vec<[f64; 2]> = lines(&s)
        .iter()
        .flat_map(|(_, a, b)| [sol.points[a], sol.points[b]])
        .collect();
    xs.sort_by(|p, q| p.partial_cmp(q).unwrap());
    xs.dedup_by(|p, q| near(*p, *q));
    assert_eq!(xs.len(), 4, "{xs:?}");
    let want = [[-6.0, 1.0], [-6.0, 5.0], [0.0, 1.0], [0.0, 5.0]];
    for (got, want) in xs.iter().zip(want) {
        assert!(near(*got, want), "{xs:?}");
    }
}

// 確かめること: 点の道具で座標をパラメータの式で打ち、置いた時の値が 0 でも(カーソルが
// 原点の上で止まっていても)原点との一致は付かず、後でパラメータを変えると点が動く。
#[test]
fn a_point_typed_with_a_zero_parameter_follows_the_parameter_later() {
    let mut h = empty_sketch();
    assert!(h.state_mut().add_param("a", "0 mm"));
    h.run();
    editor(h.state_mut()).set_tool(Tool::Point);
    h.run();
    move_to(&mut h, [0.0, 0.0]);
    h.run();
    type_and_enter(&mut h, "(a), (a)");
    let s = current_sketch(h.state());
    assert!(
        !s.constraints
            .iter()
            .any(|c| matches!(c.kind, ConstraintKind::Coincident { .. })),
        "{:?}",
        s.constraints
    );
    // 置いた点(写した原点でない方)
    let p = s
        .entities
        .iter()
        .map(|e| e.id())
        .find(|id| !s.is_projected(*id))
        .expect("置いた点");
    assert!(near(solved(h.state()).points[&p], [0.0, 0.0]));
    let id = h.state().document().data().param_by_name("a").unwrap().id;
    assert!(h.state_mut().set_param_expr(id, "10 mm"));
    h.run();
    let at = solved(h.state()).points[&p];
    assert!(near(at, [10.0, 10.0]), "パラメータに付いて動かない: {at:?}");
}
