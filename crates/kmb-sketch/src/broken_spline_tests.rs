//! 確かめること: 保存した文書の 1 本のスプラインが壊れていても(点が足りない・数が有限でない・
//! 節が減っていく)文書は開け、そのスケッチと下流だけが誤りになり、別のスケッチは計算できる。
use super::*;
use kmb_core::{Document, FeatureId, FeatureStatus, NullKernel};
use serde_json::{Value, json};

const USE: &str = "test.use_profile@1";

/// スケッチの `profile` を読むだけの下流の機能。
struct UseProfile(FeatureId);
impl Feature for UseProfile {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        Ok(vec![InputRef::Output {
            feature: self.0,
            slot: "profile".into(),
        }])
    }
    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        ctx.output(self.0, "profile")?;
        Ok(Outputs::new())
    }
}

fn registry() -> Registry {
    let mut r = crate::tests::registry();
    r.register(USE, |d| {
        Ok(Box::new(UseProfile(FeatureId(
            d["of"]
                .as_u64()
                .ok_or_else(|| EvalError::InvalidData("of".into()))?,
        ))))
    });
    r
}

fn pt(id: u64, x: f64, y: f64) -> Value {
    json!({"type": "point", "id": id, "x": x, "y": y})
}

/// 5 点のスプライン(壊す前は正しい)のスケッチ。点は E1〜E5、スプラインは E10。
fn spline_sketch(control: bool, closed: bool) -> Value {
    let mut entities: Vec<Value> = (0..5u64)
        .map(|i| {
            let a = i as f64 * 1.2;
            pt(i + 1, 10.0 * a.cos(), 10.0 * a.sin() + i as f64)
        })
        .collect();
    entities.push(json!({
        "type": "spline", "id": 10, "points": [1, 2, 3, 4, 5],
        "control": control, "closed": closed, "degree": 3,
    }));
    json!({"entities": entities, "constraints": []})
}

/// 壊れたスプラインのスケッチ・その下流・別のスケッチの文書を JSON で作る(保存した物と同じ形)。
fn saved(broken: Value) -> String {
    let (mut doc, other) = crate::tests::doc_with_rectangle();
    let ids = doc
        .apply_edits(
            "見本",
            vec![kmb_core::Edit::Insert {
                type_id: SKETCH.into(),
                name: "スプライン".into(),
                data: json!({"entities": [], "constraints": []}),
            }],
        )
        .unwrap();
    let ids2 = doc
        .apply_edits(
            "下流",
            vec![kmb_core::Edit::Insert {
                type_id: USE.into(),
                name: "下流".into(),
                data: json!({"of": ids[0].0}),
            }],
        )
        .unwrap();
    let mut v: Value = serde_json::from_str(&doc.to_json()).unwrap();
    for f in v["features"].as_array_mut().unwrap() {
        if f["id"] == json!(ids[0].0) {
            f["data"] = broken.clone();
        }
    }
    let _ = (other, ids2);
    serde_json::to_string_pretty(&v).unwrap()
}

/// 開いて計算し、(壊れたスケッチ, 下流, 別のスケッチ)の状態を返す。
fn open(broken: Value) -> (FeatureStatus, FeatureStatus, FeatureStatus) {
    let text = saved(broken);
    let mut doc = Document::from_json(&text).expect("壊れたスプラインがあっても文書は開ける");
    let ids: Vec<FeatureId> = doc.data().features.iter().map(|f| f.id).collect();
    let report = doc.recompute(&registry(), &NullKernel);
    let st = |i: usize| report.feature(ids[i]).cloned().unwrap();
    (st(1), st(2), st(0))
}

/// 壊し方と、そのスケッチが誤りになるはずか。
fn breaks() -> Vec<(String, Value, bool)> {
    let mut out = vec![];
    for (control, closed) in [(false, false), (false, true), (true, false), (true, true)] {
        let good = spline_sketch(control, closed);
        let mut case = |what: &str, edit: &dyn Fn(&mut Value), error: bool| {
            let mut v = good.clone();
            edit(&mut v);
            out.push((
                format!("{what}(制御点={control} 閉じる={closed})"),
                v,
                error,
            ));
        };
        // 壊す前は計算できる
        case("壊す前", &|_| {}, false);
        // 点が足りない
        case(
            "点が 0 個",
            &|v| v["entities"][5]["points"] = json!([]),
            true,
        );
        case(
            "点が 1 個",
            &|v| v["entities"][5]["points"] = json!([1]),
            true,
        );
        case(
            "無い点",
            &|v| v["entities"][5]["points"] = json!([1, 2, 99]),
            true,
        );
        // 数が有限でない(NaN を保存すると null になる)
        case("点が null", &|v| v["entities"][2]["x"] = Value::Null, true);
        // 次数は点の数に合わせて下げる決まりなので、壊れていない
        case("次数 0", &|v| v["entities"][5]["degree"] = json!(0), false);
        case(
            "次数 255",
            &|v| v["entities"][5]["degree"] = json!(255),
            false,
        );
        // 節点が減っていく・数が合わない・幅が無い・null。節点を読むのは開いた制御点のスプラインだけ
        let knots_used = control && !closed;
        for k in [
            json!([0.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.5, 0.5, 0.5]),
            json!([0.0, 1.0]),
            json!([1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
        ] {
            case(
                &format!("節点 {k}"),
                &|v| v["entities"][5]["knots"] = k.clone(),
                knots_used,
            );
        }
        case(
            "節点に null",
            &|v| v["entities"][5]["knots"] = json!([0.0, 0.0, 0.0, 0.0, null, 1.0, 1.0, 1.0, 1.0]),
            true,
        );
        // 通る点が全部重なる(制御点なら 1 点に縮んだ曲線として残る)
        if !control {
            case(
                "点が重なる",
                &|v| v["entities"][5]["points"] = json!([1, 1, 1, 1, 1]),
                true,
            );
        }
    }
    out
}

#[test]
fn a_broken_spline_errors_only_its_sketch_and_downstream() {
    let mut wrong = vec![];
    for (name, v, error) in breaks() {
        let Ok((sketch, down, other)) = std::panic::catch_unwind(|| open(v)) else {
            wrong.push(format!("{name}: 落ちた"));
            continue;
        };
        // 別のスケッチはいつも計算できる
        if !matches!(other, FeatureStatus::Ok { .. }) {
            wrong.push(format!("{name}: 別のスケッチが {other:?}"));
        }
        match (&sketch, error) {
            (FeatureStatus::Error { message }, true) => {
                assert!(!message.is_empty());
                if !matches!(down, FeatureStatus::Blocked { .. }) {
                    wrong.push(format!("{name}: 下流が止まらない {down:?}"));
                }
            }
            (FeatureStatus::Ok { .. }, false) => {
                if !matches!(down, FeatureStatus::Ok { .. }) {
                    wrong.push(format!("{name}: 下流が {down:?}"));
                }
            }
            (s, _) => wrong.push(format!("{name}: スケッチが {s:?}(誤りのはず: {error})")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_reason_names_the_spline_and_what_to_do() {
    let mut v = spline_sketch(true, false);
    v["entities"][5]["points"] = json!([1]);
    let FeatureStatus::Error { message } = open(v).0 else {
        panic!("誤りのはず")
    };
    assert!(message.contains("スプライン E10"), "{message}");
    assert!(message.contains("1 個"), "{message}");
}
