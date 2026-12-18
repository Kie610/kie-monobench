//! 写した位置で面を探し直す作り方の共通部(ねじ・面のオフセット)。パターン・ミラーが使う。
//!
//! 面の名前は写した先では別の名前になるので、面の形(平らな面は外向きの法線・辺の重心・広さ、
//! 円筒の面は軸・径・長さ)を持って、写した位置で同じ形の面を探す。見つからない時と、同じ形の
//! 面が 2 つ以上ある時は、別の面を選ばずに理由を返す(黙って壊さない)。
use crate::cylinder::{Cylinder, cylinder_of};
use kmb_core::kernel::{self as k, P3};
use kmb_core::{Kernel, ShapeHandle};
use serde::{Deserialize, Serialize};

/// 位置・径・長さを同じとみなす差(mm)。写しは同じ道具を動かして作るので、計算の誤差だけを許す。
const NEAR: f64 = 1e-4;
/// 向きを同じとみなす差(内積の 1 からの差)
const PARALLEL: f64 = 1e-6;

/// 写しても同じ形で探し直せる面の形(mm)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FaceAt {
    /// 平らな面。`center` は面を囲む辺の端(円の辺は円の中心)の重心
    Plane { normal: P3, center: P3, area: f64 },
    /// 平らな面と直角に交わる円筒の面。`center` は両端の円の中心の 1 つ
    Cylinder {
        center: P3,
        axis: P3,
        diameter: f64,
        length: f64,
        internal: bool,
    },
}

impl From<&Cylinder> for FaceAt {
    fn from(c: &Cylinder) -> FaceAt {
        FaceAt::Cylinder {
            center: c.center,
            axis: k::normalize(c.axis),
            diameter: c.diameter,
            length: c.length,
            internal: c.internal,
        }
    }
}

/// 向き `v` を動かす(行列の回す部分だけ)。
fn direction(m: &k::Matrix4, v: P3) -> P3 {
    k::normalize(k::sub(
        k::transform_point(m, v),
        k::transform_point(m, [0.0; 3]),
    ))
}

fn dist(a: P3, b: P3) -> f64 {
    let d = k::sub(a, b);
    k::dot(d, d).sqrt()
}

/// 平らな面ごとの、囲む辺の端(円の辺は中心)の重心。
fn plane_centers(
    kernel: &dyn Kernel,
    body: ShapeHandle,
) -> Result<std::collections::HashMap<String, P3>, String> {
    let mut sums: std::collections::HashMap<String, (P3, usize)> = Default::default();
    let mut add = |face: &str, p: P3| {
        let e = sums.entry(face.to_string()).or_insert(([0.0; 3], 0));
        e.0 = k::add(e.0, p);
        e.1 += 1;
    };
    for e in kernel.edges(body).map_err(|e| e.to_string())? {
        for f in &e.faces {
            add(f, e.a);
            add(f, e.b);
        }
    }
    for e in kernel.arc_edges(body).map_err(|e| e.to_string())? {
        if let Some(arc) = e.arc {
            // 円の辺は平らな面が先
            add(&e.faces[0], arc.center);
        }
    }
    Ok(sums
        .into_iter()
        .map(|(f, (s, n))| (f, k::scale(s, 1.0 / n as f64)))
        .collect())
}

impl FaceAt {
    /// ボディ `body` の面 `face` の形。平らな面と、平らな面と直角に交わる円筒の面だけを扱う。
    pub fn of(kernel: &dyn Kernel, body: ShapeHandle, face: &str) -> Result<FaceAt, String> {
        let info = kernel
            .faces(body)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|f| f.name == face)
            .ok_or_else(|| format!("面 {face} がありません"))?;
        if let Some(p) = info.planar {
            let center = plane_centers(kernel, body)?
                .remove(face)
                .ok_or_else(|| format!("面 {face} を囲む辺が分からず、写せません"))?;
            return Ok(FaceAt::Plane {
                normal: k::normalize(p.normal),
                center,
                area: info.area,
            });
        }
        cylinder_of(kernel, body, face)
            .map(|c| FaceAt::from(&c))
            .map_err(|_| format!("面 {face} は平らな面でも円筒の面でもないため、写せません"))
    }

    /// 動かした(写した)面の形。
    pub fn moved(&self, m: &k::Matrix4) -> FaceAt {
        match *self {
            FaceAt::Plane {
                normal,
                center,
                area,
            } => FaceAt::Plane {
                normal: direction(m, normal),
                center: k::transform_point(m, center),
                area,
            },
            FaceAt::Cylinder {
                center,
                axis,
                diameter,
                length,
                internal,
            } => FaceAt::Cylinder {
                center: k::transform_point(m, center),
                axis: direction(m, axis),
                diameter,
                length,
                internal,
            },
        }
    }

    /// ボディ `body` の、この形の面の名前。無い時と、2 つ以上ある時は理由を返す
    /// (近い面へ黙って付け替えない)。
    pub fn find(&self, kernel: &dyn Kernel, body: ShapeHandle) -> Result<String, String> {
        let faces = kernel.faces(body).map_err(|e| e.to_string())?;
        let found: Vec<String> = match *self {
            FaceAt::Plane {
                normal,
                center,
                area,
            } => {
                let centers = plane_centers(kernel, body)?;
                faces
                    .iter()
                    .filter(|f| {
                        f.planar.is_some_and(|p| {
                            k::dot(k::normalize(p.normal), normal) >= 1.0 - PARALLEL
                        }) && (f.area - area).abs() <= NEAR * area.abs().max(1.0)
                            && centers
                                .get(&f.name)
                                .is_some_and(|c| dist(*c, center) <= NEAR)
                    })
                    .map(|f| f.name.clone())
                    .collect()
            }
            FaceAt::Cylinder {
                center,
                axis,
                diameter,
                length,
                internal,
            } => faces
                .iter()
                .filter(|f| f.planar.is_none())
                .filter(|f| {
                    cylinder_of(kernel, body, &f.name).is_ok_and(|c| {
                        let a = k::normalize(c.axis);
                        let d = k::sub(center, c.center);
                        let along = k::dot(d, a);
                        let off = dist(d, k::scale(a, along));
                        c.internal == internal
                            && (c.diameter - diameter).abs() <= NEAR
                            && (c.length - length).abs() <= NEAR
                            && k::dot(a, axis).abs() >= 1.0 - PARALLEL
                            && off <= NEAR
                            && [0.0, c.length, -c.length]
                                .iter()
                                .any(|t| (along - t).abs() <= NEAR)
                    })
                })
                .map(|f| f.name.clone())
                .collect(),
        };
        let what = match self {
            FaceAt::Plane { .. } => "平らな面",
            FaceAt::Cylinder { .. } => "円筒の面",
        };
        match found.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(format!("写した位置に同じ形の{what}がありません")),
            _ => Err(format!(
                "写した位置に同じ形の{what}が {} つあり、どれか決められません",
                found.len()
            )),
        }
    }
}
