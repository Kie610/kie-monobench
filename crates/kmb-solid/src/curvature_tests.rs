//! 確かめること: 形状カーネルの口で取り出した辺の曲線と面の微分から、曲率のくしと辺をまたぐ面の
//! つながりが形どおりに出る(SMLib)。
//! - 箱の上の辺を半径 r で丸めると、上の面と丸めの面の境は「接線」で、曲率の差は 1/r
//! - 同じ形の縦の角は「位置」で、角度は 90°
//! - 円柱の縁のくしの曲率は、どの点でも 1/半径
//! - 同じ円を 3 つの円弧に分けた断面のロフトの側面の継ぎ目は「曲率」
//! - 寸法を変えても同じ区分になる。truck は対応していない誤りで断る

use kmb_cad_curvature::{
    CombScale, Continuity, Tolerances, body_edge_comb, body_edge_continuity, body_edge_samples,
};
use kmb_contract::kernel::{circle_loop, rect_loop};
use kmb_core::kernel::{
    EdgeBlend, Kernel, KernelError, Plane, Profile, ProfileEdge, ProfileLoop, Region, Segment,
    ShapeHandle,
};
use kmb_kernel_smlib::SmlibKernel;
use std::f64::consts::PI;

const POINTS: usize = 17;

fn on(plane: Plane, outer: ProfileLoop) -> Profile {
    Profile {
        plane,
        regions: vec![Region {
            outer,
            holes: vec![],
        }],
    }
}

/// 面の名前の中から、`pick` に合う平らな面。
fn planar_face(
    k: &dyn Kernel,
    h: ShapeHandle,
    pick: impl Fn([f64; 3], [f64; 3]) -> bool,
) -> String {
    k.faces(h)
        .unwrap()
        .into_iter()
        .find(|f| f.planar.is_some_and(|p| pick(p.point, p.normal)))
        .expect("平らな面")
        .name
}

/// w×d×h の箱の、y = 0 の側の上の辺を半径 r で丸めた形と、上の面・丸めの面・y = 0 の面・x = 0 の面。
fn rounded_box(k: &SmlibKernel, w: f64, d: f64, h: f64, r: f64) -> (ShapeHandle, [String; 4]) {
    let body = k
        .extrude(&on(Plane::XY, rect_loop(0.0, 0.0, w, d, 1)), 0.0, h, "f1")
        .unwrap();
    let top = planar_face(k, body, |_, n| n[2] > 0.99);
    let front = planar_face(k, body, |_, n| n[1] < -0.99);
    let left = planar_face(k, body, |_, n| n[0] < -0.99);
    let blend = EdgeBlend::new([top.clone(), front.clone()], [w / 2.0, 0.0, h], r, false);
    let rounded = k.blend_edges(body, &[blend], "round").unwrap();
    let fillet = k
        .face_names(rounded)
        .unwrap()
        .into_iter()
        .find(|n| n.starts_with("round:"))
        .expect("丸めの面");
    (rounded, [top, fillet, front, left])
}

#[test]
fn a_rounded_edge_is_tangent_and_a_box_corner_is_positional_at_any_size() {
    let k = SmlibKernel::new();
    let tol = Tolerances::default();
    for (w, d, h, r) in [(20.0, 10.0, 8.0, 3.0), (45.0, 30.0, 16.0, 5.0)] {
        let (body, [top, fillet, front, left]) = rounded_box(&k, w, d, h, r);
        // 上の面と丸めの面の境: 接線がそろい、辺を横切る向きの曲率は平面の 0 と丸めの 1/r
        let seam =
            body_edge_continuity(&k, body, &[top.clone(), fillet.clone()], POINTS, &tol).unwrap();
        assert_eq!(
            seam.class,
            Continuity::Tangent,
            "{w}×{d}×{h} r{r}: {seam:?}"
        );
        let diff = seam.max_curvature_diff.unwrap();
        assert!(
            (diff - 1.0 / r).abs() < 0.02 / r,
            "曲率の差 {diff} (1/r = {})",
            1.0 / r
        );
        // 縦の角(x = 0 の面と y = 0 の面の境): 位置だけそろい、角度は 90°
        let corner = body_edge_continuity(&k, body, &[left, front], POINTS, &tol).unwrap();
        assert_eq!(corner.class, Continuity::Position, "{corner:?}");
        assert!((corner.max_angle_deg - 90.0).abs() < 1e-6, "{corner:?}");
        // 辺の向きは `faces[0]` が左: 上の面の外(+z)から見て、上の面が左になる向き
        let samples = body_edge_samples(&k, body, &[top.clone(), fillet.clone()], POINTS).unwrap();
        assert_eq!(samples.len(), POINTS);
        let t = samples[POINTS / 2].tangent;
        let left_of = [-t[1], t[0]];
        // 上の面は丸めた辺(y = r)より +y の側にある
        assert!(left_of[1] > 0.9, "辺の向き {t:?}");
        // 組を逆にすると、向きも逆になる
        let back = body_edge_samples(&k, body, &[fillet, top], POINTS).unwrap();
        let tb = back[POINTS / 2].tangent;
        assert!(
            t[0] * tb[0] + t[1] * tb[1] + t[2] * tb[2] < -0.99,
            "{t:?} {tb:?}"
        );
    }
}

#[test]
fn the_comb_of_a_cylinder_rim_has_the_curvature_of_its_radius() {
    let k = SmlibKernel::new();
    for r in [5.0, 12.0] {
        let body = k
            .extrude(
                &on(Plane::XY, circle_loop([0.0, 0.0], r, "e1", false)),
                0.0,
                10.0,
                "f1",
            )
            .unwrap();
        let rim = k
            .arc_edges(body)
            .unwrap()
            .into_iter()
            .find(|e| e.a[2] > 9.9)
            .expect("上の縁");
        let comb = body_edge_comb(&k, body, &rim.faces, POINTS, CombScale::Fit(4.0)).unwrap();
        assert_eq!(comb.spines.len(), POINTS);
        for s in &comb.spines {
            assert!((s.curvature - 1.0 / r).abs() < 1e-6 / r, "r{r}: {s:?}");
            // 棘は円の外(中心と反対)へ、いちばん長い棘の長さ 4 で立つ
            let out = [s.tip[0] - s.at[0], s.tip[1] - s.at[1]];
            let radial = [s.at[0] / r, s.at[1] / r];
            assert!(
                (out[0] * radial[0] + out[1] * radial[1] - 4.0).abs() < 1e-6,
                "{s:?}"
            );
        }
        assert!((comb.min_radius().unwrap() - r).abs() < 1e-6);
        // 縁の点は辺に沿って等しい間隔(1 周を POINTS - 1 等分)
        let step = 2.0 * PI * r / (POINTS - 1) as f64;
        for w in comb.spines.windows(2) {
            let chord =
                ((w[1].at[0] - w[0].at[0]).powi(2) + (w[1].at[1] - w[0].at[1]).powi(2)).sqrt();
            let want = 2.0 * r * (step / (2.0 * r)).sin();
            assert!((chord - want).abs() < 1e-3 * want, "{chord} {want}");
        }
    }
}

/// 中心 (0, 0)・半径 r の円を 3 つの円弧に分けた輪。
fn three_arcs(r: f64) -> ProfileLoop {
    ProfileLoop {
        edges: (0..3)
            .map(|i| ProfileEdge {
                curve: None,
                name: format!("e{}", i + 1),
                segment: Segment::Arc {
                    center: [0.0, 0.0],
                    radius: r,
                    start: 2.0 * PI * i as f64 / 3.0,
                    end: 2.0 * PI * (i + 1) as f64 / 3.0,
                },
                reversed: false,
            })
            .collect(),
    }
}

#[test]
fn the_seam_of_a_loft_between_split_circles_is_curvature_continuous() {
    let k = SmlibKernel::new();
    let tol = Tolerances::default();
    for (r0, r1, h) in [(5.0, 8.0, 10.0), (9.0, 14.0, 25.0)] {
        let body = k
            .loft(
                &[
                    on(Plane::XY, three_arcs(r0)),
                    on(Plane::XY.offset(h), three_arcs(r1)),
                ],
                &[],
                "f1",
            )
            .unwrap();
        let sides: Vec<String> = k
            .faces(body)
            .unwrap()
            .into_iter()
            .filter(|f| f.planar.is_none())
            .map(|f| f.name)
            .collect();
        assert!(sides.len() >= 2, "{sides:?}");
        let seam = body_edge_continuity(
            &k,
            body,
            &[sides[0].clone(), sides[1].clone()],
            POINTS,
            &tol,
        )
        .unwrap();
        assert_eq!(seam.class, Continuity::Curvature, "{r0}→{r1}: {seam:?}");
    }
}

#[test]
fn edges_that_cannot_be_told_apart_are_refused() {
    let k = SmlibKernel::new();
    let (body, [top, fillet, front, _]) = rounded_box(&k, 20.0, 10.0, 8.0, 3.0);
    // 境目の無い面の組・無い面・同じ面の組・点が 1 つ
    for (faces, count) in [
        ([top.clone(), front.clone()], POINTS),
        ([top.clone(), "無い面".to_string()], POINTS),
        ([top.clone(), top.clone()], POINTS),
        ([top.clone(), fillet.clone()], 1),
    ] {
        assert!(
            matches!(
                k.edge_jets(body, &faces, count),
                Err(KernelError::Failed(_))
            ),
            "{faces:?} {count}"
        );
    }
    assert!(k.face_jets(body, "無い面", &[[0.0; 3]]).is_err());
    // truck は辺の曲線も面の微分も評価しない
    let t = kmb_kernel_truck::TruckKernel::new();
    let b = t
        .extrude(
            &on(Plane::XY, rect_loop(0.0, 0.0, 5.0, 5.0, 1)),
            0.0,
            5.0,
            "f1",
        )
        .unwrap();
    let names = t.face_names(b).unwrap();
    assert!(matches!(
        t.edge_jets(b, &[names[0].clone(), names[1].clone()], POINTS),
        Err(KernelError::Unsupported(_))
    ));
    assert!(matches!(
        t.face_jets(b, &names[0], &[[0.0; 3]]),
        Err(KernelError::Unsupported(_))
    ));
}
