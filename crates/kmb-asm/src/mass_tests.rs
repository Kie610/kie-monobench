//! 確かめること: 測れないボディがあっても、部品表と質量特性の表に残りの値が出て、数えなかった
//! ボディの名前と理由が一緒に出る。

use crate::{AsmCommands, BOM, BOM_CSV, MASS_PROPS};
use kmb_core::{
    Component, Context, Document, Extensions, FeatureEntry, FeatureId, FeatureResult,
    FeatureStatus, Kernel, KernelError, MassProps, Op, Outcome, RecomputeReport, Registry,
    ShapeHandle, Table, Transaction, Value,
};
use serde_json::json;
use std::sync::Arc;

/// 形の番号の辺の立方体。`broken` の形は体積を求められない。
struct Cubes {
    broken: Vec<u64>,
}
impl Kernel for Cubes {
    fn name(&self) -> &str {
        "cubes-test"
    }
    fn mass(&self, h: ShapeHandle) -> Result<MassProps, KernelError> {
        if self.broken.contains(&h.0) {
            return Err(KernelError::Failed("体積を積分できません".into()));
        }
        let a = 10.0 * h.0 as f64;
        Ok(MassProps {
            volume: a.powi(3),
            area: 6.0 * a * a,
            min: [0.0; 3],
            max: [a; 3],
            centroid: Some([a / 2.0; 3]),
            inertia: None,
        })
    }
}

/// 立体 1 と、立体 2・3 の入った部品「箱」に操作 `action` を行う。
fn run(broken: &[u64], action: &str) -> Outcome {
    let mut doc = Document::new();
    let mut report = RecomputeReport::default();
    for name in ["台", "側板", "底板"] {
        let id = doc.alloc_feature_id();
        doc.apply(Transaction::new(
            "形",
            vec![Op::InsertFeature {
                index: None,
                entry: FeatureEntry {
                    id,
                    type_id: "test.cube@1".into(),
                    name: name.into(),
                    data: json!({}),
                    suppressed: false,
                    pin_bodies: false,
                },
            }],
        ))
        .unwrap();
        report.features.push(FeatureResult {
            id,
            name: name.into(),
            status: FeatureStatus::Ok {
                outputs: [("body".into(), Value::Shape(ShapeHandle(id.0)))].into(),
                reused: false,
            },
        });
    }
    let id = doc.alloc_group_id();
    doc.apply(Transaction::new(
        "部品",
        vec![Op::SetComponents {
            components: vec![Component {
                id,
                name: "箱".into(),
                parent: None,
                bodies: vec![FeatureId(2), FeatureId(3)],
            }],
        }],
    ))
    .unwrap();
    let kernel: Arc<dyn Kernel> = Arc::new(Cubes {
        broken: broken.to_vec(),
    });
    let reg = Registry::new();
    let cx = Context::new(doc.data(), &report, &reg, &kernel);
    Extensions(vec![Arc::new(AsmCommands)])
        .run(action, &cx)
        .unwrap()
}

fn table(broken: &[u64], action: &str) -> Table {
    match run(broken, action) {
        Outcome::Table { table, .. } => table,
        _ => panic!("表"),
    }
}

/// 行の名前と、列 `column` の値。
fn values(t: &Table, column: &str) -> Vec<(String, String)> {
    let at = |id: &str| t.columns.iter().position(|c| c.id == id).unwrap();
    t.rows
        .iter()
        .map(|r| (r[at("name")].clone(), r[at(column)].clone()))
        .collect()
}

#[test]
fn tables_keep_the_measured_bodies_and_name_the_uncounted_one() {
    for action in [BOM, MASS_PROPS] {
        let whole = table(&[], action);
        assert!(!whole.note.contains("数えなかった"), "{}", whole.note);
        // 部品の中の 1 つ(側板)が測れない: 部品の行は残りの底板だけの質量で出す
        let t = table(&[2], action);
        assert!(
            t.note.contains("数えなかったボディ 1 個") && t.note.contains("体積を積分できません"),
            "{}",
            t.note
        );
        let mass = values(&t, "mass");
        assert_eq!(mass.len(), whole.rows.len(), "{mass:?}");
        assert!(
            mass.iter()
                .any(|(n, g)| n == "箱" && (g.parse::<f64>().unwrap() - 27.0 * 7.85).abs() < 0.1),
            "{mass:?}"
        );
        // 部品に入っていないボディが測れない: 残りの部品の行はそのまま
        let t = table(&[1], action);
        assert!(t.note.contains("数えなかったボディ 1 個"), "{}", t.note);
        let of_box = |t: &Table| values(t, "mass").into_iter().find(|(n, _)| n == "箱");
        assert!(of_box(&t).is_some());
        assert_eq!(of_box(&t), of_box(&whole));
        // 1 つも測れない: 行が無い理由が分かる
        let t = table(&[1, 2, 3], action);
        assert!(t.rows.is_empty());
        assert!(t.note.contains("数えなかったボディ 3 個"), "{}", t.note);
        assert_eq!(t.empty, "測れるボディがありません");
    }
}

#[test]
fn the_parts_list_file_warns_about_uncounted_bodies() {
    let info = |broken: &[u64]| match run(broken, BOM_CSV) {
        Outcome::File { info, .. } => info,
        _ => panic!("ファイル"),
    };
    let warnings = |v: &serde_json::Value| kmb_core::warnings_from_info_with(v, |_| None);
    assert!(warnings(&info(&[])).is_empty());
    let got = warnings(&info(&[2]));
    assert!(
        got.len() == 1 && got[0].contains("数えなかったボディ 1 個"),
        "{got:?}"
    );
}
