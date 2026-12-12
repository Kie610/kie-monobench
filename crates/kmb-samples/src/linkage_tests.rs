//! 輪になる機構の見本(四節リンク・スライダクランク)を計算して確かめる。

use crate::linkage::{
    FOUR_BAR, Linkage, SLIDER_CRANK, four_bar, four_bar_points, slider_crank, slider_crank_points,
};
use kmb_asm::{AsmCommands, NEW_JOINT, Origin};
use kmb_core::{
    Context, Document, Extension, FacePick, FeatureId, FeatureStatus, Op, Outcome, RecomputeReport,
    Transaction,
};
use kmb_interchange::animation;
use serde_json::json;

use kmb_core::{Kernel, Registry};
use std::sync::{Arc, LazyLock};

static REG: LazyLock<Registry> = LazyLock::new(kmb_bundle::registry);

thread_local! {
    /// 文書の形はカーネルの中に持ち、計算し直すと使わなくなった形を片付けるので、1 つの文書は同じ
    /// カーネルで計算し続け、ほかの試験(別の糸)とは分ける。
    static KERNEL: Arc<dyn Kernel> = kmb_bundle::kernel();
}

fn kernel() -> Arc<dyn Kernel> {
    KERNEL.with(Arc::clone)
}

fn recompute(doc: &mut Document) -> RecomputeReport {
    doc.recompute(&REG, kernel().as_ref())
}

/// ジョイント `id` の欄 `key` を `expr` にして計算し直す。
fn set(doc: &mut Document, id: FeatureId, key: &str, expr: &str) -> RecomputeReport {
    let mut data = doc.data().feature(id).unwrap().data.clone();
    data[key] = json!(expr);
    doc.apply(Transaction::new(
        "値",
        vec![Op::SetFeatureData { id, data }],
    ))
    .unwrap();
    recompute(doc)
}

/// ジョイントの操作(画面の「位置のままのジョイント」)を、動かすボディ `moving` の `at` を通る
/// 軸 `axis` と土台のボディ `base` で流し、足した機能を返す。
fn joint_action(
    doc: &mut Document,
    report: &RecomputeReport,
    moving: FeatureId,
    at: [f64; 2],
    axis: [f64; 3],
    base: FeatureId,
) -> Vec<FeatureId> {
    let k = kernel();
    let origin = Origin {
        feature: moving,
        point: [at[0], at[1], 0.0],
        axis,
        at: None,
    };
    let args = json!({"moving": "f", "origin": origin, "base": "f"});
    let pick = FacePick {
        feature: base,
        face: "f".into(),
    };
    let cx = Context {
        args: &args,
        picked: Some(&pick),
        ..Context::new(doc.data(), report, &REG, &k)
    };
    let Some(Ok(Outcome::Change { label, edits })) = AsmCommands.run(NEW_JOINT, &cx) else {
        panic!("ジョイントを作れない");
    };
    doc.apply_edits(&label, edits).unwrap()
}

/// 確かめること: 見本のジョイント(輪を閉じるジョイントも)は、ボディだけの文書で画面と同じ
/// 「位置のままのジョイント」の操作を同じ順・同じ所で流して作った物と同じデータ・番号・種類に
/// なる(スライダクランクのピストンは、作った後に種類をスライダに替える)。
#[test]
fn the_joints_of_each_sample_are_what_the_joint_action_makes() {
    let z = [0.0, 0.0, 1.0];
    let [a, b, c, d] = four_bar_points();
    let [sa, sb, sc] = slider_crank_points();
    // (見本, [(動かすボディ, 軸の点, 軸の向き, 土台のボディ, 作った後にスライダにするか)]。
    // ボディは Linkage::bodies の番号)
    type Step = (usize, [f64; 2], [f64; 3], usize, bool);
    type Case = (fn(usize) -> Linkage, [Step; 4]);
    let cases: [Case; 2] = [
        (
            four_bar,
            [
                (1, a, z, 0, false),
                (2, b, z, 1, false),
                (3, d, z, 0, false),
                (3, c, z, 2, false),
            ],
        ),
        (
            slider_crank,
            [
                (1, sa, z, 0, false),
                (2, sb, z, 1, false),
                (3, sc, [1.0, 0.0, 0.0], 0, true),
                (3, sc, z, 2, false),
            ],
        ),
    ];
    for (make, steps) in cases {
        let want = make(4).doc;
        let bare = make(0);
        let mut doc = bare.doc;
        let mut report = recompute(&mut doc);
        for (moving, at, axis, base, slide) in steps {
            let added = joint_action(
                &mut doc,
                &report,
                bare.bodies[moving],
                at,
                axis,
                bare.bodies[base],
            );
            if slide {
                let mut data = doc.data().feature(added[0]).unwrap().data.clone();
                data["kind"] = json!("slider");
                doc.apply(Transaction::new(
                    "滑り",
                    vec![Op::SetFeatureData { id: added[0], data }],
                ))
                .unwrap();
            }
            report = recompute(&mut doc);
            assert_eq!(report.error_count(), 0);
        }
        let ids: Vec<FeatureId> = want.data().features.iter().map(|f| f.id).collect();
        let got_ids: Vec<FeatureId> = doc.data().features.iter().map(|f| f.id).collect();
        assert_eq!(got_ids, ids);
        for w in &want.data().features {
            let g = doc.data().feature(w.id).unwrap();
            assert_eq!(
                (&g.type_id, &g.data),
                (&w.type_id, &w.data),
                "{} が操作で作った物と違う\n操作 {}\n見本 {}",
                w.name,
                g.data,
                w.data
            );
        }
    }
}

fn drive(report: &RecomputeReport, id: FeatureId) -> f64 {
    animation::drive_of(report, id)
        .unwrap_or_else(|| panic!("{:?}", report.feature(id)))
        .value
}

/// 確かめること: 四節リンクの見本はそのまま計算でき、クランクを回すと揺れ腕が、2 つの円の
/// 交わり(連結棒の先と揺れ腕の先が同じ点)の角度まで回る。1 回りしても輪は閉じたまま。
#[test]
fn the_four_bar_sample_swings_the_rocker_where_the_bars_meet() {
    let mut s = four_bar(4);
    let mut report = recompute(&mut s.doc);
    assert_eq!(report.error_count(), 0);
    let [crank, coupler, rocker, _] = FOUR_BAR;
    let [a, _, c0, d] = four_bar_points();
    let start = (c0[1] - d[1]).atan2(c0[0] - d[0]);
    for deg in [30.0, 90.0, 180.0, 270.0, -45.0] {
        report = set(&mut s.doc, s.crank, "angle", &format!("{deg} deg"));
        assert_eq!(
            report.error_count(),
            0,
            "{deg} 度 {:?}",
            report
                .features
                .iter()
                .filter(|f| matches!(f.status, FeatureStatus::Error { .. }))
                .map(|f| (f.id, &f.status))
                .collect::<Vec<_>>()
        );
        let t = (90.0f64 + deg).to_radians();
        let pb = [a[0] + crank * t.cos(), a[1] + crank * t.sin()];
        let c = crate::linkage::circles_meet(pb, coupler, d, rocker);
        let mut want = (c[1] - d[1]).atan2(c[0] - d[0]) - start;
        want =
            (want + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let got = drive(&report, s.output);
        assert!(
            (got - want).abs() < 1e-6,
            "{deg} 度: 揺れ腕 {got} rad、式 {want} rad"
        );
    }
}

/// 確かめること: スライダクランクの見本はそのまま計算でき、クランクを回すとピストンが、連結棒の
/// 長さで届く X の位置へ滑る。
#[test]
fn the_slider_crank_sample_slides_the_piston_where_the_rod_reaches() {
    let mut s = slider_crank(4);
    let mut report = recompute(&mut s.doc);
    assert_eq!(report.error_count(), 0);
    let [crank, rod] = SLIDER_CRANK;
    let x0 = slider_crank_points()[2][0];
    for deg in [40.0, 120.0, 180.0, -150.0] {
        report = set(&mut s.doc, s.crank, "angle", &format!("{deg} deg"));
        assert_eq!(
            report.error_count(),
            0,
            "{deg} 度 {:?}",
            report
                .features
                .iter()
                .filter(|f| matches!(f.status, FeatureStatus::Error { .. }))
                .map(|f| (f.id, &f.status))
                .collect::<Vec<_>>()
        );
        let t = (90.0f64 + deg).to_radians();
        let pb = [crank * t.cos(), crank * t.sin()];
        let x = pb[0] + (rod * rod - pb[1] * pb[1]).sqrt();
        let got = drive(&report, s.output);
        assert!(
            (got - (x - x0)).abs() < 1e-6,
            "{deg} 度: ピストン {got}、式 {}",
            x - x0
        );
    }
}

/// 確かめること: 四節リンクの揺れ腕を輪を動かす側にして、揺れ腕の届かない角度を入れると、輪を
/// 閉じるジョイントが誤りになる(黙って近くに置かない)。
#[test]
fn an_angle_the_four_bar_cannot_reach_stops_at_the_closing_joint() {
    let mut s = four_bar(4);
    let close = s.closing.unwrap();
    let mut data = s.doc.data().feature(close).unwrap().data.clone();
    data["driver"] = json!(s.output.0);
    s.doc
        .apply(Transaction::new(
            "動かす側",
            vec![Op::SetFeatureData { id: close, data }],
        ))
        .unwrap();
    let report = recompute(&mut s.doc);
    assert_eq!(report.error_count(), 0);
    let report = set(&mut s.doc, s.output, "angle", "-120 deg");
    match report.feature(close) {
        Some(FeatureStatus::Error { message }) => {
            assert!(message.contains("輪が閉じません"), "{message}")
        }
        r => panic!("{r:?}"),
    }
}
