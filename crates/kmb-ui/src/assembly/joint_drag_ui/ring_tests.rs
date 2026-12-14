//! 輪になる機構(四節リンク)の部品を引く。

use crate::Workspace;
use kmb_cad_extrude::{EXTRUDE, Extrude};
use kmb_core::FeatureId;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;

/// 四節リンク: クランク(O から (0, 40))・連結棒((0, 40) から (100, 40))・揺れ腕((100, -30) から
/// (100, 40))を、位置のままのジョイントで地面–クランク・クランク–連結棒・地面–揺れ腕とつなぎ、最後に
/// 揺れ腕を連結棒へつなぐ(輪を閉じる)。[クランク, 連結棒, 揺れ腕] の押し出しと、ジョイントを返す。
fn four_bar() -> (Workspace, [FeatureId; 3], [FeatureId; 4]) {
    let mut b = DocBuilder::new();
    let mut bodies = Vec::new();
    for (name, [x, y, w, h], z) in [
        ("クランク", [-2.0, 0.0, 4.0, 40.0], 0.0),
        ("連結棒", [0.0, 38.0, 100.0, 4.0], 2.0),
        ("揺れ腕", [98.0, -30.0, 4.0, 70.0], 4.0),
    ] {
        let mut s = SketchBuilder::new(SketchPlane::Xy);
        let o = s.fixed_point(x, y);
        s.rectangle(
            o,
            &format!("{w} mm"),
            &format!("{h} mm"),
            [x, y, x + w, y + h],
        );
        let sk = b.feature(kmb_sketch::SKETCH, &format!("{name}のスケッチ"), s.build());
        let e = b.feature(
            EXTRUDE,
            name,
            Extrude {
                profile: Some(sk),
                distance: "2 mm".into(),
                ..Default::default()
            },
        );
        if z > 0.0 {
            b.feature(
                kmb_cad_modify::MOVE,
                &format!("{name}を上げる"),
                json!({"body": e.0, "z": format!("{z} mm")}),
            );
        }
        bodies.push(e);
    }
    let mut ws = Workspace::new(b.finish("四節リンク"), None, kmb_bundle::modules());
    ws.wait();
    let last = |ws: &Workspace, root: FeatureId| {
        let data = ws.cur.work.doc().data();
        kmb_core::visible_bodies(data, &ws.win.registry, ws.cur.work.report())
            .into_iter()
            .map(|(id, _)| id)
            .find(|id| kmb_core::body_root(data, &ws.win.registry, *id) == root)
            .expect("見えているボディ")
    };
    let pin = |ws: &mut Workspace, moving: usize, at: [f64; 2], base: Option<usize>| {
        let feature = last(ws, bodies[moving]);
        ws.cur.picked = base.map(|i| kmb_core::FacePick {
            feature: last(ws, bodies[i]),
            face: "f".into(),
        });
        let origin =
            json!({"feature": feature.0, "point": [at[0], at[1], 0.0], "axis": [0.0, 0.0, 1.0]});
        let args = json!({"moving": "f", "origin": origin, "base": base.map(|_| "f")});
        let id = ws.try_run_action_args("asm.joint", args).expect("つなげる");
        ws.wait();
        id.expect("ジョイントを足す")
    };
    let joints = [
        pin(&mut ws, 0, [0.0, 0.0], None),
        pin(&mut ws, 1, [0.0, 40.0], Some(0)),
        pin(&mut ws, 2, [100.0, -30.0], None),
        pin(&mut ws, 2, [100.0, 40.0], Some(1)),
    ];
    ws.cur.picked = None;
    // 足した機能の欄を閉じる(作る・直すの途中は部品を引かない)
    ws.finish_edit();
    ws.wait();
    (ws, [bodies[0], bodies[1], bodies[2]], joints)
}

/// 確かめること: 四節リンクのクランクを、コマンド欄の台本(AI の画面の操作と同じ道)で 3D のビューの
/// 上で引くと、引いている間も揺れ腕と連結棒が閉じたまま付いて動き、離すと再計算でも揺れ腕が回った
/// 位置にある(輪を閉じるジョイントは誤りにならない)。
#[test]
fn dragging_the_crank_of_a_four_bar_moves_the_rocker_too() {
    use egui_kittest::Harness;
    let (mut ws, bodies, [crank, _, rocker, close]) = four_bar();
    let data = ws.cur.work.doc().data();
    assert_eq!(data.feature(close).unwrap().type_id, "asm.closing_joint@1");
    ws.set_view(0., 90.);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 800.))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    let fit = h.state_mut().run_script("click 全体表示").unwrap();
    let mut fitted = false;
    for _ in 0..100 {
        h.step();
        if let Some(result) = h.state_mut().script_result(fit) {
            assert!(result.ok, "{result:?}");
            fitted = true;
            break;
        }
    }
    assert!(fitted, "全体表示が時間内に終わる");
    h.run();
    let face = format!("f{}:end", bodies[0].0);
    let batch = h
        .state_mut()
        .run_script(&format!("drag {face} 120 0"))
        .unwrap();
    // 引いている間: 形を作り直さず、揺れ腕も動いて見える
    let rocker_shown = |ws: &Workspace| {
        let data = ws.cur.work.doc().data();
        ws.cur.drag_pose.as_ref().is_some_and(|p| {
            p.iter().any(|(id, m)| {
                kmb_core::body_root(data, &ws.win.registry, *id) == bodies[2]
                    && *m != kmb_core::kernel::IDENTITY
            })
        })
    };
    let mut seen = false;
    for _ in 0..100 {
        h.step();
        if h.state().joint_dragging() && rocker_shown(h.state()) {
            seen = true;
            break;
        }
    }
    assert!(seen, "引いている間に揺れ腕も動いて見える");
    let mut released = false;
    for _ in 0..200 {
        h.step();
        if let Some(result) = h.state_mut().script_result(batch) {
            assert!(result.ok, "{result:?}");
            released = true;
            break;
        }
    }
    assert!(released, "離す入力が時間内に終わる");
    h.state_mut().wait();
    let ws = h.state();
    let report = ws.cur.work.report();
    let turned = kmb_interchange::animation::drive_of(report, crank).expect("クランク");
    assert!(turned.value.abs() > 1e-3, "クランクが回った: {turned:?}");
    let swung = kmb_interchange::animation::drive_of(report, rocker).expect("揺れ腕");
    assert!(swung.value.abs() > 1e-3, "揺れ腕も回った: {swung:?}");
    assert!(
        matches!(
            report.feature(close),
            Some(kmb_core::FeatureStatus::Ok { .. })
        ),
        "輪が閉じる"
    );
}
