//! クラッチ(kmb-cad-gear の機構)のボディの試験。確かめること: 切りの位置で固定の側と動く側が
//! 重ならないこと、動く側を入りの位置へ動かすと歯どうしが重ならず隙間なく埋まること(2 つの
//! 体積の和が輪の体積と等しい)、摩擦板が重ならずに板の数だけの体積を持つこと。

use super::tests::{TestKernel, assert_ok, close, registry};
use kmb_core::kernel::{BooleanOp, ShapeHandle, translation};
use kmb_core::{FeatureStatus, Payload, Value};
use kmb_samples::sample::DocBuilder;
use std::f64::consts::PI;

/// 固定の側と動く側のボディ、入りまでの動き。
fn bodies(k: &TestKernel, data: serde_json::Value) -> Option<(ShapeHandle, ShapeHandle, f64)> {
    let mut b = DocBuilder::new();
    let c = b.feature(kmb_cad_gear::mech::clutch::CLUTCH, "クラッチ", data);
    let m = b.feature(
        kmb_cad_gear::mech::clutch::CLUTCH_MOVING,
        "クラッチの動く側",
        serde_json::json!({ "clutch": c }),
    );
    let mut doc = b.finish("クラッチ");
    let mut reg = registry();
    kmb_cad_gear::mech::register(&mut reg);
    let report = doc.recompute(&reg, &**k);
    if k.is_truck() {
        // 歯の付いた円板の和は truck では作れないことがある(対応していない誤りでもよい)
        return None;
    }
    assert_ok(&report);
    let body = |id| {
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(id) else {
            unreachable!()
        };
        (
            outputs.clone(),
            match outputs["body"] {
                Value::Shape(s) => s,
                _ => unreachable!(),
            },
        )
    };
    let (out, fixed) = body(c);
    let (_, moving) = body(m);
    let spec = kmb_interchange::gear::CouplingSpec::from_value(&out["coupling"]).unwrap();
    assert_eq!(spec.input.direction, [0.0, 0.0, 1.0]);
    Some((fixed, moving, spec.engage_travel))
}

fn volume(k: &TestKernel, s: ShapeHandle) -> f64 {
    k.mass(s).unwrap().volume
}

/// 2 つが重ならなければ、和の体積は体積の和。
fn union_volume(k: &TestKernel, a: ShapeHandle, b: ShapeHandle) -> f64 {
    volume(k, k.boolean(BooleanOp::Union, a, b).unwrap())
}

#[test]
fn dog_clutch_teeth_clear_when_open_and_fill_the_ring_when_engaged() {
    for form in ["square", "triangle"] {
        let k = TestKernel::new();
        let Some((fixed, moving, travel)) = bodies(
            &k,
            serde_json::json!({"kind":"dog","teeth":"12","form":form,
                "outer_diameter":"40 mm","inner_diameter":"16 mm",
                "tooth_height":"3 mm","gap":"1 mm","thickness":"5 mm"}),
        ) else {
            kmb_contract::skip!("クラッチのボディは SMLib で確かめる");
        };
        assert!((travel - 4.0).abs() < 1e-12);
        let ring = PI * (20.0f64.powi(2) - 8.0f64.powi(2));
        let (vf, vm) = (volume(&k, fixed), volume(&k, moving));
        // 歯は輪のちょうど半分を占める
        let half = ring * (5.0 + 1.5);
        assert!(close(vf, half, 2e-3), "{form}: 固定の側 {vf} 理論 {half}");
        assert!(close(vm, half, 2e-3), "{form}: 動く側 {vm} 理論 {half}");
        // 切りの位置: 重ならない(軸の向きの外形もすき間だけ離れる)
        let (fmin, fmax) = k.bounds(fixed).unwrap();
        let (mmin, _) = k.bounds(moving).unwrap();
        assert!(fmin[2].abs() < 1e-4 && (mmin[2] - fmax[2] - 1.0).abs() < 1e-4);
        assert!(close(union_volume(&k, fixed, moving), vf + vm, 1e-4));
        // 入りの位置: 2 つは高さ 13 mm の輪の中に収まり、体積の和が輪の体積に等しい。重ならなければ
        // 隙間も無い。斜面どうしがぴったり重なる所のブーリアンはカーネルが解けないことがあるので、
        // 重なりは入りの 0.01 mm 手前で確かめる(歯が重なっていれば手前でもほぼ同じ体積が重なる)。
        assert!(
            close(vf + vm, ring * 13.0, 2e-3),
            "{form}: 和 {} 輪 {}",
            vf + vm,
            ring * 13.0
        );
        let engaged = k
            .transform(moving, &translation([0.0, 0.0, -(travel - 0.01)]), "")
            .unwrap();
        let (emin, _) = k.bounds(engaged).unwrap();
        assert!((emin[2] - 5.01).abs() < 1e-4, "{form}: 歯の先 {emin:?}");
        let joined = union_volume(&k, fixed, engaged);
        // 三角の歯の斜面はロフトの曲面の近似の分(厚さにして約 0.002 mm)だけ重なりうる
        let tol = if form == "square" { 1e-6 } else { 5e-4 };
        assert!(
            close(joined, vf + vm, tol),
            "{form}: 重なり {}",
            vf + vm - joined
        );
    }
}

#[test]
fn friction_plates_do_not_overlap_and_close_up_when_engaged() {
    let k = TestKernel::new();
    let Some((fixed, moving, travel)) = bodies(
        &k,
        serde_json::json!({"kind":"friction","plates":"5",
            "outer_diameter":"48 mm","inner_diameter":"12 mm",
            "plate_thickness":"2 mm","gap":"1 mm"}),
    ) else {
        kmb_contract::skip!("クラッチのボディは SMLib で確かめる");
    };
    assert!((travel - 1.0).abs() < 1e-12);
    let (ri, ro) = (6.0f64, 24.0f64);
    let w = (ro - ri) / 6.0;
    let annulus = |a: f64, b: f64| PI * (b * b - a * a);
    // 内の側: 板 3 枚(0・2・4)と内径の筒(板 4 の上端 14 mm まで)。板と筒の重なりは筒の側で数える
    let inner = 3.0 * 2.0 * annulus(ri + w, ro - w) + 14.0 * annulus(ri, ri + w);
    // 外の側: 板 2 枚(1・3)と外径の筒(板 1 の下端 3 mm から板 3 の上端 11 mm まで)
    let outer = 2.0 * 2.0 * annulus(ri + w, ro - w) + 8.0 * annulus(ro - w, ro);
    let (vf, vm) = (volume(&k, fixed), volume(&k, moving));
    assert!(close(vm, inner, 2e-3), "内の側 {vm} 理論 {inner}");
    assert!(close(vf, outer, 2e-3), "外の側 {vf} 理論 {outer}");
    assert!(close(union_volume(&k, fixed, moving), vf + vm, 1e-4));
    let engaged = k
        .transform(moving, &translation([0.0, 0.0, -travel]), "")
        .unwrap();
    assert!(close(union_volume(&k, fixed, engaged), vf + vm, 1e-4));
}
