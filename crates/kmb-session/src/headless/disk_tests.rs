//! 確かめること: 同じファイルを 2 か所(画面と CLI・AI など)で開き、片方が保存した後でもう片方が
//! 保存すると、黙って上書きせずに断る。上書きを選べば書け、読み直せば知らせは消える。

use super::*;

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("kmb-disk-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn saving_over_a_file_changed_elsewhere_is_refused_until_chosen() {
    let d = temp("two");
    let file = d.join("部品.kmb");
    let mut screen = Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    screen.save(Some(&file)).unwrap();
    assert!(!screen.changed_elsewhere());

    // ほか(CLI・AI)が同じファイルを開いて書き換える
    let mut cli = Headless::open(kmb_bundle::modules(), &file).unwrap();
    cli.add_param("h", "5 mm").unwrap();
    cli.save(None).unwrap();
    let theirs = std::fs::read_to_string(&file).unwrap();
    assert!(screen.changed_elsewhere());

    // 画面で保存しても上書きしない(ほかの変更が残る)
    let e = screen.save(None).unwrap_err();
    assert!(e.contains("ほかで書き換えられています"), "{e}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    // 別の名前へは保存できる
    let other = d.join("写し.kmb");
    screen.save(Some(&other)).unwrap();
    assert_eq!(screen.path(), Some(other.as_path()));
    screen.set_path(Some(file.clone()));

    // 上書きを選べば書ける。書いた後は知らせない
    std::fs::write(&file, &theirs).unwrap();
    let mut screen2 = Headless::new(kmb_bundle::modules());
    screen2.set_path(Some(file.clone()));
    cli.add_param("t", "1 mm").unwrap();
    cli.save_to(None, None, "", true).unwrap();
    assert!(screen2.changed_elsewhere());
    screen2.save_to(None, None, "", true).unwrap();
    assert!(!screen2.changed_elsewhere());

    // 読み直すと知らせは消える
    cli.add_param("u", "2 mm").unwrap();
    cli.save_to(None, None, "", true).unwrap();
    assert!(screen2.changed_elsewhere());
    let again = load_design(&file).unwrap();
    screen2.replace(again.document, again.path);
    assert!(!screen2.changed_elsewhere());
    assert!(screen2.doc().data().params.iter().any(|p| p.name == "u"));
    let _ = std::fs::remove_dir_all(&d);
}

/// 確かめること: 落ちた後に自動保存の写しから戻して保存する時、写しを取った後でほか(別の画面・
/// CLI・AI)が同じファイルへ保存していたら、黙って古い写しで上書きせずに断る。上書きを選べば書ける。
/// 写しを取った後に誰も書いていなければ、そのまま保存できる。
#[test]
fn saving_a_recovered_copy_over_a_newer_save_is_refused_until_chosen() {
    let d = temp("recover");
    let file = d.join("部品.kmb");
    let data = d.join("data");
    let mut screen = Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    screen.save(Some(&file)).unwrap();
    // 保存した後に直して、自動保存の写しを取る(この後で落ちる)
    screen.add_param("h", "3 mm").unwrap();
    let mut auto = crate::Autosave::new(&data);
    auto.write(
        screen.doc(),
        screen.path(),
        screen.disk_stamp(),
        std::time::SystemTime::now(),
    )
    .unwrap();
    drop(screen);

    // 落ちている間に、ほか(CLI・AI)が同じファイルへ新しい中身を保存する
    let mut cli = Headless::open(kmb_bundle::modules(), &file).unwrap();
    cli.add_param("t", "1 mm").unwrap();
    cli.save(None).unwrap();
    let theirs = std::fs::read_to_string(&file).unwrap();

    // 起動し直して写しから戻す
    let r = crate::recoveries(&data).remove(0);
    let mut back = Headless::new(kmb_bundle::modules());
    back.replace(crate::restore(&r).unwrap(), r.original.clone());
    back.recovered_from(&r);
    assert!(back.changed_elsewhere(), "写しより新しい保存に気付く");
    let e = back.save(None).unwrap_err();
    assert!(e.contains("ほかで書き換えられています"), "{e}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    // 上書きを選べば書ける
    back.save_to(None, None, "", true).unwrap();
    assert!(!back.changed_elsewhere());
    assert!(back.doc().data().params.iter().any(|p| p.name == "h"));

    // 写しの後で誰も書いていなければ、戻してそのまま保存できる
    back.add_param("u", "2 mm").unwrap();
    auto.write(
        back.doc(),
        back.path(),
        back.disk_stamp(),
        std::time::SystemTime::now(),
    )
    .unwrap();
    let r = crate::recoveries(&data).remove(0);
    let mut again = Headless::new(kmb_bundle::modules());
    again.replace(crate::restore(&r).unwrap(), r.original.clone());
    again.recovered_from(&r);
    assert!(!again.changed_elsewhere());
    again.save(None).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// 確かめること: 保存の前半(`begin_save`)はファイルに触らず、書く所(`SaveJob::write`)は文書を
/// 持たずに別の糸で書ける。書いている間に文書を直しても、書くのは前半の時の中身で、後半
/// (`finish_save`)の後は自分の書き込みをほかの書き換えと見違えない。書けなかった時は理由を返す。
#[test]
fn a_save_is_written_on_another_thread_from_what_it_was_when_begun() {
    let d = temp("job");
    let file = d.join("部品.kmb");
    let mut doc = Headless::new(kmb_bundle::modules());
    doc.add_param("w", "10 mm").unwrap();
    let job = doc.begin_save(Some(&file), None, "裏で", false).unwrap();
    assert!(!file.exists(), "前半ではファイルに書かない");
    let writer = std::thread::spawn(move || job.write());
    // 書いている間も文書を直せる
    doc.add_param("h", "5 mm").unwrap();
    let done = writer.join().unwrap();
    assert!(done.error().is_none());
    assert_eq!(doc.finish_save(done).unwrap(), file);
    assert_eq!(doc.path(), Some(file.as_path()));
    assert!(
        !doc.changed_elsewhere(),
        "自分の書き込みはほかの書き換えではない"
    );
    let saved = crate::load(&file).unwrap();
    let names: Vec<_> = saved.data().params.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, ["w"], "書くのは保存を始めた時の中身");
    assert_eq!(crate::history::list(&file)[0].note, "裏で");
    // 書けない場所(フォルダの名前のファイル)は理由を返し、保存先を変えない
    let bad = d.join(format!("フォルダ.{}", kmb_core::DOCUMENT_EXTENSION));
    std::fs::create_dir_all(bad.join("x")).unwrap();
    let done = doc.begin_save(Some(&bad), None, "", false).unwrap().write();
    assert!(done.error().is_some());
    assert!(doc.finish_save(done).is_err());
    assert_eq!(doc.path(), Some(file.as_path()));
    std::fs::remove_dir_all(&d).ok();
}

/// `to` を今の作業フォルダからの相対の道筋で書く(作業フォルダは変えない。並べて流す試験が困る)。
/// ドライブが違うなど相対で書けない時は `None`。
fn relative_from_here(to: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let here = std::env::current_dir().ok()?.canonicalize().ok()?;
    let to = to.canonicalize().ok()?;
    let a: Vec<_> = here.components().collect();
    let b: Vec<_> = to.components().collect();
    if a.first() != b.first() {
        return None;
    }
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut rel = std::path::PathBuf::new();
    for c in &a[common..] {
        if matches!(c, Component::Normal(_)) {
            rel.push("..");
        }
    }
    for c in &b[common..] {
        rel.push(c);
    }
    Some(rel)
}

/// 確かめること: 開いている文書と同じファイルを、別の書き方の道筋(`..` を挟む・相対・Windows では
/// 大文字と小文字の違う名前)で保存先に選んでも、ほかで書き換えられていれば黙って上書きせずに断る。
/// 別のファイルへは今までどおり保存できる。
#[test]
fn saving_to_the_same_file_spelled_differently_is_refused() {
    let d = temp("spelled");
    std::fs::create_dir_all(d.join("sub")).unwrap();
    let file = d.join("Part.kmb");
    let mut screen = Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    screen.save(Some(&file)).unwrap();

    let mut cli = Headless::open(kmb_bundle::modules(), &file).unwrap();
    cli.add_param("h", "5 mm").unwrap();
    cli.save(None).unwrap();
    let theirs = std::fs::read_to_string(&file).unwrap();
    assert!(screen.changed_elsewhere());

    let mut spellings = vec![d.join("sub").join("..").join("Part.kmb")];
    if let Some(rel) = relative_from_here(&file) {
        spellings.push(rel);
    }
    if cfg!(windows) {
        spellings.push(d.join("PART.KMB"));
        spellings.push(d.join("part.kmb"));
    }
    for other in &spellings {
        let e = screen
            .save(Some(other))
            .expect_err(&format!("{} は同じファイル", other.display()));
        assert!(e.contains("ほかで書き換えられています"), "{e}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    }
    // 別のファイルへは保存できる
    screen.save(Some(&d.join("sub").join("Part.kmb"))).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// 確かめること: 自動保存の写しから戻した文書の保存先が、写しの元と同じファイルを別の書き方で
/// 指していても、写しを取った時の控えと比べる(写しの後でほかが保存した中身に気付く)。
#[test]
fn a_recovered_copy_compares_the_same_file_spelled_differently() {
    let d = temp("recover-spelled");
    std::fs::create_dir_all(d.join("sub")).unwrap();
    let file = d.join("Part.kmb");
    let data = d.join("data");
    let mut screen = Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    screen.save(Some(&file)).unwrap();
    screen.add_param("h", "3 mm").unwrap();
    let mut auto = crate::Autosave::new(&data);
    auto.write(
        screen.doc(),
        screen.path(),
        screen.disk_stamp(),
        std::time::SystemTime::now(),
    )
    .unwrap();
    drop(screen);

    let mut cli = Headless::open(kmb_bundle::modules(), &file).unwrap();
    cli.add_param("t", "1 mm").unwrap();
    cli.save(None).unwrap();

    let r = crate::recoveries(&data).remove(0);
    let dotted = d.join("sub").join("..").join("Part.kmb");
    let mut back = Headless::new(kmb_bundle::modules());
    back.replace(crate::restore(&r).unwrap(), Some(dotted));
    back.recovered_from(&r);
    assert!(back.changed_elsewhere(), "写しより新しい保存に気付く");
    let _ = std::fs::remove_dir_all(&d);
}

/// 確かめること: 保存を始めた後、書き終える前にほか(別の窓・CLI・AI)が同じファイルを保存したら、
/// 置き換えずに断る。ほかの中身も `.bak` もそのままで、一時ファイルを残さず、次の保存もまた断る。
/// 上書きを選んだ保存は、途中で書き換えられても書く。
#[test]
fn a_file_changed_while_the_save_is_being_written_is_not_replaced() {
    let d = temp("meanwhile");
    let file = d.join("部品.kmb");
    let mut screen = Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    screen.save(Some(&file)).unwrap();
    let mut cli = Headless::open(kmb_bundle::modules(), &file).unwrap();

    screen.add_param("h", "3 mm").unwrap();
    let job = screen.begin_save(None, None, "", false).unwrap();
    cli.add_param("t", "1 mm").unwrap();
    cli.save(None).unwrap();
    let theirs = std::fs::read_to_string(&file).unwrap();
    let bak = std::fs::read_to_string(crate::backup_path(&file)).unwrap();

    let done = job.write();
    let noticed = done.changed_elsewhere();
    let e = screen.finish_save(done).unwrap_err();
    assert!(noticed);
    assert!(e.contains("ほかで書き換えられています"), "{e}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    assert_eq!(
        std::fs::read_to_string(crate::backup_path(&file)).unwrap(),
        bak
    );
    let left: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(screen.unsaved(), "保存していない印は残る");
    assert!(screen.save(None).is_err(), "選ぶまでは断り続ける");

    // 上書きを選んだ保存は、途中で書き換えられても書く
    let job = screen.begin_save(None, None, "", true).unwrap();
    cli.add_param("u", "2 mm").unwrap();
    cli.save(None).unwrap();
    screen.finish_save(job.write()).unwrap();
    let names = |f: &std::path::Path| -> Vec<String> {
        let doc = crate::load(f).unwrap();
        doc.data().params.iter().map(|p| p.name.clone()).collect()
    };
    assert_eq!(names(&file), ["w", "h"]);
    // ほかで変わっていなければ、そのまま保存できる
    screen.add_param("x", "4 mm").unwrap();
    screen.save(None).unwrap();
    assert_eq!(names(&file), ["w", "h", "x"]);
    let _ = std::fs::remove_dir_all(&d);
}

/// 確かめること: 初めての保存と別名の保存で、保存を始めた時に無かったファイルを書き終える前に
/// ほかが作ったら、置き換えずに断る。名前を決めてから(`set_path`)現れた時は、始めの確かめで断る。
/// 別名の先が在る時も、始めた後で中身が変われば断る。
#[test]
fn a_file_that_appears_while_the_save_is_being_written_is_not_replaced() {
    let d = temp("appears");
    let mut screen = Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    let other = kmb_core::Document::new();

    // 保存先を渡す保存(CLI・AI の別名)
    let file = d.join("別名.kmb");
    let job = screen.begin_save(Some(&file), None, "", false).unwrap();
    crate::save(&file, &other).unwrap();
    let theirs = std::fs::read_to_string(&file).unwrap();
    assert!(screen.finish_save(job.write()).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    assert_eq!(screen.path(), None, "断ったら保存先は変えない");

    // 名前を決めてから保存する(画面の名前を付けて保存)
    let file = d.join("初めて.kmb");
    screen.set_path(Some(file.clone()));
    let job = screen.begin_save(None, None, "", false).unwrap();
    crate::save(&file, &other).unwrap();
    assert!(screen.finish_save(job.write()).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    assert!(screen.changed_elsewhere(), "次の保存の前にも気付く");
    assert!(screen.save(None).is_err());
    screen.save_to(None, None, "", true).unwrap();
    assert!(!screen.changed_elsewhere());

    // 在るファイルへの別名
    let file = d.join("別名.kmb");
    let job = screen.begin_save(Some(&file), None, "", false).unwrap();
    let mut cli = Headless::open(kmb_bundle::modules(), &file).unwrap();
    cli.add_param("t", "1 mm").unwrap();
    cli.save(None).unwrap();
    let theirs = std::fs::read_to_string(&file).unwrap();
    assert!(screen.finish_save(job.write()).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    // 始めた後で変わらなければ保存できる
    screen.save(Some(&file)).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// 確かめること: 前の版に戻す時も、ほかで書き換えられていれば戻さず断り、今の文書を残す。
/// 読み直せば戻せる。
#[test]
fn restoring_a_version_over_a_file_changed_elsewhere_is_refused() {
    let d = temp("restore");
    let file = d.join("部品.kmb");
    let mut screen = Headless::new(kmb_bundle::modules());
    screen.add_param("w", "10 mm").unwrap();
    screen.save(Some(&file)).unwrap();
    screen.add_param("h", "3 mm").unwrap();
    screen.save(None).unwrap();
    // 版の履歴を残さないほかのソフトが書き換える
    let theirs = std::fs::read_to_string(&file).unwrap() + "\n";
    std::fs::write(&file, &theirs).unwrap();

    let e = screen.restore_version("1").unwrap_err();
    assert!(e.contains("ほかで書き換えられています"), "{e}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    assert_eq!(screen.doc().data().params.len(), 2, "今の文書を残す");

    let again = load_design(&file).unwrap();
    screen.replace(again.document, again.path);
    screen.restore_version("1").unwrap();
    assert_eq!(crate::load(&file).unwrap().data().params.len(), 1);
    assert!(!screen.changed_elsewhere());
    assert!(!screen.unsaved());
    let _ = std::fs::remove_dir_all(&d);
}
