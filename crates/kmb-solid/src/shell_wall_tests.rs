//! シェルと面のオフセットで、壁がつぶれたり交わったりする形が黙ってできないこと(12-19 k2)。
//! どれも、できた形の体積を壁の厚みから求めた値と比べる(崩れた形は体積が合わない)か、理由つきで
//! 止まることを確かめる。

use super::tests::{TestKernel, close, registry};
use super::*;
use kmb_cad_modify::OFFSET_FACES;
use kmb_core::{FeatureId, FeatureStatus, Ref};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::f64::consts::PI;

/// 機能を最後に足す。
pub(super) fn insert(
    doc: &mut kmb_core::Document,
    type_id: &str,
    data: serde_json::Value,
) -> FeatureId {
    doc.apply_edits(
        "足す",
        vec![kmb_core::Edit::Insert {
            type_id: type_id.into(),
            name: type_id.into(),
            data,
        }],
    )
    .unwrap()[0]
}

/// 機能 `id` の結果: 形の体積か、止まった理由。
pub(super) fn outcome(
    doc: &mut kmb_core::Document,
    id: FeatureId,
    k: &TestKernel,
) -> Result<f64, String> {
    let report = doc.recompute(&registry(), &**k);
    match report.feature(id).unwrap() {
        FeatureStatus::Ok { outputs, .. } => {
            let kmb_core::Value::Shape(h) = &outputs["body"] else {
                panic!("形が無い")
            };
            Ok(k.mass(*h).unwrap().volume)
        }
        FeatureStatus::Error { message } => Err(message.clone()),
        s => panic!("{s:?}"),
    }
}

/// 機能 `id` の形の面(名前と平面)。
pub(super) fn faces_of(
    doc: &mut kmb_core::Document,
    id: FeatureId,
    k: &TestKernel,
) -> Vec<kmb_core::FaceInfo> {
    let report = doc.recompute(&registry(), &**k);
    let FeatureStatus::Ok { outputs, .. } = report.feature(id).unwrap() else {
        panic!("{:?}", report.feature(id))
    };
    let kmb_core::Value::Shape(h) = &outputs["body"] else {
        panic!()
    };
    k.faces(*h).unwrap()
}

/// 法線 `n` を向き、点 `p` を通る平らな面の名前。
pub(super) fn plane_face(faces: &[kmb_core::FaceInfo], n: [f64; 3], p: [f64; 3]) -> String {
    faces
        .iter()
        .find(|f| {
            f.planar.is_some_and(|q| {
                (0..3).all(|i| close(q.normal[i], n[i], 1e-9))
                    && (0..3)
                        .map(|i| (p[i] - q.point[i]) * n[i])
                        .sum::<f64>()
                        .abs()
                        < 1e-6
            })
        })
        .unwrap_or_else(|| panic!("{n:?} {p:?} の面が無い"))
        .name
        .clone()
}

/// XY 平面の多角形を高さ `h` に押し出した立体。
pub(super) fn prism(b: &mut DocBuilder, points: &[[f64; 2]], h: f64) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let ids: Vec<_> = points.iter().map(|p| s.fixed_point(p[0], p[1])).collect();
    for i in 0..ids.len() {
        s.line(ids[i], ids[(i + 1) % ids.len()]);
    }
    let profile = b.feature(kmb_sketch::SKETCH, "輪郭", s.build());
    b.feature(
        EXTRUDE,
        "立体",
        Extrude {
            profile: Some(profile),
            distance: format!("{h} mm"),
            ..Default::default()
        },
    )
}

/// 内側へ厚さ `t` のシェルの中身。
pub(super) fn shell_of(faces: Vec<Ref>, t: f64) -> serde_json::Value {
    serde_json::to_value(Shell {
        faces,
        thickness: format!("{t} mm"),
        direction: ShellDirection::Inside,
        tangent_chain: false,
        around: vec![],
    })
    .unwrap()
}

/// 20×20×10 の箱の縦の辺 1 本を半径 `r` で丸め、上の面を開けて厚さ 2 のシェルにする。丸めが壁の
/// 厚さと同じ(2)・小さい(1.5)・少し大きい(2.2)どれでも、形ができるなら内側の角は「丸めの半径 −
/// 厚さ」の丸め(0 以下なら角)で、体積は外の形から内の空所を引いた分に合う。作れない時は理由つきで
/// 止まる(今のカーネルは縦の丸めのある箱の上を開けると作れず、止まる)。2.2 は、カーネルが重なった
/// 頂点をつなぐ時に、短い辺と長い辺の 2 本で結ばれた頂点を消した後でもう一度つなごうとして落ちる形
/// (third_party/README.md の smlibpy-patches の直し)。この試験を 1 つだけの手続きで流すと出やすい。
#[test]
fn shell_round_a_fillet_as_thick_as_the_wall_keeps_the_wall() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let t = 2.0;
    // 丸めで欠ける面積(半径 r の角 1 つ)
    let corner = |r: f64| (1.0 - PI / 4.0) * r * r;
    for r in [2.0, 1.5, 2.2] {
        let mut b = DocBuilder::new();
        let block = prism(
            &mut b,
            &[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            10.0,
        );
        let mut doc = b.finish("丸めた箱");
        let faces = faces_of(&mut doc, block, &k);
        let front = plane_face(&faces, [0.0, -1.0, 0.0], [0.0, 0.0, 0.0]);
        let right = plane_face(&faces, [1.0, 0.0, 0.0], [20.0, 0.0, 0.0]);
        let top = plane_face(&faces, [0.0, 0.0, 1.0], [0.0, 0.0, 10.0]);
        let fillet = insert(
            &mut doc,
            FILLET,
            json!({"target": block.0, "edges": [[front, right]], "radius": format!("{r} mm")}),
        );
        let sh = insert(
            &mut doc,
            SHELL,
            shell_of(
                vec![Ref::Face {
                    feature: fillet,
                    face: top,
                }],
                t,
            ),
        );
        let outer = 20.0 * 20.0 - corner(r);
        let inner = 16.0 * 16.0 - corner((r - t).max(0.0));
        let want = outer * 10.0 - inner * 8.0;
        match outcome(&mut doc, sh, &k) {
            Ok(v) => assert!(close(v, want, 1e-4), "r={r}: 体積 {v} vs {want}"),
            Err(m) => assert!(m.contains("シェルを作れません"), "r={r}: {m}"),
        }
    }
}

/// 20×20×10 の箱の上の前の辺を半径 3 で丸め、上の面を開ける。開ける面の縁は丸めになめらかに
/// 続く。接線チェーンを外すと、理由つきで止まるか、丸めを壁として残した殻になる(どちらになるかは
/// 今のカーネルでは前に計算した形によって変わる。断片の「残り」)。入れると丸めの面も開けた殻になる。
/// 殻ができた時の体積は、壁の分より大きく、元の形の 6 割より小さい。
#[test]
fn shell_opening_a_face_that_meets_a_smooth_fillet_stops_or_opens_the_fillet_too() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let mut b = DocBuilder::new();
    let block = prism(
        &mut b,
        &[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
        10.0,
    );
    let mut doc = b.finish("丸めた箱");
    let faces = faces_of(&mut doc, block, &k);
    let front = plane_face(&faces, [0.0, -1.0, 0.0], [0.0, 0.0, 0.0]);
    let top = plane_face(&faces, [0.0, 0.0, 1.0], [0.0, 0.0, 10.0]);
    let fillet = insert(
        &mut doc,
        FILLET,
        json!({"target": block.0, "edges": [[front, top.clone()]], "radius": "3 mm"}),
    );
    let open = vec![Ref::Face {
        feature: fillet,
        face: top,
    }];
    let sh = insert(&mut doc, SHELL, shell_of(open.clone(), 2.0));
    let rounded = 20.0 * 20.0 * 10.0 - (1.0 - PI / 4.0) * 9.0 * 20.0;
    let sane = |v: f64| v > 2.0 * 16.0 * 16.0 && v < rounded * 0.6;
    match outcome(&mut doc, sh, &k) {
        Err(m) => assert!(m.contains("シェルを作れません"), "{m}"),
        Ok(v) => assert!(sane(v), "{v} / {rounded}"),
    }
    let mut data = shell_of(open, 2.0);
    data["tangent_chain"] = json!(true);
    doc.apply(kmb_core::Transaction::new(
        "接線チェーン",
        vec![kmb_core::Op::SetFeatureData { id: sh, data }],
    ))
    .unwrap();
    let v = outcome(&mut doc, sh, &k).unwrap();
    // 壁は前を除く 4 面と底(どれも 2)。前の面は丸めの下 7 の高さだけ
    assert!(
        v > 2.0 * 16.0 * 16.0 && v < rounded * 0.6,
        "{v} / {rounded}"
    );
}

/// 厚い台(20×10)の上に幅 `w`・高さ 10 のリブが立つ T の形(奥行 20)。手前の端の面を開けて
/// 厚さ 2 のシェルにする。リブの幅が厚みのちょうど 2 倍(4)の時、リブの内側の壁どうしが重なり
/// 幅 0 の隙間になる。隙間の無い詰まったリブとして作るか、理由つきで止まる(幅 0 の面や重なった
/// 壁を残した形を返さない)。少し広い(4.4)時は 0.4 の隙間が開く。少し狭い(3.6)時は詰まったリブに
/// なるか、止まる。台とリブの入り隅の内側は、角か、厚さ 2 の丸め(4 の時は、左右の丸めが 1 点で触れる)。
#[test]
fn shell_of_a_rib_exactly_twice_the_wall_thick_does_not_leave_a_zero_gap() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let t = 2.0;
    // 台の中の空所 16×6、奥行は 20 − 底の 2
    let base_void = 16.0 * 6.0 * 18.0;
    for w in [4.4, 4.0, 3.6] {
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
        let mut doc = b.finish("リブ");
        let full = (200.0 + 10.0 * w) * 20.0;
        let end = format!("f{}:end", tee.0);
        let sh = insert(
            &mut doc,
            SHELL,
            shell_of(
                vec![Ref::Face {
                    feature: tee,
                    face: end,
                }],
                t,
            ),
        );
        // リブの中の隙間(幅 w − 2t、台の空所の上 8 から リブの上 − t の 18 まで)
        let slot = (w - 2.0 * t).max(0.0) * 10.0 * 18.0;
        let want = full - base_void - slot;
        match outcome(&mut doc, sh, &k) {
            Ok(v) => {
                let round = (w >= 2.0 * t).then(|| want - 2.0 * (1.0 - PI / 4.0) * t * t * 18.0);
                let ok = close(v, want, 1e-4) || round.is_some_and(|r| close(v, r, 1e-4));
                assert!(ok, "w={w}: 体積 {v} vs {want} か {round:?}");
            }
            Err(m) => assert!(
                w <= 2.0 * t && m.contains("シェルを作れません"),
                "w={w}: {m}"
            ),
        }
    }
}

/// 段のある板(XY の L: 下の段 0〜10 は高さ 5、上の段 10〜20 は高さ 10、奥行 20)の上の段の面を
/// 開けて厚さ 2 のシェルにする。壁は段を回り込んでも厚さ 2 を保つ。空所は、下の段の上 2 まで
/// (x 2〜12)と上の段(x 12〜18、y 2〜10)を合わせた形で、段の入り隅の内側は角か、厚さ 2 の丸め。
#[test]
fn shell_wall_keeps_its_thickness_through_a_step() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はシェルに対応していない");
    }
    let mut b = DocBuilder::new();
    let step = prism(
        &mut b,
        &[
            [0.0, 0.0],
            [20.0, 0.0],
            [20.0, 10.0],
            [10.0, 10.0],
            [10.0, 5.0],
            [0.0, 5.0],
        ],
        20.0,
    );
    let mut doc = b.finish("段");
    let faces = faces_of(&mut doc, step, &k);
    let high = plane_face(&faces, [0.0, 1.0, 0.0], [15.0, 10.0, 0.0]);
    let sh = insert(
        &mut doc,
        SHELL,
        shell_of(
            vec![Ref::Face {
                feature: step,
                face: high,
            }],
            2.0,
        ),
    );
    let full = (200.0 - 50.0) * 20.0;
    // 空所の断面: 下の段の上 y 2〜3(x 2〜12)と上の段 x 12〜18(y 2〜10)。奥行 16
    let void = (10.0 * 1.0 + 6.0 * 8.0) * 16.0;
    let sharp = full - void;
    // 入り隅を厚さ 2 の丸めで回すと、空所が 2×2 の角から 1/4 円を除いた分だけ広い
    let round = sharp - (4.0 - PI) * 16.0;
    match outcome(&mut doc, sh, &k) {
        Ok(v) => assert!(
            close(v, sharp, 1e-4) || close(v, round, 1e-4),
            "体積 {v}(角 {sharp}・丸め {round})"
        ),
        Err(m) => panic!("止まった: {m}"),
    }
}

/// 太さの半径 3・中心の半径 5 の円環(輪の穴の半径 2)の面をオフセットする。外へ 1 なら太さ 4 の
/// 円環、内へ 2 なら太さ 1 の円環。外へ 3 だと太さ 6 が中心の半径 5 を越えて穴の向こう側の面と
/// 交わる。黙って形を返さず、理由つきで止まる。
#[test]
fn offsetting_a_torus_face_past_its_hole_is_refused() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は面のオフセットに対応していない");
    }
    let torus = |minor: f64| 2.0 * PI * PI * 5.0 * minor * minor;
    let run = |d: f64| {
        let mut b = DocBuilder::new();
        let mut s = SketchBuilder::new(SketchPlane::Xy);
        let c = s.fixed_point(0.0, 5.0);
        s.circle(c, "6 mm", 3.0);
        let profile = b.feature(kmb_sketch::SKETCH, "断面", s.build());
        let ring = b.feature(
            REVOLVE,
            "円環",
            Revolve {
                profile: Some(profile),
                axis: Axis::SketchX,
                angle: "360 deg".into(),
                ..Default::default()
            },
        );
        let mut doc = b.finish("円環");
        assert!(close(
            outcome(&mut doc, ring, &k).unwrap(),
            torus(3.0),
            1e-3
        ));
        let faces: Vec<_> = faces_of(&mut doc, ring, &k)
            .into_iter()
            .map(|f| Ref::Face {
                feature: ring,
                face: f.name,
            })
            .collect();
        let off = insert(
            &mut doc,
            OFFSET_FACES,
            json!({"faces": faces, "distance": format!("{d} mm")}),
        );
        outcome(&mut doc, off, &k)
    };
    for (d, minor) in [(1.0, 4.0), (-2.0, 1.0)] {
        let v = run(d).unwrap_or_else(|m| panic!("d={d}: {m}"));
        assert!(
            close(v, torus(minor), 1e-3),
            "d={d}: {v} vs {}",
            torus(minor)
        );
    }
    match run(3.0) {
        Err(m) => assert!(m.contains("交わ") || m.contains("オフセット"), "{m}"),
        Ok(v) => panic!("穴を越えた円環の面が返った(体積 {v})"),
    }
}
