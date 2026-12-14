//! 時計塔の機械の見本の試験。確かめること: 見本を組むと再計算が誤り無く終わり、分の軸を 3 つの角度
//! (0・360・720 deg。がんぎ車とつめ車が歯の区切りに来る角)のどれに回しても、どのボディも重ならないこと。
//! 分の軸 1 回りで時の針が 1/12 回り(逆の向き)、腕が太陽の 1/4、がんぎ車が 1 歯、巻き上げの軸が
//! 30° 回ること。干渉を調べるのが重い(1 つの角度で歯車の組 16 組)ので、角度ごとに試験を分けて
//! 並べて流せるようにする。

use kmb_core::{Context, Edit, FeatureId, Modules, RecomputeReport};

fn modules() -> Modules {
    Modules::assemble(
        kmb_bundle::all(),
        kmb_bundle::kernel_of(kmb_bundle::KernelKind::Smlib),
    )
}

fn deg(report: &RecomputeReport, j: FeatureId) -> f64 {
    kmb_interchange::animation::drive_of(report, j)
        .expect("ジョイントの今の様子")
        .value
        .to_degrees()
}

/// 見本を組み、分の軸を `turn` deg 回して、重なりが無いことと各軸の角を確かめる。
fn turn_to(turn: f64) {
    let m = modules();
    let c = crate::clock_tower(&m).unwrap_or_else(|e| panic!("{e}"));
    let mut doc = c.doc;
    let mut data = doc.data().feature(c.minute).unwrap().data.clone();
    data["angle"] = serde_json::json!(format!("{turn} deg"));
    doc.apply_edits("分の軸を回す", vec![Edit::SetData { id: c.minute, data }])
        .unwrap();
    let report = doc.recompute(&m.registry, m.kernel.as_ref());
    assert_eq!(report.error_count(), 0);
    let near = |got: f64, want: f64, what: &str| {
        assert!(
            (got - want).abs() < 1e-6,
            "{turn} deg で{what} {got}° (欲しいのは {want}°)"
        );
    };
    near(deg(&report, c.minute), turn, "分の軸");
    near(deg(&report, c.hour), -turn / 12.0, "時の針");
    near(deg(&report, c.carrier), turn / 3.0 / 4.0, "腕");
    near(
        deg(&report, c.escape).abs(),
        turn / 360.0 * 12.0,
        "がんぎ車",
    );
    near(deg(&report, c.winding).abs(), turn / 12.0, "巻き上げの軸");
    let cx = Context::new(doc.data(), &report, &m.registry, &m.kernel);
    let (clash, unchecked) = kmb_asm::inspect::interferences(&cx);
    assert!(unchecked.is_empty(), "{turn} deg: {unchecked:?}");
    let name = |id: FeatureId| doc.data().feature(id).map_or("?", |e| e.name.as_str());
    let names: Vec<_> = clash
        .iter()
        .map(|c| (name(c.bodies[0]), name(c.bodies[1]), c.volume))
        .collect();
    assert!(names.is_empty(), "{turn} deg で重なる: {names:?}");
}

#[test]
fn the_clock_tower_sample_rests_without_clashing() {
    turn_to(0.0);
}

#[test]
fn after_one_turn_of_the_minute_arbor_the_hour_hand_has_gone_one_twelfth() {
    turn_to(360.0);
}

#[test]
fn after_two_turns_nothing_clashes_and_the_hour_hand_has_gone_one_sixth() {
    turn_to(720.0);
}
