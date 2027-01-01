//! 奥行きのある所の拾い方の試験: 重なって見える角は手前を選ぶ、薄い板の向こうの辺・角・測る点を
//! 選ばない、見えている縁は斜めからも寄っても選べる、断面で切り取った側の物を選ばない。

use crate::tests::{on_truck, reg};
use crate::{PickFilter, Shading, Workspace, view3d};
use egui::{Pos2, Rect, Vec2};
use kmb_cad_extrude::{EXTRUDE, Extrude};
use kmb_core::FeatureId;
use kmb_measure::Target;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;

fn rect() -> Rect {
    Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 700.0))
}

/// XY 平面の長方形 `[x, y, 幅, 奥行き]` を高さ `h` まで押し出したボディ。
fn block(b: &mut DocBuilder, name: &str, [x, y, w, d]: [f64; 4], h: f64) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(x, y);
    s.rectangle(o, &format!("{w} mm"), &format!("{d} mm"), [x, y, w, d]);
    let sketch = b.feature(kmb_sketch::SKETCH, &format!("{name}の輪郭"), s.build());
    b.feature(
        EXTRUDE,
        name,
        Extrude {
            profile: Some(sketch),
            distance: format!("{h} mm"),
            ..Default::default()
        },
    )
}

fn open(b: DocBuilder, label: &str) -> Workspace {
    let mut ws = Workspace::new(b.finish(label), None, reg());
    ws.wait();
    assert_eq!(ws.report().error_count(), 0);
    // 同じプロセスのほかの試験がカーネルを使っていると、網と辺は空のまま先に戻る。待つ呼び出し(質量)を
    // 挟んで、そろうまで作り直す
    let bodies: Vec<_> = ws.visible_bodies().iter().map(|b| b.1).collect();
    for _ in 0..1000 {
        ws.cur.scene.retry(ws.cur.work.kernel().as_ref());
        let edges = ws.scene_edges().len();
        if !ws.cur.scene.is_pending() && edges == bodies.len() {
            return ws;
        }
        for b in &bodies {
            let _ = ws.cur.work.kernel().mass(*b);
        }
    }
    panic!("{label}: 網と辺がそろわない");
}

fn look(ws: &mut Workspace, yaw: f32, pitch: f32, perspective: bool) {
    ws.cur.camera.perspective = perspective;
    ws.cur.camera.set_view(yaw, pitch);
    ws.cur.camera.fit(&ws.cur.scene, rect());
}

fn at(ws: &Workspace, p: [f64; 3]) -> Pos2 {
    ws.cur.camera.project(p.map(|v| v as f32), rect()).0
}

fn measured(ws: &Workspace, p: Pos2) -> Option<Target> {
    view3d::measure_hit(&ws.cur.scene, &ws.cur.camera, rect(), p, false)
}

/// 30×20×10 の箱。
const SIZE: [f64; 3] = [30.0, 20.0, 10.0];

fn plain_box() -> Workspace {
    let mut b = DocBuilder::new();
    block(&mut b, "箱", [0.0, 0.0, SIZE[0], SIZE[1]], SIZE[2]);
    open(b, "箱")
}

/// 真上・真下・真横の向きと、手前になる面の(軸、座標)。マウスで回して止めた時のように、奥の輪郭が
/// 1 点に満たないだけはみ出す、わずかに傾いた向きも見る。
const STRAIGHT: [(f32, f32, usize, f64); 8] = [
    (-90.0, 90.0, 2, 10.0),
    (-90.0, 89.95, 2, 10.0),
    (-90.0, -90.0, 2, 0.0),
    (-90.0, -89.95, 2, 0.0),
    (-90.0, 0.0, 1, 0.0),
    (-89.95, 0.05, 1, 0.0),
    (0.0, 0.0, 0, 30.0),
    (-0.05, -0.05, 0, 30.0),
];

/// `axis` の座標が `front` の 4 つの角。
fn corners(axis: usize, front: f64) -> Vec<[f64; 3]> {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut out = Vec::new();
    for a in [0.0, SIZE[u]] {
        for b in [0.0, SIZE[v]] {
            let mut p = [0.0; 3];
            (p[axis], p[u], p[v]) = (front, a, b);
            out.push(p);
        }
    }
    out
}

#[test]
fn the_front_corner_is_picked_on_both_sides_of_the_outline() {
    let mut ws = plain_box();
    let mut wrong = Vec::new();
    for (yaw, pitch, axis, front) in STRAIGHT {
        look(&mut ws, yaw, pitch, false);
        for shading in [Shading::ShadedEdges, Shading::Wireframe] {
            ws.win.layout.shading = shading;
            for c in corners(axis, front) {
                let q = at(&ws, c);
                let out = (q - rect().center()).normalized();
                // 角の内側・真上・外側
                for px in [-4.0, 0.0, 4.0] {
                    let v = ws.vertex_hit(rect(), q + out * px).expect("角の近く");
                    let got = ws.vertex_at(&v).unwrap();
                    if (0..3).any(|k| (got[k] - c[k]).abs() > 1e-6) {
                        wrong.push((yaw, pitch, shading, px, c, got));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "奥の角を選んだ {}: {wrong:?}",
        wrong.len()
    );
}

#[test]
fn the_front_edge_is_picked_just_outside_the_outline() {
    let mut ws = plain_box();
    let mut wrong = Vec::new();
    for (yaw, pitch, axis, front) in STRAIGHT {
        look(&mut ws, yaw, pitch, false);
        let c = corners(axis, front);
        for (a, b) in [(0, 1), (0, 2), (1, 3), (2, 3)] {
            let mid = [0, 1, 2].map(|k| (c[a][k] + c[b][k]) / 2.0);
            let q = at(&ws, mid);
            let out = (q - rect().center()).normalized();
            let e = ws
                .edge_hit(rect(), q + out * 4.0)
                .unwrap_or_else(|| panic!("縁の近く {yaw}/{pitch} {mid:?} {q:?}"));
            let ends = view3d::edge_ends(&ws.cur.edge_cache.1, &e);
            if ends.iter().any(|(p, _)| (p[axis] - front).abs() > 1e-6) {
                wrong.push((yaw, pitch, mid, ends));
            }
        }
    }
    assert!(wrong.is_empty(), "奥の辺を選んだ: {wrong:?}");
}

#[test]
fn measuring_two_corners_is_not_off_by_the_thickness() {
    let mut ws = plain_box();
    let mut wrong = Vec::new();
    for (yaw, pitch, axis, front) in STRAIGHT {
        look(&mut ws, yaw, pitch, false);
        let c = corners(axis, front);
        for px in [-4.0, 4.0] {
            let points: Vec<[f64; 3]> = c
                .iter()
                .map(|p| {
                    let q = at(&ws, *p);
                    let out = (q - rect().center()).normalized();
                    match measured(&ws, q + out * px) {
                        Some(Target::Vertex { at, .. }) => at,
                        other => panic!("角の近くは点を拾う: {other:?}"),
                    }
                })
                .collect();
            for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2)] {
                let d = |p: [f64; 3], q: [f64; 3]| {
                    (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt()
                };
                let (got, want) = (d(points[i], points[j]), d(c[i], c[j]));
                if (got - want).abs() > 1e-4 {
                    wrong.push((yaw, pitch, px, got, want));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "(向き、ずらし、測った値、正しい値): {wrong:?}"
    );
}

/// 厚さ 2 mm の板、その 0.5 mm 後ろの部品、離れた大きな部品(全体の対角は 400 mm を超える)。
/// 正面(Y の負の側)から見ると、部品は板に全部隠れる。
fn behind_a_thin_plate() -> (Workspace, FeatureId) {
    let mut b = DocBuilder::new();
    block(&mut b, "板", [0.0, 0.0, 100.0, 2.0], 80.0);
    let part = block(&mut b, "部品", [30.0, 2.5, 40.0, 1.0], 40.0);
    block(&mut b, "大きな部品", [150.0, 0.0, 250.0, 100.0], 80.0);
    (open(b, "薄い板の向こう"), part)
}

/// 部品の角と、辺の真ん中(底の辺は板の縁と重なって見えるので除く)。
fn part_points() -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
    let mut corners = Vec::new();
    let mut mids = Vec::new();
    for y in [2.5, 3.5] {
        corners.extend([[30.0, y, 40.0], [70.0, y, 40.0]]);
        mids.extend([[50.0, y, 40.0], [30.0, y, 20.0], [70.0, y, 20.0]]);
    }
    (corners, mids)
}

const FROM_THE_FRONT: [(f32, f32, bool); 4] = [
    (-90.0, 0.0, false),
    (-90.0, 0.0, true),
    (-75.0, 10.0, false),
    (-110.0, 20.0, true),
];

#[test]
fn nothing_behind_a_thin_plate_is_picked_or_measured() {
    let (mut ws, part) = behind_a_thin_plate();
    let (corners, mids) = part_points();
    let mut wrong = Vec::new();
    for (yaw, pitch, perspective) in FROM_THE_FRONT {
        look(&mut ws, yaw, pitch, perspective);
        for p in corners.iter().chain(&mids) {
            let q = at(&ws, *p);
            if let Some(v) = ws.vertex_hit(rect(), q).filter(|v| v.feature == part) {
                wrong.push(format!("{yaw}/{pitch} {p:?} 頂点 {}", v.vertex));
            }
            if ws.edge_hit(rect(), q).is_some_and(|e| e.feature == part) {
                wrong.push(format!("{yaw}/{pitch} {p:?} 辺"));
            }
            match measured(&ws, q) {
                Some(Target::Face(_)) => {}
                other => wrong.push(format!("{yaw}/{pitch} {p:?} 計測 {other:?}")),
            }
        }
    }
    assert!(wrong.is_empty(), "{} 件: {wrong:#?}", wrong.len());
    // 面を塗らない表示では、向こうの物も選べる
    ws.win.layout.shading = Shading::Wireframe;
    let q = at(&ws, corners[0]);
    assert!(ws.vertex_hit(rect(), q).is_some_and(|v| v.feature == part));
}

#[test]
fn a_box_selection_skips_what_a_thin_plate_hides() {
    let (mut ws, part) = behind_a_thin_plate();
    for (yaw, pitch, perspective) in FROM_THE_FRONT {
        look(&mut ws, yaw, pitch, perspective);
        for crossing in [false, true] {
            let ev = view3d::ViewEvents {
                boxed: Some(rect().into()),
                crossing,
                ..Default::default()
            };
            let what = format!("{yaw}/{pitch} {perspective} {crossing}");
            ws.win.layout.shading = Shading::ShadedEdges;
            ws.set_pick_filter(PickFilter::EDGE);
            ws.pick_events_with(&ev, rect(), egui::Modifiers::default());
            assert!(ws.picked_edges().len() >= 8, "{what}: 見えている辺は入る");
            let hidden = ws.picked_edges().iter().filter(|e| e.feature == part);
            assert_eq!(hidden.count(), 0, "{what}: 隠れた辺");
            ws.set_pick_filter(PickFilter::VERTEX);
            ws.pick_events_with(&ev, rect(), egui::Modifiers::default());
            assert!(
                ws.picked_vertices().len() >= 8,
                "{what}: 見えている角は入る"
            );
            let hidden = ws.picked_vertices().iter().filter(|v| v.feature == part);
            assert_eq!(hidden.count(), 0, "{what}: 隠れた角");
            // 面を塗らない表示では、全部の辺と角が入る
            ws.win.layout.shading = Shading::Wireframe;
            ws.pick_events_with(&ev, rect(), egui::Modifiers::default());
            assert_eq!(ws.picked_vertices().len(), 24, "{what}");
            ws.set_pick_filter(PickFilter::EDGE);
            ws.pick_events_with(&ev, rect(), egui::Modifiers::default());
            assert_eq!(ws.picked_edges().len(), 36, "{what}");
        }
    }
}

#[test]
fn visible_outline_edges_and_corners_are_picked_from_slanted_views() {
    // 見える向きの面を 1 つでも持つ辺と角は、面をかすめる向きからも拾える
    let mut ws = plain_box();
    let mut wrong = Vec::new();
    for perspective in [false, true] {
        for (yaw, pitch) in [(-60.0, 30.0), (-88.0, 4.0), (-45.0, 3.0), (20.0, 85.0)] {
            look(&mut ws, yaw, pitch, perspective);
            let cam = ws.cur.camera;
            // 面(軸、座標)が視点を向いているか
            let faces = |axis: usize, side: f64| {
                let mut c = [15.0f32, 10.0, 5.0];
                c[axis] = side as f32;
                let (_, d) = cam.ray(cam.project(c, rect()).0, rect());
                (d[axis] < 0.0) == (side > 0.0)
            };
            let on =
                |p: [f64; 3]| (0..3).any(|k| (p[k] == 0.0 || p[k] == SIZE[k]) && faces(k, p[k]));
            for i in 0..27usize {
                let g = [i % 3, i / 3 % 3, i / 9];
                let p = [0, 1, 2].map(|k| SIZE[k] * g[k] as f64 / 2.0);
                let mids = g.iter().filter(|v| **v == 1).count();
                let q = at(&ws, p);
                let same = |a: [f64; 3]| (0..3).all(|k| (a[k] - p[k]).abs() < 1e-6);
                let got = match mids {
                    0 => {
                        let v = ws.vertex_hit(rect(), q);
                        v.and_then(|v| ws.vertex_at(&v)).is_some_and(same)
                    }
                    1 => ws.edge_hit(rect(), q).is_some_and(|e| {
                        view3d::edge_ends(&ws.cur.edge_cache.1, &e)
                            .iter()
                            .any(|(a, b)| same([0, 1, 2].map(|k| (a[k] + b[k]) / 2.0)))
                    }),
                    _ => continue,
                };
                if got != on(p) {
                    wrong.push((perspective, yaw, pitch, p, got));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} 件: {wrong:?}", wrong.len());
}

#[test]
fn the_rim_of_a_boss_is_picked_even_when_zoomed_in() {
    if on_truck() {
        kmb_contract::skip!("truck は円の辺を返さない");
    }
    // 円の辺は網とも折れ線ともわずかにずれる。寄って 1 点がそのずれより細かくなっても選べる
    let mut b = DocBuilder::new();
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let c = s.fixed_point(0.0, 0.0);
    s.circle(c, "60 mm", 30.0);
    let sketch = b.feature(kmb_sketch::SKETCH, "円", s.build());
    b.feature(
        EXTRUDE,
        "円柱",
        Extrude {
            profile: Some(sketch),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    let mut ws = open(b, "円柱");
    let top = |p: &[f64; 3]| (p[2] - 10.0).abs() < 1e-6;
    // 画面に描く折れ線の区間の真ん中(弧からいちばん離れる所)
    let rim: Vec<[f64; 3]> = ws
        .scene_edges()
        .iter()
        .flat_map(|(_, l)| l)
        .map(view3d::edge_polyline)
        .filter(|l| l.iter().all(top))
        .flat_map(|l| {
            l.windows(2)
                .map(|w| [0, 1, 2].map(|k| (w[0][k] + w[1][k]) / 2.0))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(rim.len() >= 32, "{}", rim.len());
    let mut wrong = Vec::new();
    for zoom in [1.0, 60.0] {
        look(&mut ws, -90.0, 20.0, false);
        ws.cur.camera.zoom *= zoom;
        for p in &rim {
            ws.cur.camera.set_pivot(p.map(|v| v as f32));
            for off in [Vec2::ZERO, egui::vec2(2.0, 0.0), egui::vec2(0.0, 2.0)] {
                let e = ws.edge_hit(rect(), at(&ws, *p) + off);
                let ends = e.map(|e| view3d::edge_ends(&ws.cur.edge_cache.1, &e));
                if !ends.is_some_and(|l| l.iter().all(|(a, _)| top(a))) {
                    wrong.push((zoom, *p, off));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} 件: {wrong:?}", wrong.len());
}

/// 断面で X が 12 mm より大きい側を切り取る。
const CUT: f32 = 12.0;

fn cut(ws: &mut Workspace) {
    ws.cur.scene.section = Some(view3d::Section {
        normal: [1.0, 0.0, 0.0],
        offset: CUT,
        by_body: true,
        outside: false,
    });
}

/// 30×20×10 の箱と、その奥の円柱 2 本(断面の面に軸が乗る物と、切り取る側の物)。
fn box_and_posts() -> Workspace {
    let mut b = DocBuilder::new();
    block(&mut b, "箱", [0.0, 0.0, SIZE[0], SIZE[1]], SIZE[2]);
    for (name, x) in [("またぐ円柱", 12.0), ("切り取る円柱", 50.0)] {
        let mut s = SketchBuilder::new(SketchPlane::Xy);
        let c = s.fixed_point(x, 40.0);
        s.circle(c, "10 mm", 5.0);
        let sketch = b.feature(kmb_sketch::SKETCH, &format!("{name}の輪郭"), s.build());
        b.feature(
            EXTRUDE,
            name,
            Extrude {
                profile: Some(sketch),
                distance: "10 mm".into(),
                ..Default::default()
            },
        );
    }
    open(b, "箱と円柱")
}

/// 断面の試験で見る向き(斜め、真上の近く、切り口の正面)。
const AROUND_THE_CUT: [(f32, f32); 4] = [(-60.0, 30.0), (-88.0, 80.0), (20.0, 85.0), (10.0, 5.0)];

/// 断面の有無で、`look` の向きと表示の組ごとに `check(文言, 断面の前の答え, 後の答え)` を呼ぶ。
fn compare_with_the_cut<T>(
    ws: &mut Workspace,
    points: &[[f64; 3]],
    hit: impl Fn(&mut Workspace, Pos2) -> T,
    mut check: impl FnMut(String, [f64; 3], T, T),
) {
    for perspective in [false, true] {
        for (yaw, pitch) in AROUND_THE_CUT {
            look(ws, yaw, pitch, perspective);
            for shading in [Shading::ShadedEdges, Shading::Wireframe] {
                ws.win.layout.shading = shading;
                for p in points {
                    let q = at(ws, *p);
                    ws.cur.scene.section = None;
                    let before = hit(ws, q);
                    cut(ws);
                    let after = hit(ws, q);
                    let what = format!("{yaw}/{pitch} {perspective} {shading:?} {p:?}");
                    check(what, *p, before, after);
                }
            }
        }
    }
    ws.cur.scene.section = None;
}

fn same(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
}

#[test]
fn corners_on_the_side_a_section_removes_are_not_picked() {
    let mut ws = box_and_posts();
    let mut points = corners(0, 0.0);
    points.extend(corners(0, SIZE[0]));
    let mut wrong = Vec::new();
    compare_with_the_cut(
        &mut ws,
        &points,
        |ws, q| {
            let v = ws.vertex_hit(rect(), q)?;
            ws.vertex_at(&v)
        },
        |what, p, before, after| {
            if after.is_some_and(|at| at[0] > f64::from(CUT)) {
                wrong.push(format!("{what}: 見えない角 {after:?}"));
            }
            // 残した側の角は、断面を出す前に選べたら、今も選べる
            if p[0] == 0.0
                && before.is_some_and(|b| same(b, p))
                && !after.is_some_and(|a| same(a, p))
            {
                wrong.push(format!("{what}: 残した角が選べない {after:?}"));
            }
        },
    );
    assert!(wrong.is_empty(), "{} 件: {wrong:#?}", wrong.len());
}

#[test]
fn edges_are_picked_only_on_the_side_a_section_keeps() {
    let mut ws = box_and_posts();
    // またぐ辺の、残した側・切った所・切り取った側(どの向きでも切った所から画面で離れて見える所)と、
    // 両端の面の辺の真ん中
    let mut points = Vec::new();
    for [_, y, z] in corners(0, 0.0) {
        points.extend([4.0, 12.0, 25.0].map(|x| [x, y, z]));
    }
    for x in [0.0, SIZE[0]] {
        points.extend([
            [x, 10.0, 0.0],
            [x, 10.0, 10.0],
            [x, 0.0, 5.0],
            [x, 20.0, 5.0],
        ]);
    }
    let mut wrong = Vec::new();
    let mut measured_wrong = Vec::new();
    let on = |ends: &[([f64; 3], [f64; 3])], p: [f64; 3]| {
        ends.iter().any(|(a, b)| {
            (0..3).all(|k| (a[k].min(b[k]) - 1e-3..=a[k].max(b[k]) + 1e-3).contains(&p[k]))
        })
    };
    let removed =
        |ends: &[([f64; 3], [f64; 3])]| ends.iter().all(|(a, b)| a[0].min(b[0]) > f64::from(CUT));
    compare_with_the_cut(
        &mut ws,
        &points,
        |ws, q| {
            let e = ws.edge_hit(rect(), q)?;
            Some(view3d::edge_ends(&ws.cur.edge_cache.1, &e))
        },
        |what, p, before, after| {
            let hit = after.as_ref().is_some_and(|e| on(e, p));
            if p[0] > f64::from(CUT) && (hit || after.as_ref().is_some_and(|e| removed(e))) {
                wrong.push(format!("{what}: 見えない辺 {after:?}"));
            }
            if p[0] <= f64::from(CUT) && before.is_some_and(|e| on(&e, p)) && !hit {
                wrong.push(format!("{what}: 残した辺が選べない {after:?}"));
            }
        },
    );
    compare_with_the_cut(
        &mut ws,
        &points,
        |ws, q| {
            let see_through = !ws.win.layout.shading.faces();
            let t = view3d::measure_hit(&ws.cur.scene, &ws.cur.camera, rect(), q, see_through)?;
            matches!(t, Target::Edge { .. }).then(|| {
                let g = kmb_measure::resolve(&ws.cur.scene, &t).unwrap();
                g.segs.iter().map(|s| (s[0], s[1])).collect::<Vec<_>>()
            })
        },
        |what, p, before, after| {
            let hit = after.as_ref().is_some_and(|e| on(e, p));
            if p[0] > f64::from(CUT) && (hit || after.as_ref().is_some_and(|e| removed(e))) {
                measured_wrong.push(format!("{what}: 見えない辺 {after:?}"));
            }
            if p[0] <= f64::from(CUT) && before.is_some_and(|e| on(&e, p)) && !hit {
                measured_wrong.push(format!("{what}: 残した辺が測れない {after:?}"));
            }
        },
    );
    assert!(
        wrong.is_empty() && measured_wrong.is_empty(),
        "選ぶ {} 件・測る {} 件: {wrong:#?} {measured_wrong:#?}",
        wrong.len(),
        measured_wrong.len()
    );
}

#[test]
fn measuring_points_on_the_side_a_section_removes_are_not_picked() {
    let mut ws = box_and_posts();
    let mut points = corners(0, 0.0);
    points.extend(corners(0, SIZE[0]));
    for x in [12.0, 50.0] {
        points.extend([[x, 40.0, 0.0], [x, 40.0, 10.0]]);
    }
    let mut wrong = Vec::new();
    compare_with_the_cut(
        &mut ws,
        &points,
        |ws, q| {
            let see_through = !ws.win.layout.shading.faces();
            let t = view3d::measure_hit(&ws.cur.scene, &ws.cur.camera, rect(), q, see_through)?;
            match kmb_measure::resolve(&ws.cur.scene, &t)?.kind {
                kmb_measure::Kind::Point(p) => Some(p),
                _ => None,
            }
        },
        |what, p, before, after| {
            if after.is_some_and(|at| at[0] > f64::from(CUT) + 1e-3) {
                wrong.push(format!("{what}: 見えない点 {after:?}"));
            }
            // 切る面にちょうど乗る円の中心は、残した側と同じに測れる
            if p[0] <= f64::from(CUT)
                && before.is_some_and(|b| same(b, p))
                && !after.is_some_and(|a| same(a, p))
            {
                wrong.push(format!("{what}: 残した点が測れない {after:?}"));
            }
        },
    );
    assert!(wrong.is_empty(), "{} 件: {wrong:#?}", wrong.len());
}

#[test]
fn a_box_selection_takes_only_what_a_section_keeps() {
    let mut ws = plain_box();
    look(&mut ws, -90.0, 90.0, false);
    // 真上から見た、X が `x0`〜`x1` の帯
    let strip = |ws: &Workspace, x0: f64, x1: f64| {
        Rect::from_two_pos(at(ws, [x0, -5.0, 10.0]), at(ws, [x1, 25.0, 10.0]))
    };
    let (left, right) = (strip(&ws, -5.0, 14.0), strip(&ws, 14.0, 35.0));
    let counts = |ws: &mut Workspace, area: Rect, crossing: bool| {
        let ev = view3d::ViewEvents {
            boxed: Some(area.into()),
            crossing,
            ..Default::default()
        };
        [PickFilter::VERTEX, PickFilter::EDGE, PickFilter::FACE].map(|f| {
            ws.set_pick_filter(f);
            ws.pick_events_with(&ev, rect(), egui::Modifiers::default());
            match f {
                PickFilter::VERTEX => ws.picked_vertices().len(),
                PickFilter::EDGE => ws.picked_edges().len(),
                _ => ws.picked_faces().len(),
            }
        })
    };
    for shading in [Shading::ShadedEdges, Shading::Wireframe] {
        ws.win.layout.shading = shading;
        // 面を塗る表示では、真上から見える上の面の角 2 つと辺 3 本。線だけなら下の面の分と縦の辺も入る
        let kept = match shading {
            Shading::Wireframe => [4, 8],
            _ => [2, 3],
        };
        for crossing in [false, true] {
            cut(&mut ws);
            let what = format!("{shading:?} かかった物={crossing}");
            // 残した側を全部囲めば、またぐ辺と面も「全部入った」
            let got = counts(&mut ws, left, crossing);
            assert_eq!(got[..2], kept, "{what}: 残した側(角・辺)");
            // 真横を向いた側面は、丸めで見える向きに数えることがある
            assert!(got[2] >= 1, "{what}: 残した側の面");
            let got = counts(&mut ws, right, crossing);
            assert_eq!(got, [0, 0, 0], "{what}: 切り取った側(角・辺・面)");
            // 断面を消すと、切り取っていた側も選べる
            ws.cur.scene.section = None;
            let got = counts(&mut ws, right, crossing);
            assert!(got[0] > 0 && got[1] > 0, "{what}: 断面なし {got:?}");
        }
    }
}
