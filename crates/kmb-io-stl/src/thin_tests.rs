//! 確かめること: 許容差が径より大きい粗い設定で書き出しても、細い円柱(ピン・軸)の面が網から抜けない。
//! 抜ける時は、そのボディの名前を出して書き出しを誤りにする(黙ってファイルから消さない)。
use crate::commands::{EXPORT_3MF, EXPORT_OBJ, EXPORT_STL, ExportCommands};
use kmb_core::{
    Context, DocumentData, Extensions, FeatureId, FeatureResult, FeatureStatus, Kernel,
    KernelError, Mesh, Outcome, Plane, Profile, ProfileEdge, ProfileLoop, RecomputeReport, Region,
    Registry, Segment, ShapeHandle, Value,
};
use serde_json::json;
use std::sync::Arc;

/// 原点を中心にした半径 `r`・高さ `h` の円柱。
fn pin(kernel: &Arc<dyn Kernel>, r: f64, h: f64) -> ShapeHandle {
    let profile = Profile {
        plane: Plane::XY,
        regions: vec![Region {
            outer: ProfileLoop {
                edges: vec![ProfileEdge {
                    curve: None,
                    name: "circle".into(),
                    segment: Segment::Circle {
                        center: [0., 0.],
                        radius: r,
                    },
                    reversed: false,
                }],
            },
            holes: vec![],
        }],
    };
    kernel.extrude(&profile, 0., h, "pin").unwrap()
}

/// ボディ 1 つの文書で書き出しの操作を流す。
fn export(
    kernel: &Arc<dyn Kernel>,
    shape: ShapeHandle,
    id: &str,
    args: &serde_json::Value,
) -> Result<Outcome, kmb_core::Problem> {
    let mut data = DocumentData::default();
    data.body_names.insert(FeatureId(1), "ピン".into());
    let mut report = RecomputeReport::default();
    report.features.push(FeatureResult {
        id: FeatureId(1),
        name: "ピン".into(),
        status: FeatureStatus::Ok {
            outputs: [("body".into(), Value::Shape(shape))].into(),
            reused: false,
        },
    });
    let reg = Registry::new();
    let cx = Context {
        args,
        ..Context::new(&data, &report, &reg, kernel)
    };
    Extensions(vec![Arc::new(ExportCommands)]).run(id, &cx)
}

/// 2 進の STL の網が囲む体積。
fn stl_volume(bytes: &[u8]) -> f64 {
    let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    let f = |o: usize| f64::from(f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()));
    (0..n)
        .map(|i| {
            let o = 84 + i * 50 + 12;
            let v = |k: usize| [f(o + k * 12), f(o + k * 12 + 4), f(o + k * 12 + 8)];
            let (a, b, c) = (v(0), v(1), v(2));
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

#[test]
fn thin_pins_keep_their_volume_at_the_coarsest_tolerance() {
    // 環境変数 JC_KERNEL のカーネル(truck の回でも流す)
    let kernel = kmb_bundle::kernel_of(kmb_bundle::KernelKind::from_env());
    // 径 0.1・0.5・1.5 mm(許容差の上限 1 mm より細い物と太い物)
    for r in [0.05, 0.25, 0.75] {
        let h = pin(&kernel, r, 10.);
        let full = std::f64::consts::PI * r * r * 10.;
        for (id, args) in [
            (EXPORT_STL, json!({"tolerance":1.0})),
            (EXPORT_3MF, json!({"tolerance":1.0})),
            (EXPORT_OBJ, json!({"tolerance":1.0})),
        ] {
            let Outcome::File { info, contents, .. } = export(&kernel, h, id, &args).unwrap()
            else {
                panic!("{id} のファイル")
            };
            assert_eq!(info["bodies"], 1, "{id} 半径 {r}");
            assert!(info["triangles"].as_u64().unwrap() > 0, "{id} 半径 {r}");
            if id == EXPORT_STL {
                // 網は円に内接する多角形なので少し小さい。平たく潰れていない(半分より大きい)ことを見る
                let v = stl_volume(&contents);
                assert!(
                    v > 0.5 * full && v <= full * 1.001,
                    "{} 半径 {r}: 網の体積 {v}、円柱 {full}、{info}",
                    kernel.name()
                );
            }
        }
    }
}

/// 面を網にできなかったカーネル(面の名前は 3 つ、三角形は 1 面だけ)。
struct Lossy;
impl Kernel for Lossy {
    fn name(&self) -> &str {
        "lossy-test"
    }
    fn body_kind(&self, _: ShapeHandle) -> Result<kmb_core::kernel::BodyKind, KernelError> {
        Ok(kmb_core::kernel::BodyKind::Solid)
    }
    fn mesh(&self, _: ShapeHandle, _: f64) -> Result<Mesh, KernelError> {
        Ok(Mesh {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            triangles: vec![[0, 1, 2]],
            triangle_faces: vec![0],
            face_names: vec!["top".into(), "side".into(), "bottom".into()],
            ..Default::default()
        })
    }
}

#[test]
fn a_body_that_loses_faces_stops_the_export_and_names_the_body() {
    let kernel: Arc<dyn Kernel> = Arc::new(Lossy);
    for id in [EXPORT_STL, EXPORT_3MF, EXPORT_OBJ] {
        for each in [false, true] {
            let err = export(&kernel, ShapeHandle(1), id, &json!({"each":each}))
                .err()
                .unwrap_or_else(|| panic!("{id} each={each}: 面の抜けた網を書かない"));
            let text = err.to_string();
            assert!(text.contains("ピン"), "{id}: ボディの名前 {text}");
            assert!(text.contains("の2 面"), "{id}: 抜けた面の数 {text}");
        }
    }
}
