//! 確かめること: クラッチ(入力の軸 = Z)の動く側をスライダ、入力の軸と出力の軸を回転のジョイントで動かす
//! 文書で(出力の軸は横に離して置く)、「組立 ▾」の「クラッチで入り切りする」を押し、クラッチ・シフト・入力の軸・出力の軸の候補を
//! 順に選ぶと、出力の軸が入力の軸に連動し、シフトの値で入り切りする。切りの位置で入力を 90 deg 回しても
//! 出力は止まり、動く側を入りの位置へ動かすと入力と同じ角になる。操作は MCP の ui_* の道具と set_value
//! だけで行う。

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
            "kmb-clutch-link-{}-{}",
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
fn revolute(body: kmb_core::FeatureId, at: [f64; 3]) -> Value {
    json!({
        "kind": "revolute",
        "moving": {"kind": "body", "root": body.0},
        "bodies": [body.0],
        "origin": at,
        "axis": [0.0, 0.0, 1.0],
    })
}

/// (画面, シフト, 入力の軸, 出力の軸)。
fn fixture(
    dir: &Path,
) -> (
    Harness<'static, Workspace>,
    kmb_core::FeatureId,
    kmb_core::FeatureId,
    kmb_core::FeatureId,
) {
    let mut b = DocBuilder::new();
    let c = b.feature(kmb_cad_gear::mech::clutch::CLUTCH, "クラッチ", json!({}));
    let m = b.feature(
        kmb_cad_gear::mech::clutch::CLUTCH_MOVING,
        "クラッチの動く側",
        json!({ "clutch": c }),
    );
    let g = b.feature(
        kmb_cad_gear::GEAR,
        "出力の歯車",
        json!({"teeth": "20", "x": "80 mm"}),
    );
    let out = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "出力の歯車のボディ",
        json!({"gear": g.0, "width": "3 mm"}),
    );
    let input = b.feature(JOINT, "入力の軸", revolute(c, [0.0; 3]));
    let shift = b.feature(
        JOINT,
        "シフト",
        json!({
            "kind": "slider",
            "moving": {"kind": "body", "root": m.0},
            "bodies": [m.0],
            "origin": [0.0, 0.0, 0.0],
            "axis": [0.0, 0.0, 1.0],
        }),
    );
    let output = b.feature(JOINT, "出力の軸", revolute(out, [80.0, 0.0, 0.0]));
    let mut doc = b.finish("クラッチ");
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
    (h, shift, input, output)
}

#[test]
fn a_clutch_linked_from_the_menu_turns_the_output_only_when_engaged() {
    let dir = Scratch::new();
    let (mut h, shift, input, output) = fixture(&dir.0);
    call(&mut h, &dir.0, "ui_click", json!({"target": "組立 ▾"}));
    call(
        &mut h,
        &dir.0,
        "ui_click",
        json!({"target": "クラッチで入り切りする"}),
    );
    for face in [
        "候補:クラッチ",
        "候補:シフト",
        "候補:入力の軸",
        "候補:出力の軸",
    ] {
        call(&mut h, &dir.0, "ui_pick", json!({"face": face}));
    }
    assert_eq!(h.state().report().error_count(), 0);
    let j = h
        .state()
        .document()
        .data()
        .feature(output)
        .unwrap()
        .data
        .clone();
    assert_eq!(j["drive_by"], "link", "{j}");
    assert_eq!(j["link_joint"], input.0);
    assert_eq!(j["link_gate"], shift.0);
    let out_deg = |h: &Harness<'static, Workspace>| {
        kmb_interchange::animation::drive_of(h.state().report(), output)
            .unwrap()
            .value
            .to_degrees()
    };
    call(
        &mut h,
        &dir.0,
        "set_value",
        json!({"feature": input.0, "key": "angle", "expr": "90 deg"}),
    );
    assert!(out_deg(&h).abs() < 1e-9, "切りで {}", out_deg(&h));
    call(
        &mut h,
        &dir.0,
        "set_value",
        json!({"feature": shift.0, "key": "distance", "expr": "-10 mm"}),
    );
    assert_eq!(h.state().report().error_count(), 0);
    assert!((out_deg(&h) - 90.0).abs() < 1e-9, "入りで {}", out_deg(&h));
    h.state_mut().live_disconnect();
}
