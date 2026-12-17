//! 確かめること: 機能のデータの読み書き(知らない鍵は誤り、省いた欄は既定)、式の欄の並び、
//! 作れない種類の誤り、歯車のボディのデータ。

use super::*;
use kmb_cad::Exprs;
use kmb_core::Profile;
use serde_json::json;

#[test]
fn unknown_keys_are_errors_and_omitted_fields_take_defaults() {
    let g: Gear = serde_json::from_value(json!({"module": "2 mm", "teeth": "24"})).unwrap();
    assert_eq!(g.kind, GearKind::External);
    assert_eq!(g.pressure_angle, "20 deg");
    assert_eq!(g.x, "0 mm");
    assert!(serde_json::from_value::<Gear>(json!({"modul": "2 mm"})).is_err());
    // 書き戻すと既定の種類と空の欄は省く
    let v = serde_json::to_value(&g).unwrap();
    assert!(v.get("kind").is_none() && v.get("bore").is_none(), "{v}");
}

#[test]
fn every_expression_field_is_listed_for_renaming() {
    let mut g = Gear {
        profile_shift: Some("s".into()),
        backlash: Some("s".into()),
        tip_round: Some("s".into()),
        root_round: Some("s".into()),
        bore: Some("s".into()),
        phase: Some("s".into()),
        pulley_diameter: Some("s".into()),
        pulley_width: Some("s".into()),
        crown_height: Some("s".into()),
        groove_count: Some("s".into()),
        groove_angle: Some("s".into()),
        groove_top_width: Some("s".into()),
        groove_depth: Some("s".into()),
        rope_diameter: Some("s".into()),
        flange_height: Some("s".into()),

        chain_pitch: Some("s".into()),
        roller_diameter: Some("s".into()),
        chain_inner_width: Some("s".into()),
        lightening_count: Some("s".into()),
        lightening_diameter: Some("s".into()),
        lightening_circle: Some("s".into()),
        boss_diameter: Some("s".into()),
        key_width: Some("s".into()),
        key_depth: Some("s".into()),
        rack_length: Some("s".into()),
        rack_back: Some("s".into()),
        outer_diameter: Some("s".into()),
        helix_angle: Some("s".into()),
        mate_teeth: Some("s".into()),
        shaft_angle: Some("s".into()),
        ..Gear::default()
    };
    assert_eq!(g.exprs_mut().len(), 35);
    let mut m = Gear {
        slot_count: Some("s".into()),
        drive_radius: Some("s".into()),
        pin_diameter: Some("s".into()),
        clearance: Some("s".into()),
        lock_radius: Some("s".into()),
        strike_angle: Some("s".into()),
        wheel_diameter: Some("s".into()),
        notch_depth: Some("s".into()),
        notch_width: Some("s".into()),
        tooth_height: Some("s".into()),
        face_angle: Some("s".into()),
        pawl_length: Some("s".into()),
        pawl_width: Some("s".into()),
        pawl_hole: Some("s".into()),
        pivot_angle: Some("s".into()),
        pivot_distance: Some("s".into()),
        ..Gear::default()
    };
    assert_eq!(m.exprs_mut().len(), 5 + 16);
}

#[test]
fn kinds_without_a_shape_yet_say_so() {
    for k in GearKind::ALL {
        let r = kinds::outline(k, &kinds::Params::default());
        assert_eq!(r.is_ok(), kinds::available(k), "{k:?}");
        if let Err(e) = r {
            assert!(e.contains("まだ作れません") && e.contains(k.label()), "{e}");
        }
    }
}

#[test]
fn the_body_reads_its_gear_and_takes_the_default_width() {
    let b: GearBody = serde_json::from_value(json!({"gear": 3})).unwrap();
    assert_eq!(b, GearBody::new(FeatureId(3)));
    assert_eq!(b.width, "");
    assert!(serde_json::from_value::<GearBody>(json!({"gear": 3, "side": "normal"})).is_err());
    let v = serde_json::to_value(&b).unwrap();
    assert_eq!(v, json!({"gear": 3}));
}

#[test]
fn sprocket_outputs_chain_pitch_and_its_default_body_width() {
    use kmb_core::{Document, Edit, FeatureStatus, NullKernel};
    for (data, want_pitch, want_width) in [
        (
            json!({"kind":"sprocket","teeth":"17","bore":"6 mm"}),
            12.7,
            7.95 * 0.93,
        ),
        (
            json!({"kind":"sprocket","teeth":"17","chain":"manual","chain_pitch":"14 mm","roller_diameter":"8 mm","chain_inner_width":"9 mm"}),
            14.0,
            9.0 * 0.95,
        ),
        (json!({"teeth":"20"}), 0.0, 10.0),
    ] {
        let mut doc = Document::new();
        let mut reg = Registry::new();
        register(&mut reg);
        let id = doc
            .apply_edits(
                "輪郭",
                vec![Edit::Insert {
                    type_id: GEAR.into(),
                    name: "輪郭".into(),
                    data,
                }],
            )
            .unwrap()[0];
        let report = doc.recompute(&reg, &NullKernel);
        assert_eq!(report.error_count(), 0, "{report:?}");
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
            panic!("輪郭")
        };
        let spec = GearSpec::from_value(&outputs[GEAR_OUTPUT]).unwrap();
        assert_eq!(spec.chain_pitch.unwrap_or(0.0), want_pitch);
        assert!(spec.face_width.is_none());
        let profile = Profile::from_value(&outputs["profile"]).unwrap();
        let parts = hub::Parts::from_value(&outputs[hub::PARTS_OUTPUT]).unwrap();
        if spec.kind == GearKind::Sprocket {
            assert_eq!(parts.rim, profile);
            assert!(parts.web.is_none() && parts.boss.is_none());
        } else {
            assert_eq!(spec.kind, GearKind::External);
            assert_eq!(parts.rim.regions[0].outer, profile.regions[0].outer);
            assert_eq!(parts.rim.regions[0].holes.len(), 1);
            assert!(parts.web.is_some() && parts.boss.is_none());
        }
        if want_pitch == 12.7 {
            assert_eq!(profile.regions[0].holes.len(), 1);
            assert_eq!(profile.regions[0].holes[0].edges[0].name, "bore");
        }
        if want_pitch > 0.0 {
            assert_eq!(spec.module, 0.0);
        }
        let kmb_core::Value::Scalar(width) = &outputs[DEFAULT_WIDTH_OUTPUT] else {
            panic!("長さ")
        };
        assert_eq!(width.dim, Dim::LENGTH);
        assert!((width.value - want_width).abs() < 1e-12);
    }
}

#[test]
fn omitted_and_empty_body_widths_remain_automatic_but_explicit_width_is_preserved() {
    for data in [json!({"gear":3}), json!({"gear":3,"width":""})] {
        let body: GearBody = serde_json::from_value(data).unwrap();
        assert!(body.width.is_empty());
        assert!(
            body.inputs()
                .unwrap()
                .contains(&output(FeatureId(3), DEFAULT_WIDTH_OUTPUT))
        );
    }
    let body: GearBody = serde_json::from_value(json!({"gear":3,"width":"10 mm"})).unwrap();
    assert_eq!(body.width, "10 mm");
    assert!(
        !body
            .inputs()
            .unwrap()
            .contains(&output(FeatureId(3), DEFAULT_WIDTH_OUTPUT))
    );
}

#[test]
fn default_hub_fields_do_not_change_saved_gear_data() {
    let gear = Gear::default();
    let saved = serde_json::to_value(&gear).unwrap();
    for key in [
        "lightening_count",
        "lightening_diameter",
        "lightening_circle",
        "boss_diameter",
        "keyway",
        "key_width",
        "key_depth",
    ] {
        assert!(saved.get(key).is_none(), "{key}: {saved}");
    }
    assert_eq!(body::Alignment::default(), body::Alignment::Centered);
}

#[test]
fn a_count_expression_rounded_to_an_integer_keeps_every_hole() {
    let mut doc = kmb_core::Document::new();
    let mut reg = Registry::new();
    register(&mut reg);
    let gear = Gear {
        module: "2 mm".into(),
        teeth: "24".into(),
        lightening_count: Some("0.3 / 0.1".into()),
        lightening_diameter: Some("2 mm".into()),
        lightening_circle: Some("20 mm".into()),
        ..Default::default()
    };
    let id = doc
        .apply_edits(
            "穴の数",
            vec![kmb_core::Edit::Insert {
                type_id: GEAR.into(),
                name: "歯車".into(),
                data: serde_json::to_value(gear).unwrap(),
            }],
        )
        .unwrap()[0];
    let report = doc.recompute(&reg, &kmb_core::NullKernel);
    assert_eq!(report.error_count(), 0, "{report:?}");
    let Some(kmb_core::FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
        panic!("輪郭を計算できる");
    };
    let profile = kmb_core::Profile::from_value(&outputs["profile"]).unwrap();
    assert_eq!(profile.regions[0].holes.len(), 3);
}

#[test]
fn keyway_size_fields_are_available_with_the_boolean_enabled() {
    let mut reg = Registry::new();
    register(&mut reg);
    let descriptor = reg.descriptor(GEAR).unwrap();
    let data = json!({"keyway": true});
    for key in ["key_width", "key_depth"] {
        let field = descriptor.fields.iter().find(|f| f.key == key).unwrap();
        assert!(field.applies(&data));
    }
}

fn internal_profile(data: serde_json::Value) -> Result<(Profile, GearSpec), String> {
    let mut doc = kmb_core::Document::new();
    let mut reg = Registry::new();
    register(&mut reg);
    let id = doc
        .apply_edits(
            "内歯車",
            vec![kmb_core::Edit::Insert {
                type_id: GEAR.into(),
                name: "内歯車".into(),
                data,
            }],
        )
        .unwrap()[0];
    let report = doc.recompute(&reg, &kmb_core::NullKernel);
    match report.feature(id).unwrap() {
        kmb_core::FeatureStatus::Ok { outputs, .. } => {
            let profile = Profile::from_value(&outputs["profile"]).unwrap();
            let parts = hub::Parts::from_value(&outputs[hub::PARTS_OUTPUT]).unwrap();
            assert_eq!(parts.rim, profile);
            assert!(parts.web.is_none() && parts.boss.is_none());
            Ok((
                profile,
                GearSpec::from_value(&outputs[GEAR_OUTPUT]).unwrap(),
            ))
        }
        kmb_core::FeatureStatus::Error { message } => Err(message.clone()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn internal_gears_are_a_ring_with_a_clockwise_tooth_hole_and_internal_spec() {
    let (p, spec) = internal_profile(
        json!({"kind":"internal", "module":"2 mm", "teeth":"20", "outer_diameter":"60 mm"}),
    )
    .unwrap();
    assert_eq!(spec.kind, GearKind::Internal);
    assert_eq!(spec.teeth, 20);
    assert_eq!(spec.pitch_radius, 20.0);
    let region = &p.regions[0];
    assert_eq!(region.outer.edges[0].name, "rim");
    assert_eq!(region.holes.len(), 1);
    assert!(region.outer.signed_area() > 0.0 && region.holes[0].signed_area() < 0.0);
    let area = region.outer.signed_area() + region.holes[0].signed_area();
    let pitch_ring = std::f64::consts::PI / 4.0 * (60.0f64.powi(2) - 40.0f64.powi(2));
    assert!(
        (area - pitch_ring).abs() < 0.05 * pitch_ring,
        "{area} vs {pitch_ring}"
    );
}

#[test]
fn an_internal_outer_diameter_is_required_and_the_minimum_is_in_the_error() {
    let base = json!({"kind":"internal", "module":"2 mm", "teeth":"20"});
    assert!(
        internal_profile(base.clone())
            .unwrap_err()
            .contains("輪の外径")
    );
    let mut data = base.clone();
    data["outer_diameter"] = json!("48 mm");
    assert!(
        internal_profile(data.clone())
            .unwrap_err()
            .contains("49.000 mm")
    );
    data["outer_diameter"] = json!("49 mm");
    assert!(
        internal_profile(data.clone()).is_ok(),
        "最小の外径ちょうどは使える"
    );
    data["outer_diameter"] = json!("2 in");
    let (profile, _) = internal_profile(data).unwrap();
    let Segment::Circle { radius, .. } = profile.regions[0].outer.edges[0].segment else {
        panic!("外径の円")
    };
    assert!((radius - 25.4).abs() < 1e-10);

    let mut data = base;
    data["outer_diameter"] = json!("60 mm");
    data["bore"] = json!("2 mm");
    assert!(internal_profile(data).unwrap_err().contains("軸の穴"));
}

#[test]
fn internal_outer_diameter_is_an_expression_for_dependency_and_rename() {
    let mut gear = Gear {
        kind: GearKind::Internal,
        outer_diameter: Some("rim_size".into()),
        ..Gear::default()
    };
    assert!(gear.exprs_mut().iter().any(|v| v.as_str() == "rim_size"));
    let renamed = gear.rename_param("rim_size", "ring_size").unwrap().unwrap();
    assert_eq!(renamed["outer_diameter"], "ring_size");
}

#[test]
fn internal_and_rack_fields_remain_available_for_their_own_kinds() {
    let mut reg = Registry::new();
    register(&mut reg);
    let descriptor = reg.descriptor(GEAR).unwrap();
    for kind in [GearKind::External, GearKind::Internal, GearKind::Rack] {
        let data = json!({"kind":kind.key(),"rack_size":"teeth"});
        let applies = |key: &str| {
            descriptor
                .fields
                .iter()
                .find(|field| field.key == key)
                .unwrap()
                .applies(&data)
        };
        assert!(applies("teeth"));
        assert_eq!(applies("profile_shift"), kind != GearKind::Rack);
        assert_eq!(applies("bore"), kind == GearKind::External);
        assert_eq!(applies("outer_diameter"), kind == GearKind::Internal);
        assert_eq!(applies("rack_size"), kind == GearKind::Rack);
        assert_eq!(applies("rack_back"), kind == GearKind::Rack);
        assert!(!applies("rack_length"));
    }
    let length = json!({"kind":"rack","rack_size":"length"});
    for (key, expected) in [
        ("teeth", false),
        ("rack_length", true),
        ("rack_back", true),
        ("outer_diameter", false),
    ] {
        let field = descriptor
            .fields
            .iter()
            .find(|field| field.key == key)
            .unwrap();
        assert_eq!(field.applies(&length), expected, "{key}");
    }
}

#[test]
fn helical_outline_keeps_normal_spec_and_uses_the_transverse_pitch() {
    let mut doc = kmb_core::Document::new();
    let mut reg = Registry::new();
    register(&mut reg);
    let id = doc
        .apply_edits(
            "はすば",
            vec![kmb_core::Edit::Insert {
                type_id: GEAR.into(),
                name: "はすば".into(),
                data: json!({"module":"2 mm","teeth":"20","helix_angle":"30 deg","hand":"left"}),
            }],
        )
        .unwrap()[0];
    let report = doc.recompute(&reg, &kmb_core::NullKernel);
    assert_eq!(report.error_count(), 0, "{report:?}");
    let Some(kmb_core::FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
        panic!("輪郭")
    };
    let spec = GearSpec::from_value(&outputs[GEAR_OUTPUT]).unwrap();
    assert_eq!(spec.module, 2.0);
    assert!(spec.normal_module);
    assert_eq!(spec.hand, kmb_interchange::gear::Hand::Left);
    assert!((spec.pressure_angle - 20f64.to_radians()).abs() < 1e-12);
    assert!((spec.pitch_radius - 20.0 / 30f64.to_radians().cos()).abs() < 1e-12);
    assert!((spec.helix_angle - 30f64.to_radians()).abs() < 1e-12);
}

#[test]
fn internal_helical_gears_use_transverse_pitch_and_keep_the_circular_rim() {
    for hand in ["right", "left"] {
        let (profile, spec) = internal_profile(json!({
            "kind":"internal", "module":"2 mm", "teeth":"24", "outer_diameter":"70 mm",
            "helix_angle":"25 deg", "hand":hand
        }))
        .unwrap();
        assert_eq!(spec.module, 2.0);
        assert!(spec.normal_module);
        assert!((spec.pitch_radius - 24.0 / 25f64.to_radians().cos()).abs() < 1e-12);
        assert!(
            matches!(profile.regions[0].outer.edges[0].segment, Segment::Circle { radius, .. } if radius == 35.0)
        );
        assert!(profile.regions[0].holes[0].signed_area() < 0.0);
    }
}

#[test]
fn helix_fields_apply_to_external_and_internal_but_not_to_racks() {
    let mut reg = Registry::new();
    register(&mut reg);
    let descriptor = reg.descriptor(GEAR).unwrap();
    for kind in [GearKind::External, GearKind::Internal, GearKind::Rack] {
        let data = json!({"kind":kind.key()});
        for key in ["helix_angle", "hand"] {
            let field = descriptor.fields.iter().find(|f| f.key == key).unwrap();
            assert_eq!(
                field.applies(&data),
                kind != GearKind::Rack,
                "{kind:?} {key}"
            );
        }
    }
    let gear = Gear {
        helix_angle: Some("slope".into()),
        ..Gear::default()
    };
    let renamed = gear.rename_param("slope", "angle").unwrap().unwrap();
    assert_eq!(renamed["helix_angle"], "angle");
}

#[test]
fn the_center_groove_field_is_available_when_herringbone_is_enabled() {
    let mut reg = Registry::new();
    body::register(&mut reg);
    let descriptor = reg.descriptor(GEAR_BODY).unwrap();
    let groove = descriptor
        .fields
        .iter()
        .find(|f| f.key == "groove")
        .unwrap();
    assert!(
        groove.applies(&json!({"herringbone":true})),
        "やまばを入れた時に中央の溝の幅を指定できる"
    );
}

#[test]
fn default_rack_parts_keep_the_finite_placed_profile() {
    let (profile, spec) = internal_profile(json!({
        "kind":"rack", "module":"2 mm", "teeth":"12", "rack_back":"5 mm",
        "phase":"30 deg", "x":"7 mm", "y":"11 mm"
    }))
    .unwrap();
    assert_eq!(spec.kind, GearKind::Rack);
    assert_eq!(spec.pitch_radius, 0.0);
    assert!(profile.regions[0].holes.is_empty());
    assert!(profile.regions[0].outer.signed_area().is_finite());
}

#[test]
fn hub_options_are_external_only_and_do_not_replace_other_profiles() {
    for kind in ["internal", "rack"] {
        let data = json!({"kind":kind, "outer_diameter":"60 mm", "boss_diameter":"6 mm"});
        assert!(internal_profile(data).unwrap_err().contains("平歯車で指定"));
    }
    let mut reg = Registry::new();
    register(&mut reg);
    for field in &reg.descriptor(GEAR).unwrap().fields {
        if [
            "lightening_count",
            "lightening_diameter",
            "lightening_circle",
            "boss_diameter",
            "keyway",
            "key_width",
            "key_depth",
        ]
        .contains(&field.key.as_str())
        {
            assert!(field.applies(&json!({"kind":"external"})), "{}", field.key);
            assert!(!field.applies(&json!({"kind":"internal"})), "{}", field.key);
            assert!(!field.applies(&json!({"kind":"rack"})), "{}", field.key);
        }
    }
}

#[test]
fn pulley_profiles_contain_the_axis_and_curves_stay_perpendicular_to_it() {
    use kmb_core::{Document, Edit, FeatureStatus, NullKernel};
    for kind in [
        GearKind::FlatPulley,
        GearKind::VPulley,
        GearKind::RopeSheave,
    ] {
        let mut reg = Registry::new();
        register(&mut reg);
        let mut doc = Document::new();
        let data = serde_json::to_value(Gear {
            kind,
            plane: PlaneRef::OriginYz,
            pulley_diameter: Some("80 mm".into()),
            pulley_width: Some("30 mm".into()),
            x: "7 mm".into(),
            y: "11 mm".into(),
            phase: Some("30 deg".into()),
            ..Default::default()
        })
        .unwrap();
        let id = doc
            .apply_edits(
                "輪郭",
                vec![Edit::Insert {
                    type_id: GEAR.into(),
                    name: "車".into(),
                    data,
                }],
            )
            .unwrap()[0];
        let report = doc.recompute(&reg, &NullKernel);
        assert_eq!(report.error_count(), 0, "{report:?}");
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
            panic!("輪郭")
        };
        let profile = Profile::from_value(&outputs["profile"]).unwrap();
        let curves = Curves::from_value(&outputs["curves"]).unwrap();
        let spec = GearSpec::from_value(&outputs[GEAR_OUTPUT]).unwrap();
        assert_eq!(spec.kind, kind);
        assert_eq!(spec.module, 0.0);
        assert_eq!(spec.teeth, 0);
        assert_eq!(spec.pitch_radius, 40.0);
        assert_eq!(profile.plane.y_axis, spec.axis.direction);
        assert_eq!(profile.plane.origin, Plane::YZ.to_world([7.0, 11.0]));
        assert!((spec.phase - 30f64.to_radians()).abs() < 1e-12);
        for i in 0..3 {
            let expected = Plane::YZ.x_axis[i] * 30f64.to_radians().cos()
                + Plane::YZ.y_axis[i] * 30f64.to_radians().sin();
            assert!((profile.plane.x_axis[i] - expected).abs() < 1e-12);
        }
        assert_eq!(curves.plane.normal(), spec.axis.direction);
        assert_eq!(curves.segments.len(), 1);
        assert!(matches!(curves.segments[0], Segment::Circle { .. }));
        assert!(
            kmb_core::warnings_of(outputs)
                .iter()
                .any(|s| s.contains("軸断面") && s.contains("2D"))
        );
    }
}

#[test]
fn the_seven_integrated_kinds_keep_their_own_fields() {
    let mut reg = Registry::new();
    register(&mut reg);
    let fields = reg.descriptor(GEAR).unwrap();
    for kind in [
        GearKind::External,
        GearKind::Internal,
        GearKind::Rack,
        GearKind::Sprocket,
        GearKind::FlatPulley,
        GearKind::VPulley,
        GearKind::RopeSheave,
    ] {
        assert!(kinds::available(kind));
        let data = json!({"kind":kind.key(),"rack_size":"teeth"});
        let on = |key| fields.field_at(key).unwrap().applies(&data);
        assert_eq!(
            on("module"),
            matches!(
                kind,
                GearKind::External | GearKind::Internal | GearKind::Rack
            ),
            "{kind:?}"
        );
        assert_eq!(on("teeth"), !kind.is_pulley(), "{kind:?}");
        assert_eq!(
            on("bore"),
            matches!(kind, GearKind::External | GearKind::Sprocket) || kind.is_pulley(),
            "{kind:?}"
        );
        assert_eq!(on("outer_diameter"), kind == GearKind::Internal, "{kind:?}");
        assert_eq!(
            on("lightening_count"),
            kind == GearKind::External,
            "{kind:?}"
        );
        assert_eq!(on("boss_diameter"), kind == GearKind::External, "{kind:?}");
        assert_eq!(on("chain"), kind == GearKind::Sprocket, "{kind:?}");
        assert!(!on("rack_length"), "歯数で指定するラックの長さは隠す");
        assert_eq!(on("pulley_diameter"), kind.is_pulley(), "{kind:?}");
        assert_eq!(on("groove_count"), kind == GearKind::VPulley, "{kind:?}");
        assert_eq!(
            on("rope_diameter"),
            kind == GearKind::RopeSheave,
            "{kind:?}"
        );
    }
}

#[test]
fn every_integrated_outline_exports_finite_parts_in_the_same_placement() {
    use kmb_core::{Document, Edit, FeatureStatus, NullKernel};
    let mut reg = Registry::new();
    register(&mut reg);
    for kind in [
        GearKind::External,
        GearKind::Internal,
        GearKind::Rack,
        GearKind::Sprocket,
        GearKind::FlatPulley,
        GearKind::VPulley,
        GearKind::RopeSheave,
    ] {
        let mut doc = Document::new();
        let g = Gear {
            kind,
            teeth: "12".into(),
            plane: PlaneRef::OriginYz,
            outer_diameter: (kind == GearKind::Internal).then(|| "40 mm".into()),
            x: "7 mm".into(),
            y: "11 mm".into(),
            phase: Some("30 deg".into()),
            ..Default::default()
        };
        let id = doc
            .apply_edits(
                "輪郭",
                vec![Edit::Insert {
                    type_id: GEAR.into(),
                    name: "輪郭".into(),
                    data: serde_json::to_value(g).unwrap(),
                }],
            )
            .unwrap()[0];
        let report = doc.recompute(&reg, &NullKernel);
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
            panic!("{kind:?}: {report:?}")
        };
        let profile = Profile::from_value(&outputs["profile"]).unwrap();
        let parts = hub::Parts::from_value(&outputs[hub::PARTS_OUTPUT]).unwrap();
        if kind == GearKind::External {
            assert_eq!(parts.rim.plane, profile.plane);
            assert_eq!(parts.rim.regions[0].outer, profile.regions[0].outer);
            assert!(
                !parts.rim.regions[0].holes.is_empty(),
                "リムの内側は腕に渡す"
            );
            let web = parts.web.as_ref().expect("平歯車の腕の領域");
            assert_eq!(web.plane, profile.plane);
            assert!(parts.boss.is_none());
        } else {
            assert_eq!(
                parts.rim, profile,
                "分割しない種類は全profileを渡す: {kind:?}"
            );
            assert!(parts.web.is_none() && parts.boss.is_none());
        }
        for placed in std::iter::once(&profile)
            .chain(std::iter::once(&parts.rim))
            .chain(parts.web.iter())
            .chain(parts.boss.iter())
        {
            for edge in placed
                .regions
                .iter()
                .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
                .flat_map(|r| &r.edges)
            {
                assert!(
                    edge.from_point()
                        .into_iter()
                        .chain(edge.to_point())
                        .all(f64::is_finite),
                    "{kind:?}"
                );
            }
            assert!(
                placed
                    .plane
                    .origin
                    .into_iter()
                    .chain(placed.plane.x_axis)
                    .chain(placed.plane.y_axis)
                    .all(f64::is_finite)
            );
        }
    }
}

#[test]
fn old_data_keeps_default_disk_and_rectangle_without_new_serialized_keys() {
    let g: Gear = serde_json::from_value(json!({"module":"2 mm","teeth":"24"})).unwrap();
    let value = serde_json::to_value(g).unwrap();
    for key in [
        "web_form",
        "spoke_count",
        "spoke_root_width",
        "spoke_tip_width",
        "spoke_curve",
        "spoke_curve_angle",
        "spoke_root_round",
        "rim_width",
    ] {
        assert!(value.get(key).is_none(), "{key}");
    }
    let body: GearBody = serde_json::from_value(json!({"gear":3})).unwrap();
    assert_eq!(body.spoke_section, SpokeSection::Rectangle);
    assert!(
        serde_json::to_value(body)
            .unwrap()
            .get("spoke_section")
            .is_none()
    );
    // Inactive arm expressions must not change any of the seven outline kinds.
    for kind in GearKind::ALL
        .into_iter()
        .filter(|kind| kinds::available(*kind))
    {
        let mut legacy = Gear {
            kind,
            ..Default::default()
        };
        if kind == GearKind::Internal {
            legacy.outer_diameter = Some("40 mm".into());
        }
        let mut inactive = legacy.clone();
        inactive.spoke_count = Some("hidden_count".into());
        inactive.spoke_root_width = Some("hidden_width".into());
        inactive.spoke_tip_width = Some("hidden_tip".into());
        inactive.spoke_curve = SpokeCurve::Curved;
        inactive.spoke_curve_angle = Some("hidden_angle".into());
        inactive.spoke_root_round = Some("hidden_round".into());
        let evaluate = |gear: Gear| {
            let mut doc = kmb_core::Document::new();
            let mut reg = Registry::new();
            register(&mut reg);
            let id = doc
                .apply_edits(
                    "輪郭",
                    vec![kmb_core::Edit::Insert {
                        type_id: GEAR.into(),
                        name: "輪郭".into(),
                        data: serde_json::to_value(gear).unwrap(),
                    }],
                )
                .unwrap()[0];
            let report = doc.recompute(&reg, &kmb_core::NullKernel);
            assert_eq!(report.error_count(), 0, "{kind:?}: {report:?}");
            let kmb_core::FeatureStatus::Ok { outputs, .. } = report.feature(id).unwrap() else {
                unreachable!()
            };
            let parts = hub::Parts::from_value(&outputs[hub::PARTS_OUTPUT]).unwrap();
            assert!(parts.spokes.is_none());
            outputs.clone()
        };
        assert_eq!(evaluate(legacy), evaluate(inactive), "{kind:?}");
    }
}

#[test]
fn hidden_spoke_expressions_do_not_create_inputs_but_remain_renameable() {
    let mut gear = Gear {
        spoke_root_width: Some("not_defined".into()),
        spoke_curve_angle: Some("also_missing".into()),
        ..Default::default()
    };
    assert!(gear.inputs().unwrap().is_empty());
    let changed = gear.rename_param("not_defined", "width").unwrap().unwrap();
    assert_eq!(changed["spoke_root_width"], "width");
    gear.web_form = WebForm::Spokes;
    assert!(!gear.inputs().unwrap().is_empty());
}

/// 確かめること: 歯車の輪郭の種類の欄は、どの種類(一覧に隠した作れない種類も)にも互いに違う絵の
/// 名前を持つ。種類を足したら絵の名前も書かないと、この試験とコンパイル(`kind_icon` の match)が落ちる。
#[test]
fn every_kind_choice_names_its_own_picture() {
    let mut reg = kmb_core::Registry::new();
    register(&mut reg);
    let d = reg.descriptor(GEAR).unwrap();
    let f = d.fields.iter().find(|f| f.key == "kind").unwrap();
    let kmb_core::FieldKind::Choice { choices } = &f.kind else {
        panic!("種類は選ぶ欄");
    };
    assert_eq!(choices.len(), GearKind::ALL.len());
    let mut seen = std::collections::HashSet::new();
    for c in choices {
        assert!(!c.icon.is_empty(), "{} に絵が無い", c.value);
        assert!(seen.insert(c.icon.clone()), "{} の絵が重なる", c.value);
    }
}

/// 歯車の機能を 1 つだけ置いて再計算し、輪郭か誤りの文を返す。
fn profile_of(data: serde_json::Value) -> Result<Profile, String> {
    let mut doc = kmb_core::Document::new();
    let mut reg = Registry::new();
    register(&mut reg);
    let id = doc
        .apply_edits(
            "歯車",
            vec![kmb_core::Edit::Insert {
                type_id: GEAR.into(),
                name: "歯車".into(),
                data,
            }],
        )
        .unwrap()[0];
    let report = doc.recompute(&reg, &kmb_core::NullKernel);
    match report.feature(id).unwrap() {
        kmb_core::FeatureStatus::Ok { outputs, .. } => {
            Ok(Profile::from_value(&outputs["profile"]).unwrap())
        }
        kmb_core::FeatureStatus::Error { message } => Err(message.clone()),
        other => panic!("{other:?}"),
    }
}

/// 1 枚目の歯の右の歯面がピッチ円(半径 `r`)を横切る点の、中心からの角(歯の中心から測る)。
fn flank_angle_on_pitch(p: &Profile, r: f64, hole: bool) -> f64 {
    let ring = if hole {
        &p.regions[0].holes[0]
    } else {
        &p.regions[0].outer
    };
    let cross = ring
        .edges
        .iter()
        .filter(|e| e.name.starts_with("t0:r") && e.name[4..].chars().all(|c| c.is_ascii_digit()))
        .flat_map(|e| e.polyline(200_000))
        .min_by(|a, b| {
            (a[0].hypot(a[1]) - r)
                .abs()
                .total_cmp(&(b[0].hypot(b[1]) - r).abs())
        })
        .unwrap();
    -cross[1].atan2(cross[0])
}

fn with(base: &serde_json::Value, key: &str, value: &str) -> serde_json::Value {
    let mut d = base.clone();
    d[key] = json!(value);
    d
}

/// 遊び(相手との組の円周方向の遊び)を入れると、この歯車の歯はピッチ円の上で遊びの半分だけ薄くなる。
/// 2 枚とも同じ値にすると、組の遊びが入れた値になる。
#[test]
fn backlash_thins_an_external_tooth_by_half_on_the_pitch_circle() {
    let base = json!({"module": "2 mm", "teeth": "20"});
    let r = 20.0;
    let full = 2.0 * r * flank_angle_on_pitch(&profile_of(base.clone()).unwrap(), r, false);
    let thin = 2.0
        * r
        * flank_angle_on_pitch(
            &profile_of(with(&base, "backlash", "0.2 mm")).unwrap(),
            r,
            false,
        );
    assert!((full - thin - 0.1).abs() < 1e-3, "歯厚 {full} → {thin}");
    // 設定の単位(in)の式でも長さとして読む
    let inch = 2.0
        * r
        * flank_angle_on_pitch(
            &profile_of(with(&base, "backlash", "0.01 in")).unwrap(),
            r,
            false,
        );
    assert!((full - inch - 0.127).abs() < 1e-3, "歯厚 {full} → {inch}");
}

/// 内歯車も内向きの歯がピッチ円の上で遊びの半分だけ薄くなる(歯溝がその分広がる)。
#[test]
fn backlash_thins_an_internal_tooth_by_half_on_the_pitch_circle() {
    let base =
        json!({"kind": "internal", "module": "2 mm", "teeth": "40", "outer_diameter": "100 mm"});
    let r = 40.0;
    // 区間の名前は穴でなく内向きの歯を指す(1 枚目の歯が X 軸の上)
    let full = 2.0 * r * flank_angle_on_pitch(&profile_of(base.clone()).unwrap(), r, true);
    let thin = 2.0
        * r
        * flank_angle_on_pitch(
            &profile_of(with(&base, "backlash", "0.2 mm")).unwrap(),
            r,
            true,
        );
    assert!((full - thin - 0.1).abs() < 1e-3, "歯厚 {full} → {thin}");
}

/// 遊びの限度: 負の値と、ピッチ円の上の歯厚(転位なしなら円ピッチの半分)を越える値は理由と限度を言って断る。
/// ねじれ角のある歯車は正面の断面の歯厚で測る。遊びを持たない種類・歯形に入れても断る。
#[test]
fn backlash_beyond_the_limits_is_refused_with_the_limit() {
    let base = json!({"module": "2 mm", "teeth": "20"});
    let e = profile_of(with(&base, "backlash", "-0.1 mm")).unwrap_err();
    assert!(e.contains("遊び") && e.contains("0 mm 以上"), "{e}");
    let e = profile_of(with(&base, "backlash", "3.2 mm")).unwrap_err();
    assert!(e.contains("遊び") && e.contains("3.142 mm"), "{e}");
    let e = profile_of(with(&base, "backlash", "2 deg")).unwrap_err();
    assert!(e.contains("遊び"), "{e}");
    let e = profile_of(
        json!({"module": "2 mm", "teeth": "20", "tooth_form": "cycloid", "backlash": "0.2 mm"}),
    )
    .unwrap_err();
    assert!(e.contains("遊び"), "{e}");
    let e =
        profile_of(json!({"kind": "worm", "module": "2 mm", "backlash": "0.2 mm"})).unwrap_err();
    assert!(e.contains("遊び"), "{e}");
    // ねじれ角 30 deg: 正面のモジュール 2 / cos 30° → 歯厚 π × 2.309 / 2 = 3.628 mm までは入る
    assert!(
        profile_of(
            json!({"module": "2 mm", "teeth": "40", "helix_angle": "30 deg", "backlash": "0.5 mm"})
        )
        .is_ok()
    );
}

/// 遊びの欄は長さの欄で、インボリュートの外歯・内歯・ラック・かさ歯車に出る。空の欄は保存しない(古い文書は遊び 0)。
#[test]
fn the_backlash_field_is_a_length_for_involute_teeth_and_is_not_saved_when_empty() {
    let mut reg = Registry::new();
    register(&mut reg);
    let descriptor = reg.descriptor(GEAR).unwrap();
    let field = descriptor
        .fields
        .iter()
        .find(|f| f.key == "backlash")
        .unwrap();
    for kind in GearKind::ALL {
        let data = json!({"kind": kind.key()});
        assert_eq!(
            field.applies(&data),
            matches!(
                kind,
                GearKind::External | GearKind::Internal | GearKind::Rack | GearKind::Bevel
            ),
            "{kind:?}"
        );
    }
    assert!(!field.applies(&json!({"tooth_form": "cycloid"})));
    let g: Gear = serde_json::from_value(json!({"teeth": "20"})).unwrap();
    assert_eq!(g.backlash, None);
    assert!(serde_json::to_value(&g).unwrap().get("backlash").is_none());
    let g = Gear {
        backlash: Some("play".into()),
        ..Gear::default()
    };
    assert_eq!(
        g.rename_param("play", "gap").unwrap().unwrap()["backlash"],
        "gap"
    );
}
