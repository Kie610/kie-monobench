//! 内側でつぶれる丸め(半径が壁の厚さ以下)と細い台(幅が壁の 2 倍以下)のある立体のシェルが、寸法から
//! 求めた体積どおりになること。作れない形は断ること。
use kmb_core::kernel::*;
use kmb_kernel_smlib::*;
use std::f64::consts::PI;

/// 壁の厚さ
const T: f64 = 2.0;

fn line(name: &str, a: [f64; 2], b: [f64; 2]) -> ProfileEdge {
    ProfileEdge {
        curve: None,
        name: name.into(),
        segment: Segment::Line { a, b },
        reversed: false,
    }
}

fn circle(name: &str, center: [f64; 2], radius: f64) -> ProfileLoop {
    ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: name.into(),
            segment: Segment::Circle { center, radius },
            reversed: false,
        }],
    }
}

/// 点を順につないだ閉じた輪。辺の名前は e1 から。
fn polygon(pts: &[[f64; 2]]) -> ProfileLoop {
    let n = pts.len();
    ProfileLoop {
        edges: (0..n)
            .map(|i| line(&format!("e{}", i + 1), pts[i], pts[(i + 1) % n]))
            .collect(),
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> ProfileLoop {
    polygon(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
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

/// 箱。面は `<tag>:side:e1`(y = 下)・`e2`(x = 右)・`e3`(y = 上)・`e4`(x = 左)・`:end`(上)・`:start`(下)。
fn cuboid(k: &SmlibKernel, lo: [f64; 3], hi: [f64; 3], tag: &str) -> ShapeHandle {
    k.extrude(
        &on(Plane::XY.offset(lo[2]), rect(lo[0], lo[1], hi[0], hi[1])),
        0.0,
        hi[2] - lo[2],
        tag,
    )
    .unwrap()
}

/// z 向きの円柱。側面は `<tag>:side:c1`。
fn cylinder(k: &SmlibKernel, c: [f64; 2], r: f64, z0: f64, z1: f64, tag: &str) -> ShapeHandle {
    k.extrude(
        &on(Plane::XY.offset(z0), circle("c1", c, r)),
        0.0,
        z1 - z0,
        tag,
    )
    .unwrap()
}

fn blend(a: &str, b: &str, point: P3, size: f64) -> EdgeBlend {
    EdgeBlend::new([a.into(), b.into()], point, size, false)
}

fn names(k: &SmlibKernel, h: ShapeHandle) -> Vec<String> {
    k.faces(h).unwrap().into_iter().map(|f| f.name).collect()
}

/// `shape` をシェルにすると、体積が `void` だけ減る。`open` が空なら中に閉じた空洞ができる。
fn hollows(k: &SmlibKernel, name: &str, shape: ShapeHandle, open: &[&str], void: f64) {
    let open: Vec<String> = open.iter().map(|s| s.to_string()).collect();
    let h = k
        .shell(shape, &open, T, "s")
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let voids = i64::from(open.is_empty());
    assert_eq!(k.check(h).unwrap(), (true, 1, voids), "{name}");
    let (v, want) = (k.volume(h).unwrap(), k.volume(shape).unwrap() - void);
    assert!((v - want).abs() < 1e-4, "{name}: {v} と {want}");
}

fn join(k: &SmlibKernel, a: ShapeHandle, b: ShapeHandle) -> ShapeHandle {
    k.boolean(BooleanOp::Union, a, b).unwrap()
}

fn base(k: &SmlibKernel) -> ShapeHandle {
    cuboid(k, [0.0; 3], [20.0, 20.0, 10.0], "b")
}

/// 正三角形(角が 60 度)と正六角形(120 度)の柱の、上の縁だけと、上の縁と縦の辺の両方を壁より小さく
/// 丸める。直角でない角でも、内側は角のままの柱になる。
#[test]
fn small_rounds_on_prisms_leave_sharp_corners_inside() {
    let k = SmlibKernel::new();
    let (inner, r) = (10.0, 1.5);
    for n in [3usize, 6] {
        let turn = PI / n as f64;
        let pts: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let a = 2.0 * turn * i as f64;
                [a.cos(), a.sin()].map(|v| v * inner / turn.cos())
            })
            .collect();
        let prism = k
            .extrude(&on(Plane::XY, polygon(&pts)), 0.0, 10.0, "b")
            .unwrap();
        let side = |i: usize| format!("b:side:e{}", i % n + 1);
        let top = (0..n).map(|i| {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let at = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, 10.0];
            blend("b:end", &side(i), at, r)
        });
        let up = (0..n).map(|i| blend(&side(i + n - 1), &side(i), [pts[i][0], pts[i][1], 5.0], r));
        let top: Vec<_> = top.collect();
        let all: Vec<_> = top.iter().cloned().chain(up).collect();
        let area = n as f64 * (inner - T).powi(2) * turn.tan();
        for (which, edges) in [("上", &top), ("両方", &all)] {
            let shape = k.blend_edges(prism, edges, "f").unwrap();
            let name = format!("{n} 角柱 {which}");
            hollows(&k, &name, shape, &["b:start"], area * 8.0);
            hollows(&k, &name, shape, &[], area * 6.0);
        }
    }
}

/// 外側の面と丸めと台は元の名前のまま残り、内側の面は、動かした元の面の名前で呼ぶ(つぶれる所の無い
/// シェルと同じ決め方)。
#[test]
fn faces_keep_the_names_of_an_ordinary_shell() {
    let k = SmlibKernel::new();
    let box_ = base(&k);
    let edge = blend("b:side:e1", "b:side:e2", [20.0, 0.0, 5.0], 1.0);
    let round = k.blend_edges(box_, &[edge], "f").unwrap();
    let shape = join(
        &k,
        round,
        cuboid(&k, [8.0, 8.0, 10.0], [11.0, 11.0, 14.0], "c"),
    );
    let open = ["b:start".to_string()];
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    let plain = names(&k, k.shell(box_, &open, T, "s").unwrap());
    let mut want = names(&k, shape);
    want.extend(plain.into_iter().filter(|n| n.starts_with("s:in:")));
    let got = names(&k, k.shell(shape, &open, T, "s").unwrap());
    assert_eq!(sorted(got), sorted(want));
}

/// 細い台が、丸めた箱・太い台・ほかの細い台の上に載る形と、側面に付く形。太い台は低くても細いと
/// みなさず、中に空所を作る。
#[test]
fn thin_bosses_stay_solid_and_wide_ones_do_not() {
    let k = SmlibKernel::new();
    let floor = ["b:start"];
    let post =
        |lo: f64, hi: f64, z0: f64, z1: f64, tag: &str| cuboid(&k, [lo, lo, z0], [hi, hi, z1], tag);
    let wide = join(&k, base(&k), post(6.0, 14.0, 10.0, 14.0, "c"));
    let on_wide = join(&k, wide, post(9.0, 11.0, 14.0, 18.0, "d"));
    hollows(&k, "太い台の上", on_wide, &floor, 2048.0 + 64.0);
    let thin = join(&k, base(&k), post(8.0, 12.0, 10.0, 14.0, "c"));
    let on_thin = join(&k, thin, post(9.0, 11.0, 14.0, 18.0, "d"));
    hollows(&k, "細い台の上", on_thin, &floor, 2048.0);
    let beside = join(&k, thin, post(3.0, 6.0, 10.0, 18.0, "d"));
    hollows(&k, "台が 2 つ", beside, &floor, 2048.0);
    let wall = cuboid(&k, [20.0, 8.5, 3.0], [24.0, 11.5, 8.0], "c");
    hollows(&k, "側面の台", join(&k, base(&k), wall), &floor, 2048.0);
    for r in [1.5, 2.0] {
        let pin = cylinder(&k, [10.0, 10.0], r, 10.0, 18.0, "c");
        let shape = join(&k, base(&k), pin);
        hollows(&k, "丸い台", shape, &floor, 2048.0);
        hollows(&k, "丸い台", shape, &[], 1536.0);
    }
}

/// 台を抜けて箱の中まで入る穴、箱の端まで通るリブ、壁より厚みの足りない箱は、計算どおりか断る。
#[test]
fn shapes_beyond_the_simple_ones_are_exact_or_refused() {
    let k = SmlibKernel::new();
    let pin = join(
        &k,
        base(&k),
        cylinder(&k, [10.0, 10.0], 2.0, 10.0, 14.0, "c"),
    );
    let drill = cylinder(&k, [10.0, 10.0], 0.5, 9.0, 15.0, "d");
    let drilled = k.boolean(BooleanOp::Subtract, pin, drill).unwrap();
    let open = ["b:start".to_string()];
    assert!(k.shell(drilled, &open, T, "s").is_err());
    let rib = cuboid(&k, [8.5, 0.0, 10.0], [11.5, 20.0, 14.0], "c");
    let ribbed = join(&k, base(&k), rib);
    if let Ok(h) = k.shell(ribbed, &open, T, "s") {
        let want = k.volume(ribbed).unwrap() - 2048.0;
        assert!((k.volume(h).unwrap() - want).abs() < 1e-4);
    }
    let edge = blend("b:side:e1", "b:side:e2", [20.0, 0.0, 5.0], 1.0);
    let round = k.blend_edges(base(&k), &[edge], "f").unwrap();
    assert!(k.shell(round, &[], 5.0, "s").is_err());
}
