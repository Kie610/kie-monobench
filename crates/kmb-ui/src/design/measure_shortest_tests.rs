//! 画面の試験: 測る道具で球と平らな面を選ぶと、最短は表示用の網でなく形そのもので詰めた値になり、
//! 精度の注が消える。裏の計算を使う設定では、受け取るまで網の値と注を出し、受け取ったら差し替える。
//! 測る道具を開かずに 2 つ選んだ時の、下の帯の最小距離も同じ値になる。

use crate::Workspace;
use crate::measure::{self, Basis, Target};
use kmb_cad_extrude::{EXTRUDE, Extrude};
use kmb_cad_revolve::{Axis, REVOLVE, Revolve};
use kmb_core::FacePick;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;

/// 板の面が球の中心から向く向き(網の経線の間に最短の点が来るよう、半端な角度にする)。
const TURN: f64 = 8.0_f64.to_radians();

/// 中心 (0, 0, 5)・半径 10 の球と、球の中心から `TURN` の向きに 12 離れた面を持つ板。隙間は 2。
fn sphere_and_plate() -> kmb_core::Document {
    let mut b = DocBuilder::new();
    // ZX の平面(スケッチの x が世界の z、y が世界の x)の半円を、直径(スケッチの X 軸)の周りに回す
    let mut s = SketchBuilder::new(SketchPlane::Zx);
    let c = s.fixed_point(5.0, 0.0);
    let (p0, p1) = (s.fixed_point(15.0, 0.0), s.fixed_point(-5.0, 0.0));
    s.arc(c, p0, p1);
    s.line(p1, p0);
    let half = b.feature(kmb_sketch::SKETCH, "半円", s.build());
    b.feature(
        REVOLVE,
        "球",
        Revolve {
            profile: Some(half),
            axis: Axis::SketchX,
            angle: "360 deg".into(),
            ..Default::default()
        },
    );
    // 板: 球に向く辺が中心から 12、厚さ 5、幅 30、高さ 10(z = 0〜10)
    let (n, t) = ([TURN.cos(), TURN.sin()], [-TURN.sin(), TURN.cos()]);
    let at = |d: f64, w: f64| [n[0] * d + t[0] * w, n[1] * d + t[1] * w];
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let corners = [
        at(12.0, -15.0),
        at(12.0, 15.0),
        at(17.0, 15.0),
        at(17.0, -15.0),
    ]
    .map(|p| s.fixed_point(p[0], p[1]));
    for i in 0..4 {
        s.line(corners[i], corners[(i + 1) % 4]);
    }
    let rect = b.feature(kmb_sketch::SKETCH, "板の輪郭", s.build());
    b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(rect),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    b.finish("球と板")
}

/// `feature` のボディで、外向きの法線がいちばん `dir` に近い三角形の面。
fn face_toward(ws: &Workspace, feature: kmb_core::FeatureId, dir: [f64; 3]) -> Target {
    let mesh = &ws
        .cur
        .scene
        .bodies
        .iter()
        .find(|b| b.feature == feature)
        .expect("ボディ")
        .mesh;
    let best = (0..mesh.triangles.len())
        .max_by(|&i, &j| {
            let along = |k: usize| {
                let p = mesh.triangles[k].map(|v| mesh.positions[v as usize].map(f64::from));
                let n = kmb_core::kernel::cross(
                    kmb_core::kernel::sub(p[1], p[0]),
                    kmb_core::kernel::sub(p[2], p[0]),
                );
                let l = kmb_core::kernel::dot(n, n).sqrt().max(1e-30);
                kmb_core::kernel::dot(n, dir) / l
            };
            along(i).total_cmp(&along(j))
        })
        .expect("三角形");
    Target::Face(FacePick {
        feature,
        face: mesh.face_names[mesh.triangle_faces[best] as usize].clone(),
    })
}

fn picks(ws: &Workspace) -> Vec<Target> {
    let features: Vec<_> = ws.cur.scene.bodies.iter().map(|b| b.feature).collect();
    assert_eq!(features.len(), 2, "球と板");
    let n = [TURN.cos(), TURN.sin(), 0.0];
    vec![
        face_toward(ws, features[0], n),
        face_toward(ws, features[1], n.map(|v| -v)),
    ]
}

fn shortest_row(ws: &Workspace) -> (String, bool) {
    let r = &ws.cur.measure.as_ref().unwrap().report;
    let row = r
        .rows
        .iter()
        .find(|(k, _)| k == "最短の距離")
        .unwrap_or_else(|| panic!("最短の行: {:?}", r.rows))
        .1
        .clone();
    (row, r.rows.iter().any(|(k, _)| k == "注"))
}

/// 網だけで測ると 2 から目に見えてずれ、注が付く(試験の組が意味を持つことの確かめ)。
fn assert_mesh_is_off(ws: &Workspace, picks: &[Target]) {
    let mesh = measure::measure(&ws.cur.scene, picks, Basis::Min, false, None);
    let (p, q) = mesh.line.expect("寸法の線");
    let d = measure::dist(p, q);
    assert!(d - 2.0 > 1e-3, "網の最短 {d}");
    assert!(mesh.rows.iter().any(|(k, _)| k == "注"), "{:?}", mesh.rows);
}

#[test]
fn the_shortest_between_a_sphere_and_a_face_uses_the_true_shape() {
    let mut ws = Workspace::new(sphere_and_plate(), None, kmb_bundle::modules());
    ws.wait();
    let picks = picks(&ws);
    assert_mesh_is_off(&ws, &picks);
    ws.toggle_measure();
    ws.cur.measure.as_mut().unwrap().picks = picks;
    ws.measure_refresh();
    assert_eq!(shortest_row(&ws), ("2.000 mm".to_string(), false));
}

#[test]
fn in_the_background_the_mesh_value_is_replaced_by_the_true_shortest() {
    let mut ws = Workspace::open(sphere_and_plate(), None, true, kmb_bundle::modules());
    ws.wait();
    let picks = picks(&ws);
    assert_mesh_is_off(&ws, &picks);
    ws.toggle_measure();
    ws.cur.measure.as_mut().unwrap().picks = picks.clone();
    ws.measure_refresh();
    // 受け取るまでは網の値と注
    let (before, note) = shortest_row(&ws);
    assert_ne!(before, "2.000 mm");
    assert!(note);
    assert!(ws.measure_is_waiting());
    let ctx = egui::Context::default();
    for _ in 0..20 {
        ws.measure_tick(&ctx);
        ws.wait();
        if !ws.measure_is_waiting() && ws.cur.measure_job.is_none() {
            break;
        }
    }
    assert!(!ws.measure_is_waiting(), "詰めた最短を受け取る");
    assert_eq!(shortest_row(&ws), ("2.000 mm".to_string(), false));
    // 選び直すと古い答えを使わず、網の値から測り直す(同じ組に戻すと、また詰める)
    ws.cur.measure.as_mut().unwrap().picks = vec![picks[1].clone(), picks[0].clone()];
    ws.measure_refresh();
    assert!(shortest_row(&ws).1, "選び直した直後は網の値と注");
    for _ in 0..20 {
        ws.measure_tick(&ctx);
        ws.wait();
        if !ws.measure_is_waiting() && ws.cur.measure_job.is_none() {
            break;
        }
    }
    assert_eq!(shortest_row(&ws), ("2.000 mm".to_string(), false));
}

/// 測る道具を開かずに、3D のビューで 2 つの面を選ぶ。
fn select(ws: &mut Workspace, picks: &[Target]) {
    for (i, t) in picks.iter().enumerate() {
        let Target::Face(p) = t else {
            unreachable!("面")
        };
        ws.pick_hit(
            Some(crate::design::select_ui::Hit::Face(p.clone())),
            i > 0,
            false,
        );
    }
}

/// 裏の読み取りが終わるまで進める。
fn settle(ws: &mut Workspace) {
    let ctx = egui::Context::default();
    for _ in 0..20 {
        ws.measure_tick(&ctx);
        ws.wait();
        if ws.cur.measure_job.is_none() {
            break;
        }
    }
}

#[test]
fn the_status_bar_shows_the_same_shortest_as_the_measure_panel() {
    let mut ws = Workspace::new(sphere_and_plate(), None, kmb_bundle::modules());
    ws.wait();
    let picks = picks(&ws);
    assert_mesh_is_off(&ws, &picks);
    select(&mut ws, &picks);
    assert_eq!(ws.selection_info().unwrap(), "2 面 | 最小距離: 2.000 mm");
}

#[test]
fn in_the_background_the_status_bar_shows_an_approximate_value_until_the_true_shortest_arrives() {
    let mut ws = Workspace::open(sphere_and_plate(), None, true, kmb_bundle::modules());
    ws.wait();
    let picks = picks(&ws);
    select(&mut ws, &picks);
    // 受け取るまでは網の値に「約」が付く。待たせず、操作も止めない
    let before = ws.selection_info().unwrap();
    assert!(before.starts_with("2 面 | 最小距離: 約 2.0"), "{before}");
    let ready = |ws: &Workspace| ws.actions().iter().filter(|a| a.disabled.is_none()).count();
    let usable = ready(&ws);
    assert!(usable > 0);
    ws.measure_tick(&egui::Context::default());
    assert!(ws.cur.measure_job.is_some(), "裏で詰め始める");
    assert_eq!(ready(&ws), usable, "詰める間も操作を始められる");
    settle(&mut ws);
    assert_eq!(ws.selection_info().unwrap(), "2 面 | 最小距離: 2.000 mm");
    // 計測の窓を開いても、窓と帯の値がそろう
    ws.toggle_measure();
    settle(&mut ws);
    assert_eq!(shortest_row(&ws), ("2.000 mm".to_string(), false));
    assert_eq!(ws.selection_info().unwrap(), "2 面 | 最小距離: 2.000 mm");
    ws.toggle_measure();
    // 選びを変えたら古い値を使わない(1 つにすると距離を出さず、選び直すと測り直す)
    select(&mut ws, &picks[..1]);
    assert!(!ws.selection_info().unwrap().contains("最小距離"));
    select(&mut ws, &picks);
    assert!(ws.selection_info().unwrap().contains("約 "));
}

#[test]
fn the_status_bar_refines_without_any_further_input() {
    let mut ws = Workspace::open(sphere_and_plate(), None, true, kmb_bundle::modules());
    ws.wait();
    let picks = picks(&ws);
    select(&mut ws, &picks);
    let mut h = egui_kittest::Harness::builder()
        .with_size([1280.0, 800.0])
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    // 入力が無くても、描き直しの頼みだけで詰めた値まで進む(頼みが途切れたら窓は止まる)
    let shown = |h: &egui_kittest::Harness<'_, Workspace>| {
        egui_kittest::kittest::Queryable::query_by_label(h, "2 面 | 最小距離: 2.000 mm").is_some()
    };
    let began = std::time::Instant::now();
    while !shown(&h) {
        assert!(h.ctx.has_requested_repaint(), "描き直しを頼む");
        assert!(began.elapsed().as_secs() < 60, "詰めた値が帯に出ない");
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.step();
    }
}

#[test]
fn the_status_bar_measures_a_curved_edge_on_the_true_shape() {
    // 穴の縁の円と、板の外の角
    let mut ws = Workspace::new(
        kmb_samples::reference_part().doc,
        None,
        kmb_bundle::modules(),
    );
    ws.wait();
    let edges = ws.scene_edges().to_vec();
    let corner = [0.0, 0.0, 10.0];
    let (feature, round) = edges
        .iter()
        .flat_map(|(f, l)| l.iter().map(move |e| (*f, e)))
        .find(|(_, e)| {
            e.arc
                .is_some_and(|a| (a.sweep.abs() - std::f64::consts::TAU).abs() < 1e-6)
                && (e.a[2] - 10.0).abs() < 1e-6
        })
        .expect("上の面の穴の縁");
    let arc = round.arc.unwrap();
    let want = {
        let d = [corner[0] - arc.center[0], corner[1] - arc.center[1]];
        d[0].hypot(d[1]) - arc.radius
    };
    ws.cur.picked_edges = vec![kmb_core::EdgePick {
        feature,
        faces: round.faces.clone(),
    }];
    let vertex = ws
        .cur
        .vertex_cache
        .iter()
        .flat_map(|(_, l)| l)
        .find(|v| {
            kmb_core::kernel::sub(v.at, corner)
                .iter()
                .all(|d| d.abs() < 1e-6)
        })
        .expect("板の角")
        .name
        .clone();
    ws.cur.picked_vertices = vec![kmb_core::VertexPick { feature, vertex }];
    assert_eq!(
        ws.selection_info().unwrap(),
        format!("1 頂点 1 辺 | 最小距離: {}", measure::mm(want))
    );
}
