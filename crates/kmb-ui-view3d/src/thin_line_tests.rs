//! 確かめること: 稜線は、透視で大きく拡大して視点の手前を横切る時も、縮小して入り隅にある時も、
//! CPU と GPU のどちらの描き方でも消えない。
//! 線のある絵と線の無い絵を比べ、線の上の点の近くの色が変わっていれば「線が見える」と数える。
use super::section_gpu_tests::picture;
use super::*;
use crate::view3d::Palette;
use kmb_core::{FeatureId, Mesh, ShapeHandle};

const SIZE: usize = 256;

/// 輪郭 `profile`(xy、左回り、最初の角から全部の角が見える形)を高さ `height` だけ z へ押し出した柱。
/// 側面は 1 辺ごとに別の面にし、角と上下の縁を稜線にする。
fn prism(profile: &[[f32; 2]], height: f32) -> Mesh {
    let n = profile.len();
    let mut mesh = Mesh::default();
    let tri = |mesh: &mut Mesh, a: [f32; 3], b: [f32; 3], c: [f32; 3], face: u32| {
        let u = [0, 1, 2].map(|i| b[i] - a[i]);
        let v = [0, 1, 2].map(|i| c[i] - a[i]);
        let w = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = w.iter().map(|x| x * x).sum::<f32>().sqrt();
        let start = mesh.positions.len() as u32;
        mesh.positions.extend([a, b, c]);
        mesh.normals.extend([w.map(|x| x / l); 3]);
        mesh.triangles.push([start, start + 1, start + 2]);
        mesh.triangle_faces.push(face);
    };
    let at = |i: usize, z: f32| [profile[i % n][0], profile[i % n][1], z];
    for i in 0..n {
        let [a, b, c, d] = [at(i, 0.0), at(i + 1, 0.0), at(i + 1, height), at(i, height)];
        tri(&mut mesh, a, b, c, i as u32);
        tri(&mut mesh, a, c, d, i as u32);
        mesh.face_names.push(format!("side{i}"));
        mesh.edges.push(vec![a, d]);
        mesh.edges.push(vec![a, b]);
        mesh.edges.push(vec![d, c]);
    }
    let (top, bottom) = (n as u32, n as u32 + 1);
    for i in 1..n - 1 {
        tri(
            &mut mesh,
            at(0, height),
            at(i, height),
            at(i + 1, height),
            top,
        );
        tri(&mut mesh, at(0, 0.0), at(i + 1, 0.0), at(i, 0.0), bottom);
    }
    mesh.face_names.extend(["top".into(), "bottom".into()]);
    mesh
}

/// 画面の明るい・暗い配色の字の色(稜線の色はここから決まる)。
fn colors(dark: bool) -> Colors {
    let hex = |v: u32| egui::Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let (ink, ink2, ink3, canvas) = if dark {
        (0xe2e8e6, 0xa3b0ad, 0x6f7c79, 0x2a3231)
    } else {
        (0x1f2725, 0x66726f, 0x9aa4a2, 0xe6eae9)
    };
    // ボディは稜線と見分けられる明るさにする(明るい画面は明るい灰、暗い画面は暗い灰)
    let inks = if dark {
        crate::Inks {
            body: hex(0x505858),
            ..crate::Inks::DARK
        }
    } else {
        crate::Inks {
            body: hex(0xc8cccb),
            ..crate::Inks::LIGHT
        }
    };
    Colors::from_look(Palette {
        dark,
        canvas: hex(canvas),
        ink: hex(ink),
        ink2: hex(ink2),
        ink3: hex(ink3),
        err: inks.gouge,
        warn: inks.leftover,
        design: inks.path_entry,
        cam: inks.path_lead,
        shade3: hex(ink3),
        accent: inks.profile,
        inks,
    })
}

fn scene_of(mesh: Mesh) -> (Scene, Vec<[[f32; 3]; 2]>) {
    let edges = mesh.edges.iter().map(|e| [e[0], e[1]]).collect();
    let mut scene = Scene::default();
    scene.set(
        &[(FeatureId(1), ShapeHandle(1))],
        vec![(FeatureId(1), mesh)],
    );
    (scene, edges)
}

/// 視点の向きが `toward`(場面から視点へ)に一番近くなる向きにする。
fn look_from(cam: &mut Camera, toward: [f32; 3]) {
    let l = toward.iter().map(|v| v * v).sum::<f32>().sqrt();
    let toward = toward.map(|v| v / l);
    let mut best = (f32::MIN, 0.0, 0.0);
    for yaw in (0..360).step_by(3) {
        for pitch in (-80..=80).step_by(3) {
            cam.yaw = (yaw as f32).to_radians();
            cam.pitch = (pitch as f32).to_radians();
            let e = cam.basis_pub().2;
            let d = (0..3).map(|i| e[i] * toward[i]).sum::<f32>();
            if d > best.0 {
                best = (d, cam.yaw, cam.pitch);
            }
        }
    }
    (cam.yaw, cam.pitch) = (best.1, best.2);
}

/// 確かめる場面: 名前・場面・カメラ・線の上の見えているはずの点。
struct Case {
    name: String,
    scene: Scene,
    cam: Camera,
    points: Vec<[f32; 3]>,
    /// 場面の全部の稜線(線の無い所に線が出ていないかを見る)
    edges: Vec<[[f32; 3]; 2]>,
}

fn cases() -> Vec<Case> {
    let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(SIZE as f32, SIZE as f32));
    let mut out = Vec::new();
    // 縮小した L 字の柱: 内側の縦の角(入り隅)の線
    let l = [
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 10.0],
        [10.0, 10.0],
        [10.0, 40.0],
        [0.0, 40.0],
    ];
    for perspective in [false, true] {
        for (zoom, toward) in [
            (1.5, [1.0, 1.0, 0.6]),
            (1.5, [1.0, 0.4, 0.5]),
            (3.0, [1.0, 1.0, 0.6]),
        ] {
            let mut cam = Camera::default();
            cam.perspective = perspective;
            look_from(&mut cam, toward);
            cam.fit_box([0.0, 0.0, 0.0], [40.0, 40.0, 20.0], rect);
            cam.zoom = zoom;
            let (scene, edges) = scene_of(prism(&l, 20.0));
            out.push(Case {
                name: format!(
                    "縮小した入り隅(透視 {perspective}、{zoom} 画素/mm、向き {toward:?})"
                ),
                scene,
                edges,
                cam,
                points: (3..=17).map(|z| [10.0, 10.0, z as f32]).collect(),
            });
        }
    }
    // 視点の後ろまで伸びる長い棒を、透視で手前の一部だけ見る: 上の縁の線
    let bar = [
        [-5.0, -2000.0],
        [5.0, -2000.0],
        [5.0, 2000.0],
        [-5.0, 2000.0],
    ];
    for toward in [[0.3, -1.0, 0.5], [0.6, -1.0, 0.8]] {
        let mut cam = Camera::default();
        cam.perspective = true;
        look_from(&mut cam, toward);
        cam.fit_box([-5.0, -20.0, 0.0], [5.0, 20.0, 10.0], rect);
        let (scene, edges) = scene_of(prism(&bar, 10.0));
        out.push(Case {
            name: format!("視点の手前を横切る線(向き {toward:?})"),
            scene,
            edges,
            cam,
            points: (-8..=8).map(|y| [5.0, y as f32, 10.0]).collect(),
        });
    }
    out
}

/// 線の上の点のうち、線のある絵で線の色へ 4 分の 1 以上近づいた画素が近くにある割合。
/// 太さ 1 画素の線が画素の境に乗ると、なめらかにする分で 2 画素に半分ずつの濃さになり、
/// 明るい画面の暗い線は色の混ぜ方(光の量で混ぜる)で見た目の差がさらに小さくなる。
/// 面と稜線の色の差は配色と光で変わるので、線の無い絵から稜線の色までの差を物差しにする
/// (差が小さすぎて見分けられない点は数えない)。
fn seen(case: &Case, colors: &Colors, with: &[[u8; 3]], without: &[[u8; 3]]) -> f32 {
    let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(SIZE as f32, SIZE as f32));
    let body = case.scene.body_color(0, colors);
    let ink = crate::view3d::hover_edge_color(None, FeatureId(1), body, colors);
    let ink = [ink.r(), ink.g(), ink.b()];
    let gap = |a: &[u8; 3], b: &[u8; 3]| -> i32 {
        (0..3)
            .map(|k| (i32::from(a[k]) - i32::from(b[k])).abs())
            .sum()
    };
    let mut hit = 0;
    let mut total = 0;
    for p in &case.points {
        let q = case.cam.project(*p, rect).0;
        let (x, y) = (q.x.floor() as isize, q.y.floor() as isize);
        if x < 2 || y < 2 || x >= SIZE as isize - 2 || y >= SIZE as isize - 2 {
            continue;
        }
        let mut judged = false;
        let mut found = false;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let i = (y + dy) as usize * SIZE + (x + dx) as usize;
                let full = gap(&ink, &without[i]);
                if full < 30 {
                    continue;
                }
                judged = true;
                if 4 * gap(&with[i], &without[i]) >= full {
                    found = true;
                }
            }
        }
        if judged {
            total += 1;
            if found {
                hit += 1;
            }
        }
    }
    assert!(
        total * 2 >= case.points.len(),
        "{}: 線の点が絵の外か、面と線の色が見分けられない",
        case.name
    );
    hit as f32 / total as f32
}

/// 線のある絵で色が変わった画素のうち、どの稜線の写しからも 3 画素より離れている割合。
fn stray(case: &Case, with: &[[u8; 3]], without: &[[u8; 3]]) -> f32 {
    let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(SIZE as f32, SIZE as f32));
    let lines: Vec<_> = case
        .edges
        .iter()
        .filter_map(|[p, q]| case.cam.clip_segment(*p, *q, rect))
        .map(|(p, q)| (case.cam.project(p, rect).0, case.cam.project(q, rect).0))
        .collect();
    let (mut changed, mut far) = (0, 0);
    for i in 0..SIZE * SIZE {
        let d: i32 = (0..3)
            .map(|k| (i32::from(with[i][k]) - i32::from(without[i][k])).abs())
            .sum();
        if d < 24 {
            continue;
        }
        changed += 1;
        let at = egui::pos2((i % SIZE) as f32 + 0.5, (i / SIZE) as f32 + 0.5);
        let near = lines.iter().any(|(a, b)| {
            let ab = *b - *a;
            let t = ((at - *a).dot(ab) / ab.length_sq().max(1e-9)).clamp(0.0, 1.0);
            (*a + ab * t - at).length() <= 3.0
        });
        if !near {
            far += 1;
        }
    }
    far as f32 / changed.max(1) as f32
}

fn check(
    renderer: &str,
    mut draw: impl FnMut(&Case, &Colors, Shading) -> Vec<[u8; 3]>,
) -> Vec<String> {
    let mut bad = Vec::new();
    for case in cases() {
        for dark in [false, true] {
            let colors = colors(dark);
            let with = draw(&case, &colors, Shading::ShadedEdges);
            let without = draw(&case, &colors, Shading::Shaded);
            let r = seen(&case, &colors, &with, &without);
            let off = stray(&case, &with, &without);
            if let Ok(dir) = std::env::var("KMB_THIN_DUMP") {
                let name = format!(
                    "{dir}/{renderer}-{}-{dark}.ppm",
                    case.name.replace(['/', ' '], "_")
                );
                let mut b = format!("P6 {SIZE} {SIZE} 255\n").into_bytes();
                b.extend(with.iter().flatten());
                std::fs::write(name, b).unwrap();
            }
            println!(
                "{renderer}: {}(暗い {dark}): 見える割合 {r:.2}、線の無い所 {off:.3}",
                case.name
            );
            if r < 0.9 || off > 0.01 {
                bad.push(format!(
                    "{renderer}: {}(暗い {dark}): 見える割合 {r:.2}、線の無い所 {off:.3}",
                    case.name
                ));
            }
        }
    }
    bad
}

fn settings() {
    crate::render::set_current(&crate::render::RenderSettings {
        ao: false,
        ..Default::default()
    });
}

#[test]
fn thin_edges_stay_visible_on_the_cpu() {
    settings();
    let bad = check("CPU", |case, colors, shading| {
        crate::view3d::render_guided(
            &case.scene,
            &case.cam,
            [SIZE; 2],
            1.0,
            &[],
            None,
            colors,
            shading,
            Guides::default(),
            &[],
            &Behind::default(),
        )
        .pixels
        .iter()
        .map(|c| [c.r(), c.g(), c.b()])
        .collect()
    });
    assert!(bad.is_empty(), "線が消える:\n{}", bad.join("\n"));
}

#[test]
fn thin_edges_stay_visible_on_the_gpu() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let Ok(rs) = pollster_block(egui_wgpu::RenderState::create(
        &Default::default(),
        &instance,
        None,
        Default::default(),
    )) else {
        kmb_contract::skip!("GPU の描画装置を作れない");
    };
    let gpu = Gpu::new(&rs).expect("GPU の描く管を作る");
    settings();
    let bad = check("GPU", |case, colors, shading| {
        picture(&gpu, &case.scene, &case.cam, colors, shading)
            .chunks(4)
            .map(|c| [c[0], c[1], c[2]])
            .collect()
    });
    println!("GPU: {}", gpu.adapter);
    assert!(bad.is_empty(), "線が消える:\n{}", bad.join("\n"));
}
