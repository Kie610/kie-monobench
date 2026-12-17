//! 楕円・スプラインの辺を測る通しの試験。
//!
//! 確かめること: 楕円とスプラインの輪郭を押し出したボディの上の縁を 1 つ測ると、長さの行は表示用の
//! 網の折れ線(弦の分だけ短い)でなく、形そのものの長さになる。楕円は周の長さの式(積分)の値に合う。

use kmb_cad_extrude::{EXTRUDE, Extrude};
use kmb_samples::sample::DocBuilder;
use kmb_session::{Headless, MeasurePick};
use kmb_sketch::{Sketch, SketchPlane};

/// XY 平面に `draw` で描いたスケッチを 10 mm 押し出した文書を開いた Headless と、ボディの ID。
fn extruded(draw: impl FnOnce(&mut Sketch)) -> (Headless, u64) {
    let mut s = Sketch {
        plane: SketchPlane::Xy,
        ..Default::default()
    };
    draw(&mut s);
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
    let h = Headless::with_document(kmb_bundle::modules(), b.finish("曲線の柱"), None);
    (h, body.0)
}

/// 上の面(z = 10)にある、曲がった網の稜線(3 点以上)の番号と、折れ線の長さ。
fn top_curves(h: &Headless, body: u64) -> Vec<(usize, f64)> {
    let meshes = h.meshes().unwrap();
    let (_, mesh) = meshes
        .iter()
        .find(|(f, _)| f.0 == body)
        .expect("ボディの網");
    mesh.edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.len() > 2 && e.iter().all(|p| (p[2] - 10.0).abs() < 1e-4))
        .map(|(i, e)| {
            let len = e
                .windows(2)
                .map(|w| {
                    (0..3)
                        .map(|k| (w[1][k] - w[0][k]) as f64)
                        .map(|d| d * d)
                        .sum::<f64>()
                        .sqrt()
                })
                .sum();
            (i, len)
        })
        .collect()
}

/// 辺を 1 つ測った時の、長さの行(名前と mm の数)。
fn length_row(h: &Headless, body: u64, edge: usize) -> (String, f64) {
    let r = h
        .measure(
            &[MeasurePick {
                body: Some(body),
                face: None,
                edge: Some(edge),
                center: None,
                point: None,
            }],
            None,
        )
        .unwrap();
    let row = r["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"].as_str().unwrap().starts_with("長さ"))
        .unwrap_or_else(|| panic!("長さの行が無い: {r}"));
    let v = row["value"].as_str().unwrap();
    (
        row["name"].as_str().unwrap().to_string(),
        v.split_whitespace().next().unwrap().parse().unwrap(),
    )
}

#[test]
fn the_length_of_an_ellipse_or_spline_edge_is_measured_on_the_true_shape() {
    // 長半径 30・短半径 12 の楕円
    let (h, body) = extruded(|s| {
        s.add_ellipse((None, [0.0, 0.0]), (None, [30.0, 0.0]), [4.0, 12.0])
            .unwrap();
    });
    let (a, b) = (30.0f64, 12.0f64);
    let n = 200_000;
    let want: f64 = (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * (i as f64 + 0.5) / n as f64;
            (a * a * t.sin().powi(2) + b * b * t.cos().powi(2)).sqrt()
        })
        .sum::<f64>()
        * std::f64::consts::TAU
        / n as f64;
    let curves = top_curves(&h, body);
    assert_eq!(curves.len(), 1, "上の縁は楕円 1 本: {curves:?}");
    let (edge, mesh) = curves[0];
    // 網の折れ線は弦の分だけ短い(表示で 0.001 mm の桁に出る差)
    assert!(want - mesh > 1e-3, "{mesh} vs {want}");
    let (name, got) = length_row(&h, body, edge);
    assert_eq!(name, "長さ", "形そのものの長さ");
    assert!((got - want).abs() < 1e-3, "{got} vs {want}");

    // フィット点のスプライン (0,0)→(10,8)→(20,0) と両端を結ぶ線分
    let (h, body) = extruded(|s| {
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
    });
    let curves = top_curves(&h, body);
    assert_eq!(curves.len(), 1, "上の縁の曲線はスプライン 1 本: {curves:?}");
    let (edge, mesh) = curves[0];
    let (name, got) = length_row(&h, body, edge);
    assert_eq!(name, "長さ", "形そのものの長さ");
    // 網の弦は内側を通るので、形の長さは折れ線より長く、その差は表示の許容差の範囲
    assert!(got >= mesh - 1e-3 && got < mesh + 0.1, "{got} vs {mesh}");
}
