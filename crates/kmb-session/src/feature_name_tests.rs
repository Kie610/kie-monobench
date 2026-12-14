//! 確かめること: 機能の名前が重ならない。前の物を消した後に足しても「作業平面2」を 2 つ並べず、
//! 名前の変更と名前を指定した追加は、別の機能と同じ名前を断る。既に同じ名前が並ぶ文書でも、
//! 参照は機能の番号で結ぶので別の機能を指さない。
use super::*;
use serde_json::json;

const PLANE: &str = "test.plane@1";

struct Nothing;
impl kmb_core::Feature for Nothing {
    fn inputs(&self) -> Result<Vec<kmb_core::InputRef>, kmb_core::EvalError> {
        Ok(vec![])
    }
    fn evaluate(
        &self,
        _: &mut kmb_core::EvalCtx<'_>,
    ) -> Result<kmb_core::Outputs, kmb_core::EvalError> {
        Ok(Default::default())
    }
}

fn planes() -> Headless {
    let module = kmb_core::Module::new("test", |r| {
        r.register_described(
            kmb_core::Descriptor::new(PLANE, kmb_core::category::SOLID, "作業平面"),
            |_| Ok(Box::new(Nothing)),
        );
    });
    Headless::new(kmb_core::Modules::assemble(
        vec![module],
        std::sync::Arc::new(kmb_core::NullKernel),
    ))
}

fn names(h: &Headless) -> Vec<String> {
    h.doc()
        .data()
        .features
        .iter()
        .map(|f| f.name.clone())
        .collect()
}

#[test]
fn a_feature_added_after_a_delete_does_not_reuse_a_name() {
    let mut h = planes();
    let a = h.add_feature(PLANE, None, json!({})).unwrap();
    h.add_feature(PLANE, None, json!({})).unwrap();
    assert_eq!(names(&h), ["作業平面1", "作業平面2"]);
    let (tx, _) = h.remove_with_users_tx(&[a]);
    h.apply(tx).unwrap();
    // 数え方(種類の数 + 1)だけなら「作業平面2」がもう 1 つできる
    h.add_feature(PLANE, None, json!({})).unwrap();
    assert_eq!(names(&h), ["作業平面2", "作業平面3"]);
    // 操作の結果(Edit::Insert)で足す時も、数え方の名前が重なれば数を増やす
    h.apply_edits(
        "足す",
        vec![
            kmb_core::Edit::Insert {
                type_id: PLANE.into(),
                name: "作業平面3".into(),
                data: json!({}),
            },
            kmb_core::Edit::Insert {
                type_id: PLANE.into(),
                name: "作業平面3".into(),
                data: json!({}),
            },
        ],
    )
    .unwrap();
    assert_eq!(
        names(&h),
        ["作業平面2", "作業平面3", "作業平面4", "作業平面5"]
    );
}

#[test]
fn renaming_or_adding_with_a_taken_name_is_refused() {
    let mut h = planes();
    let a = h.add_feature(PLANE, None, json!({})).unwrap();
    let b = h.add_feature(PLANE, None, json!({})).unwrap();
    let before = h.doc().to_json();
    let e = crate::edit::rename_feature(h.doc().data(), b, "作業平面1").unwrap_err();
    assert!(e.contains("作業平面1"), "{e}");
    let e = h
        .add_feature(PLANE, Some("作業平面2"), json!({}))
        .unwrap_err();
    assert!(e.contains("作業平面2"), "{e}");
    assert_eq!(h.doc().to_json(), before);
    // 自分の今の名前や空いている名前には変えられる
    assert!(crate::edit::rename_feature(h.doc().data(), a, "作業平面1").is_ok());
    let tx = crate::edit::rename_feature(h.doc().data(), a, "基準").unwrap();
    h.apply(tx).unwrap();
    assert_eq!(names(&h), ["基準", "作業平面2"]);
}
