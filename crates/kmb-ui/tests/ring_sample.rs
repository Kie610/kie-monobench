//! 確かめること: 輪になる機構の見本(四節リンク)を開いた画面で、AI がコマンド欄の `run` で
//! ジョイントの一覧を出し、`set_value` でクランクを回すと、開いたままの一覧の揺れ腕の行が輪で
//! 決まる今の値(2 つの円の交わりの向き)に作り直され、`ui_find` で画面の一覧の行を探せる。揺れ腕を輪を動かす側にして届かない角度を入れると、答えの機能の一覧で輪を閉じる
//! ジョイントが名前と種類 `kind` つきの誤りになる。操作は MCP の ui_* の道具と run・set_value だけ。

use egui_kittest::Harness;
use kmb_samples::linkage::{FOUR_BAR, circles_meet, four_bar, four_bar_points};
use kmb_ui::Workspace;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "kmb-ring-sample-{}-{}",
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

/// MCP の道具 `tool` を画面へ送り、答えと、計算し直しが終わるのを待つ。
fn call(h: &mut Harness<'static, Workspace>, dir: &Path, tool: &str, args: Value) -> Value {
    let dir = dir.to_owned();
    let tool = tool.to_string();
    let worker = std::thread::spawn(move || kmb_session::live::call(&dir, &tool, args));
    let began = Instant::now();
    let late = || began.elapsed() > Duration::from_secs(60);
    while !worker.is_finished() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(!late(), "MCP の答えが届きません");
    }
    let reply = worker.join().unwrap().expect("MCP の要求に答える");
    while h.state().is_busy() {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(!late(), "再計算が終わりません");
    }
    h.run_steps(8);
    reply
}

/// 開いている表の窓(ジョイントの一覧)の、名前が `name` の行の「今の値」の列にある「今 …」の値。
fn now_value(h: &Harness<'static, Workspace>, name: &str) -> (String, f64) {
    let (title, t) = h.state().table_view().expect("表の窓");
    assert_eq!(title, "ジョイントの一覧");
    let col = |key: &str| t.columns.iter().position(|c| c.id == key).unwrap();
    let row = t
        .rows
        .iter()
        .find(|r| r[col("name")] == name)
        .unwrap_or_else(|| panic!("{name} の行が無い: {:?}", t.rows));
    let cell = row
        .iter()
        .find(|c| c.contains("今 "))
        .unwrap_or_else(|| panic!("今の値が無い: {row:?}"));
    let at = cell.find("今 ").unwrap() + "今 ".len();
    let num = cell[at..].split(' ').next().unwrap().parse().unwrap();
    (cell.clone(), num)
}

#[test]
fn turning_the_four_bar_sample_redraws_the_rocker_in_the_joint_list() {
    let dir = Scratch::new();
    let s = four_bar(4);
    // 揺れ腕を輪を動かす側にする欄は、届かない角度を確かめる所で使う(初めはクランクが動かす側)
    let close = s.closing.unwrap();
    let mut doc = s.doc;
    doc.clear_history();
    let mut ws = Workspace::new(doc, None, kmb_bundle::modules()).with_data_dir(dir.0.clone());
    ws.layout_mut().ai_live = true;
    ws.layout_mut().appearance.language = "ja".into();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run_steps(8);
    assert!(h.state().live_port().is_some());
    assert_eq!(h.state().report().error_count(), 0);

    let reply = call(&mut h, &dir.0, "run", json!({"id": "asm.joints"}));
    assert!(reply["ran"].is_string(), "{reply}");
    let (_, start) = now_value(&h, "揺れ腕の軸");
    assert!(start.abs() < 1e-6, "作った位置では 0: {start}");
    // クランクを 60 deg 回すと、揺れ腕は 2 つの円の交わりの向きまで回る
    let [crank, coupler, rocker, _] = FOUR_BAR;
    let [_, _, c0, d] = four_bar_points();
    let t = 150f64.to_radians();
    let c = circles_meet([crank * t.cos(), crank * t.sin()], coupler, d, rocker);
    let angle = |p: [f64; 2]| (p[1] - d[1]).atan2(p[0] - d[0]).to_degrees();
    let want = angle(c) - angle(c0);
    let st = call(
        &mut h,
        &dir.0,
        "set_value",
        json!({"feature": s.crank.0, "key": "angle", "expr": "60 deg"}),
    );
    assert_eq!(st["errors"], 0, "{st}");
    let (_, got) = now_value(&h, "揺れ腕の軸");
    assert!((got - want).abs() < 1e-3, "揺れ腕 {got} deg、式 {want} deg");
    // 画面に出ている一覧の行を、名前で探して読む
    let r = call(&mut h, &dir.0, "ui_find", json!({"target": "揺れ腕の軸"}));
    assert_eq!(r["ok"], true, "{r}");
    // 揺れ腕を輪を動かす側にして、揺れ腕の届かない角度を入れる
    // (タイムラインの輪を閉じるジョイントを二度押しして編集パネルを開き、欄「動かす側のジョイント」で選ぶ)
    for (tool, args) in [
        (
            "ui_click",
            json!({"target": "button:輪を閉じる軸", "button": "double"}),
        ),
        (
            "ui_select",
            json!({"target": "動かす側のジョイント", "option": "揺れ腕の軸"}),
        ),
        ("ui_key", json!({"keys": "Enter"})),
    ] {
        let r = call(&mut h, &dir.0, tool, args);
        assert_eq!(r["ok"], true, "{tool}: {r}");
    }
    let driver = &h.state().document().data().feature(close).unwrap().data["driver"];
    assert_eq!(driver, &json!(s.output.0));
    let st = call(
        &mut h,
        &dir.0,
        "set_value",
        json!({"feature": s.output.0, "key": "angle", "expr": "-120 deg"}),
    );
    let f = st["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "輪を閉じる軸")
        .unwrap_or_else(|| panic!("{st}"));
    assert_eq!(
        (&f["status"], &f["kind"]),
        (&json!("error"), &json!("compute")),
        "{f}"
    );
    assert!(
        f["reason"].as_str().unwrap().contains("輪が閉じません"),
        "{f}"
    );
    h.state_mut().live_disconnect();
}
