//! 通しの試験(e2e)。MCP の道具と同じ [`Session`] を、人や AI が使う順に動かし、
//! 見本ごとの結果(G-code・質量)を基準のファイル(`tests/golden/`)と比べる。
//!
//! 基準を作り直すとき(加工の結果を変えたとき)は、
//! `JC_BLESS=1 cargo nextest run -p kmb-mcp --test e2e` で書き直し、差分を読んでからコミットする。
//! 小数は 0.0015 までの違いを許す(PC とクラウドで C++ の丸めが違っても通るように)。

mod args;
mod golden;

use kmb_mcp::Session;
use serde_json::{Value as Json, json};
use std::path::PathBuf;

fn temp_root(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("e2e-{name}"));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// エラーのない状態か(あれば理由つきで止める)。
fn assert_clean(st: &Json) {
    assert_eq!(st["errors"], 0, "{st:#}");
}

/// 質量の値を、基準のファイルに書く形の文字にする。
fn mass_text(m: &Json) -> String {
    let mut s = String::new();
    for (i, b) in m.as_array().expect("ボディの一覧").iter().enumerate() {
        let num = |v: &Json| format!("{:.3}", v.as_f64().expect("数"));
        let vec3 = |v: &Json| {
            v.as_array()
                .expect("3 つの数")
                .iter()
                .map(num)
                .collect::<Vec<_>>()
                .join(" ")
        };
        s += &format!("body {i}\n");
        s += &format!("volume {}\n", num(&b["volume"]));
        s += &format!("area {}\n", num(&b["area"]));
        s += &format!("min {}\n", vec3(&b["min"]));
        s += &format!("max {}\n", vec3(&b["max"]));
    }
    s
}

fn gcode(s: &mut Session) -> String {
    let r = s.gcode(None, None, None).expect("G-code を作れる");
    r["gcode"].as_str().expect("G-code の文字").to_string()
}

/// 保存して別の Session で開き直すと、同じ G-code になる。
fn reopened_gives_the_same_gcode(s: &mut Session, root: &std::path::Path, g: &str) {
    s.save(Some("part.json"), false).expect("保存できる");
    let mut t = Session::new(root.to_path_buf());
    assert_clean(&t.open("part.json").expect("開き直せる"));
    assert_eq!(gcode(&mut t), g, "開き直すと G-code が変わった");
}

#[test]
fn the_reference_part_has_the_expected_mass_and_survives_a_save() {
    let root = temp_root("part");
    let mut s = Session::new(root.clone());
    assert_clean(&s.sample(false, false, false).unwrap());
    let m = mass_text(&s.mass().unwrap());
    golden::check("part.mass.txt", &m);
    s.save(Some("part.json"), false).unwrap();
    let mut t = Session::new(root.clone());
    assert_clean(&t.open("part.json").unwrap());
    assert_eq!(mass_text(&t.mass().unwrap()), m);
}

#[test]
fn the_3d_cam_sample_writes_the_expected_gcode() {
    let root = temp_root("cam3d");
    let mut s = Session::new(root.clone());
    assert_clean(&s.sample(true, true, false).unwrap());
    let g = gcode(&mut s);
    golden::check("cam3d.nc", &g);
    reopened_gives_the_same_gcode(&mut s, &root, &g);
}

/// 同じ 2D の見本を 1 回だけ作って確かめる:
/// - 2D の加工の見本は基準どおりの G-code を書き、削っても食い込まず、開き直しても同じ
/// - 幅を変えると、形と経路が作り直される。取り消すと元の G-code に戻る
#[test]
fn the_2d_cam_sample_writes_the_expected_gcode_and_a_width_change_is_undone() {
    let root = temp_root("cam");
    let mut s = Session::new(root.clone());
    assert_clean(&s.sample(true, false, false).unwrap());
    let g = gcode(&mut s);
    golden::check("cam.nc", &g);
    let sim = s.simulate(None, None).unwrap();
    assert_eq!(sim["ok"], json!(true), "{sim:#}");
    reopened_gives_the_same_gcode(&mut s, &root, &g);

    let before = s.mass().unwrap()[0]["max"][0].as_f64().unwrap();
    assert_clean(&s.set_param("width", "75 mm").unwrap());
    let after = s.mass().unwrap()[0]["max"][0].as_f64().unwrap();
    assert!((after - before - 15.0).abs() < 1e-6, "{before} → {after}");
    golden::check("cam-width75.nc", &gcode(&mut s));
    let sim = s.simulate(None, None).unwrap();
    assert_eq!(sim["ok"], json!(true), "{sim:#}");
    assert_clean(&s.undo().unwrap());
    golden::check("cam.nc", &gcode(&mut s));
}

/// ジョイントの一覧(`run_action` の `asm.joints` の答えの表)の、名前が `name` の行の「今 …」の値。
fn now_value(table: &str, name: &str) -> f64 {
    let line = table
        .lines()
        .find(|l| l.contains(&format!(" {name} ")))
        .unwrap_or_else(|| panic!("{name} の行が無い: {table}"));
    let at = line
        .find("今 ")
        .unwrap_or_else(|| panic!("今の値が無い: {line}"));
    line[at + "今 ".len()..]
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// 名前が `name` の機能の、状態の答えの行。
fn feature<'a>(st: &'a Json, name: &str) -> &'a Json {
    st["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("{name} が無い: {st}"))
}

/// 確かめること: AI が輪になる機構の見本(四節リンク・スライダクランク)を開き、クランクの角度を
/// `set_value` で変え、`run_action` のジョイントの一覧で揺れ腕の角度とピストンの位置(輪で決まる
/// 今の値)を式どおりに読める。揺れ腕を輪を動かす側にして届かない角度を入れると、答えの機能の
/// 一覧で輪を閉じるジョイントが、名前と種類 `kind`(計算の誤り)と理由つきの誤りになり、ほかの
/// ジョイントは誤りにならない。取り消すと閉じた形に戻る。
#[test]
fn the_ai_turns_a_ring_mechanism_sample_and_reads_where_it_goes() {
    use kmb_samples::linkage::{
        FOUR_BAR, SLIDER_CRANK, circles_meet, four_bar, four_bar_points, slider_crank,
    };
    let root = temp_root("ring");
    let four = four_bar(4);
    let slider = slider_crank(4);
    kmb_session::save(&root.join("four.json"), &four.doc).unwrap();
    kmb_session::save(&root.join("slider.json"), &slider.doc).unwrap();
    let mut s = Session::new(root.clone());
    let joints = |s: &mut Session| {
        let r = s
            .run_action_at("asm.joints", None, None, &Json::Null, None)
            .expect("ジョイントの一覧");
        r.to_string().replace("\\n", "\n")
    };
    // 四節リンク: クランクを 60 deg 回すと、揺れ腕は 2 つの円の交わりの向きまで回る
    assert_clean(&s.open("four.json").unwrap());
    let [crank, coupler, rocker, _] = FOUR_BAR;
    let [_, _, c0, d] = four_bar_points();
    let t = 150f64.to_radians();
    let c = circles_meet([crank * t.cos(), crank * t.sin()], coupler, d, rocker);
    let angle = |p: [f64; 2]| (p[1] - d[1]).atan2(p[0] - d[0]).to_degrees();
    let want = angle(c) - angle(c0);
    assert_clean(&s.set_value(four.crank.0, "angle", "60 deg").unwrap());
    let got = now_value(&joints(&mut s), "揺れ腕の軸");
    assert!((got - want).abs() < 1e-3, "揺れ腕 {got} deg、式 {want} deg");
    // 揺れ腕を動かす側にして、届かない角度を入れる
    let close = four.closing.unwrap();
    let mut data = four.doc.data().feature(close).unwrap().data.clone();
    data["driver"] = four.output.0.into();
    assert_clean(&s.set_feature(close.0, data).unwrap());
    let st = s.set_value(four.output.0, "angle", "-120 deg").unwrap();
    assert_eq!(st["errors"], 1, "{st:#}");
    let f = feature(&st, "輪を閉じる軸");
    assert_eq!(f["status"], "error", "{f}");
    assert_eq!(f["kind"], "compute", "{f}");
    assert!(
        f["reason"].as_str().unwrap().contains("輪が閉じません"),
        "{f}"
    );
    assert_clean(&s.undo().unwrap());
    // スライダクランク: クランクを 120 deg 回すと、ピストンは連結棒で届く X まで滑る
    assert_clean(&s.open("slider.json").unwrap());
    let [crank, rod] = SLIDER_CRANK;
    let t = 210f64.to_radians();
    let (bx, by) = (crank * t.cos(), crank * t.sin());
    let want = bx + (rod * rod - by * by).sqrt() - (rod * rod - crank * crank).sqrt();
    assert_clean(&s.set_value(slider.crank.0, "angle", "120 deg").unwrap());
    let got = now_value(&joints(&mut s), "ピストンの滑り");
    assert!((got - want).abs() < 1e-3, "ピストン {got} mm、式 {want} mm");
}
