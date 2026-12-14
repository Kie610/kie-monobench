//! 確かめること: 5 種の連動(1 次・ゼネバ・段送り・カム・自在継手)の値を角の表で、自在継手の十字の
//! ピンの軸が両方のヨークのピンの軸に直角のままか、曲線の無い連動の JSON がそのまま読めて値も同じか。

use super::*;
use crate::animation::Lead;
use crate::gear::{CamSegment, MotionLaw};
use kmb_core::FeatureId;

fn deg(d: f64) -> f64 {
    d.to_radians()
}

/// 種類 `kind`・歯数 `teeth`・機構の諸元 `mechanism` の歯車の諸元(ほかは既定)。
fn gear(kind: &str, teeth: u32, mechanism: serde_json::Value) -> GearSpec {
    let spec: GearSpec = serde_json::from_value(serde_json::json!({
        "kind": kind,
        "module": 1.0,
        "pressure_angle": deg(20.0),
        "teeth": teeth,
        "pitch_radius": 10.0,
        "mechanism": mechanism,
    }))
    .unwrap();
    assert_eq!(spec.kind.key(), kind);
    spec
}

fn table(c: &LeadCurve, rows: &[(f64, f64)], to_shown: impl Fn(f64) -> f64) {
    for (x, want) in rows {
        let got = to_shown(c.at(deg(*x)));
        assert!(
            (got - want).abs() < 1e-6,
            "{}: 連動元 {x}° で {got}(期待 {want})",
            c.label()
        );
    }
}

#[test]
fn linear_lead_without_curve_reads_and_computes_as_before() {
    let old = serde_json::json!({"joint": 3, "ratio": -0.5, "second": {"joint": 4, "ratio": 2.0}});
    let l: Lead = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(l.curve, None);
    assert_eq!(
        serde_json::to_value(&l).unwrap(),
        old,
        "曲線の鍵を足さずに書き戻す"
    );
    let v = l.value(|j| Some(if j == FeatureId(3) { 10.0 } else { 1.0 }));
    assert_eq!(v, Some(-5.0 + 2.0));
    assert_eq!(Lead::one(FeatureId(3), 2.0).value(|_| Some(1.5)), Some(3.0));
}

#[test]
fn geneva_dwells_then_indexes_a_quarter_turn_per_drive_turn() {
    // 溝 4 つ・R = 20、C = R / sin 45°(止まりと送りがなめらかにつながる形)
    let c = LeadCurve::Geneva {
        slots: 4,
        drive_radius: 20.0,
        center_distance: 20.0 / deg(45.0).sin(),
        start: PI,
    };
    c.check().unwrap();
    // 置いた形は止まりの真ん中。ピンが入るのは駆動車 135°〜225° の間(係合の真ん中が 180°)
    table(
        &c,
        &[
            (0.0, 0.0),
            (90.0, 0.0),
            (135.0, 0.0),
            (140.0, 0.238_843_016_734),
            (160.0, 9.217_093_022_362),
            (180.0, 45.0),
            (200.0, 80.782_906_977_638),
            (220.0, 89.761_156_983_266),
            (225.0, 90.0),
            (300.0, 90.0),
            (360.0, 90.0),
            (540.0, 135.0),
            (720.0, 180.0),
            (-180.0, -45.0),
        ],
        f64::to_degrees,
    );
}

#[test]
fn escape_wheel_advances_one_tooth_per_pendulum_cycle_in_two_beats() {
    let spec = gear("escape_wheel", 30, serde_json::Value::Null);
    let c = LeadCurve::from_gear(&spec).expect("がんぎ車は段送り");
    c.check().unwrap();
    // 1 歯 = 12°。振り子の半往復(連動元 180°)ごとに半歯 6°、区切りの始めの 1/4 の間に進む
    table(
        &c,
        &[
            (0.0, 0.0),
            (22.5, 3.0),
            (45.0, 6.0),
            (90.0, 6.0),
            (180.0, 6.0),
            (225.0, 12.0),
            (360.0, 12.0),
            (3600.0, 120.0),
            (-90.0, 0.0),
        ],
        f64::to_degrees,
    );
}

#[test]
fn count_wheel_steps_once_per_strike_and_rests_after_each_count() {
    let spec = gear(
        "count_wheel",
        6,
        serde_json::json!({"type": "count_wheel", "counts": [1, 2, 3], "strike_angle": deg(10.0)}),
    );
    let c = LeadCurve::from_gear(&spec).expect("カウントホイールは段送り");
    // 1 打 = 連動元 1 回り。1 打・休み・2 打・休み・3 打・休み で 60° 進んで繰り返す
    let turn = |n: f64| n * 360.0;
    table(
        &c,
        &[
            (turn(1.0), 10.0),
            (turn(2.0), 10.0),
            (turn(3.0), 20.0),
            (turn(4.0), 30.0),
            (turn(5.0), 30.0),
            (turn(8.0), 60.0),
            (turn(9.0), 60.0),
            (turn(10.0), 70.0),
            (turn(1.5), 10.0),
        ],
        f64::to_degrees,
    );
}

#[test]
fn cam_follower_follows_the_displacement_diagram() {
    let seg = |span: f64, lift: f64| CamSegment {
        span: deg(span),
        lift,
        law: MotionLaw::Cycloidal,
    };
    let spec: CamSpec = serde_json::from_value(serde_json::json!({
        "follower": "translating",
        "base_radius": 20.0,
        "segments": [seg(90.0, 10.0), seg(90.0, 0.0), seg(90.0, -10.0), seg(90.0, 0.0)],
    }))
    .unwrap();
    let c = LeadCurve::from_cam(&spec);
    assert!(c.slide(), "直動の従節はスライダ(mm)");
    table(
        &c,
        &[
            (0.0, 0.0),
            (45.0, 5.0),
            (90.0, 10.0),
            (135.0, 10.0),
            (225.0, 5.0),
            (300.0, 0.0),
            (405.0, 5.0),
        ],
        |v| v,
    );
}

#[test]
fn universal_joint_output_follows_tan_over_cos_and_comes_back_each_turn() {
    let c = LeadCurve::Universal {
        shaft_angle: deg(30.0),
        cross: false,
    };
    let a = 49.106_605_350_869;
    table(
        &c,
        &[
            (0.0, 0.0),
            (45.0, a),
            (90.0, 90.0),
            (135.0, 180.0 - a),
            (180.0, 180.0),
            (360.0, 360.0),
            (405.0, 360.0 + a),
        ],
        f64::to_degrees,
    );
}

/// 回転 `a`(ラジアン)を軸 `n`(長さ 1)のまわりに `v` に掛ける(ロドリゲスの式)。
fn turn(v: [f64; 3], n: [f64; 3], a: f64) -> [f64; 3] {
    let (s, c) = a.sin_cos();
    let d = n[0] * v[0] + n[1] * v[1] + n[2] * v[2];
    let x = [
        n[1] * v[2] - n[2] * v[1],
        n[2] * v[0] - n[0] * v[2],
        n[0] * v[1] - n[1] * v[0],
    ];
    [0, 1, 2].map(|i| v[i] * c + x[i] * s + n[i] * d * (1.0 - c))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn universal_joint_cross_keeps_its_pins_square_to_both_yokes() {
    // 入力の軸は Z、出力の軸は X の向きへ β 傾ける。入力のヨークのピンは X、出力のヨークのピンは Y
    let beta = deg(35.0);
    let out_axis = [beta.sin(), 0.0, beta.cos()];
    let output = LeadCurve::Universal {
        shaft_angle: beta,
        cross: false,
    };
    let cross = LeadCurve::Universal {
        shaft_angle: beta,
        cross: true,
    };
    for i in 0..=24 {
        let t1 = deg(15.0 * i as f64);
        // 十字は入力のヨークに乗って回り、入力のピンの軸のまわりに振れる
        let pin_in = turn([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], t1);
        let arm = turn(
            turn([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], t1),
            pin_in,
            cross.at(t1),
        );
        // 出力のヨークのピンは出力の軸のまわりに θ₂ 回る
        let pin_out = turn([0.0, 1.0, 0.0], out_axis, output.at(t1));
        assert!(dot(arm, pin_in).abs() < 1e-9, "十字の 2 本のピンは直角");
        assert!(
            dot(arm, out_axis).abs() < 1e-9,
            "十字のピンは出力の軸に直角"
        );
        assert!(
            dot(arm, pin_out) > 1.0 - 1e-9,
            "十字の出力の側のピンが出力のヨークのピンと重なる({}°)",
            15 * i
        );
    }
}

#[test]
fn curves_survive_json_and_reject_broken_values() {
    for c in [
        LeadCurve::Geneva {
            slots: 6,
            drive_radius: 10.0,
            center_distance: 20.0,
            start: PI,
        },
        LeadCurve::Steps {
            period: PI,
            steps: vec![0.1, 0.0],
            start: 0.0,
        },
        LeadCurve::Universal {
            shaft_angle: 0.3,
            cross: true,
        },
    ] {
        assert_eq!(LeadCurve::from_value(&c.to_value()), Some(c.clone()));
        assert!(!c.reverse_refusal().is_empty());
    }
    let bad = LeadCurve::Geneva {
        slots: 4,
        drive_radius: 30.0,
        center_distance: 20.0,
        start: 0.0,
    };
    assert!(bad.check().is_err());
}
