//! 機構の見本の試験。確かめること: 見本を組むと再計算が誤り無く終わり、カムの軸を 3 つの角度
//! (0・150・270 deg。上がりの後の止まり・下がりの途中を含む)のどれに回しても、どのボディも重ならない
//! こと。どの角度でも、従節の滑りはカムの諸元 `CamSpec` の線図の値、自在継手の出力の軸は
//! tan θ₂ = tan θ₁ / cos β の角、鎖車とベルト車の後ろの車は径(歯数)の比で回ること。
//! クラッチは切り(シフト 0)で出力の軸が止まり、入れると入力の軸と同じ角になること。
//! 干渉を調べるのが重い(鎖の環が数十)ので、角度ごとに試験を分けて並べて流せるようにする。
//!
//! 鎖の環が関わる組は干渉の比べから外す。巻き掛けの鎖は、隣の環がピンとローラーを共にする形で
//! 重なり、環は経路の上に弧の長さで等しく並ぶ(鎖車の座は弦がピッチの所にある)ので、ローラーが歯に
//! かかる。どちらも巻き掛けの鎖の形の作りで決まり、見本の置き方では消せない。

use kmb_core::{Context, Edit, FeatureId, Modules, Payload, RecomputeReport};
use kmb_interchange::gear::{CAM_OUTPUT, COUPLING_OUTPUT, CamSpec, CouplingSpec};

fn modules() -> Modules {
    Modules::assemble(
        kmb_bundle::all(),
        kmb_bundle::kernel_of(kmb_bundle::KernelKind::Smlib),
    )
}

/// ジョイント `j` の今の値(回転は deg、スライダは mm)。
fn value(report: &RecomputeReport, j: FeatureId) -> f64 {
    kmb_interchange::animation::drive_of(report, j)
        .expect("ジョイントの今の様子")
        .value
}

fn deg(report: &RecomputeReport, j: FeatureId) -> f64 {
    value(report, j).to_degrees()
}

fn output<T: Payload>(
    m: &Modules,
    doc: &kmb_core::Document,
    r: &RecomputeReport,
    id: FeatureId,
    key: &str,
) -> T {
    let cx = Context::new(doc.data(), r, &m.registry, &m.kernel);
    cx.output(id, key)
        .and_then(T::from_value)
        .expect("機構の諸元")
}

/// ジョイント `j` の欄 `key` を `v` にする。
fn set(doc: &mut kmb_core::Document, j: FeatureId, key: &str, v: String) {
    let mut data = doc.data().feature(j).unwrap().data.clone();
    data[key] = serde_json::json!(v);
    doc.apply_edits("ジョイントを動かす", vec![Edit::SetData { id: j, data }])
        .unwrap();
}

/// 見本を組み、カムの軸を `turn` deg 回して、重なりが無いことと各軸の値を確かめる。
fn turn_to(turn: f64) {
    let m = modules();
    let s = crate::mechanisms(&m).unwrap_or_else(|e| panic!("{e}"));
    let mut doc = s.doc;
    set(&mut doc, s.cam_shaft, "angle", format!("{turn} deg"));
    let report = doc.recompute(&m.registry, m.kernel.as_ref());
    assert_eq!(report.error_count(), 0);
    let near = |got: f64, want: f64, what: &str| {
        assert!(
            (got - want).abs() < 1e-6,
            "{turn} deg で{what} {got} (欲しいのは {want})"
        );
    };
    let th = turn.to_radians();
    // 従節は線図どおり
    let cam: CamSpec = output(&m, &doc, &report, s.cam, CAM_OUTPUT);
    near(
        value(&report, s.follower),
        cam.displacement(th),
        "従節の滑り(mm)",
    );
    // 自在継手の出力の軸は不等速
    let uj: CouplingSpec = output(&m, &doc, &report, s.universal, COUPLING_OUTPUT);
    near(deg(&report, s.universal_in), turn, "自在継手の入力の軸");
    let want = uj.output_angle(th).to_degrees();
    let got = deg(&report, s.universal_out);
    let off = (got - want).rem_euclid(360.0);
    assert!(
        off.min(360.0 - off) < 1e-6,
        "{turn} deg で自在継手の出力 {got}° (欲しいのは {want}°)"
    );
    // クラッチは切りなので出力の軸は止まる
    near(deg(&report, s.clutch_in), turn, "クラッチの入力の軸");
    near(deg(&report, s.clutch_out), 0.0, "切りのクラッチの出力の軸");
    // 鎖車 12 → 18、ベルト車 60 → 40
    near(deg(&report, s.sprockets[0]), turn, "鎖車 12");
    near(deg(&report, s.sprockets[1]), turn * 12.0 / 18.0, "鎖車 18");
    near(deg(&report, s.pulleys[0]), turn, "ベルト車 60");
    near(
        deg(&report, s.pulleys[1]),
        turn * 60.0 / 40.0,
        "ベルト車 40",
    );
    let cx = Context::new(doc.data(), &report, &m.registry, &m.kernel);
    let (clash, unchecked) = kmb_asm::inspect::interferences(&cx);
    assert!(unchecked.is_empty(), "{turn} deg: {unchecked:?}");
    let name = |id: FeatureId| doc.data().feature(id).map_or("?", |e| e.name.as_str());
    let chain: Vec<FeatureId> = doc
        .data()
        .features
        .iter()
        .filter(|f| f.type_id == kmb_cad_gear::mech::wrap::BELT_LINK)
        .map(|f| f.id)
        .chain([s.chain])
        .collect();
    let names: Vec<_> = clash
        .iter()
        .filter(|c| !c.bodies.iter().any(|b| chain.contains(b)))
        .map(|c| (name(c.bodies[0]), name(c.bodies[1]), c.volume))
        .collect();
    assert!(names.is_empty(), "{turn} deg で重なる: {names:?}");
}

#[test]
fn the_mechanism_sample_rests_without_clashing() {
    turn_to(0.0);
}

#[test]
fn after_the_rise_the_follower_dwells_at_the_top_and_nothing_clashes() {
    turn_to(150.0);
}

#[test]
fn on_the_fall_the_follower_comes_down_and_nothing_clashes() {
    turn_to(270.0);
}

#[test]
fn the_clutch_output_stops_when_open_and_turns_with_the_input_when_engaged() {
    let m = modules();
    let s = crate::mechanisms(&m).unwrap_or_else(|e| panic!("{e}"));
    let mut doc = s.doc;
    set(&mut doc, s.cam_shaft, "angle", "90 deg".into());
    let r = doc.recompute(&m.registry, m.kernel.as_ref());
    assert_eq!(r.error_count(), 0);
    assert!(
        deg(&r, s.clutch_out).abs() < 1e-9,
        "切り {}",
        deg(&r, s.clutch_out)
    );
    set(
        &mut doc,
        s.clutch_shift,
        "distance",
        format!("{} mm", -s.clutch_travel),
    );
    let r = doc.recompute(&m.registry, m.kernel.as_ref());
    assert_eq!(r.error_count(), 0);
    assert!(
        (deg(&r, s.clutch_out) - 90.0).abs() < 1e-9,
        "入り {}",
        deg(&r, s.clutch_out)
    );
    set(&mut doc, s.clutch_shift, "distance", "0 mm".into());
    let r = doc.recompute(&m.registry, m.kernel.as_ref());
    assert!(
        deg(&r, s.clutch_out).abs() < 1e-9,
        "切り直し {}",
        deg(&r, s.clutch_out)
    );
}
