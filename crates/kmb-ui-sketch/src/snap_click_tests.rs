//! 確かめること: 描く道具で押した点が、押す直前の下見に出ていた吸い付く先と同じ所に入ること。
//! 吸い付く先が重なる所(2 本の線の中点と交点が同じ所など)では、下見に出すのは 1 つだけなので、
//! 押した時もその 1 つに付き、重なった別の拘束を付けない。

use crate::Tool;
use crate::tests::{
    click_at, current_sketch, editor, empty_sketch, move_to, press_key, screen, solved,
};
use egui_kittest::Harness;
use kmb_sketch::{ConstraintKind, Entity, EntityId};
use kmb_ui::Workspace;

/// 下見を出してから押す(人がカーソルを合わせてから押すのと同じ順)。
fn aim_and_click(h: &mut Harness<'static, Workspace>, p: [f64; 2]) {
    move_to(h, p);
    h.run();
    click_at(h, p);
}

fn line(h: &mut Harness<'static, Workspace>, a: [f64; 2], b: [f64; 2]) {
    editor(h.state_mut()).set_tool(Tool::Line);
    h.run();
    aim_and_click(h, a);
    aim_and_click(h, b);
    press_key(h, egui::Key::Escape);
    press_key(h, egui::Key::Escape);
}

/// 線の道具の下見が `p` で指す吸い付く先(下見の印と同じ求め方: 仮の点を足したスケッチの、
/// いちばん近い点)と、それが仮の中点ならその線。
fn previewed(h: &Harness<'static, Workspace>, p: [f64; 2]) -> (EntityId, Option<EntityId>) {
    // 画面の画素に置いたカーソルが指すスケッチの座標(押した所と同じく画素を通して戻す)
    let t = h
        .state()
        .editor::<crate::SketchEditor>()
        .and_then(|e| e.view.last.clone())
        .expect("作図面を描いた後");
    let p = t.to_world(screen(h, p));
    let s = current_sketch(h.state());
    let sol = solved(h.state());
    let aug = crate::snap::augment(&s, &sol, &[], crate::view::snap_wants(Tool::Line));
    let tol = 0.5;
    let hit = aug
        .sketch
        .nearest_point(&aug.sol, p[0], p[1], tol)
        .expect("吸い付く先がある")
        .entity;
    let line = aug.sketch.constraints.iter().find_map(|c| match c.kind {
        ConstraintKind::Midpoint { point, line } if point == hit => Some(line),
        _ => None,
    });
    (hit, line)
}

#[test]
fn a_click_where_two_midpoints_and_a_crossing_overlap_lands_on_the_previewed_one() {
    let mut h = empty_sketch();
    // 横の線と縦の線が、互いの中点 (5, 11) で交わる。中点 2 つと交点が同じ所に重なる
    // (押した位置は画素に丸まるので、2 つの中点は百万分の 1 mm ほど離れて両方とも吸い付く先になる)
    line(&mut h, [1.0, 11.0], [9.0, 11.0]);
    line(&mut h, [5.0, 8.0], [5.0, 14.0]);
    let before = current_sketch(h.state());
    let lines: Vec<EntityId> = before
        .entities
        .iter()
        .filter(|e| matches!(e, Entity::Line { .. }))
        .map(|e| e.id())
        .collect();
    assert_eq!(lines.len(), 2);
    let (_, shown) = previewed(&h, [5.0, 11.0]);
    let shown = shown.expect("下見は線の中点を出す");
    // 重なった所を押し、斜めへ線を引く
    line(&mut h, [5.0, 11.0], [12.0, 15.0]);
    let s = current_sketch(h.state());
    let start = s
        .entities
        .iter()
        .find_map(|e| match e {
            Entity::Line { a, id, .. } if !lines.contains(id) => Some(*a),
            _ => None,
        })
        .unwrap_or_else(|| panic!("新しい線: {s:#?}"));
    let on_start: Vec<&ConstraintKind> = s
        .constraints
        .iter()
        .map(|c| &c.kind)
        .filter(|k| kmb_sketch::refs(k).contains(&start))
        .collect();
    assert_eq!(
        on_start,
        vec![&ConstraintKind::Midpoint {
            point: start,
            line: shown
        }],
        "下見に出た線の中点にだけ付く"
    );
    assert_eq!(h.state().report().error_count(), 0);
}

/// 点 `p` が原点に付いているか(原点を写した点そのものか、それと一致の拘束)。
fn on_origin(s: &kmb_sketch::Sketch, p: EntityId) -> bool {
    let origin: Vec<EntityId> = s
        .projections
        .iter()
        .filter(|x| x.source == kmb_sketch::ProjectionSource::Origin)
        .map(|x| x.entity)
        .collect();
    origin.contains(&p)
        || s.constraints.iter().any(|c| match c.kind {
            ConstraintKind::Coincident { a, b } => {
                (a == p && origin.contains(&b)) || (b == p && origin.contains(&a))
            }
            _ => false,
        })
}

#[test]
fn a_line_started_at_the_previewed_origin_starts_there() {
    let mut h = empty_sketch();
    // 原点の印に吸い付いた所を押してから、次の点を押す
    line(&mut h, [0.0, 0.0], [6.0, 4.0]);
    let s = current_sketch(h.state());
    let (a, b) = s
        .entities
        .iter()
        .find_map(|e| match e {
            Entity::Line { a, b, .. } => Some((*a, *b)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("線: {s:#?}"));
    assert!(on_origin(&s, a), "原点から始まる: {s:#?}");
    let sol = solved(h.state());
    assert!((sol.points[&b][0] - 6.0).abs() < 0.1 && (sol.points[&b][1] - 4.0).abs() < 0.1);
    assert_eq!(h.state().report().error_count(), 0);
}
