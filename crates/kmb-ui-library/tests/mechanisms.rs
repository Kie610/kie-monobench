//! 確かめること: 開始画面の「見本とはじめての手順」から見本「カム・自在継手・クラッチ・巻き掛け」を開くと、
//! 再計算が誤り無く終わる。作業空間をアニメーションに替えて「再生」を押し、「止める」を押すと時刻が
//! 進んで止まっている。カムが 1 回りする段の途中の時刻で、従節がカムの回った角の線図の値だけ上がっている。操作は MCP の ui_* の道具だけで行う。

use egui_kittest::Harness;
use kmb_core::FeatureId;
use kmb_ui::Workspace;
use kmb_ui_library::Library;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "kmb-mechanisms-{}-{}",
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

/// MCP の道具を 1 つ呼び、答えが来て再計算が終わるまで画面を進める。見本を組むのは重い(機構の
/// ボディと鎖の環と操作の実行)ので、待つ上限を長めにとる。
fn call(h: &mut Harness<'static, Workspace>, dir: &Path, tool: &str, args: Value) -> Value {
    let limit = Duration::from_secs(600);
    let dir = dir.to_owned();
    let tool = tool.to_string();
    let worker = std::thread::spawn(move || kmb_session::live::call(&dir, &tool, args));
    let began = Instant::now();
    while !worker.is_finished() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(began.elapsed() < limit, "MCP の答えが届きません");
    }
    let reply = worker.join().unwrap().expect("MCP の要求に答える");
    assert!(reply["ok"] == true, "{reply}");
    while h.state().is_busy() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(began.elapsed() < limit, "再計算が終わりません");
    }
    h.run_steps(4);
    reply
}

fn click(h: &mut Harness<'static, Workspace>, dir: &Path, target: &str) {
    call(h, dir, "ui_click", json!({ "target": target }));
}

/// 名前が `name` の機能。
fn feature(ws: &Workspace, name: &str) -> FeatureId {
    ws.document()
        .data()
        .features
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("機能「{name}」が無い"))
        .id
}

/// 置き方の行列の、Z のまわりの回す角(deg)。行と列のどちらの並びでも、比べる 2 つで同じ向きになる。
fn turn_of(m: &kmb_core::kernel::Matrix4) -> f64 {
    m[1][0].atan2(m[0][0]).to_degrees()
}

#[test]
fn the_mechanism_sample_plays_and_the_follower_rises_by_the_cam_diagram() {
    let dir = Scratch::new();
    let samples = kmb_bundle::Sample::ALL
        .iter()
        .map(|s| (s.label().to_string(), s.make()))
        .collect();
    let mut ws = Workspace::new(kmb_core::Document::new(), None, kmb_bundle::modules())
        .with_home(Library::new())
        .with_data_dir(dir.0.clone())
        .with_samples(samples)
        .show_start();
    ws.layout_mut().ai_live = true;
    ws.layout_mut().appearance.language = "ja".into();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run_steps(8);
    assert!(h.state().live_port().is_some());

    // 見本を開く
    click(&mut h, &dir.0, "見本とはじめての手順");
    click(&mut h, &dir.0, "カム・自在継手・クラッチ・巻き掛け");
    assert_eq!(h.state().report().error_count(), 0);
    let (cam, follower) = (feature(h.state(), "カム"), feature(h.state(), "従節"));

    // アニメーションに替えて再生し、少し進めて止める
    click(&mut h, &dir.0, "作業空間: 設計");
    click(&mut h, &dir.0, "アニメーション");
    click(&mut h, &dir.0, "再生");
    assert!(h.state().is_animation_playing());
    click(&mut h, &dir.0, "止める");
    assert!(!h.state().is_animation_playing());
    let played = h.state().animation_time();
    assert!(played > 0.0, "再生で時刻が進む: {played} 秒");

    // 止めた時刻は押す間に実際に過ぎた時間で決まり、実行機の混み具合で変わる(10〜20 秒だとカムは
    // 1 段目の終わりの 360° にいて動きが無い)。置き方は、1 段目(カムの 1 回り)の途中の決めた時刻で確かめる
    let data = h.state().document().data();
    let steps = kmb_interchange::animation::steps(data);
    assert!(
        matches!(
            steps.first().map(|s| &s.kind),
            Some(kmb_interchange::animation::StepKind::Drive { .. })
        ),
        "1 段目はカムの軸の動き"
    );
    let t = steps[0].seconds * 0.3;

    // その時刻の置き方: 従節は +Y へ、カムの回った角の線図の値だけ上がっている
    let modules = kmb_bundle::modules();
    let report = h.state().report();
    let poses = kmb_interchange::animation::poses(data, &modules.registry, report, &steps, t);
    let turned = turn_of(poses.get(&cam).expect("カムが回る")).to_radians();
    let lift = poses
        .get(&follower)
        .map_or(0.0, |m| kmb_core::kernel::transform_point(m, [0.0; 3])[1]);
    let cx = kmb_core::Context::new(data, report, &modules.registry, &modules.kernel);
    let spec = cx
        .output(cam, kmb_interchange::gear::CAM_OUTPUT)
        .and_then(<kmb_interchange::gear::CamSpec as kmb_core::Payload>::from_value)
        .expect("カムの諸元");
    let want = spec.displacement(turned.rem_euclid(std::f64::consts::TAU));
    assert!(
        (lift - want).abs() < 1e-3,
        "カム {}° で従節 {lift} mm (線図は {want} mm)",
        turned.to_degrees()
    );
    h.state_mut().live_disconnect();
}
