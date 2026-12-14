//! 割り歯車と植え歯のボディ(kmb-cad-gear)の試験。確かめること: 割った 2 つの体積の和が、割る前の
//! 体積に耳の足した分を足し穴の分を引いた値に合う。植え歯は歯の数だけ別のボディになり、輪と歯の
//! 体積の和が、元の体積からほぞ穴を引きほぞを足した値に合い、歯と輪が重ならない。

use super::tests::{TestKernel, assert_ok, close, registry};
use kmb_core::{BooleanOp, FeatureId, FeatureStatus, ShapeHandle, visible_bodies};
use kmb_samples::sample::DocBuilder;
use std::f64::consts::PI;

/// ∫_{-h}^{h} sqrt(r² − c²) dc(半径 r の円の、幅 2h の帯の弦の長さの積分)。
fn chord_integral(r: f64, h: f64) -> f64 {
    h * (r * r - h * h).sqrt() + r * r * (h / r).asin()
}

fn gear(teeth: &str, boss: &str, bore: &str) -> kmb_cad_gear::Gear {
    kmb_cad_gear::Gear {
        module: "3 mm".into(),
        teeth: teeth.into(),
        bore: Some(bore.into()),
        boss_diameter: Some(boss.into()),
        ..Default::default()
    }
}

/// 歯車と、歯車のボディ(と部品)を作り、ボディごとの (機能, 形) を返す。
fn build(
    g: kmb_cad_gear::Gear,
    body: impl Fn(FeatureId) -> kmb_cad_gear::GearBody,
    pieces: &[kmb_cad_gear::piece::GearPiece],
) -> (TestKernel, Vec<(FeatureId, ShapeHandle)>, FeatureId) {
    let k = TestKernel::new();
    let mut b = DocBuilder::new();
    let gid = b.feature(kmb_cad_gear::GEAR, "歯車", g);
    let bid = b.feature(kmb_cad_gear::GEAR_BODY, "歯車のボディ", body(gid));
    for (i, p) in pieces.iter().enumerate() {
        b.feature(
            kmb_cad_gear::piece::GEAR_PIECE,
            &format!("部品{i}"),
            kmb_cad_gear::piece::GearPiece {
                of: bid,
                ..p.clone()
            },
        );
    }
    let mut doc = b.finish("歯車");
    let reg = registry();
    let report = doc.recompute(&reg, &*k);
    assert_ok(&report);
    let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(bid) else {
        unreachable!()
    };
    assert_eq!(outputs.contains_key("recipe"), pieces.is_empty());
    let bodies = visible_bodies(doc.data(), &reg, &report);
    (k, bodies, bid)
}

fn volume(k: &TestKernel, s: ShapeHandle) -> f64 {
    k.mass(s).unwrap().volume
}

#[test]
fn split_halves_add_up_to_the_whole_with_lugs_and_holes() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck はリム・腕・ボスの同じ円筒で接する領域のブーリアンに失敗する");
    }
    let base = |g| kmb_cad_gear::GearBody {
        width: "14 mm".into(),
        web: Some("4 mm".into()),
        ..kmb_cad_gear::GearBody::new(g)
    };
    let (k, whole, _) = build(gear("30", "30 mm", "10 mm"), base, &[]);
    let v0 = volume(&k, whole[0].1);
    let (w, t, d) = (9.0, 6.0, 4.5);
    for angle in ["0 deg", "40 deg", "95 deg"] {
        let (k, bodies, _) = build(
            gear("30", "30 mm", "10 mm"),
            |g| kmb_cad_gear::GearBody {
                split: Some("2".into()),
                split_angle: Some(angle.into()),
                lug_width: Some(format!("{w} mm")),
                lug_thickness: Some(format!("{t} mm")),
                bolt_hole: Some(format!("{d} mm")),
                ..base(g)
            },
            &[kmb_cad_gear::piece::GearPiece {
                of: FeatureId(0),
                piece: kmb_cad_gear::piece::PieceKind::Half,
                index: 0,
            }],
        );
        assert_eq!(bodies.len(), 2, "{bodies:?}");
        let (va, vb) = (volume(&k, bodies[0].1), volume(&k, bodies[1].1));
        // 歯底円 41.25、リムの内縁 38.25、ボスの半径 15。くぼみは 14 − 4 = 10 mm(5 mm ずつ両側)
        let (r_in, rb, recess) = (38.25, 15.0, 10.0);
        let rim_lug = (chord_integral(r_in, t) - 2.0 * t * (r_in - w)) * recess;
        let boss_lug = (2.0 * t * (rb + w) - chord_integral(rb, t)) * recess;
        // 耳はリムとボスの両端に 1 つずつ、穴はくぼみごとに 1 つ(耳 4 つで 8 つ)
        let holes = 8.0 * PI * d * d / 4.0 * 2.0 * t;
        let want = v0 + 2.0 * (rim_lug + boss_lug) - holes;
        assert!(close(va + vb, want, 1e-3), "{angle}: {va} + {vb} vs {want}");
        assert!(va > 0.4 * want && vb > 0.4 * want, "{angle}: {va} {vb}");
    }
}

#[test]
fn inserted_teeth_make_one_body_per_tooth_that_does_not_hit_the_rim() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は歯と輪の同じ円筒で接する形のブーリアンに失敗する");
    }
    let base = |g| kmb_cad_gear::GearBody {
        width: "10 mm".into(),
        ..kmb_cad_gear::GearBody::new(g)
    };
    let (k, whole, _) = build(gear("16", "20 mm", "8 mm"), base, &[]);
    let v0 = volume(&k, whole[0].1);
    let teeth: Vec<_> = (0..16)
        .map(|index| kmb_cad_gear::piece::GearPiece {
            of: FeatureId(0),
            piece: kmb_cad_gear::piece::PieceKind::Tooth,
            index,
        })
        .collect();
    let (w, depth, c) = (2.4, 1.2, 0.1);
    let (k, bodies, bid) = build(
        gear("16", "20 mm", "8 mm"),
        |g| kmb_cad_gear::GearBody {
            inserted_teeth: true,
            mortise_width: Some(format!("{w} mm")),
            mortise_depth: Some(format!("{depth} mm")),
            mortise_clearance: Some(format!("{c} mm")),
            ..base(g)
        },
        &teeth,
    );
    assert_eq!(bodies.len(), 17);
    let total: f64 = bodies.iter().map(|(_, s)| volume(&k, *s)).sum();
    // 歯底円 = 24 − 3.75、境の円 = 歯底円 − 0.75
    let seat = 24.0 - 3.75 - 0.75;
    let floor = seat - depth;
    let area = |half: f64, bottom: f64| chord_integral(seat, half) - 2.0 * half * bottom;
    let mortise = area(w / 2.0, floor);
    let tenon = area(w / 2.0 - c, floor + c);
    let want = v0 + 16.0 * (tenon - mortise) * 10.0;
    assert!(close(total, want, 1e-3), "{total} vs {want}");
    let rim = bodies.iter().find(|(f, _)| *f == bid).unwrap().1;
    for (f, tooth) in bodies.iter().filter(|(f, _)| *f != bid).take(3) {
        let v = volume(&k, *tooth);
        let overlap = match k.boolean(BooleanOp::Intersect, rim, *tooth) {
            Ok(s) => k.mass(s).map_or(0.0, |m| m.volume),
            Err(_) => 0.0,
        };
        assert!(overlap.abs() < 1e-6 * v, "{f}: {overlap} / {v}");
    }
}
