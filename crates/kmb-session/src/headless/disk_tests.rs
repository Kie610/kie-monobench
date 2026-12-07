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
