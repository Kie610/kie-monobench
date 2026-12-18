//! 画面の試験: 測る道具で球と平らな面を選ぶと、最短は表示用の網でなく形そのもので詰めた値になり、
//! 精度の注が消える。裏の計算を使う設定では、受け取るまで網の値と注を出し、受け取ったら差し替える。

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
