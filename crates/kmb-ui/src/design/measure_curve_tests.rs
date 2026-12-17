//! 画面の試験: 測る道具で楕円の辺を 1 つ選ぶと、長さは表示用の網の折れ線でなく、形そのものの長さ。

use crate::Workspace;
use crate::measure::Target;
use kmb_cad_extrude::{EXTRUDE, Extrude};
use kmb_samples::sample::DocBuilder;
use kmb_sketch::{Sketch, SketchPlane};

#[test]
fn an_ellipse_edge_is_measured_on_the_true_shape() {
    // 長半径 30・短半径 12 の楕円を 10 mm 押し出す
    let mut s = Sketch {
        plane: SketchPlane::Xy,
        ..Default::default()
    };
    s.add_ellipse((None, [0.0, 0.0]), (None, [30.0, 0.0]), [4.0, 12.0])
        .unwrap();
    let mut b = DocBuilder::new();
    let sk = b.feature(kmb_sketch::SKETCH, "楕円", s);
    b.feature(
        EXTRUDE,
        "柱",
        Extrude {
            profile: Some(sk),
            distance: "10 mm".into(),
            ..Default::default()
        },
    );
    let mut ws = Workspace::new(b.finish("楕円の柱"), None, kmb_bundle::modules());
    ws.wait();
    let body = &ws.cur.scene.bodies[0];
    let feature = body.feature;
    let edge = body
        .mesh
        .edges
        .iter()
        .position(|e| e.len() > 2 && e.iter().all(|p| (p[2] - 10.0).abs() < 1e-4))
        .expect("上の縁の楕円");
    ws.toggle_measure();
    ws.cur.measure.as_mut().unwrap().picks = vec![Target::Edge { feature, edge }];
    ws.measure_refresh();
    let rows = ws.cur.measure.as_ref().unwrap().report.rows.clone();
    // 周の長さ(楕円の速さの積分を細かく足した値)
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
    assert_eq!(
        rows,
        vec![("長さ".to_string(), format!("{want:.3} mm"))],
        "形そのものの長さ"
    );
}
