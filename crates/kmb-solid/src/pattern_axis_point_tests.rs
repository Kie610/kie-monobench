//! 円形パターンの軸の通る点を点の参照で持つ: パラメータを変えて元の形が動くと、軸も同じ点に付いて来る。
//! 座標で持つ前からの文書は座標のまま動き、「軸の通る点を選ぶ」はこのパターンより前の点だけを受ける。
use super::tests::{TestKernel, assert_ok, registry};
use super::*;
use kmb_cad::PointRef;
use kmb_cad_pattern::{MirrorCommands, PATTERN_AXIS_POINT};
use kmb_core::{Context, Extension, FeatureId, Op, Transaction, visible_bodies_before};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;

/// スケッチの点 (w, 0) から (3, -1) ずらした所を左下の角とする 4×2 の長方形を 3 mm 押し出した種と、
/// Z 向きの軸で 4 つ並べる円形パターン。`axis` は軸の通る点の持ち方(パターンのデータに足す。
/// スケッチと点 (w, 0) の番号を受ける)。写しは互いに離れる(面や辺で接すると truck が足し合わせられない)。
fn seed_and_pattern(
    axis: impl Fn(FeatureId, u32) -> serde_json::Value,
) -> (kmb_core::Document, FeatureId) {
    let mut b = DocBuilder::new();
    b.param("w", "10 mm");
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(0.0, 0.0);
    let c = s.point_from(o, "w", "0 mm", [10.0, 0.0]);
    let d = s.point_from(c, "3 mm", "1 mm", [13.0, -1.0]);
    s.rectangle(d, "4 mm", "2 mm", [13.0, -1.0, 4.0, 2.0]);
    let sk = b.feature(kmb_sketch::SKETCH, "種の形", s.build());
    let seed = b.feature(
        EXTRUDE,
        "種",
        Extrude {
            profile: Some(sk),
            distance: "3 mm".into(),
            ..Default::default()
        },
    );
    let mut data = json!({"kind": "bodies", "bodies": [seed.0], "axis": [0, 0, 1], "count": "4"});
    for (k, v) in axis(sk, c.0).as_object().unwrap() {
        data[k] = v.clone();
    }
    let p = b.feature(CIRCULAR_PATTERN, "円形", data);
    (b.finish("種と円形パターン"), p)
}

/// 見えているボディ(機能 `id`)の外形の x の最小と最大(角の座標で比べる)。
fn x_range(doc: &mut kmb_core::Document, k: &TestKernel, id: FeatureId) -> (f64, f64) {
    let reg = registry();
    let report = doc.recompute(&reg, &**k);
    assert_ok(&report);
    let (_, h) = visible_bodies_before(doc.data(), &reg, &report, None)
        .into_iter()
        .find(|(f, _)| *f == id)
        .unwrap_or_else(|| panic!("機能 {id} のボディが見えていない"));
    kmb_core::vertices(&**k, h)
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| {
            (lo.min(v.at[0]), hi.max(v.at[0]))
        })
}

fn set_w(doc: &mut kmb_core::Document, expr: &str) {
    let id = doc.data().param_by_name("w").unwrap().id;
    doc.apply(Transaction::new(
        "w",
        vec![Op::SetParamExpr {
            id,
            expr: expr.into(),
        }],
    ))
    .unwrap();
}

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
}

/// 確かめること: 軸の通る点を種と同じスケッチの点の参照にすると、パラメータで種を動かした時に軸も
/// 動き、4 つの長方形はその点のまわりに同じ並びのまま。座標で持った軸は動かない(前からの文書の形)
#[test]
fn the_axis_follows_a_point_moved_by_a_parameter() {
    let k = TestKernel::new();
    let (mut doc, p) = seed_and_pattern(
        |sk, c| json!({"origin_ref": {"kind": "sketch", "sketch": sk.0, "point": c}}),
    );
    assert!(close(x_range(&mut doc, &k, p), (3.0, 17.0)));
    set_w(&mut doc, "20 mm");
    let got = x_range(&mut doc, &k, p);
    assert!(
        close(got, (13.0, 27.0)),
        "軸がスケッチの点に付いて来る: {got:?}"
    );

    // 座標で持つと、種だけが動いて軸は (10, 0) に残る(種は軸から 13〜17 の所を回る)
    let (mut doc, p) = seed_and_pattern(|_, _| json!({"origin": [10, 0, 0]}));
    assert!(close(x_range(&mut doc, &k, p), (3.0, 17.0)));
    set_w(&mut doc, "20 mm");
    let got = x_range(&mut doc, &k, p);
    assert!(close(got, (-7.0, 27.0)), "{got:?}");
}

/// 確かめること: 「軸の通る点を選ぶ」はこのパターンより前の点の候補を出し、選んだ点を参照で入れる。
/// 候補に無い点は誤り
#[test]
fn picking_the_point_on_the_axis_stores_the_reference() {
    let (doc, p) = seed_and_pattern(|_, _| json!({"axis_ref": {"kind": "origin_z"}}));
    let reg = registry();
    let kernel: std::sync::Arc<dyn kmb_core::Kernel> =
        std::sync::Arc::new(kmb_kernel_smlib::SmlibKernel::new());
    let mut doc = doc;
    let report = doc.recompute(&reg, kernel.as_ref());
    let data = doc.data().clone();
    let none = json!({});
    let cx = Context {
        selected: Some(p),
        args: &none,
        ..Context::new(&data, &report, &reg, &kernel)
    };
    let handles = MirrorCommands.handles(PATTERN_AXIS_POINT, &cx).unwrap();
    let chosen = handles[0]
        .choices
        .iter()
        .find(|c| {
            matches!(
                serde_json::from_value::<PointRef>(c.value.clone()),
                Ok(PointRef::Sketch { .. })
            )
        })
        .expect("スケッチの点が候補に出る")
        .value
        .clone();
    let args = json!({"point": chosen});
    let cx = Context { args: &args, ..cx };
    let Some(Ok(kmb_core::Outcome::Change { edits, .. })) =
        MirrorCommands.run(PATTERN_AXIS_POINT, &cx)
    else {
        panic!("軸の通る点を選べない");
    };
    let kmb_core::Edit::SetData { id, data: new } = &edits[0] else {
        panic!();
    };
    assert_eq!(*id, p);
    assert_eq!(new["origin_ref"], chosen);
    // 通る点は向きで指定の軸で使うので、軸も向きで指定に戻す
    assert_eq!(new["axis_ref"]["kind"], "vector");
    let wrong = json!({"point": {"kind": "vertex", "feature": p.0, "vertex": "x"}});
    let cx = Context { args: &wrong, ..cx };
    assert!(matches!(
        MirrorCommands.run(PATTERN_AXIS_POINT, &cx),
        Some(Err(_))
    ));
}
