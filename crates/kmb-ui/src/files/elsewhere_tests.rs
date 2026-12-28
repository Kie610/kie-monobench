//! 確かめること: 動いている画面への口(開く頼み)と、ほかで書き換えられたファイルの知らせ。

use crate::tests::{reg, temp_dir};
use crate::*;
use kmb_samples::sample_document;

/// 2 つ目の起動が渡す開く頼みは、AI の接続を入れていなくても画面に届き、文書が新しいタブで開く。
/// 開いている文書を頼まれたら、そのタブへ切り替えるだけ。
#[test]
fn a_file_passed_by_a_second_start_opens_in_a_tab() {
    let d = temp_dir("pass-open");
    let data = d.join("data");
    let file = d.join(format!("板.{}", kmb_core::DOCUMENT_EXTENSION));
    kmb_session::save(&file, &sample_document()).unwrap();
    let mut ws = Workspace::new(sample_document(), None, reg()).with_data_dir(data.clone());
    ws.live_tick();
    assert_eq!(ws.live_state(), LiveState::Off, "AI の口は立てない");
    let pass = |ws: &mut Workspace| {
        let (dd, f) = (data.clone(), file.clone());
        let h = std::thread::spawn(move || kmb_session::live::pass_open(&dd, &f));
        while !h.is_finished() {
            ws.live_tick();
            ws.wait();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        h.join().unwrap()
    };
    let v = pass(&mut ws).unwrap();
    assert_eq!(v["opened"], serde_json::json!(file.display().to_string()));
    ws.wait();
    assert_eq!(ws.tab_count(), 2);
    assert_eq!(ws.path(), Some(file.as_path()));
    ws.switch_tab(0);
    pass(&mut ws).unwrap();
    assert_eq!(ws.tab_count(), 2, "開いている文書は 2 度開かない");
    assert_eq!(ws.path(), Some(file.as_path()));
    drop(ws);
    assert!(!kmb_session::live::open_ticket_path(&data).exists());
    std::fs::remove_dir_all(&d).ok();
}

/// 画面で開いている文書を CLI・AI がファイルごと書き換えたら、画面の保存は上書きせずに札を出す。
/// 「読み直す」でほかの中身になり、「このまま保存」で画面の中身になる。
#[test]
fn saving_over_a_file_changed_elsewhere_asks_first() {
    let d = temp_dir("elsewhere");
    let file = d.join(format!("板.{}", kmb_core::DOCUMENT_EXTENSION));
    kmb_session::save(&file, &sample_document()).unwrap();
    let mut ws = Workspace::new(kmb_session::load(&file).unwrap(), Some(file.clone()), reg());
    ws.wait();
    assert!(!ws.cur.elsewhere);
    // ほか(CLI)が同じファイルを開いてパラメータを足し、保存する
    let theirs = || {
        let mut cli = kmb_session::Headless::open(kmb_bundle::modules(), &file).unwrap();
        let name = format!("cli{}", cli.doc().data().params.len());
        cli.add_param(&name, "3 mm").unwrap();
        cli.save(None).unwrap();
        name
    };
    let name = theirs();
    let written = std::fs::read_to_string(&file).unwrap();
    // 窓へ戻った・タブを替えた時に気づく
    ws.check_elsewhere();
    assert!(ws.cur.elsewhere);
    ws.cur.elsewhere = false;
    // 保存しても上書きしない
    ws.save();
    ws.wait_saving();
    assert!(ws.cur.elsewhere, "札を出す");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    // 読み直すと、ほかで足したパラメータが見える
    ws.reload_from_disk();
    ws.wait();
    assert!(!ws.cur.elsewhere);
    assert!(
        ws.cur
            .work
            .doc()
            .data()
            .params
            .iter()
            .any(|p| p.name == name)
    );
    // もう一度書き換えられ、今度は「このまま保存」
    let again = theirs();
    ws.check_elsewhere();
    assert!(ws.cur.elsewhere);
    ws.save_over_elsewhere();
    ws.wait_saving();
    assert!(!ws.cur.elsewhere);
    let doc = kmb_session::load(&file).unwrap();
    assert!(
        !doc.data().params.iter().any(|p| p.name == again),
        "画面の中身で上書きした"
    );
    // 自分で保存した後は知らせない
    ws.check_elsewhere();
    assert!(!ws.cur.elsewhere);
    std::fs::remove_dir_all(&d).ok();
}

/// 落ちた後に開始画面で自動保存の写しから戻した文書は、写しの後でほか(CLI・AI)が同じファイルへ
/// 保存していたら、保存しても古い写しで上書きせずに札を出す。
#[test]
fn saving_a_recovered_copy_over_a_newer_save_asks_first() {
    let d = temp_dir("elsewhere-recover");
    let file = d.join(format!("板.{}", kmb_core::DOCUMENT_EXTENSION));
    let data = d.join("data");
    let mut screen = kmb_session::Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    screen.save(Some(&file)).unwrap();
    screen.add_param("h", "3 mm").unwrap();
    kmb_session::Autosave::new(&data)
        .write(
            screen.doc(),
            screen.path(),
            screen.disk_stamp(),
            std::time::SystemTime::now(),
        )
        .unwrap();
    // 落ちている間に CLI が保存する
    let mut cli = kmb_session::Headless::open(kmb_bundle::modules(), &file).unwrap();
    cli.add_param("t", "1 mm").unwrap();
    cli.save(None).unwrap();
    let written = std::fs::read_to_string(&file).unwrap();

    let mut ws = Workspace::new(Document::new(), None, reg());
    ws.home.recoveries = kmb_session::recoveries(&data);
    ws.recover(0);
    ws.wait();
    ws.save();
    ws.wait_saving();
    assert!(ws.cur.elsewhere, "札を出す");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    std::fs::remove_dir_all(&d).ok();
}

/// 確かめること: 画面の保存を裏で書いている間に、ほか(CLI・AI)が同じファイルを保存したら、上書きせずに
/// 札を出す。保存していない印は残り、「このまま保存」で画面の中身になる。
#[test]
fn a_file_changed_while_the_screen_is_saving_asks_first() {
    let d = temp_dir("elsewhere-meanwhile");
    let file = d.join(format!("板.{}", kmb_core::DOCUMENT_EXTENSION));
    kmb_session::save(&file, &sample_document()).unwrap();
    let mut ws = Workspace::new(kmb_session::load(&file).unwrap(), Some(file.clone()), reg());
    ws.wait();
    ws.add_param("extra", "1 mm");
    // 画面の保存を、書く中身を作った所で止める
    let job = ws.cur.work.begin_save(None, None, "", false).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    ws.cur.saving = Some(crate::doc_state::Saving {
        done: rx,
        data: ws.cur.work.doc().data().clone(),
        asked: file.clone(),
    });
    let mut cli = kmb_session::Headless::open(kmb_bundle::modules(), &file).unwrap();
    cli.add_param("cli", "3 mm").unwrap();
    cli.save(None).unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    tx.send(job.write()).unwrap();
    ws.wait_saving();
    assert!(
        std::fs::read_to_string(&file).unwrap() == written,
        "上書きしない"
    );
    assert!(ws.cur.elsewhere, "札を出す");
    assert!(ws.is_modified(), "保存していない印は残る");
    // 窓へ戻っても札は残り、「このまま保存」で書ける
    ws.check_elsewhere();
    assert!(ws.cur.elsewhere);
    ws.save_over_elsewhere();
    ws.wait_saving();
    assert!(!ws.cur.elsewhere);
    assert!(!ws.is_modified());
    let doc = kmb_session::load(&file).unwrap();
    assert!(doc.data().params.iter().any(|p| p.name == "extra"));
    std::fs::remove_dir_all(&d).ok();
}

/// 確かめること: 前の版に戻す時も、ほかで書き換えられていれば戻さずに札を出し、今の文書を残す。
#[test]
fn restoring_a_version_over_a_file_changed_elsewhere_asks_first() {
    let d = temp_dir("elsewhere-restore");
    let file = d.join(format!("板.{}", kmb_core::DOCUMENT_EXTENSION));
    kmb_session::save(&file, &Document::new()).unwrap();
    let mut ws = Workspace::new(kmb_session::load(&file).unwrap(), Some(file.clone()), reg());
    ws.wait();
    ws.add_param("extra", "1 mm");
    ws.save();
    ws.wait_saving();
    // 版の履歴を残さないほかのソフトが書き換える
    let written = std::fs::read_to_string(&file).unwrap() + "\n";
    std::fs::write(&file, &written).unwrap();
    let first = ws.versions().last().unwrap().id.clone();
    assert!(!ws.restore_version(&first));
    assert!(ws.cur.elsewhere, "札を出す");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    assert_eq!(ws.document().data().params.len(), 1, "今の文書を残す");
    std::fs::remove_dir_all(&d).ok();
}
