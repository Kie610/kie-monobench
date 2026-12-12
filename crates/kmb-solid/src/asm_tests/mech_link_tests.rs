//! 機構の動きを結ぶ(kmb-asm の mech_link)の試験。確かめること: ゼネバ車の駆動車のジョイントにゼネバ車の
//! ジョイントを結ぶと、駆動車の角で止まっては 90° ずつ送る値になり、欄の再計算・アニメーション・
//! モーション スタディが同じ値でボディを動かすこと。動く側を段やキーで動かすのは理由つきで断り、
//! 保存して読み直してもつなぎが残ること。

use super::motion_tests::near_mm;
use super::*;
use kmb_asm::mech_link::MECH_LINK;

/// 回転のジョイント(Z の軸、`at` を通る)のデータ。
fn revolute(body: FeatureId, at: [f64; 3]) -> serde_json::Value {
    json!({
        "kind": "revolute",
        "moving": {"kind": "body", "root": body.0},
        "bodies": [body.0],
        "origin": at,
        "axis": [0.0, 0.0, 1.0],
    })
}

fn run(t: &mut Bench, id: &str, args: serde_json::Value) -> Result<(), String> {
    let cx = Context {
        args: &args,
        ..t.cx()
    };
    match AsmCommands.run(id, &cx) {
        Some(Ok(Outcome::Change { label, edits })) => {
            t.doc.apply_edits(&label, edits).unwrap();
            t.recompute();
            Ok(())
        }
        Some(Ok(o)) => Err(format!("{o:?}")),
        Some(Err(e)) => Err(e.to_string()),
        None => Err("操作が無い".into()),
    }
}

#[test]
fn geneva_wheel_follows_the_driver_the_same_way_in_fields_animation_and_studies() {
    // 溝 4 つ・駆動ピンの半径 20 mm(既定)。駆動車の軸は X の上の C = 20 / sin 45°
    let c = 20.0 / 45f64.to_radians().sin();
    let mut b = DocBuilder::new();
    let o = b.feature(
        kmb_cad_gear::GEAR,
        "ゼネバ車の輪郭",
        json!({"kind": "geneva"}),
    );
    let wheel = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "ゼネバ車",
        json!({"gear": o.0, "width": "3 mm"}),
    );
    let driver = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "駆動車",
        json!({"gear": o.0, "width": "3 mm", "part": "mate"}),
    );
    let j_drive = b.feature(JOINT, "駆動車の軸", revolute(driver, [c, 0.0, 0.0]));
    let j_wheel = b.feature(JOINT, "ゼネバ車の軸", revolute(wheel, [0.0; 3]));
    let mut t = Bench::new(b.finish("ゼネバ"));
    t.recompute();
    // 動く側がタイムラインで前なら断る
    let back = json!({"mechanism": wheel.0, "joint": j_wheel.0, "other": j_drive.0});
    assert!(
        run(&mut t, MECH_LINK, back)
            .unwrap_err()
            .contains("前にあります")
    );
    run(
        &mut t,
        MECH_LINK,
        json!({"mechanism": wheel.0, "joint": j_drive.0, "other": j_wheel.0}),
    )
    .unwrap();
    let j = t.joint_data(j_wheel);
    assert_eq!(
        (j.linked(), j.link_mech, j.link_flip),
        (Some(j_drive), Some(wheel), true)
    );
    let wheel_deg = |t: &Bench| {
        animation::drive_of(&t.report, j_wheel)
            .unwrap()
            .value
            .to_degrees()
    };
    // 欄: 止まりの間は動かず、係合の真ん中で半分、抜けると 90°(駆動車と逆の向き)
    for (drive, want) in [(90.0, 0.0), (180.0, -45.0), (270.0, -90.0), (360.0, -90.0)] {
        t.set_joint(j_drive, |j| j.angle = format!("{drive} deg"));
        assert!(
            (wheel_deg(&t) - want).abs() < 1e-6,
            "駆動車 {drive}°: {}",
            wheel_deg(&t)
        );
    }
    t.set_joint(j_drive, |j| j.angle = "0 deg".into());
    // アニメーションとモーション スタディ: 駆動車を 180° にした時のゼネバ車の点の動き
    let data = t.doc.data();
    let root = body_root(data, &t.reg, wheel);
    let p0 = [10.0, 0.0, 1.0];
    let want = {
        let a = (-45f64).to_radians();
        [10.0 * a.cos(), 10.0 * a.sin(), 1.0]
    };
    let values = [(j_drive, 180.0)].into_iter().collect();
    let poses = animation::joint_poses(data, &t.reg, &t.report, &values);
    let p = kmb_core::kernel::transform_point(poses.get(&root).expect("ゼネバ車が動く"), p0);
    assert!(near_mm(p, want), "アニメーション {p:?}");
    let mut study = motion::MotionStudy::new("送り");
    study.track_mut(j_drive).set_key(0, 0.0);
    study.track_mut(j_drive).set_key(100, 360.0);
    let by_body = motion::body_poses(data, &t.reg, &t.report, &study, 50.0);
    let m = by_body
        .iter()
        .find(|(id, _)| body_root(data, &t.reg, **id) == root)
        .expect("スタディでもゼネバ車が動く")
        .1;
    let p = kmb_core::kernel::transform_point(m, p0);
    assert!(near_mm(p, want), "モーション スタディ {p:?}");
    // 動く側を直に動かす段とキーは断る
    let e = run(&mut t, kmb_asm::anim::DRIVE, json!({"joint": j_wheel.0})).unwrap_err();
    assert!(e.contains("連動する側からは動かせません"), "{e}");
    let e = run(
        &mut t,
        kmb_asm::motion::MOTION_STUDY,
        json!({"joint": j_wheel.0, "value": 10.0}),
    )
    .unwrap_err();
    assert!(e.contains("連動する側からは動かせません"), "{e}");
    run(&mut t, kmb_asm::anim::DRIVE, json!({"joint": j_drive.0})).unwrap();
    // 保存して読み直してもつなぎは残る
    let back = Document::from_json(&t.doc.to_json()).unwrap();
    let j: Joint =
        serde_json::from_value(back.data().feature(j_wheel).unwrap().data.clone()).unwrap();
    assert_eq!((j.linked(), j.link_mech), (Some(j_drive), Some(wheel)));
}

#[test]
fn joints_saved_without_a_mechanism_read_and_link_by_ratio() {
    // 機構の欄の無いジョイント(前の文書の形)は、そのまま比で連動する
    let old = json!({
        "kind": "revolute",
        "moving": {"kind": "body", "root": 1},
        "bodies": [1],
        "origin": [0.0, 0.0, 0.0],
        "axis": [0.0, 0.0, 1.0],
        "drive_by": "link",
        "link_joint": 7,
        "link_lead": "360 deg",
        "link_follow": "180 deg",
    });
    let j: Joint = serde_json::from_value(old.clone()).unwrap();
    assert_eq!((j.link_mech, j.link_cross), (None, false));
    let again = serde_json::to_value(&j).unwrap();
    assert!(again.get("link_mech").is_none() && again.get("link_cross").is_none());
}
