//! 経路に沿って動くジョイントとクラッチの入り切り(kmb-asm の path_joint)の試験。
//!
//! 確かめること:
//! - 鎖車を回すと、環ごとのボディにした鎖の環が、車の回る角 × ピッチ円の半径だけ経路を進み、車に
//!   巻き付いた環は車と同じ向きに同じ角だけ回る。1 周分進むと全部の環が元の位置に戻る。欄の再計算・
//!   アニメーション・モーション スタディが同じ位置に動かす。
//! - クラッチで入り切りすると、切れている間は出力の軸が止まり、入れるとその位置から続ける(跳ばない)。
//!   アニメーションとモーション スタディが同じ値にする。
//! - 経路のジョイントを知らない前のアプリでは、そのジョイントだけが誤りになり、データは書き戻される。
//!   入り切り・経路の欄の無い前の文書のジョイントはそのまま読める。

use super::motion_tests::near_mm;
use super::*;
use kmb_asm::path_joint::{CLUTCH_LINK, PATH_JOINT, PATH_JOINT_ADD};
use kmb_cad_gear::mech::clutch::{CLUTCH, CLUTCH_MOVING};
use kmb_cad_gear::mech::wrap::{BELT, BELT_LINK, Belt, BeltLink};
use kmb_core::kernel::{self as k, Matrix4};
use kmb_core::{FeatureStatus, Payload};
use kmb_interchange::GearKind;
use kmb_interchange::animation::{Drive, Step, StepKind};
use kmb_interchange::gear::{BELT_DRIVE_OUTPUT, BeltDrive};

fn registry_with_mech() -> kmb_core::Registry {
    let mut reg = registry();
    kmb_cad_gear::mech::register(&mut reg);
    reg
}

fn bench(doc: Document) -> Bench {
    let mut t = Bench::new(doc);
    t.reg = registry_with_mech();
    t.recompute();
    t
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

/// Z の軸の回転のジョイント。
fn revolute(body: FeatureId, at: [f64; 3]) -> serde_json::Value {
    json!({
        "kind": "revolute",
        "moving": {"kind": "body", "root": body.0},
        "bodies": [body.0],
        "origin": at,
        "axis": [0.0, 0.0, 1.0],
    })
}

/// 歯数 12 の鎖車を `x` に置いたボディ。
fn sprocket(b: &mut DocBuilder, x: f64) -> FeatureId {
    let g = b.feature(
        kmb_cad_gear::GEAR,
        "鎖車",
        kmb_cad_gear::Gear {
            kind: GearKind::Sprocket,
            teeth: "12".into(),
            x: format!("{x} mm"),
            ..Default::default()
        },
    );
    b.feature(
        kmb_cad_gear::GEAR_BODY,
        "鎖車のボディ",
        kmb_cad_gear::GearBody {
            width: "8 mm".into(),
            ..kmb_cad_gear::GearBody::new(g)
        },
    )
}

/// 2 つの鎖車と、環ごとのボディにした鎖と、1 つ目の鎖車の回転のジョイント。
/// (文書, 鎖, 環のボディ(1 つ目は鎖の機能), 1 つ目の鎖車, ジョイント)
fn chain() -> (Document, FeatureId, Vec<FeatureId>, FeatureId, FeatureId) {
    let build = |links: usize| {
        let mut b = DocBuilder::new();
        let a = sprocket(&mut b, 0.0);
        let _c = sprocket(&mut b, 70.0);
        let belt = b.feature(
            BELT,
            "鎖",
            Belt {
                wheels: vec![a, _c],
                separate: true,
                ..Default::default()
            },
        );
        let mut bodies = vec![belt];
        for index in 2..=links {
            bodies.push(b.feature(BELT_LINK, "鎖の環", BeltLink { of: belt, index }));
        }
        let j = b.feature(JOINT, "鎖車の軸", revolute(a, [0.0; 3]));
        (b.finish("鎖"), belt, bodies, a, j)
    };
    // 環の数は経路の長さで決まるので、1 度計算して数える
    let (mut doc, belt, ..) = build(1);
    let report = doc.recompute(&registry_with_mech(), &SmlibKernel::new());
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(belt) else {
        panic!("{:?}", report.feature(belt))
    };
    let links = BeltDrive::from_value(&outputs[BELT_DRIVE_OUTPUT])
        .unwrap()
        .links as usize;
    build(links)
}

fn center(t: &Bench, root: FeatureId) -> [f64; 3] {
    let (lo, hi) = t.bounds(root);
    k::scale(k::add(lo, hi), 0.5)
}

fn path_joint_id(t: &Bench) -> FeatureId {
    t.doc
        .data()
        .features
        .iter()
        .find(|f| f.type_id == PATH_JOINT)
        .expect("経路のジョイント")
        .id
}

#[test]
fn chain_links_advance_by_the_wheel_turn_times_the_pitch_radius() {
    let (doc, belt, links, wheel, j) = chain();
    let mut t = bench(doc);
    run(&mut t, PATH_JOINT_ADD, json!({"belt": belt.0})).unwrap();
    assert_ok(&t.report);
    let pj = path_joint_id(&t);
    let belt_drive = {
        let Some(FeatureStatus::Ok { outputs, .. }) = t.report.feature(belt) else {
            unreachable!()
        };
        BeltDrive::from_value(&outputs[BELT_DRIVE_OUTPUT]).unwrap()
    };
    let r = belt_drive.wheels[0].spec.pitch_radius;
    let before: Vec<[f64; 3]> = links.iter().map(|l| center(&t, *l)).collect();
    // 鎖車を 30° 回す
    let theta = 30f64.to_radians();
    t.set_joint(j, |j| j.angle = "30 deg".into());
    assert_ok(&t.report);
    let d: Drive = animation::drive_of(&t.report, pj).unwrap();
    assert!(
        (d.value.abs() - theta * r).abs() < 1e-6,
        "{} {}",
        d.value,
        theta * r
    );
    // 1 つ目の鎖車に巻き付いた環(中心がピッチ円の近く)は、車と同じ向きに同じ角だけ回る
    let along = d.along.clone().unwrap();
    let on_wheel = (0..links.len())
        .find(|i| {
            let p = before[*i];
            let rr = p[0].hypot(p[1]);
            rr < r && rr > r - 2.0 && p[0] < -r / 2.0
        })
        .expect("車に巻き付いた環");
    let p0 = before[on_wheel];
    let p1 = center(&t, links[on_wheel]);
    let turned = p1[1].atan2(p1[0]) - p0[1].atan2(p0[0]);
    assert!((turned - theta).abs() < 2e-3, "環の回った角 {turned}");
    // 全部の環が経路の上の自分の場所 + 進んだ距離にある
    for (i, l) in links.iter().enumerate() {
        let want = k::transform_point(&along.carry(i, 0.0, d.value), before[i]);
        assert!(near_mm(center(&t, *l), want), "環 {i}");
    }
    // アニメーションとモーション スタディも同じ所へ動かす(欄は 0 に戻してから動きだけで見る)
    t.set_joint(j, |j| j.angle = "0 deg".into());
    let data = t.doc.data();
    let root = body_root(data, &t.reg, links[on_wheel]);
    let values = [(j, 30.0)].into_iter().collect();
    let poses = animation::joint_poses(data, &t.reg, &t.report, &values);
    let p = k::transform_point(poses.get(&root).expect("アニメーションで環が動く"), p0);
    assert!(near_mm(p, p1), "アニメーション {p:?} {p1:?}");
    let mut study = motion::MotionStudy::new("送り");
    study.track_mut(j).set_key(0, 0.0);
    study.track_mut(j).set_key(100, 60.0);
    let by_body = motion::body_poses(data, &t.reg, &t.report, &study, 50.0);
    let m = by_body
        .iter()
        .find(|(id, _)| body_root(data, &t.reg, **id) == root)
        .expect("スタディでも環が動く")
        .1;
    assert!(
        near_mm(k::transform_point(m, p0), p1),
        "モーション スタディ"
    );
    // 経路の 1 周分回すと、全部の環が元の位置へ戻る(閉じた経路は周を回る)
    let turn = (belt_drive.length / r).to_degrees();
    let values = [(j, turn)].into_iter().collect();
    let poses = animation::joint_poses(data, &t.reg, &t.report, &values);
    for (i, l) in links.iter().enumerate() {
        let root = body_root(data, &t.reg, *l);
        let m = poses.get(&root).copied().unwrap_or(k::IDENTITY);
        assert!(
            near_mm(k::transform_point(&m, before[i]), before[i]),
            "環 {i}"
        );
    }
    let _ = wheel;
}

#[test]
fn a_chain_in_one_body_and_a_belt_without_marks_are_refused_with_the_reason() {
    let mut b = DocBuilder::new();
    let a = sprocket(&mut b, 0.0);
    let c = sprocket(&mut b, 70.0);
    let belt = b.feature(
        BELT,
        "鎖",
        Belt {
            wheels: vec![a, c],
            ..Default::default()
        },
    );
    let mut t = bench(b.finish("鎖"));
    let e = run(&mut t, PATH_JOINT_ADD, json!({"belt": belt.0})).unwrap_err();
    assert!(e.contains("環ごとのボディ"), "{e}");
}

/// クラッチ(入力の軸 = Z)、入力の軸・シフト・出力の軸のジョイント。出力の軸は歯車のボディ。
/// (文書, クラッチ, 入力, シフト, 出力, 出力のボディ, 入りの量)
fn clutch() -> (
    Document,
    FeatureId,
    FeatureId,
    FeatureId,
    FeatureId,
    FeatureId,
) {
    let mut b = DocBuilder::new();
    let c = b.feature(CLUTCH, "クラッチ", json!({}));
    let m = b.feature(CLUTCH_MOVING, "クラッチの動く側", json!({ "clutch": c }));
    let g = b.feature(kmb_cad_gear::GEAR, "出力の歯車", json!({"teeth": "20"}));
    let out_body = b.feature(
        kmb_cad_gear::GEAR_BODY,
        "出力の歯車のボディ",
        json!({"gear": g.0, "width": "3 mm"}),
    );
    let input = b.feature(JOINT, "入力の軸", revolute(c, [0.0; 3]));
    let shift = b.feature(
        JOINT,
        "シフト",
        json!({
            "kind": "slider",
            "moving": {"kind": "body", "root": m.0},
            "bodies": [m.0],
            "origin": [0.0, 0.0, 0.0],
            "axis": [0.0, 0.0, 1.0],
        }),
    );
    let output = b.feature(JOINT, "出力の軸", revolute(out_body, [0.0; 3]));
    (b.finish("クラッチ"), c, input, shift, output, out_body)
}

/// 行列の Z のまわりの回る角(度)。
fn z_turn(m: &Matrix4) -> f64 {
    m[1][0].atan2(m[0][0]).to_degrees()
}

#[test]
fn a_clutch_stops_the_output_when_open_and_continues_without_a_jump_when_engaged() {
    let (doc, c, input, shift, output, out_body) = clutch();
    let mut t = bench(doc);
    assert_ok(&t.report);
    run(
        &mut t,
        CLUTCH_LINK,
        json!({"clutch": c.0, "shift": shift.0, "joint": input.0, "other": output.0}),
    )
    .unwrap();
    assert_ok(&t.report);
    let j = t.joint_data(output);
    assert_eq!(
        (j.linked(), j.link_gate, j.link_gate_below),
        (Some(input), Some(shift), true)
    );
    let travel = {
        let Some(FeatureStatus::Ok { outputs, .. }) = t.report.feature(c) else {
            unreachable!()
        };
        kmb_interchange::gear::CouplingSpec::from_value(&outputs["coupling"])
            .unwrap()
            .engage_travel
    };
    let out_deg = |t: &Bench| {
        animation::drive_of(&t.report, output)
            .unwrap()
            .value
            .to_degrees()
    };
    // 欄: 切りの位置では入力を回しても止まり、入れると入力と同じ角
    t.set_joint(input, |j| j.angle = "90 deg".into());
    assert!(out_deg(&t).abs() < 1e-9, "切り {}", out_deg(&t));
    t.set_joint(shift, |j| j.distance = format!("{} mm", -travel));
    assert!((out_deg(&t) - 90.0).abs() < 1e-9, "入り {}", out_deg(&t));
    t.set_joint(shift, |j| j.distance = "0 mm".into());
    t.set_joint(input, |j| j.angle = "0 deg".into());
    // アニメーション: 切ったまま入力を 90° → 入れる → 入力を 180° まで。出力は入れた所(0°)から 90° 進む
    let steps = vec![
        Step::new(
            StepKind::Drive {
                joint: input,
                from: 0.0,
                to: 90.0,
            },
            1.0,
        ),
        Step::new(
            StepKind::Drive {
                joint: shift,
                from: 0.0,
                to: -travel,
            },
            1.0,
        ),
        Step::new(
            StepKind::Drive {
                joint: input,
                from: 90.0,
                to: 180.0,
            },
            1.0,
        ),
    ];
    let data = t.doc.data();
    let root = body_root(data, &t.reg, out_body);
    let anim_at = |time: f64| {
        let poses = animation::poses(data, &t.reg, &t.report, &steps, time);
        poses.get(&root).map_or(0.0, z_turn)
    };
    assert!(
        anim_at(1.0).abs() < 1e-6,
        "切りの間は止まる {}",
        anim_at(1.0)
    );
    assert!(
        anim_at(2.0).abs() < 1e-6,
        "入れた瞬間に跳ばない {}",
        anim_at(2.0)
    );
    assert!(
        (anim_at(3.0) - 90.0).abs() < 0.5,
        "入れた所から続ける {}",
        anim_at(3.0)
    );
    // モーション スタディ: 同じ動きをキーで
    let mut study = motion::MotionStudy::new("入り切り");
    for (s, v) in [(0, 0.0), (40, 90.0), (60, 90.0), (100, 180.0)] {
        study.track_mut(input).set_key(s, v);
    }
    for (s, v) in [(0, 0.0), (40, 0.0), (60, -travel), (100, -travel)] {
        study.track_mut(shift).set_key(s, v);
    }
    let study_at = |s: f64| {
        let by_body = motion::body_poses(data, &t.reg, &t.report, &study, s);
        by_body
            .iter()
            .find(|(id, _)| body_root(data, &t.reg, **id) == root)
            .map_or(0.0, |(_, m)| z_turn(m))
    };
    assert!(study_at(40.0).abs() < 1e-6, "{}", study_at(40.0));
    assert!(study_at(60.0).abs() < 1e-6, "{}", study_at(60.0));
    assert!((study_at(100.0) - 90.0).abs() < 0.5, "{}", study_at(100.0));
}

#[test]
fn an_app_without_the_path_joint_opens_the_document_and_keeps_the_joint() {
    let (doc, belt, links, _, j) = chain();
    let mut t = bench(doc);
    run(&mut t, PATH_JOINT_ADD, json!({"belt": belt.0})).unwrap();
    let pj = path_joint_id(&t);
    let saved = t.doc.to_json();
    // 経路のジョイントを知らないアプリ(種類の登録が無い)で開く
    let mut old = Document::from_json(&saved).unwrap();
    let mut reg = kmb_core::Registry::new();
    kmb_sketch::register(&mut reg);
    kmb_cad_gear::register(&mut reg);
    kmb_cad_gear::body::register(&mut reg);
    kmb_cad_gear::mech::register(&mut reg);
    kmb_asm::joint::register(&mut reg);
    let report = old.recompute(&reg, &SmlibKernel::new());
    assert!(matches!(
        report.feature(pj),
        Some(FeatureStatus::Error { .. })
    ));
    for id in links.iter().chain([&j]) {
        assert!(
            matches!(report.feature(*id), Some(FeatureStatus::Ok { .. })),
            "{id}: {:?}",
            report.feature(*id)
        );
    }
    let again = Document::from_json(&old.to_json()).unwrap();
    assert_eq!(
        again.data().feature(pj).unwrap().data,
        t.doc.data().feature(pj).unwrap().data
    );
}

#[test]
fn joints_and_drives_saved_without_the_gate_or_the_path_read_the_same() {
    let old = json!({
        "kind": "revolute",
        "moving": {"kind": "body", "root": 1},
        "bodies": [1],
        "origin": [0.0, 0.0, 0.0],
        "axis": [0.0, 0.0, 1.0],
        "drive_by": "link",
        "link_joint": 7,
    });
    let j: Joint = serde_json::from_value(old.clone()).unwrap();
    assert_eq!((j.link_gate, j.link_gate_below), (None, false));
    let again = serde_json::to_value(&j).unwrap();
    assert!(again.get("link_gate").is_none() && again.get("link_gate_at").is_none());
    let drive = json!({
        "slide": false, "origin": [0.0, 0.0, 0.0], "axis": [0.0, 0.0, 1.0], "value": 0.5,
        "bodies": [1], "lead": {"joint": 7, "ratio": 2.0},
    });
    let d: Drive = serde_json::from_value(drive.clone()).unwrap();
    assert!(d.along.is_none() && d.lead.as_ref().unwrap().gate.is_none());
    assert_eq!(serde_json::to_value(&d).unwrap(), drive);
}
