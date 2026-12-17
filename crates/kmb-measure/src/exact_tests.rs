//! 確かめること: 2 つ選んだ物の最短を、網で見つけた近い所から形そのもので詰めると、式の値に合う
//! (球と平面・円柱どうし・円の辺どうし・点と球)。カーネルが答えない時は網のまま測り、精度の注を残す。
//! 面を 1 つ選ぶと、面積はカーネルが形そのもので求めた値(式の値)になり、答えない時は網で数えた値と
//! 示す。曲線の辺を 1 つ選ぶと、長さはカーネルが形そのもので求めた値になり、無い時と網の折れ線に
//! 合わない時(別の辺を指した時)は網の値と示す。
//!
//! 形は式で答える試験用のカーネルで持ち、網はわざと粗く作る(網の点が最短の所に来ないようにずらす)。

use super::*;
use kmb_core::{ClosestPoint, KernelError, NullKernel, ShapePart};

const N: usize = 16;

/// 式で答える形。
#[derive(Clone, Copy)]
enum Form {
    Sphere {
        c: P,
        r: f64,
    },
    /// x = `x` の平らな面(y・z は ±`half`)
    Wall {
        x: f64,
        half: f64,
    },
    /// z の向きの円柱の側面(中心 (cx, cy)、半径 r、高さ z0〜z1)と、上と下の縁の円
    Cylinder {
        cx: f64,
        cy: f64,
        r: f64,
        z0: f64,
        z1: f64,
    },
}

struct Analytic(Vec<Form>);

fn on_circle(cx: f64, cy: f64, r: f64, z: f64, p: P) -> P {
    let d = [p[0] - cx, p[1] - cy];
    let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
    [cx + r * d[0] / l, cy + r * d[1] / l, z]
}

impl Kernel for Analytic {
    fn name(&self) -> &str {
        "analytic"
    }

    fn closest_point(
        &self,
        shape: ShapeHandle,
        part: &ShapePart,
        p: P,
    ) -> Result<ClosestPoint, KernelError> {
        let form = self
            .0
            .get(shape.0 as usize)
            .ok_or(KernelError::UnknownShape(shape))?;
        let point = match (*form, part) {
            (Form::Sphere { c, r }, ShapePart::Face { .. } | ShapePart::Body) => {
                add(c, scale(normalize(sub(p, c)), r))
            }
            (Form::Wall { x, half }, ShapePart::Face { .. } | ShapePart::Body) => {
                [x, p[1].clamp(-half, half), p[2].clamp(-half, half)]
            }
            (Form::Cylinder { cx, cy, r, z0, z1 }, ShapePart::Face { .. } | ShapePart::Body) => {
                on_circle(cx, cy, r, p[2].clamp(z0, z1), p)
            }
            (Form::Cylinder { cx, cy, r, z0, z1 }, ShapePart::Edge { at }) => {
                // 指した点に近い方の縁
                let z = if (at[2] - z1).abs() < (at[2] - z0).abs() {
                    z1
                } else {
                    z0
                };
                on_circle(cx, cy, r, z, p)
            }
            _ => return Err(KernelError::Failed("辺がありません".into())),
        };
        Ok(ClosestPoint {
            point,
            distance: dist(p, point),
            face: None,
            normal: None,
        })
    }

    fn face_area(&self, shape: ShapeHandle, _: &str) -> Result<f64, KernelError> {
        use std::f64::consts::PI;
        Ok(
            match *self
                .0
                .get(shape.0 as usize)
                .ok_or(KernelError::UnknownShape(shape))?
            {
                Form::Sphere { r, .. } => 4.0 * PI * r * r,
                Form::Wall { half, .. } => 4.0 * half * half,
                Form::Cylinder { r, z0, z1, .. } => 2.0 * PI * r * (z1 - z0),
            },
        )
    }
}

fn mesh_of(form: Form) -> Mesh {
    let mut m = Mesh {
        face_names: vec!["f".into()],
        ..Default::default()
    };
    let vertex = |m: &mut Mesh, p: P| {
        m.positions.push(p.map(|v| v as f32));
        m.normals.push([0.0; 3]);
        (m.positions.len() - 1) as u32
    };
    // 経度は半目ずらし、最短の所に網の点を置かない
    let angle = |i: usize| std::f64::consts::TAU * (i as f64 + 0.5) / N as f64;
    match form {
        Form::Sphere { c, r } => {
            let rows = N / 2;
            let mut grid = vec![];
            for j in 0..=rows {
                let t = std::f64::consts::PI * j as f64 / rows as f64;
                let row: Vec<u32> = (0..N)
                    .map(|i| {
                        let (s, cs) = angle(i).sin_cos();
                        let p = add(c, scale([t.sin() * cs, t.sin() * s, t.cos()], r));
                        vertex(&mut m, p)
                    })
                    .collect();
                grid.push(row);
            }
            for j in 0..rows {
                for i in 0..N {
                    let (a, b) = (grid[j][i], grid[j][(i + 1) % N]);
                    let (c2, d) = (grid[j + 1][i], grid[j + 1][(i + 1) % N]);
                    m.triangles.push([a, c2, d]);
                    m.triangles.push([a, d, b]);
                }
            }
        }
        Form::Wall { x, half } => {
            let q = [
                [x, -half, -half],
                [x, half, -half],
                [x, half, half],
                [x, -half, half],
            ]
            .map(|p| vertex(&mut m, p));
            m.triangles.push([q[0], q[1], q[2]]);
            m.triangles.push([q[0], q[2], q[3]]);
        }
        Form::Cylinder { cx, cy, r, z0, z1 } => {
            let ring = |m: &mut Mesh, z: f64| -> Vec<u32> {
                (0..N)
                    .map(|i| {
                        let (s, c) = angle(i).sin_cos();
                        vertex(m, [cx + r * c, cy + r * s, z])
                    })
                    .collect()
            };
            let (lo, hi) = (ring(&mut m, z0), ring(&mut m, z1));
            for i in 0..N {
                let k = (i + 1) % N;
                m.triangles.push([lo[i], lo[k], hi[k]]);
                m.triangles.push([lo[i], hi[k], hi[i]]);
            }
            for z in [z1, z0] {
                m.edges.push(
                    (0..=N)
                        .map(|i| {
                            let (s, c) = angle(i % N).sin_cos();
                            [(cx + r * c) as f32, (cy + r * s) as f32, z as f32]
                        })
                        .collect(),
                );
            }
        }
    }
    m.triangle_faces = vec![0; m.triangles.len()];
    m
}

struct Scene {
    kernel: Analytic,
    meshes: Vec<(FeatureId, Mesh)>,
    bodies: Vec<(FeatureId, ShapeHandle)>,
}

fn scene(forms: &[Form]) -> Scene {
    Scene {
        kernel: Analytic(forms.to_vec()),
        meshes: forms
            .iter()
            .enumerate()
            .map(|(i, f)| (FeatureId(i as u64 + 1), mesh_of(*f)))
            .collect(),
        bodies: (0..forms.len())
            .map(|i| (FeatureId(i as u64 + 1), ShapeHandle(i as u64)))
            .collect(),
    }
}

fn face(i: u64) -> Target {
    Target::Face(Pick {
        feature: FeatureId(i),
        face: "f".into(),
    })
}

/// 最短の測り方で測り、寸法の線の長さ(数)と表の行を返す。
fn shortest(s: &Scene, picks: &[Target], kernel: Option<&dyn Kernel>) -> (f64, Report) {
    let exact = kernel.map(|kernel| Exact {
        kernel,
        bodies: &s.bodies,
    });
    let r = measure_exact(&s.meshes, picks, Basis::Min, false, None, exact.as_ref());
    let (p, q) = r.line.expect("寸法の線");
    (dist(p, q), r)
}

fn has_note(r: &Report) -> bool {
    r.rows.iter().any(|(k, _)| k == "注")
}

#[test]
fn a_sphere_and_a_flat_face_are_measured_on_the_true_shape() {
    let s = scene(&[
        Form::Sphere {
            c: [0.0; 3],
            r: 3.0,
        },
        Form::Wall { x: 4.0, half: 10.0 },
    ]);
    let picks = [face(1), face(2)];
    // 網だけでは、粗い網の弦の分だけ大きく出る
    let (mesh, r) = shortest(&s, &picks, None);
    assert!(mesh - 1.0 > 0.05, "{mesh}");
    assert!(has_note(&r), "{:?}", r.rows);
    // 形そのもので詰めると式の値(4 − 3)になり、精度の注は要らない
    let (d, r) = shortest(&s, &picks, Some(&s.kernel));
    assert!((d - 1.0).abs() < 1e-9, "{d}");
    assert!(!has_note(&r), "{:?}", r.rows);
    assert_eq!(r.rows[r.primary], ("最短の距離".into(), "1.000 mm".into()));
}

#[test]
fn two_cylinders_are_measured_on_the_true_shape() {
    // 平行な 2 本の円柱(半径 2 と 1.5、中心の間 3.8)の隙間は 0.3
    let s = scene(&[
        Form::Cylinder {
            cx: 0.0,
            cy: 0.0,
            r: 2.0,
            z0: 0.0,
            z1: 10.0,
        },
        Form::Cylinder {
            cx: 3.8,
            cy: 0.0,
            r: 1.5,
            z0: 2.0,
            z1: 8.0,
        },
    ]);
    let (d, _) = shortest(&s, &[face(1), face(2)], Some(&s.kernel));
    assert!((d - 0.3).abs() < 1e-9, "{d}");
}

#[test]
fn two_circle_edges_are_measured_on_the_true_curve() {
    // 上の縁どうし: 半径 2(z = 10)と半径 1.5(z = 13)、中心は x で 6 離れる。
    // 最短は向かい合う点どうしで √((6 − 3.5)² + 3²)
    let s = scene(&[
        Form::Cylinder {
            cx: 0.0,
            cy: 0.0,
            r: 2.0,
            z0: 0.0,
            z1: 10.0,
        },
        Form::Cylinder {
            cx: 6.0,
            cy: 0.0,
            r: 1.5,
            z0: 5.0,
            z1: 13.0,
        },
    ]);
    let rim = |f: u64| Target::Edge {
        feature: FeatureId(f),
        edge: 0,
    };
    let want = (2.5f64 * 2.5 + 9.0).sqrt();
    let (d, _) = shortest(&s, &[rim(1), rim(2)], Some(&s.kernel));
    assert!((d - want).abs() < 1e-9, "{d} {want}");
}

#[test]
fn a_point_and_a_sphere_are_measured_on_the_true_shape() {
    let s = scene(&[Form::Sphere {
        c: [0.0; 3],
        r: 3.0,
    }]);
    let vertex = Target::Vertex {
        feature: FeatureId(1),
        at: [10.0 * 0.6, 10.0 * 0.8, 0.0],
    };
    let (d, _) = shortest(&s, &[vertex, face(1)], Some(&s.kernel));
    assert!((d - 7.0).abs() < 1e-9, "{d}");
}

#[test]
fn a_kernel_that_cannot_answer_leaves_the_mesh_value_and_its_note() {
    let s = scene(&[
        Form::Sphere {
            c: [0.0; 3],
            r: 3.0,
        },
        Form::Wall { x: 4.0, half: 10.0 },
    ]);
    let picks = [face(1), face(2)];
    let (mesh, _) = shortest(&s, &picks, None);
    let (d, r) = shortest(&s, &picks, Some(&NullKernel));
    assert_eq!(d, mesh);
    assert!(has_note(&r), "{:?}", r.rows);
}

/// 1 つ選んだ面の、面積の行。`kernel` があれば、選んだ面の形そのものの面積をそのカーネルに聞く。
fn area_row(s: &Scene, i: u64, kernel: Option<&dyn Kernel>) -> Option<(String, String)> {
    let body = kernel.map(|k| {
        BodyFacts {
            props: MassProps {
                volume: 1.0,
                area: 1.0,
                min: [0.0; 3],
                max: [1.0; 3],
                centroid: None,
                inertia: None,
            },
            sheet: false,
            material: None,
            face_area: None,
        }
        .with_face_area(k, ShapeHandle(i - 1), "f")
    });
    measure(
        &s.meshes,
        &[face(i)],
        Basis::Center,
        false,
        body.map(|b| Facts::Body(Box::new(b))),
    )
    .rows
    .into_iter()
    .find(|(k, _)| k.starts_with("面積"))
}

#[test]
fn the_area_of_a_curved_face_comes_from_the_true_shape() {
    use std::f64::consts::PI;
    let s = scene(&[
        Form::Sphere {
            c: [0.0; 3],
            r: 3.0,
        },
        Form::Cylinder {
            cx: 0.0,
            cy: 0.0,
            r: 2.0,
            z0: 0.0,
            z1: 5.0,
        },
    ]);
    let k: &dyn Kernel = &s.kernel;
    // 球: 粗い網(16 分割)は 4π·3² より数 % 小さいが、形そのものの値が出る
    let mesh = area_row(&s, 1, None).expect("網の面積");
    assert_eq!(mesh.0, "面積(網で)");
    let exact = area_row(&s, 1, Some(k)).expect("面積");
    assert_eq!(exact, ("面積".into(), report::area(4.0 * PI * 9.0)));
    assert_ne!(mesh.1, exact.1);
    // 円柱: 網だけでは面積の行を出さず、形そのものの値がある時だけ出す
    assert_eq!(area_row(&s, 2, None), None);
    assert_eq!(
        area_row(&s, 2, Some(k)),
        Some(("面積".into(), report::area(2.0 * PI * 2.0 * 5.0)))
    );
    // 答えないカーネルは網のまま
    assert_eq!(area_row(&s, 1, Some(&NullKernel)).unwrap().0, "面積(網で)");
}

/// 楕円(長半径 30・短半径 12、z = 0)の網の稜線 1 本だけの場面。網は粗い(16 区間)。
fn ellipse_scene() -> Vec<(FeatureId, Mesh)> {
    let edge = (0..=N)
        .map(|i| {
            let (s, c) = (std::f64::consts::TAU * (i % N) as f64 / N as f64).sin_cos();
            [(30.0 * c) as f32, (12.0 * s) as f32, 0.0]
        })
        .collect();
    vec![(
        FeatureId(1),
        Mesh {
            edges: vec![edge],
            ..Default::default()
        },
    )]
}

#[test]
fn the_length_of_a_curved_edge_comes_from_the_true_shape() {
    let scene = ellipse_scene();
    let pick = [Target::Edge {
        feature: FeatureId(1),
        edge: 0,
    }];
    let rows = |facts| measure(&scene, &pick, Basis::Center, false, facts).rows;
    let Some(Geo {
        kind: Kind::Curve { length: mesh },
        ..
    }) = resolve(&scene, &pick[0])
    else {
        panic!("楕円は曲線の辺")
    };
    assert_eq!(rows(None), vec![("長さ(網で)".into(), report::mm(mesh))]);
    // 形そのものの長さ(網の弦の分だけ長い)があれば、その値を「長さ」として出す
    let exact = mesh * 1.01;
    assert_eq!(
        rows(Some(Facts::EdgeLength(exact))),
        vec![("長さ".into(), report::mm(exact))]
    );
    // 網の折れ線より短い、または大きく長い値は別の辺を指したと見て、網の値のまま
    for wrong in [mesh * 0.9, mesh * 2.0] {
        assert_eq!(rows(Some(Facts::EdgeLength(wrong)))[0].0, "長さ(網で)");
    }
    // 辺を指す点は網の稜線の真ん中
    let at = edge_point(&scene, FeatureId(1), 0).unwrap();
    assert!((at[0] + 30.0).abs() < 1e-5 && at[1].abs() < 1e-5, "{at:?}");
    // 答えないカーネルは長さを持たない
    assert_eq!(Facts::edge(&NullKernel, ShapeHandle(0), at), None);
}
