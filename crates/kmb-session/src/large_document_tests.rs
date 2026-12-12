//! 大きな文書でも、保存・版の履歴・自動保存の写し・取り消しの記録を大きさで丸ごと落とさないかを
//! 確かめる。計算の控えはファイルに書かない(形は開いた後に再計算で作る)ので、控えを間引く所は
//! 無い。ここでは、上限のありがちな大きさ(16 MiB)を超える文書で、残すべき物が全部
//! 残ることを見る。
use super::*;
use kmb_core::{Op, Param, Transaction};

/// 知らない上の階の項目(書き戻す区画)に入れる大きな中身の長さ。
const BIG: usize = 17 * 1024 * 1024;
/// 寸法を足す変更の数と、1 回で足す寸法の数。
const STEPS: usize = 40;
const PER_STEP: usize = 50;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kmb-session-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 大きな区画を持ち、寸法を `STEPS` 回に分けて足した文書。
fn large_document() -> Document {
    let mut raw: serde_json::Value = serde_json::from_str(&Document::new().to_json()).unwrap();
    raw["large_section"] = serde_json::Value::String("x".repeat(BIG));
    let mut doc = Document::from_json(&raw.to_string()).unwrap();
    for step in 0..STEPS {
        let ops = (0..PER_STEP)
            .map(|i| Op::AddParam {
                index: None,
                param: Param::new(
                    doc.alloc_param_id(),
                    format!("p{step}_{i}"),
                    format!("{} mm", step * PER_STEP + i),
                ),
            })
            .collect();
        doc.apply(Transaction::new(format!("足す {step}"), ops))
            .unwrap();
    }
    doc
}

#[test]
fn a_large_document_keeps_its_versions_recovery_copy_and_undo_records_whole() {
    let d = temp("large");
    let path = d.join("大きな部品.json");
    let mut doc = large_document();
    let json = doc.to_json();
    assert!(
        json.len() > BIG,
        "上限のありがちな大きさを超える文書で確かめる"
    );

    // 保存して開き直すと、大きな区画も寸法も全部残る
    save(&path, &doc).unwrap();
    assert_eq!(load(&path).unwrap().to_json(), json);

    // 版の履歴に丸ごと残り、次の版を残しても前の版は丸ごと読める
    let first = history::list(&path);
    assert_eq!(first.len(), 1, "大きな文書でも版を残す");
    let id = doc.alloc_param_id();
    doc.apply(Transaction::new(
        "もう 1 つ",
        vec![Op::AddParam {
            index: None,
            param: Param::new(id, "last", "1 mm"),
        }],
    ))
    .unwrap();
    save(&path, &doc).unwrap();
    assert_eq!(history::list(&path).len(), 2);
    assert_eq!(history::read(&path, &first[0].id).unwrap().to_json(), json);

    // 自動保存の写しにも丸ごと残り、復旧できる
    let mut auto = Autosave::new(&d);
    auto.write(&doc, Some(&path), None, SystemTime::now())
        .unwrap();
    let rs = recoveries(&d);
    assert_eq!(rs.len(), 1, "大きな写しも復旧の一覧に出る");
    assert_eq!(restore(&rs[0]).unwrap().to_json(), doc.to_json());

    // 取り消しの記録は大きさで捨てず、全部取り消して全部やり直せる
    assert_eq!(doc.undo_depth(), STEPS + 1);
    while doc.undo() {}
    assert!(doc.data().params.is_empty(), "全部の変更を取り消せる");
    while doc.redo() {}
    assert_eq!(doc.data().params.len(), STEPS * PER_STEP + 1);
    std::fs::remove_dir_all(&d).ok();
}
