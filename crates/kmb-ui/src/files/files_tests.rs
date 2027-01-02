//! ファイルの扱いの通しの試験(保存・開く・未保存の確認・自動保存・書き出し)。

use crate::tests::{FakeDialogs, first_of, reg, temp_dir};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kmb_core::Document;
use kmb_samples::{reference_cam_document, sample_document};

#[test]
fn an_untitled_document_is_saved_with_a_name_and_remembered() {
    let d = temp_dir("saveas");
    let file = d.join("板");
    let mut ws = Workspace::new(sample_document(), None, reg())
        .with_dialogs(Box::new(FakeDialogs {
            open: None,
            save: Some(file.clone()),
            unsaved: Unsaved::Cancel,
        }))
        .with_data_dir(d.join("data"));
    ws.save();
    ws.wait_saving();
    let saved = d.join(format!("板.{}", kmb_core::DOCUMENT_EXTENSION));
    assert_eq!(ws.path(), Some(saved.as_path()), "拡張子を足す");
    assert!(!ws.is_modified());
    assert!(kmb_session::load(&saved).is_ok());
    assert_eq!(ws.recent_files().len(), 1);
    // 次に起動した時も最近使ったファイルに出る
    let again = Workspace::new(Document::new(), None, reg()).with_data_dir(d.join("data"));
    assert_eq!(again.recent_files(), ws.recent_files());
    std::fs::remove_dir_all(&d).ok();
}

/// 確かめること: 保存は書く中身を作るだけで戻り、ファイルへは裏で書く(画面を止めない)。書いている
/// 間の直しは、書き終えた後も未保存として残る。書き終えは毎フレームの確かめ(saving_tick)で
/// 受け取り、閉じる前の確かめは書き終えるまで待ってから変更の有無を見る。
#[test]
fn saving_writes_in_the_background_and_keeps_edits_made_meanwhile() {
    let d = temp_dir("bg-save");
    let file = d.join(format!("部品.{}", kmb_core::DOCUMENT_EXTENSION));
    let mut ws = Workspace::new(sample_document(), None, reg())
        .with_dialogs(Box::new(FakeDialogs {
            open: None,
            save: Some(file.clone()),
            unsaved: Unsaved::Cancel,
        }))
        .with_data_dir(d.join("data"));
    ws.save();
    assert!(ws.cur.saving.is_some(), "書くのは裏に任せて戻る");
    // 書いている間に直す
    ws.add_param("extra", "1 mm");
    let ctx = egui::Context::default();
    while ws.cur.saving.is_some() {
        ws.saving_tick(&ctx);
        std::thread::yield_now();
    }
    assert_eq!(ws.path(), Some(file.as_path()));
    assert!(ws.is_modified(), "書いている間の直しは未保存のまま");
    let saved = kmb_session::load(&file).unwrap();
    assert!(
        saved.data().params.iter().all(|p| p.name != "extra"),
        "書くのは保存を始めた時の中身"
    );
    // 直していなければ、書き終えると未保存の印が消える
    ws.undo();
    ws.save();
    assert!(
        ws.confirm_discard(),
        "書き終えるまで待ち、変更が無ければ聞かない"
    );
    assert!(ws.cur.saving.is_none());
    assert!(!ws.is_modified());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn unsaved_changes_are_kept_unless_the_user_discards_them() {
    let mut ws =
        Workspace::new(sample_document(), None, reg()).with_dialogs(Box::new(FakeDialogs {
            open: None,
            save: None,
            unsaved: Unsaved::Cancel,
        }));
    ws.add_param("extra", "1 mm");
    assert!(ws.is_modified());
    let before = ws.document().data().features.len();
    // 文書を閉じる時に聞く(新しい文書は別のタブに開くので、閉じるまでは聞かない。候補 20)
    assert!(!ws.close_tab(0));
    assert_eq!(
        ws.document().data().features.len(),
        before,
        "やめたら文書はそのまま"
    );
    ws = ws.with_dialogs(Box::new(FakeDialogs {
        open: None,
        save: None,
        unsaved: Unsaved::Discard,
    }));
    assert!(ws.close_tab(0));
    assert!(ws.document().data().features.is_empty());
    assert!(!ws.is_modified());
}

#[test]
fn a_document_is_opened_from_the_start_screen_and_autosaved_until_saved() {
    let d = temp_dir("start");
    let file = d.join("部品.json");
    kmb_session::save(&file, &kmb_samples::reference_document()).unwrap();
    let ws = Workspace::new(Document::new(), None, reg())
        .with_dialogs(Box::new(FakeDialogs {
            open: Some(file.clone()),
            save: None,
            unsaved: Unsaved::Cancel,
        }))
        .with_data_dir(d.join("data"))
        .with_samples(vec![("基準部品".into(), kmb_samples::reference_document)])
        .show_start();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    // ホームの中身(最近使ったデザイン・見本・手順)は kmb-ui-library の試験で確かめる。
    // 拡張の無い時も、新規デザインと開くは出す
    h.get_by_label("新規デザイン");
    h.get_by_label("開く…").click();
    h.run();
    assert!(!h.state().is_start_screen());
    assert_eq!(h.state().path(), Some(file.as_path()));
    assert!(h.state().document().data().features.len() > 3);
    // 変更して時間がたつと、写しが書かれる
    let mut ws = h.into_state();
    ws.add_param("extra", "1 mm");
    let now = std::time::SystemTime::now();
    let later = |m: u64| now + std::time::Duration::from_secs(m * 60);
    // 設定の間隔で書く(U11)。「しない」なら書かない
    ws.win.layout.autosave_minutes = 0;
    ws.autosave_tick(now);
    ws.autosave_tick(later(90));
    assert!(
        kmb_session::recoveries(&d.join("data")).is_empty(),
        "しない"
    );
    ws.win.layout.autosave_minutes = 10;
    ws.autosave_tick(now);
    ws.autosave_tick(later(9));
    assert!(
        kmb_session::recoveries(&d.join("data")).is_empty(),
        "10 分たつまで書かない"
    );
    ws.autosave_tick(later(10));
    assert_eq!(kmb_session::recoveries(&d.join("data")).len(), 1);
    ws.save();
    ws.wait_saving();
    assert!(
        kmb_session::recoveries(&d.join("data")).is_empty(),
        "保存したら写しを消す"
    );
    assert!(kmb_session::backup_path(&file).exists(), "直前の版を残す");
    // 壊れた設計の上へ保存すると、控えを残したことを知らせる
    std::fs::write(&file, "{").unwrap();
    ws.save_checked("", true);
    ws.wait_saving();
    let message = ws.win.message.clone().unwrap();
    assert!(message.contains(".bak は替えずに残しました"), "{message}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn exporting_from_an_unsaved_document_asks_where_to_write() {
    // Z23(網羅の調べ J65): 下の帯の「書き出す」は、文書を保存先つきで開いていないと
    // 「文書を保存先つきで開くと、書き出せます」と出て何もしなかった
    let d = temp_dir("export-unsaved");
    let out = d.join("板.nc");
    let mut ws =
        Workspace::new(reference_cam_document(), None, reg()).with_dialogs(Box::new(FakeDialogs {
            open: None,
            save: Some(out.clone()),
            unsaved: Unsaved::Cancel,
        }));
    let setup = first_of(&ws, kmb_cam_commands::SETUP);
    ws.select(setup);
    ws.run_action(kmb_cam_commands::EXPORT_GCODE);
    let g = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("{e}: {:?}", ws.message()));
    assert!(g.contains("M6"), "{g}");
    std::fs::remove_dir_all(&d).ok();
}

/// 窓を出せないダイアログ(Linux で zenity も portal も無い時)。
struct NoWindowDialogs;

impl Dialogs for NoWindowDialogs {
    fn open_document(&self) -> Option<std::path::PathBuf> {
        None
    }
    fn save_document(&self, _: &str) -> Option<std::path::PathBuf> {
        None
    }
    fn open_file(&self, _: &str, _: &str, _: &[&str]) -> Option<std::path::PathBuf> {
        None
    }
    fn save_file(&self, _: &str, _: &str, _: &[&str], _: &str) -> Option<std::path::PathBuf> {
        None
    }
    fn unsaved(&self, _: &str) -> Unsaved {
        Unsaved::Cancel
    }
    fn unavailable(&self) -> Option<String> {
        Some("zenity が見つかりません".into())
    }
}

#[test]
fn a_save_window_that_cannot_open_is_reported_as_such() {
    // Z24: OS の保存の窓が出せない時も「保存先が選ばれなかったので、やめました」と出ていた
    let mut ws = Workspace::new(reference_cam_document(), None, reg())
        .with_dialogs(Box::new(NoWindowDialogs));
    let setup = first_of(&ws, kmb_cam_commands::SETUP);
    ws.select(setup);
    ws.start_action(kmb_cam_commands::EXPORT_GCODE_AS);
    let m = ws.message().unwrap_or_default().to_string();
    assert!(m.contains("出せません") && m.contains("zenity"), "{m}");
}

#[test]
fn bodies_are_exported_one_file_each_with_their_names_and_hidden_ones_are_not() {
    // 2 つのボディの文書で順に確かめる:
    // - 隠したボディは書き出さず、全部隠すと理由を出す(元 hidden_bodies_are_not_exported)
    // - M55: ボディごとに分けて書き出す。名前はブラウザと同じ(付けた名前か「ボディN」)
    //   (元 bodies_are_exported_one_file_each_with_their_names)
    let d = temp_dir("export_each");
    let mut doc = kmb_samples::reference_document();
    // 最初の押し出しをもう 1 つ新しいボディとして足し、ボディを 2 つにする
    let mut second = doc
        .data()
        .features
        .iter()
        .find(|f| f.type_id.starts_with("solid.extrude"))
        .unwrap()
        .clone();
    second.id = doc.alloc_feature_id();
    second.name = "二枚目".into();
    doc.apply(kmb_core::Transaction::new(
        "足す",
        vec![kmb_core::Op::InsertFeature {
            index: None,
            entry: second.clone(),
        }],
    ))
    .unwrap();
    let mut ws = Workspace::new(doc, None, reg());
    assert_eq!(ws.visible_bodies().len(), 2);
    assert!(ws.rename_body(second.id, "ふた"));
    // 隠したボディだけなら書かない。見えていれば書く
    let bodies: Vec<FeatureId> = ws.visible_bodies().iter().map(|b| b.0).collect();
    let file = d.join("形.stl");
    for &b in &bodies {
        ws.set_hidden(b, true);
    }
    ws.run_action_with("io.export_stl", Some(file.clone()));
    assert!(!file.exists(), "隠したボディだけなら書かない");
    assert!(
        ws.message()
            .is_some_and(|m| m.contains("見えているボディがありません")),
        "{:?}",
        ws.message()
    );
    for &b in &bodies {
        ws.set_hidden(b, false);
    }
    ws.run_action_with("io.export_stl", Some(file.clone()));
    assert!(file.exists(), "見えていれば書く");
    assert_eq!(ws.visible_bodies().len(), 2);
    let file = d.join("部品.stl");
    ws.run_action_with("io.export_stl_each", Some(file.clone()));
    assert!(!file.exists(), "まとめたファイルは作らない");
    assert!(d.join("部品-ボディ1.stl").exists(), "{:?}", ws.message());
    assert!(d.join("部品-ふた.stl").exists(), "{:?}", ws.message());
    assert!(
        ws.message()
            .is_some_and(|m| m.contains("2 個書き出しました"))
    );
    // 隠したボディは書かない(番号は変えない)
    let first = ws.visible_bodies()[0].0;
    ws.set_hidden(first, true);
    let file = d.join("b.step");
    ws.run_action_with("io.export_step_each", Some(file));
    assert!(!d.join("b-ボディ1.step").exists());
    assert!(d.join("b-ふた.step").exists(), "{:?}", ws.message());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_pack_opens_in_a_new_unsaved_tab_and_a_broken_zip_leaves_no_tab() {
    let dir = temp_dir("pack-open");
    let path = dir.join("delivery.zip");
    let mut headless =
        kmb_session::Headless::with_document(kmb_bundle::modules(), sample_document(), None);
    let packed = headless
        .pack(kmb_session::PackOptions::default(), None)
        .unwrap();
    kmb_session::write_output(&path, &packed.contents).unwrap();
    let mut ws = Workspace::new(sample_document(), None, reg());
    let count = ws.tab_count();
    assert!(ws.open_in_tab(&path));
    ws.wait();
    assert_eq!(ws.tab_count(), count + 1);
    assert!(ws.path().is_none());
    assert!(!ws.is_modified());
    assert_eq!(ws.document().to_json(), headless.doc().to_json());
    let count = ws.tab_count();
    kmb_session::write_output(&dir.join("bad.zip"), b"bad").unwrap();
    assert!(!ws.open_in_tab(&dir.join("bad.zip")));
    assert_eq!(ws.tab_count(), count);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_file_menu_packages_the_checked_items() {
    let dir = temp_dir("pack-menu");
    let path = dir.join("delivery.zip");
    let ws = Workspace::new(sample_document(), None, reg()).with_dialogs(Box::new(FakeDialogs {
        open: None,
        save: Some(path.clone()),
        unsaved: Unsaved::Cancel,
    }));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    h.get_by_label("ファイル").click();
    h.run();
    h.get_by_label_contains("まとめて渡す…").click();
    h.run();
    h.get_by_label("G-codeを入れる").click();
    h.run();
    h.get_by_label("加工指示書を入れる").click();
    h.run();
    h.get_by_label("zipに書き出す").click();
    h.run();
    let packed = kmb_session::load_design(&path).unwrap();
    assert_eq!(packed.document.to_json(), h.state().document().to_json());
    assert!(h.state().message().is_some_and(|m| m.contains("(2)")));
    std::fs::remove_dir_all(dir).unwrap();
}

fn bulk_recovery_fixture(count: usize) -> (Workspace, std::path::PathBuf) {
    // 試験は並んで走るので、呼ぶたびに別の場所にする(同じ場所だと、ほかの試験の始めと終わりの
    // 片付けが写しを消してしまう)
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = temp_dir(&format!("bulk-recoveries-{n}"));
    let mut ws = Workspace::new(Document::new(), None, reg()).show_start();
    ws.win.layout.appearance.language = "ja".into();
    for i in 0..count {
        let file = dir.join(format!("copy-{i}.json"));
        std::fs::write(&file, "試験の写し").unwrap();
        ws.home.recoveries.push(kmb_session::Recovery {
            file,
            original: Some(dir.join(format!("部品{i}.json"))),
            saved_at: std::time::SystemTime::UNIX_EPOCH,
            base: None,
        });
    }
    (ws, dir)
}

fn bulk_recovery_tool(h: &mut Harness<'_, Workspace>, tool: &str, args: serde_json::Value) {
    let crate::live_ui::Answer::AfterScript(batch) =
        h.state_mut().live_request(tool, &args).unwrap()
    else {
        panic!("画面の台本で操作する");
    };
    let started = std::time::Instant::now();
    loop {
        h.step();
        if let Some(result) = h.state_mut().script_result(batch) {
            assert!(result.ok, "{}", result.report());
            break;
        }
        assert!(started.elapsed().as_secs() < 60, "復旧の操作が終わりません");
    }
}

#[test]
fn bulk_recovery_discard_confirms_then_removes_three_copies_through_ui_tools() {
    let (ws, dir) = bulk_recovery_fixture(3);
    let paths: Vec<_> = ws.home.recoveries.iter().map(|r| r.file.clone()).collect();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    h.get_by_label("全部捨てる");
    bulk_recovery_tool(
        &mut h,
        "ui_click",
        serde_json::json!({"target":"全部捨てる"}),
    );
    h.get_by_label("3 個の写しを捨てます。元に戻せません");
    assert!(paths.iter().all(|p| p.is_file()), "1回目は捨てない");
    bulk_recovery_tool(&mut h, "ui_key", serde_json::json!({"keys":"Escape"}));
    assert!(
        h.query_by_label("3 個の写しを捨てます。元に戻せません")
            .is_none()
    );
    assert!(paths.iter().all(|p| p.is_file()));
    for _ in 0..2 {
        bulk_recovery_tool(
            &mut h,
            "ui_click",
            serde_json::json!({"target":"全部捨てる"}),
        );
    }
    assert!(h.state().home.recoveries.is_empty());
    assert!(paths.iter().all(|p| !p.exists()));
    assert!(h.query_by_label("全部捨てる").is_none());
    assert!(!h.state().is_modified());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bulk_recovery_discard_keeps_an_undeletable_copy_and_its_reason() {
    let (mut ws, dir) = bulk_recovery_fixture(1);
    let file = ws.home.recoveries[0].file.clone();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let problem = ws.discard_recovery_at(0).unwrap_err();
    assert_eq!(problem.kind, kmb_core::ProblemKind::File);
    ws.discard_recovery(0);
    assert_eq!(ws.home.recoveries.len(), 1, "捨てられなかった写しは残す");
    assert!(file.is_dir());
    assert!(
        ws.message()
            .is_some_and(|message| message.contains("捨てられません"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bulk_recovery_discard_finishes_other_copies_and_keeps_failures_in_both_languages() {
    for (lang, discard, error) in [
        ("ja", "全部捨てる", "捨てられません"),
        ("en", "Discard all", "Could not discard"),
    ] {
        let (mut ws, dir) = bulk_recovery_fixture(3);
        ws.win.layout.appearance.language = lang.into();
        let files: Vec<_> = ws.home.recoveries.iter().map(|r| r.file.clone()).collect();
        std::fs::remove_file(&files[1]).unwrap();
        std::fs::create_dir(&files[1]).unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
        h.run();
        for _ in 0..2 {
            bulk_recovery_tool(&mut h, "ui_click", serde_json::json!({"target":discard}));
        }
        assert_eq!(h.state().home.recoveries.len(), 1);
        assert_eq!(h.state().home.recoveries[0].file, files[1]);
        assert!(files[1].is_dir());
        assert!(!files[0].exists() && !files[2].exists());
        assert!(
            h.state()
                .message()
                .is_some_and(|message| message.contains(error) && message.contains("部品1"))
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn bulk_recovery_discard_is_hidden_for_fewer_than_two_copies() {
    for count in [0, 1] {
        let (ws, dir) = bulk_recovery_fixture(count);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
        h.run();
        assert!(h.query_by_label("全部捨てる").is_none());
        assert_eq!(h.state().home.recoveries.len(), count);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn bulk_recovery_discard_reconfirms_when_the_copy_list_changes() {
    let (ws, dir) = bulk_recovery_fixture(3);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    bulk_recovery_tool(
        &mut h,
        "ui_click",
        serde_json::json!({"target":"全部捨てる"}),
    );
    // 確かめている間に別の自動保存の写しが到着した場合。
    let mut arrived = h.state().home.recoveries[0].clone();
    arrived.file = dir.join("arrived.json");
    std::fs::write(&arrived.file, "届いた写し").unwrap();
    h.state_mut().home.recoveries.push(arrived);
    h.run();
    assert!(h.state().home.discard_recoveries.is_none());
    bulk_recovery_tool(
        &mut h,
        "ui_click",
        serde_json::json!({"target":"全部捨てる"}),
    );
    h.get_by_label("4 個の写しを捨てます。元に戻せません");
    assert!(h.state().home.recoveries.iter().all(|r| r.file.is_file()));
    std::fs::remove_dir_all(dir).unwrap();
}

fn small_dxf(path: &std::path::Path) {
    std::fs::write(path, b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n0\nLINE\n8\n0\n10\n0\n20\n5\n11\n10\n21\n5\n0\nENDSEC\n0\nEOF\n").unwrap();
}

/// 確かめること: DXF は別の未保存タブとなり、1 回の取り消しとやり直しで空/読んだ形へ戻る。
#[test]
fn a_dxf_opens_in_a_new_unsaved_tab_with_one_undo_step() {
    let d = temp_dir("open-dxf");
    let file = d.join("外の 図.DXF");
    small_dxf(&file);
    let mut ws = Workspace::new(kmb_samples::reference_document(), None, reg()).with_dialogs(
        Box::new(FakeDialogs {
            open: None,
            save: Some(d.join("保存した設計")),
            unsaved: Unsaved::Cancel,
        }),
    );
    ws.add_param("extra", "1 mm");
    let original = ws.document().data().clone();
    let undo: Vec<String> = ws
        .document()
        .undo_labels()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let volumes: Vec<_> = ws
        .visible_bodies()
        .iter()
        .map(|(_, h)| ws.cur.work.kernel().volume(*h).unwrap())
        .collect();
    assert!(ws.open_in_tab(&file));
    assert_eq!((ws.tab_count(), ws.active_tab()), (2, 1));
    assert_eq!(ws.tab_titles()[1], ("外の 図".into(), true));
    assert!(ws.path().is_none());
    assert_eq!(ws.document().data().features.len(), 1);
    let sketch: kmb_sketch::Sketch =
        serde_json::from_value(ws.document().data().features[0].data.clone()).unwrap();
    assert_eq!(
        sketch
            .entities
            .iter()
            .filter(|e| matches!(e, kmb_sketch::Entity::Line { .. }))
            .count(),
        2
    );
    assert_eq!(ws.document().undo_labels().len(), 1);
    let imported = ws.document().data().clone();
    ws.undo();
    assert!(ws.document().data().features.is_empty());
    assert!(!ws.is_modified());
    ws.redo();
    assert_eq!(ws.document().data(), &imported);
    assert!(ws.is_modified());
    let source = std::fs::read(&file).unwrap();
    assert_eq!(ws.document_name(), "外の 図");
    ws.save();
    ws.wait_saving();
    let saved = d.join(format!("保存した設計.{}", kmb_core::DOCUMENT_EXTENSION));
    assert_eq!(ws.path(), Some(saved.as_path()));
    assert!(!ws.is_modified());
    assert_eq!(
        std::fs::read(&file).unwrap(),
        source,
        "元の DXF は保存先にしない"
    );
    assert_eq!(kmb_session::load(&saved).unwrap().data().features.len(), 1);
    ws.switch_tab(0);
    assert_eq!(ws.document().data(), &original);
    assert_eq!(ws.document().undo_labels(), undo);
    assert!(ws.is_modified());
    let now: Vec<_> = ws
        .visible_bodies()
        .iter()
        .map(|(_, h)| ws.cur.work.kernel().volume(*h).unwrap())
        .collect();
    assert_eq!(now, volumes);
    std::fs::remove_dir_all(&d).unwrap();
}

/// 確かめること: 読めない・空の DXF は、新しいタブも元の文書の形の破棄も起こさない。
#[test]
fn a_failed_dxf_open_preserves_the_document_tabs_history_and_shapes() {
    let d = temp_dir("bad-dxf");
    let mut ws = Workspace::new(kmb_samples::reference_document(), None, reg());
    ws.add_param("extra", "1 mm");
    ws.add_param("redo", "2 mm");
    ws.undo();
    let before = ws.document().data().clone();
    let undo: Vec<String> = ws
        .document()
        .undo_labels()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let redo: Vec<String> = ws
        .document()
        .redo_labels()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let tab_seq = ws.win.tab_seq;
    let bodies = ws.visible_bodies();
    let volumes: Vec<_> = bodies
        .iter()
        .map(|(_, h)| ws.cur.work.kernel().volume(*h).unwrap())
        .collect();
    for (name, bytes) in [
        ("壊れた.dxf", "壊れた図面"),
        ("空.dxf", "0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n"),
    ] {
        let path = d.join(name);
        std::fs::write(&path, bytes).unwrap();
        assert!(!ws.open_in_tab(&path));
        assert_eq!(
            (ws.tab_count(), ws.active_tab(), ws.win.tab_seq),
            (1, 0, tab_seq)
        );
        assert_eq!(ws.document().data(), &before);
        assert_eq!(ws.document().undo_labels(), undo);
        assert_eq!(ws.document().redo_labels(), redo);
        assert!(ws.is_modified());
        for ((_, h), volume) in bodies.iter().zip(&volumes) {
            assert_eq!(ws.cur.work.kernel().volume(*h).unwrap(), *volume);
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_dxf_is_opened_from_the_start_screen_as_an_unsaved_design() {
    let d = temp_dir("start-dxf");
    let file = d.join("輪郭.dxf");
    small_dxf(&file);
    let ws = Workspace::new(Document::new(), None, reg())
        .with_dialogs(Box::new(FakeDialogs {
            open: Some(file),
            save: None,
            unsaved: Unsaved::Cancel,
        }))
        .show_start();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000., 700.))
        // 最近のファイルを調べ終えた裏のスレッドが、開く途中にも 1 度だけ描き直しを頼む
        .with_max_steps(40)
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    h.get_by_label("開く…").click();
    h.run();
    assert!(!h.state().is_start_screen());
    assert_eq!(h.state().tab_count(), 1);
    assert_eq!(h.state().tab_titles(), [("輪郭".to_string(), true)]);
    assert!(h.state().path().is_none());
    assert_eq!(h.state().document().data().features.len(), 1);
    std::fs::remove_dir_all(&d).unwrap();
}
