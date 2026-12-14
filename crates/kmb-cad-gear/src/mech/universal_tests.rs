//! 確かめること: 既定の寸法で形が決まること、交わる角の上限とピンが二股に入らない時の入力の誤り、
//! β = 0 で出力の軸が入力の軸と一直線になること、操作が 3 つのボディを 1 つの宣言で足すこと。

use super::*;

fn frame() -> Frame {
    Frame {
        center: [0.0, 0.0, 50.0],
        axis: [0.0, 0.0, 1.0],
        bend: [1.0, 0.0, 0.0],
    }
}

#[test]
fn default_dimensions_fit_the_pins_into_the_forks() {
    let l = layout(Dims::default()).unwrap();
    assert!(
        l.prong_inner < l.pin_tip && l.pin_tip <= l.prong_outer,
        "{l:?}"
    );
    assert!(l.prong_half_width < l.prong_inner && l.block < l.prong_inner);
    // 胴は、もう一方の板が 45 deg まで傾いても届かない所から始まる
    let reach = l.radius.hypot(l.prong_reach);
    assert!(l.hub_start > reach && l.hub_end < l.dims.yoke_length);
}

#[test]
fn a_steep_angle_and_pins_that_miss_the_fork_are_input_errors() {
    for (dims, want) in [
        (
            Dims {
                shaft_angle: 46f64.to_radians(),
                ..Dims::default()
            },
            "交わる角",
        ),
        (
            Dims {
                shaft_angle: -5f64.to_radians(),
                ..Dims::default()
            },
            "交わる角",
        ),
        (
            Dims {
                pin_length: 40.0,
                ..Dims::default()
            },
            "二股に入りません",
        ),
        (
            Dims {
                pin_length: 10.0,
                ..Dims::default()
            },
            "二股に入りません",
        ),
        (
            Dims {
                pin_diameter: 14.0,
                ..Dims::default()
            },
            "二股に入りません",
        ),
        (
            Dims {
                shaft_diameter: 30.0,
                ..Dims::default()
            },
            "軸の径",
        ),
        (
            Dims {
                yoke_length: 20.0,
                ..Dims::default()
            },
            "ヨークの長さ",
        ),
    ] {
        let e = layout(dims).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    assert!(
        layout(Dims {
            shaft_angle: 45f64.to_radians(),
            ..Dims::default()
        })
        .is_ok()
    );
}

#[test]
fn at_zero_angle_the_output_axis_lines_up_with_the_input_axis() {
    let l = layout(Dims {
        shaft_angle: 0.0,
        ..Dims::default()
    })
    .unwrap();
    let (_, spec) = parts(&l, &frame());
    assert_eq!(spec.output.direction, spec.input.direction);
    assert_eq!(spec.output.origin, spec.input.origin);
    assert_eq!(spec.kind, CouplingKind::UniversalJoint);
    for deg in [0.0, 30.0, 75.0, 200.0] {
        let a = f64::to_radians(deg);
        assert!((spec.output_angle(a) - a).abs() < 1e-12);
    }
}

#[test]
fn the_output_axis_leans_by_the_shaft_angle_and_pins_stay_square() {
    for deg in [10.0, 20.0, 45.0] {
        let l = layout(Dims {
            shaft_angle: f64::to_radians(deg),
            ..Dims::default()
        })
        .unwrap();
        let f = frame();
        let (_, spec) = parts(&l, &f);
        let d = spec.output.direction;
        let cos = d[2];
        assert!((cos - f64::to_radians(deg).cos()).abs() < 1e-12);
        let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        // 2 組のピンは互いに直角で、それぞれ自分の軸に直角
        assert!(dot(f.bend, f.output_pins()).abs() < 1e-12);
        assert!(dot(f.output_pins(), d).abs() < 1e-12);
        assert!(dot(spec.output.reference, d).abs() < 1e-12);
    }
}

#[test]
fn the_action_adds_three_bodies_from_one_declaration_and_refuses_bad_values() {
    use kmb_core::{Context, Document, Edit, Extensions, Outcome};
    use std::sync::Arc;
    let mut reg = Registry::new();
    register(&mut reg);
    let mut doc = Document::new();
    let kernel: Arc<dyn kmb_core::Kernel> = Arc::new(kmb_core::NullKernel);
    let report = doc.recompute(&reg, &*kernel);
    let ext = Extensions(vec![Arc::new(JointCommands)]);
    let args = serde_json::json!({"plane":"yz","point":[0.0,10.0,20.0],"shaft_angle":30.0});
    let mut cx = Context::new(doc.data(), &report, &reg, &kernel);
    cx.args = &args;
    let Outcome::Change { edits, .. } = ext.run(JOINT_ADD, &cx).unwrap() else {
        panic!("自在継手を追加")
    };
    assert_eq!(edits.len(), 3);
    let Edit::Insert { type_id, data, .. } = &edits[0] else {
        panic!("自在継手")
    };
    assert_eq!(type_id, JOINT);
    let j: UniversalJoint = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(j.plane, kmb_cad::plane::PlaneRef::OriginYz);
    assert_eq!((j.x.as_str(), j.y.as_str()), ("10 mm", "20 mm"));
    assert_eq!(j.shaft_angle, "30 deg");
    for (edit, part) in edits[1..].iter().zip(["cross", "output_yoke"]) {
        let Edit::Insert { type_id, data, .. } = edit else {
            panic!("部品")
        };
        assert_eq!(type_id, JOINT_PART);
        assert_eq!(data["part"], part);
        assert_eq!(data["joint"], serde_json::json!({"$new":0}));
    }
    for args in [
        serde_json::json!({"shaft_angel":20}),
        serde_json::json!({"shaft_angle":50}),
        serde_json::json!({"pin_length":40}),
    ] {
        let mut cx = Context::new(doc.data(), &report, &reg, &kernel);
        cx.args = &args;
        assert!(ext.run(JOINT_ADD, &cx).is_err(), "{args}");
    }
}
