//! 確かめること: 2 枚の歯車(20 枚と 30 枚。どちらも回転のジョイントで動く)を置いた文書で、「組立 ▾」の
//! 「歯車をかみ合わせる」を押し、2 つのピッチ円の候補を選ぶと、2 つ目の歯車の回す角が直り、ジョイントが
//! 歯数の比で結ばれる。1 つ目を 7 deg 回しても(アニメーションを少し進めた所)干渉は無い。
//! 操作は MCP の ui_* の道具と run・set_value だけで行う。

use egui_kittest::Harness;
use kmb_samples::sample::DocBuilder;
use kmb_ui::Workspace;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const JOINT: &str = "asm.joint@1";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "kmb-gear-mesh-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn call(h: &mut Harness<'static, Workspace>, dir: &Path, tool: &str, args: Value) -> Value {
    let secs = 60;
    let dir = dir.to_owned();
    let tool = tool.to_string();
    let worker = std::thread::spawn(move || kmb_session::live::call(&dir, &tool, args));
    let began = Instant::now();
    while !worker.is_finished() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(
            began.elapsed() < Duration::from_secs(secs),
            "MCP の答えが届きません"
        );
    }
    let reply = worker.join().unwrap().expect("MCP の要求に答える");
    // ui_* は ok、文書を変えない run は実行した操作と知らせの文、set_value は計算し直した後の文書の様子で答える
    assert!(
        reply["ok"] == true || reply["ran"].is_string() || reply["errors"] == 0,
        "{reply}"
    );
    while h.state().is_busy() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(
            began.elapsed() < Duration::from_secs(secs),
            "再計算が終わりません"
        );
    }
    h.run_steps(8);
    reply
}

/// 回転のジョイント(Z の軸、`at` を通る)のデータ。
fn joint(body: kmb_core::FeatureId, at: [f64; 3]) -> Value {
    json!({
        "kind": "revolute",
        "moving": {"kind": "body", "root": body.0},
        "bodies": [body.0],
        "origin": at,
        "axis": [0.0, 0.0, 1.0],
    })
}

/// 20 枚(原点)と 30 枚(x = 25 mm、歯と歯が向き合う回す角 0 deg)の歯車と、それぞれの回転の
/// ジョイント。(画面, 2 つ目の輪郭, 1 つ目のジョイント, 2 つ目のジョイント)。
fn fixture(
    dir: &Path,
) -> (
    Harness<'static, Workspace>,
    kmb_core::FeatureId,
    kmb_core::FeatureId,
    kmb_core::FeatureId,
) {
    let mut b = DocBuilder::new();
    let o1 = b.feature(
        kmb_cad_gear::GEAR,
        "小歯車の輪郭",
        json!({"teeth": "20", "profile_shift": "-0.05"}),
    );
    let g1 = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "小歯車",
        json!({"gear": o1.0, "width": "3 mm"}),
    );
    let o2 = b.feature(
        kmb_cad_gear::GEAR,
        "大歯車の輪郭",
        json!({"teeth": "30", "profile_shift": "-0.05", "x": "25 mm"}),
    );
    let g2 = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "大歯車",
        json!({"gear": o2.0, "width": "3 mm"}),
    );
    let j1 = b.feature(JOINT, "小歯車の軸", joint(g1, [0.0, 0.0, 0.0]));
    let j2 = b.feature(JOINT, "大歯車の軸", joint(g2, [25.0, 0.0, 0.0]));
    let mut doc = b.finish("歯車の組");
    doc.clear_history();
    let mut ws = Workspace::new(doc, None, kmb_bundle::modules()).with_data_dir(dir.to_owned());
    ws.layout_mut().ai_live = true;
    ws.layout_mut().appearance.language = "ja".into();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run_steps(8);
    assert!(h.state().live_port().is_some());
    assert_eq!(h.state().report().error_count(), 0);
    (h, o2, j1, j2)
}

/// 干渉を調べ、重なった組の数を返す(知らせの文と表の窓の行が同じ数)。
fn clashes(h: &mut Harness<'static, Workspace>, dir: &Path) -> usize {
    let reply = call(h, dir, "run", json!({"id": "asm.interference"}));
    h.state_mut().wait_task();
    let (title, t) = h.state().table_view().expect("干渉の表");
    assert_eq!(title, "干渉");
    let said = format!("重なり {} 組", t.rows.len());
    assert!(
        reply["message"].as_str().is_some_and(|m| m.contains(&said)),
        "{reply}"
    );
    t.rows.len()
}

#[test]
fn meshing_two_gears_from_the_menu_links_them_and_they_turn_without_clashing() {
    let dir = Scratch::new();
    let (mut h, outline, lead, follow) = fixture(&dir.0);
    assert_eq!(clashes(&mut h, &dir.0), 1, "歯と歯が向き合って当たる");
    call(&mut h, &dir.0, "ui_click", json!({"target": "組立 ▾"}));
    call(
        &mut h,
        &dir.0,
        "ui_click",
        json!({"target": "歯車をかみ合わせる"}),
    );
    call(
        &mut h,
        &dir.0,
        "ui_pick",
        json!({"face": "候補:小歯車(平歯車・20枚)"}),
    );
    call(
        &mut h,
        &dir.0,
        "ui_pick",
        json!({"face": "候補:大歯車(平歯車・30枚)"}),
    );
    assert_eq!(h.state().report().error_count(), 0);
    let data = h.state().document().data();
    assert_eq!(data.feature(outline).unwrap().data["phase"], "6.000000 deg");
    let j = &data.feature(follow).unwrap().data;
    assert_eq!(j["drive_by"], "link", "{j}");
    assert_eq!(j["link_joint"], lead.0);
    assert_eq!(j["link_follow"], "360 deg * 20 / 30");
    assert_eq!(clashes(&mut h, &dir.0), 0, "かみ合わせた後は当たらない");
    // アニメーションを少し進めた所(1 つ目を 7 deg)
    call(
        &mut h,
        &dir.0,
        "set_value",
        json!({"feature": lead.0, "key": "angle", "expr": "7 deg"}),
    );
    assert_eq!(h.state().report().error_count(), 0);
    assert_eq!(clashes(&mut h, &dir.0), 0, "回しても当たらない");
    h.state_mut().live_disconnect();
}
