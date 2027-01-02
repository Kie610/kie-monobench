//! シェル・面のオフセット・厚み付けで、細い所や重なる所のある形が黙って誤った形にならないこと
//! (12-20 k2)。どれも、できた形の体積を寸法から求めた値か範囲と比べる(崩れた形は体積が合わない)か、
//! 理由つきで止まることを確かめる。重い形(大きな取り込んだ面の厚み付け)は ignored の測りに置く。

use super::iges_tests::iges_surface;
use super::shell_wall_tests::{faces_of, insert, outcome, plane_face, prism, shell_of};
use super::tests::{TestKernel, close};
use super::*;
use kmb_cad_import_step::{IMPORT_IGES, ImportIges};
use kmb_cad_modify::OFFSET_FACES;
use kmb_core::{FeatureId, Ref};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::f64::consts::PI;

/// 機能 `id` の形の面をすべて選ぶ参照。
fn all_faces(doc: &mut kmb_core::Document, id: FeatureId, k: &TestKernel) -> Vec<Ref> {
    faces_of(doc, id, k)
        .into_iter()
        .map(|f| Ref::Face {
            feature: id,
            face: f.name,
        })
        .collect()
}

/// 一辺 `a` の立方体を (x0, y0, z0) から作る。
fn cube_at(b: &mut DocBuilder, [x0, y0, z0]: [f64; 3], a: f64) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let p =
        [[x0, y0], [x0 + a, y0], [x0 + a, y0 + a], [x0, y0 + a]].map(|q| s.fixed_point(q[0], q[1]));
    for i in 0..4 {
        s.line(p[i], p[(i + 1) % 4]);
    }
    let profile = b.feature(kmb_sketch::SKETCH, "輪郭", s.build());
    b.feature(
        EXTRUDE,
        "塊",
        Extrude {
            profile: Some(profile),
            distance: format!("{a} mm"),
            start: Start::Offset,
            start_offset: Some(format!("{z0} mm")),
            ..Default::default()
        },
    )
}

/// 一辺 2 の小さな立方体を、原点と原点から遠い所(1 m・10 m)に置き、ボディを選んで内側へ薄い
/// シェルにする(中に閉じた空洞)。どこに置いても、空洞は一辺 2 − 2t の立方体で、体積は計算どおりか、
/// 理由つきで止まる(空洞の無いまま・壁の抜けた形を返さない)。
#[test]
fn a_thin_closed_void_in_a_small_block_far_from_the_origin_is_exact_or_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    for at in [0.0, 1000.0, 10000.0] {
        for t in [0.2, 0.02] {
            let mut b = DocBuilder::new();
            let block = cube_at(&mut b, [at, at, at], 2.0);
            let mut doc = b.finish("小さな塊");
            let sh = insert(&mut doc, SHELL, shell_of(vec![Ref::Body(block)], t));
            let want = 8.0 - (2.0 - 2.0 * t).powi(3);
            match outcome(&mut doc, sh, &k) {
                Ok(v) => assert!(close(v, want, 1e-4), "at={at} t={t}: 体積 {v} vs {want}"),
                Err(m) => assert!(
                    m.contains("シェル") || m.contains("空洞"),
                    "at={at} t={t}: {m}"
                ),
            }
        }
    }
}

/// 2 つの 10×10 の塊を幅 `w` のくびれ(長さ 10)でつないだ板(高さ 10)。上の面を開けて厚さ 2 の
/// シェルにする。くびれが壁 2 枚(4)より細い時(3・1)、くびれの中に空所は無く、塊の空所 2 つは
/// 離れる。広い時(6)は塊とくびれの空所が 1 つにつながる。入り隅の内側は、角か、厚さ 2 の丸め(細い時は、
/// くびれの側へわずかにふくらむ)。どちらも体積は計算どおりか、理由つきで止まる。
#[test]
fn shell_of_a_part_with_a_neck_thinner_than_two_walls_is_exact_or_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let t = 2.0;
    for w in [6.0, 3.0, 1.0] {
        let (y0, y1) = (5.0 - w / 2.0, 5.0 + w / 2.0);
        let mut b = DocBuilder::new();
        let part = prism(
            &mut b,
            &[
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, y0],
                [20.0, y0],
                [20.0, 0.0],
                [30.0, 0.0],
                [30.0, 10.0],
                [20.0, 10.0],
                [20.0, y1],
                [10.0, y1],
                [10.0, 10.0],
                [0.0, 10.0],
            ],
            10.0,
        );
        let mut doc = b.finish("くびれ");
        let faces = faces_of(&mut doc, part, &k);
        let top = plane_face(&faces, [0.0, 0.0, 1.0], [0.0, 0.0, 10.0]);
        let sh = insert(
            &mut doc,
            SHELL,
            shell_of(
                vec![Ref::Face {
                    feature: part,
                    face: top,
                }],
                t,
            ),
        );
        let full = (200.0 + 10.0 * w) * 10.0;
        // 塊の空所 6×6 が 2 つ(深さ 8)。くびれの空所は幅 w − 2t で、塊の空所の間(x 8〜22)を
        // つなぐ。入り隅の内側は壁の面を延ばした角
        let neck = (w - 2.0 * t).max(0.0) * 14.0;
        let want = full - (2.0 * 36.0 + neck) * 8.0;
        // 入り隅 4 つの丸みの分。くびれの真ん中より先は、向かいの入り隅の丸みになる
        let h = t.min(w / 2.0);
        let bulge = t * h - (h * (t * t - h * h).sqrt() + t * t * (h / t).asin()) / 2.0;
        let round = want - 4.0 * bulge * 8.0;
        match outcome(&mut doc, sh, &k) {
            Ok(v) => assert!(
                close(v, want, 1e-4) || close(v, round, 1e-6),
                "w={w}: 体積 {v} vs {want} か {round}"
            ),
            Err(m) => assert!(m.contains("シェルを作れません"), "w={w}: {m}"),
        }
    }
}

/// 20×20×4 の板の上に、高さが壁と同じ 2 の円錐台のボス(下の半径 3、上の半径 1)を立て、下の面を
/// 開けて厚さ 2 のシェルにする。ボスの上の面を内へ 2 ずらすと板の上の面と同じ高さになる。殻は
/// 板だけの殻(1088)より重く、それにボスをそのまま足した分以下(ボスの根元に空所が少し入る)か、
/// 理由つきで止まる。
#[test]
fn shell_of_a_plate_with_a_cone_boss_as_tall_as_the_wall_is_sane_or_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let mut b = DocBuilder::new();
    let plate = prism(
        &mut b,
        &[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
        4.0,
    );
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let c = s.fixed_point(10.0, 10.0);
    s.circle(c, "6 mm", 3.0);
    let sk = b.feature(kmb_sketch::SKETCH, "ボス", s.build());
    let boss = b.feature(
        EXTRUDE,
        "円錐のボス",
        Extrude {
            profile: Some(sk),
            distance: "2 mm".into(),
            start: Start::Offset,
            start_offset: Some("4 mm".into()),
            taper: Some("45 deg".into()),
            operation: Operation::Join,
            target: Some(plate),
            ..Default::default()
        },
    );
    let mut doc = b.finish("ボスのある板");
    let frustum = PI * 2.0 / 3.0 * (9.0 + 3.0 + 1.0);
    let solid = outcome(&mut doc, boss, &k).unwrap();
    assert!(close(solid, 1600.0 + frustum, 1e-4), "{solid}");
    let faces = faces_of(&mut doc, boss, &k);
    let bottom = plane_face(&faces, [0.0, 0.0, -1.0], [0.0, 0.0, 0.0]);
    let sh = insert(
        &mut doc,
        SHELL,
        shell_of(
            vec![Ref::Face {
                feature: boss,
                face: bottom,
            }],
            2.0,
        ),
    );
    let plate_only = 1600.0 - 16.0 * 16.0 * 2.0;
    match outcome(&mut doc, sh, &k) {
        Ok(v) => assert!(
            v > plate_only && v <= plate_only + frustum + 1e-6,
            "体積 {v}(板だけ {plate_only}、ボス {frustum})"
        ),
        Err(m) => assert!(m.contains("シェルを作れません"), "{m}"),
    }
}

/// 厚い台(20×10)の上に幅 `w`・高さ 10 のリブが立つ T の形(奥行 20)で、リブの上の 2 つの辺を
/// 半径 1 で丸める。手前の端の面を開けて厚さ 2 のシェルにすると、丸めを内へ 2 ずらした面は消える
/// (支えの丸めより壁が厚い)。リブの幅が壁 2 枚より広い(4.4)時は 0.4 の隙間が開き、隙間の上の角は
/// 角のまま。台とリブの入り隅の内側は、角か、厚さ 2 の丸め。狭い(3)時はリブが詰まる。どちらも体積は
/// 計算どおりか、理由つきで止まる。
#[test]
fn shell_of_a_rib_whose_fillets_lose_their_support_is_exact_or_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let (t, r) = (2.0, 1.0);
    let base_void = 16.0 * 6.0 * 18.0;
    for w in [4.4, 3.0] {
        let (x0, x1) = (10.0 - w / 2.0, 10.0 + w / 2.0);
        let mut b = DocBuilder::new();
        let tee = prism(
            &mut b,
            &[
                [0.0, 0.0],
                [20.0, 0.0],
                [20.0, 10.0],
                [x1, 10.0],
                [x1, 20.0],
                [x0, 20.0],
                [x0, 10.0],
                [0.0, 10.0],
            ],
            20.0,
        );
        let mut doc = b.finish("丸めたリブ");
        let faces = faces_of(&mut doc, tee, &k);
        let left = plane_face(&faces, [-1.0, 0.0, 0.0], [x0, 15.0, 0.0]);
        let right = plane_face(&faces, [1.0, 0.0, 0.0], [x1, 15.0, 0.0]);
        let top = plane_face(&faces, [0.0, 1.0, 0.0], [10.0, 20.0, 0.0]);
        let fillet = insert(
            &mut doc,
            FILLET,
            json!({"target": tee.0, "edges": [[left, top.clone()], [top, right]], "radius": format!("{r} mm")}),
        );
        let full = (200.0 + 10.0 * w) * 20.0 - 2.0 * (1.0 - PI / 4.0) * r * r * 20.0;
        assert!(close(outcome(&mut doc, fillet, &k).unwrap(), full, 1e-4));
        let sh = insert(
            &mut doc,
            SHELL,
            shell_of(
                vec![Ref::Face {
                    feature: fillet,
                    face: format!("f{}:end", tee.0),
                }],
                t,
            ),
        );
        let slot = (w - 2.0 * t).max(0.0) * 10.0 * 18.0;
        let want = full - base_void - slot;
        match outcome(&mut doc, sh, &k) {
            Ok(v) => {
                let round = (w > 2.0 * t).then(|| want - 2.0 * (1.0 - PI / 4.0) * t * t * 18.0);
                let ok = close(v, want, 1e-4) || round.is_some_and(|r| close(v, r, 1e-4));
                assert!(ok, "w={w}: 体積 {v} vs {want} か {round:?}");
            }
            Err(m) => assert!(m.contains("シェルを作れません"), "w={w}: {m}"),
        }
    }
}

/// 回転で作った管(内の半径 2、外の半径 5、長さ 10)の面をすべてオフセットする。外へ 1 なら内 1・外 6・
/// 長さ 12、内へ 1 なら内 3・外 4・長さ 8 の管。内へ 1.5 だと内と外の面が重なり(厚さ 0)、内へ 2 だと
/// 入れ替わる。黙って形を返さず、理由つきで止まる。
#[test]
fn offsetting_all_faces_of_a_revolved_tube_is_exact_or_refused_when_the_wall_vanishes() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は面のオフセットに対応していない");
    }
    let tube = |a: f64, b: f64, l: f64| PI * (b * b - a * a) * l;
    let run = |d: f64| {
        let mut b = DocBuilder::new();
        let mut s = SketchBuilder::new(SketchPlane::Xy);
        let p =
            [[0.0, 2.0], [10.0, 2.0], [10.0, 5.0], [0.0, 5.0]].map(|q| s.fixed_point(q[0], q[1]));
        for i in 0..4 {
            s.line(p[i], p[(i + 1) % 4]);
        }
        let profile = b.feature(kmb_sketch::SKETCH, "断面", s.build());
        let body = b.feature(
            REVOLVE,
            "管",
            Revolve {
                profile: Some(profile),
                axis: Axis::SketchX,
                angle: "360 deg".into(),
                ..Default::default()
            },
        );
        let mut doc = b.finish("管");
        assert!(close(
            outcome(&mut doc, body, &k).unwrap(),
            tube(2.0, 5.0, 10.0),
            1e-4
        ));
        let faces = all_faces(&mut doc, body, &k);
        let off = insert(
            &mut doc,
            OFFSET_FACES,
            json!({"faces": faces, "distance": format!("{d} mm")}),
        );
        outcome(&mut doc, off, &k)
    };
    for (d, want) in [(1.0, tube(1.0, 6.0, 12.0)), (-1.0, tube(3.0, 4.0, 8.0))] {
        let v = run(d).unwrap_or_else(|m| panic!("d={d}: {m}"));
        assert!(close(v, want, 1e-4), "d={d}: {v} vs {want}");
    }
    for d in [-1.5, -2.0] {
        match run(d) {
            Ok(v) => panic!("d={d}: 壁の消えた管が返った(体積 {v})"),
            Err(m) => assert!(m.contains("壁の厚みが無くなります"), "d={d}: {m}"),
        }
    }
    // 入れ替わった時は、残りかけた面の場所を添える
    let m = run(-2.0).unwrap_err();
    assert!(m.contains("mm の近くで"), "{m}");
}

/// フィット点のスプライン (0,0)→(10,8)→(20,0) と両端を結ぶ線分の輪郭を 10 押し出し、スプラインの
/// 面だけをオフセットする。外へ・内へ 1 なら、増減した体積は「スプラインの長さ × 1 × 高さ」に近い
/// (曲がりと端の分だけずれる)。内へ 9 はふくらみ(高さ 8)を越えて底の面と交わるので、理由つきで
/// 止まる。
#[test]
fn offsetting_a_spline_face_moves_it_by_the_distance_or_is_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は面のオフセットに対応していない");
    }
    let run = |d: f64| {
        let mut s = kmb_sketch::Sketch {
            plane: SketchPlane::Xy,
            ..Default::default()
        };
        let id = s
            .add_spline(
                &[(None, [0.0, 0.0]), (None, [10.0, 8.0]), (None, [20.0, 0.0])],
                false,
                false,
            )
            .unwrap();
        let Some(kmb_sketch::Entity::Spline { points, .. }) = s.entity(id).cloned() else {
            panic!("スプライン")
        };
        s.add_line(points[2], points[0]);
        let mut b = DocBuilder::new();
        let sk = b.feature(kmb_sketch::SKETCH, "曲線", s);
        let body = b.feature(
            EXTRUDE,
            "柱",
            Extrude {
                profile: Some(sk),
                distance: "10 mm".into(),
                ..Default::default()
            },
        );
        let mut doc = b.finish("スプラインの柱");
        let v0 = outcome(&mut doc, body, &k).unwrap();
        let side = format!("f{}:side:e{}", body.0, id.0);
        let area = faces_of(&mut doc, body, &k)
            .into_iter()
            .find(|f| f.name == side)
            .unwrap_or_else(|| panic!("{side} が無い"))
            .area;
        let off = insert(
            &mut doc,
            OFFSET_FACES,
            json!({"faces": [{"kind": "face", "feature": body.0, "face": side}], "distance": format!("{d} mm")}),
        );
        (v0, area, outcome(&mut doc, off, &k))
    };
    for d in [1.0, -1.0] {
        let (v0, area, got) = run(d);
        let v = got.unwrap_or_else(|m| panic!("d={d}: {m}"));
        let moved = area * d;
        assert!(
            ((v - v0) - moved).abs() < moved.abs() * 0.15,
            "d={d}: 増減 {} vs 面積 × 距離 {moved}",
            v - v0
        );
    }
    if let (_, _, Ok(v)) = run(-9.0) {
        panic!("底を越えたスプラインの面が返った(体積 {v})")
    }
}

/// 30×20×5 の板に直径 6 の穴を中心の間隔 10 で 2 つ開け、2 つの穴の面を内へオフセットして穴を
/// 広げる。半径 4(内へ 1)なら離れたまま。半径 5.5・8 では 2 つの穴が重なる。体積は 2 つの円を
/// 合わせた面積(重なりは 1 度だけ数える)から求めた値か、理由つきで止まる。
#[test]
fn widening_two_holes_until_they_overlap_is_exact_or_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は面のオフセットに対応していない");
    }
    // 中心の間隔 10、半径 r の 2 つの円を合わせた面積
    let union = |r: f64| {
        let lens = if r > 5.0 {
            2.0 * r * r * (5.0 / r).acos() - 5.0 * (r * r - 25.0).sqrt() * 2.0
        } else {
            0.0
        };
        2.0 * PI * r * r - lens
    };
    for d in [-1.0, -2.5, -5.0] {
        let mut b = DocBuilder::new();
        let plate = prism(
            &mut b,
            &[[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]],
            5.0,
        );
        let mut s = SketchBuilder::new(SketchPlane::Xy);
        for x in [10.0, 20.0] {
            let c = s.fixed_point(x, 10.0);
            s.circle(c, "6 mm", 3.0);
        }
        let sk = b.feature(kmb_sketch::SKETCH, "穴", s.build());
        let holes = b.feature(
            EXTRUDE,
            "穴",
            Extrude {
                profile: Some(sk),
                distance: "7 mm".into(),
                start: Start::Offset,
                start_offset: Some("-1 mm".into()),
                operation: Operation::Cut,
                target: Some(plate),
                ..Default::default()
            },
        );
        let mut doc = b.finish("穴の板");
        assert!(close(
            outcome(&mut doc, holes, &k).unwrap(),
            (600.0 - union(3.0)) * 5.0,
            1e-4
        ));
        let walls: Vec<_> = faces_of(&mut doc, holes, &k)
            .into_iter()
            .filter(|f| f.planar.is_none())
            .map(|f| Ref::Face {
                feature: holes,
                face: f.name,
            })
            .collect();
        assert_eq!(walls.len(), 2, "{walls:?}");
        let off = insert(
            &mut doc,
            OFFSET_FACES,
            json!({"faces": walls, "distance": format!("{d} mm")}),
        );
        let want = (600.0 - union(3.0 - d)) * 5.0;
        match outcome(&mut doc, off, &k) {
            Ok(v) => assert!(close(v, want, 1e-4), "d={d}: 体積 {v} vs {want}"),
            Err(m) => assert!(-d > 2.0, "d={d}: 重ならない穴で止まった: {m}"),
        }
    }
}

/// u に 3 次・v に 1 次の B スプライン曲面(2 本の波打つ断面をつないだロフトの面)の IGES の P の
/// 区画。u の制御点は `nu` 個(x は 0〜30)、断面は y = 0 と 20。
fn lofted_iges(nu: usize) -> String {
    let deg = 3.min(nu - 1);
    let inner = nu - deg - 1;
    let mut knots = vec!["0".to_string(); deg + 1];
    knots.extend((1..=inner).map(|i| format!("{}", i as f64 / (inner + 1) as f64)));
    knots.extend(vec!["1".to_string(); deg + 1]);
    let mut p = vec![
        "128".to_string(),
        format!("{}", nu - 1),
        "1".into(),
        format!("{deg}"),
        "1".into(),
        "0".into(),
        "0".into(),
        "1".into(),
        "0".into(),
        "0".into(),
    ];
    p.extend(knots);
    p.extend(["0", "0", "1", "1"].map(String::from));
    p.extend(std::iter::repeat_n("1".to_string(), nu * 2));
    for (y, amp) in [(0.0, 6.0), (20.0, -4.0)] {
        for i in 0..nu {
            let x = 30.0 * i as f64 / (nu - 1) as f64;
            let z = if i == 0 || i == nu - 1 {
                0.0
            } else {
                amp * (PI * x / 15.0).sin()
            };
            p.extend([x, y, z].map(|c| format!("{c}")));
        }
    }
    p.extend(["0", "1", "0", "1"].map(String::from));
    iges_surface(&(p.join(",") + ";"))
}

/// 取り込んだロフトの面に厚みを付けた体積(と面の面積)。
fn thicken_lofted(nu: usize, t: f64, side: &str, k: &TestKernel) -> (f64, Result<f64, String>) {
    let mut b = DocBuilder::new();
    let sheet = b.feature(
        IMPORT_IGES,
        "ロフトの面",
        &ImportIges {
            file: "loft.igs".into(),
            iges: lofted_iges(nu),
            stand_up: false,
            upright: false,
        },
    );
    let mut doc = b.finish("取り込んだロフト");
    let area: f64 = faces_of(&mut doc, sheet, k).iter().map(|f| f.area).sum();
    let thick = insert(
        &mut doc,
        kmb_cad_surface::THICKEN,
        json!({"body": sheet.0, "thickness": format!("{t} mm"), "side": side}),
    );
    (area, outcome(&mut doc, thick, k))
}

/// 取り込んだロフトの面(制御点 4×2 の軽い面)に厚み 1 を付ける。両側に半分ずつなら体積は
/// 面積 × 厚みにほぼ等しく(曲がりの分は厚みの 3 乗で小さい)、片側でも 1 割以内。厚み 0 の形や
/// 裏返った形は返らない。
#[test]
fn thickening_an_imported_loft_matches_area_times_thickness() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は IGES の面を読めない");
    }
    for (side, tol) in [("both", 0.02), ("front", 0.1), ("back", 0.1)] {
        let (area, got) = thicken_lofted(4, 1.0, side, &k);
        assert!(area > 600.0, "面積 {area}");
        let v = got.unwrap_or_else(|m| panic!("{side}: {m}"));
        assert!(
            (v - area).abs() < area * tol,
            "{side}: 体積 {v} vs 面積 × 厚み {area}"
        );
    }
}

/// 待ち時間の測り: 制御点の多い取り込んだロフトの面(u に 40 個)に厚みを付ける時間を出す。
/// 普段の検査では流さない(`cargo test -p kmb-solid thickening_a_dense -- --ignored --nocapture`)。
#[test]
#[ignore = "測り(待ち時間を出すだけ)"]
fn thickening_a_dense_imported_loft_reports_its_wait() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は IGES の面を読めない");
    }
    for nu in [4, 10, 40] {
        let started = std::time::Instant::now();
        let (area, got) = thicken_lofted(nu, 1.0, "both", &k);
        println!(
            "制御点 {nu}×2: {:?}、面積 {area:.3}、結果 {got:?}",
            started.elapsed()
        );
    }
}
