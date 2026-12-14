//! 確かめること: ゼネバ車(溝 4 つ)と駆動車を、それぞれの回転のジョイントで動かす文書で、「組立 ▾」の
//! 「機構の動きを結ぶ」を押し、ゼネバ車・駆動車の軸・ゼネバ車の軸の候補を順に選ぶと、ゼネバ車の
//! ジョイントが駆動車に機構の式で結ばれる。駆動車を 90 deg 回しても止まったまま、180 deg で 45°、
//! 270 deg で 90° 送る(駆動車と逆の向き)。操作は MCP の ui_* の道具と set_value だけで行う。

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
            "kmb-mech-link-{}-{}",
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

/// ゼネバ車と駆動車と、それぞれの回転のジョイント(駆動車が前)。
/// (画面, ゼネバ車のボディ, 駆動車のジョイント, ゼネバ車のジョイント)。
fn fixture(
    dir: &Path,
) -> (
    Harness<'static, Workspace>,
    kmb_core::FeatureId,
    kmb_core::FeatureId,
    kmb_core::FeatureId,
) {
    let c = 20.0 / 45f64.to_radians().sin();
    let mut b = DocBuilder::new();
    let o = b.feature(
        kmb_cad_gear::GEAR,
        "ゼネバ車の輪郭",
        json!({"kind": "geneva"}),
    );
    let wheel = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "ゼネバ車",
        json!({"gear": o.0, "width": "3 mm"}),
    );
    let driver = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "駆動車",
        json!({"gear": o.0, "width": "3 mm", "part": "mate"}),
    );
    let jd = b.feature(JOINT, "駆動車の軸", joint(driver, [c, 0.0, 0.0]));
    let jw = b.feature(JOINT, "ゼネバ車の軸", joint(wheel, [0.0, 0.0, 0.0]));
    let mut doc = b.finish("ゼネバ");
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
    (h, wheel, jd, jw)
}

#[test]
fn linking_a_geneva_wheel_from_the_menu_makes_it_dwell_and_index() {
    let dir = Scratch::new();
    let (mut h, wheel, drive, follow) = fixture(&dir.0);
    call(&mut h, &dir.0, "ui_click", json!({"target": "組立 ▾"}));
    call(
        &mut h,
        &dir.0,
        "ui_click",
        json!({"target": "機構の動きを結ぶ"}),
    );
    for face in [
        "候補:ゼネバ車(ゼネバ車)",
        "候補:駆動車の軸(回転)",
        "候補:ゼネバ車の軸(回転)",
    ] {
        call(&mut h, &dir.0, "ui_pick", json!({"face": face}));
    }
    assert_eq!(h.state().report().error_count(), 0);
    let j = h
        .state()
        .document()
        .data()
        .feature(follow)
        .unwrap()
        .data
        .clone();
    assert_eq!(j["drive_by"], "link", "{j}");
    assert_eq!(j["link_joint"], drive.0);
    assert_eq!(j["link_mech"], wheel.0);
    assert_eq!(j["link_flip"], true);
    for (angle, want) in [(90.0, 0.0), (180.0, -45.0), (270.0, -90.0)] {
        call(
            &mut h,
            &dir.0,
            "set_value",
            json!({"feature": drive.0, "key": "angle", "expr": format!("{angle} deg")}),
        );
        assert_eq!(h.state().report().error_count(), 0);
        let got = kmb_interchange::animation::drive_of(h.state().report(), follow)
            .unwrap()
            .value
            .to_degrees();
        assert!(
            (got - want).abs() < 1e-6,
            "駆動車 {angle}° でゼネバ車 {got}°"
        );
    }
    h.state_mut().live_disconnect();
}
