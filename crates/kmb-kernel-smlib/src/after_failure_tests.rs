//! ブーリアンが途中で失敗した後に同じ手順で作った形が、失敗の前と変わらないこと。
//! カーネルの中の状態(文脈)はプロセスに 1 つで使い回すので、失敗の道で戻し忘れた印が残ると、
//! 後の形の作り方が変わる。
use kmb_contract::kernel::rect_loop;
use kmb_core::kernel::*;

use crate::{SmlibKernel, ffi};

/// `origin` を通り、x 軸のまわりに `tilt`(rad)傾けた XY 平面。
fn tilted(origin: P3, tilt: f64) -> Plane {
    Plane {
        origin,
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, tilt.cos(), tilt.sin()],
    }
}

fn on(plane: Plane, outer: ProfileLoop) -> Profile {
    Profile {
        plane,
        regions: vec![Region {
            outer,
            holes: vec![],
        }],
    }
}

/// 一辺 10 の箱。
fn cube(k: &SmlibKernel, plane: Plane, tag: &str) -> ShapeHandle {
    k.extrude(
        &on(plane, rect_loop(0.0, 0.0, 10.0, 10.0, 1)),
        0.0,
        10.0,
        tag,
    )
    .unwrap()
}

fn circle(radius: f64) -> ProfileLoop {
    ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: "c1".into(),
            segment: Segment::Circle {
                center: [0.0, 0.0],
                radius,
            },
            reversed: false,
        }],
    }
}

/// 高さ 10 の円柱。
fn cylinder(k: &SmlibKernel, plane: Plane, radius: f64, tag: &str) -> ShapeHandle {
    k.extrude(&on(plane, circle(radius)), 0.0, 10.0, tag)
        .unwrap()
}

/// 形を比べる値: 体積と、立体の数・面の名前・表示用の網の三角形の数。
fn snapshot(k: &SmlibKernel, h: ShapeHandle) -> (f64, String) {
    let mut names: Vec<String> = k.faces(h).unwrap().into_iter().map(|f| f.name).collect();
    names.sort();
    let text = format!(
        "立体 {:?} 面 {names:?} 三角形 {}",
        k.check(h).unwrap(),
        k.mesh(h, 0.05).unwrap().triangles.len()
    );
    (k.volume(h).unwrap(), text)
}

/// 作り比べる形: 傾いた円柱が抜ける箱の 3 つの演算と、箱の丸め・シェル。
fn shapes() -> Vec<(f64, String)> {
    let k = SmlibKernel::new();
    let a = cube(&k, Plane::XY, "a");
    let b = cylinder(&k, tilted([10.0, 5.0, 2.0], 0.05), 3.0, "b");
    let mut made: Vec<ShapeHandle> = [BooleanOp::Union, BooleanOp::Subtract, BooleanOp::Intersect]
        .into_iter()
        .map(|op| k.boolean(op, a, b).unwrap())
        .collect();
    let edge = EdgeBlend::new(
        ["a:end".into(), "a:side:e1".into()],
        [5.0, 0.0, 10.0],
        2.0,
        false,
    );
    let round = k.blend_edges(a, &[edge], "r").unwrap();
    made.push(round);
    made.push(k.shell(round, &["a:start".into()], 1.0, "s").unwrap());
    made.into_iter().map(|h| snapshot(&k, h)).collect()
}

/// 太さ 5・軸からの距離 10 の輪(軸は `plane` の y 軸)。
fn ring(k: &SmlibKernel, plane: Plane, tag: &str) -> ShapeHandle {
    let mut tube = circle(5.0);
    if let Segment::Circle { center, .. } = &mut tube.edges[0].segment {
        *center = [10.0, 0.0];
    }
    let (o, axis) = (plane.origin, plane.y_axis);
    k.revolve(&on(plane, tube), o, axis, std::f64::consts::TAU, tag)
        .unwrap()
}

/// カーネルが計算の途中で失敗する組(輪どうし・輪と箱・円柱どうしがかする)を当て、失敗した数と、
/// そのうち「結合の計算中」の印が残った数を返す。どれが失敗するかは版や環境で変わりうるので、組を
/// 幾つか持つ。
fn fail() -> (usize, usize) {
    let k = SmlibKernel::new();
    let pairs = [
        (
            ring(&k, Plane::XY, "a"),
            ring(&k, tilted([-10.0, 0.0, 0.0], 0.0), "b"),
        ),
        (
            cube(&k, tilted([10.0, 5.0, 5.0], 0.7), "a"),
            ring(&k, tilted([15.0, 10.0, 5.0], 0.7), "b"),
        ),
        (
            cylinder(&k, tilted([10.0, 10.0, 15.0], 0.7), 5.0, "a"),
            cylinder(&k, tilted([0.0, 10.0, 5.0], 1e-4), 5.0, "b"),
        ),
    ];
    let (mut failed, mut left) = (0, 0);
    for (a, b) in pairs {
        for op in [BooleanOp::Union, BooleanOp::Subtract, BooleanOp::Intersect] {
            if let Err(e) = k.boolean(op, a, b)
                && e.to_string().contains("SMLib の状態")
            {
                failed += 1;
                let _g = ffi::lock_wait();
                left += usize::from(ffi::test_doing_boolean());
            }
        }
    }
    (failed, left)
}

#[test]
fn a_failed_boolean_leaves_later_shapes_unchanged() {
    let before = shapes();
    let (failed, left) = fail();
    assert!(failed > 0, "カーネルの中で失敗する組が 1 つも無い");
    let after = shapes();
    for ((v0, s0), (v1, s1)) in before.iter().zip(&after) {
        assert_eq!(s0, s1, "失敗の前と後で形が違う");
        // 体積の計算は、同じ形でもメモリの置かれ方で相対 1e-7 ほど揺れる
        assert!((v0 - v1).abs() <= 1e-6 * v0, "体積 {v0} → {v1}");
    }
    assert_eq!(left, 0, "失敗 {failed} 回のうち、計算中の印が残った数");
}
