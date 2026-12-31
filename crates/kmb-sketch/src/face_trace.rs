//! スケッチの平面に垂直な面(写すと潰れて線になる面)の跡。平らな面は端から端の 1 本の線分、
//! 平面に垂直な円筒の面は円か円弧にして、投影の道具で面ごと写す([`ProjectionSource::FaceTrace`])。
//!
//! 面が垂直かと、縁が面の端まで届いているかは網で見分け、位置は写した縁の辺
//! ([`crate::body_edge_refs`])から取る(網の点は丸めてあり、円は弦で通るため)。

use crate::geom::{cross, len, sub};
use crate::model::ProjectionSource;
use crate::reference::{RefItem, RefShape, flat_span};
use crate::silhouette::BODY_MESH_TOL;
use kmb_core::{FeatureId, Mesh, Plane, kernel};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

type P2 = [f64; 2];
type P3 = [f64; 3];
/// 反時計回りの円弧の (始点, 終点)。
type Arc = (P2, P2);

/// 跡にできなかった理由(画面の知らせに出す)。
const CURVED: &str = "曲がった面を真横から写すのは、まだできません。縁の辺を写してください";
const NO_RIM: &str = "この面の縁の形が分からないので、面の跡を写せません。縁の辺を写してください";

/// 平面の傾きの許容(ラジアン)。垂直に作った面の丸めの誤差より大きく、作図の傾きより十分小さい値。
const UPRIGHT: f64 = 1e-6;

/// 角の範囲がつながる・重なると見なす許容(ラジアン)。
const JOINED: f64 = 1e-9;

/// 平面に垂直な面 1 つと、その跡。
#[derive(Debug, Clone, PartialEq)]
pub struct FaceTrace {
    pub face: String,
    /// 写せる跡(線分・円・円弧)。まだ写せない面なら理由
    pub item: Result<RefItem, &'static str>,
}

/// 垂直らしい面 1 つの、網から集めた物。
#[derive(Default)]
struct Upright {
    /// 写した点
    pts: Vec<P2>,
    /// 外向きの法線の向き(平面の上。面積の重みつき)
    out: P2,
    /// 平面からの高さの範囲
    heights: Option<(f64, f64)>,
    /// 網の細かさの分だけ傾いた三角形がある(垂直な円筒の壁かもしれない)
    leaning: bool,
}

/// ボディ(網 `mesh`、機能 `feature`)の、平面 `plane` に垂直な面すべての跡。`edges` は
/// [`crate::body_edge_refs`] で写した縁の辺。
pub fn face_traces(
    mesh: &Mesh,
    plane: &Plane,
    feature: FeatureId,
    edges: &[RefItem],
) -> Vec<FaceTrace> {
    // 網の座標は 32 ビットなので、大きさに比例した丸めの誤差がある
    let reach = mesh
        .positions
        .iter()
        .flatten()
        .fold(0.0f64, |m, v| m.max(f64::from(v.abs())));
    let rounding = 4.0 * f64::from(f32::EPSILON) * reach + 1e-9;
    let n = plane.normal();
    // 垂直でない面は None
    let mut faces: BTreeMap<String, Option<Upright>> = BTreeMap::new();
    for (k, t) in mesh.triangles.iter().enumerate() {
        let name =
            crate::section::face_name(mesh, mesh.triangle_faces.get(k).copied().unwrap_or(0));
        let face = faces
            .entry(name)
            .or_insert_with(|| Some(Upright::default()));
        let Some(up) = face else { continue };
        let v = t.map(|i| mesh.positions[i as usize].map(f64::from));
        let q = v.map(|p| plane.to_local(p));
        let sides = [0, 1, 2].map(|i| kernel::sub(v[(i + 1) % 3], v[i]));
        let longest = sides
            .iter()
            .map(|s| kernel::dot(*s, *s).sqrt())
            .fold(0.0, f64::max);
        // 写した三角形の高さが、丸めと傾きの許容を超えるなら垂直でない
        let flat = [0, 1, 2]
            .map(|i| len(sub(q[(i + 1) % 3], q[i])))
            .into_iter()
            .fold(0.0, f64::max);
        let area = cross(sub(q[1], q[0]), sub(q[2], q[0])).abs();
        if area > flat * (rounding + UPRIGHT * longest) {
            // 円筒の壁は、溝などで縁が欠けると上下の縁の点が揃わず、弦でできた三角形が網の細かさの
            // 分だけ傾く。垂直な円筒かどうかは、縁の円と全部の点から決める
            if area > flat * 2.0 * BODY_MESH_TOL {
                *face = None;
                continue;
            }
            up.leaning = true;
        }
        for p in v {
            let h = kernel::dot(kernel::sub(p, plane.origin), n);
            let (lo, hi) = up.heights.unwrap_or((h, h));
            up.heights = Some((lo.min(h), hi.max(h)));
        }
        up.pts.extend(q);
        let normal = kernel::cross(sides[0], sides[1]);
        up.out[0] += kernel::dot(normal, plane.x_axis);
        up.out[1] += kernel::dot(normal, plane.y_axis);
    }
    faces
        .into_iter()
        .filter_map(|(face, upright)| {
            let up = upright?;
            let rim: Vec<&RefShape> = edges
                .iter()
                .filter(|r| {
                    matches!(&r.source, ProjectionSource::Edge { feature: f, faces }
                        if *f == feature && faces.contains(&face))
                })
                .map(|r| &r.shape)
                .collect();
            let shape = if up.leaning {
                // 平面に平行な円板も点は縁の円に乗るので、高さのある面だけを壁と見る
                let tall = up.heights.is_some_and(|(lo, hi)| hi - lo > BODY_MESH_TOL);
                Ok(tall.then(|| round_trace(&up.pts, &rim).ok()).flatten()?)
            } else {
                trace(&up.pts, up.out, &rim, rounding)
            };
            let item = shape.map(|shape| RefItem {
                source: ProjectionSource::FaceTrace {
                    feature,
                    face: face.clone(),
                },
                shape,
            });
            Some(FaceTrace { face, item })
        })
        .collect()
}

/// [`face_traces`] のうち、写せる跡だけ。
pub fn face_trace_refs(
    mesh: &Mesh,
    plane: &Plane,
    feature: FeatureId,
    edges: &[RefItem],
) -> Vec<RefItem> {
    face_traces(mesh, plane, feature, edges)
        .into_iter()
        .filter_map(|t| t.item.ok())
        .collect()
}

/// 面 1 つの跡。`pts` は網の点、`out` は外向きの法線、`rim` は縁の辺を写した形。
fn trace(pts: &[P2], out: P2, rim: &[&RefShape], rounding: f64) -> Result<RefShape, &'static str> {
    if let Some(span) = flat_span(pts, rounding.max(UPRIGHT * extent(pts))) {
        return line_trace(span, out, rim);
    }
    round_trace(pts, rim)
}

/// 垂直な円筒の面の跡(円か円弧)。縁の円が全部同じで、網の点がどれもその円に乗る時だけ。
fn round_trace(pts: &[P2], rim: &[&RefShape]) -> Result<RefShape, &'static str> {
    let circles: Vec<(P2, f64, Option<Arc>)> = rim
        .iter()
        .filter_map(|s| match **s {
            RefShape::Circle {
                center,
                radius,
                arc,
            } => Some((center, radius, arc)),
            _ => None,
        })
        .collect();
    let &(center, radius, _) = circles.first().ok_or(CURVED)?;
    let same = circles
        .iter()
        .all(|(c, r, _)| len(sub(*c, center)) < 1e-6 && (r - radius).abs() < 1e-6);
    let on = pts
        .iter()
        .all(|p| (len(sub(*p, center)) - radius).abs() <= BODY_MESH_TOL);
    if !same || !on {
        return Err(CURVED);
    }
    let arcs: Option<Vec<Arc>> = circles.iter().map(|(_, _, a)| *a).collect();
    let arc = match arcs {
        // 一周の縁が 1 つでもあれば、面も一周する
        None => None,
        Some(arcs) => joined(center, &arcs, pts, BODY_MESH_TOL / radius).ok_or(NO_RIM)?,
    };
    Ok(RefShape::Circle {
        center,
        radius,
        arc,
    })
}

/// 点を囲む箱の対角。
fn extent(pts: &[P2]) -> f64 {
    let side = |i: usize| {
        let (lo, hi) = pts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p[i]), hi.max(p[i]))
            });
        (hi - lo).max(0.0)
    };
    side(0).hypot(side(1))
}

/// 平らな面の跡: 写した縁の線の端のうち、いちばん外の 2 点を結ぶ線分。網の端 `span` まで縁が
/// 届いていなければ(カーネルが縁の一部を返さないなど)断る。向きは外向きの法線で決め、寸法を
/// 変えても始まりと終わりが入れ替わらないようにする。
fn line_trace(span: (P2, P2), out: P2, rim: &[&RefShape]) -> Result<RefShape, &'static str> {
    let u = {
        let d = sub(span.1, span.0);
        let l = len(d);
        let u = [d[0] / l, d[1] / l];
        if cross(out, u) < 0.0 {
            [-u[0], -u[1]]
        } else {
            u
        }
    };
    let along = |p: P2| p[0] * u[0] + p[1] * u[1];
    let ends = rim
        .iter()
        .filter_map(|s| match **s {
            RefShape::Line(a, b) => Some([a, b]),
            _ => None,
        })
        .flatten();
    let first = ends
        .clone()
        .min_by(|a, b| along(*a).total_cmp(&along(*b)))
        .ok_or(NO_RIM)?;
    let last = ends
        .max_by(|a, b| along(*a).total_cmp(&along(*b)))
        .ok_or(NO_RIM)?;
    let (lo, hi) = (
        along(span.0).min(along(span.1)),
        along(span.0).max(along(span.1)),
    );
    // 円の縁は網では弦で通るので、網の細かさの分だけ内側に見える
    let near = |x: f64, y: f64| (x - y).abs() <= 2.0 * BODY_MESH_TOL;
    if !near(along(first), lo) || !near(along(last), hi) {
        return Err(NO_RIM);
    }
    Ok(RefShape::Line(first, last))
}

/// 同じ円の上の反時計回りの円弧 `arcs` を合わせた範囲(一周するなら `Some(None)`)。離れた範囲に
/// 分かれるか、面の点 `pts` が範囲の外(許容 `slack` ラジアン)にあるなら `None`。
fn joined(center: P2, arcs: &[Arc], pts: &[P2], slack: f64) -> Option<Option<Arc>> {
    let angle = |p: P2| (p[1] - center[1]).atan2(p[0] - center[0]);
    let ahead = |from: f64, to: f64| {
        let d = (to - from).rem_euclid(TAU);
        if d > TAU - JOINED { 0.0 } else { d }
    };
    let parts: Vec<(f64, f64, P2, P2)> = arcs
        .iter()
        .map(|&(s, e)| (angle(s), ahead(angle(s), angle(e)), s, e))
        .collect();
    parts.iter().find_map(|&(a0, sweep, start, e0)| {
        let (mut reach, mut end) = (sweep, e0);
        // つながる円弧をたどって、範囲を先へ延ばす
        while let Some(p) = parts.iter().find(|p| {
            let d = ahead(a0, p.0);
            d <= reach + JOINED && d + p.1 > reach + JOINED
        }) {
            reach = ahead(a0, p.0) + p.1;
            end = p.3;
            if reach >= TAU - JOINED {
                return Some(None);
            }
        }
        let inside = |a: f64, slack: f64| {
            let d = ahead(a0, a);
            d <= reach + slack || d >= TAU - slack
        };
        (parts.iter().all(|p| inside(p.0, JOINED)) && pts.iter().all(|p| inside(angle(*p), slack)))
            .then_some(Some((start, end)))
    })
}

/// 視線 `origin + t dir`(`t > from`)が最初に当たる面の名前と `t`。
pub fn face_along(mesh: &Mesh, origin: P3, dir: P3, from: f64) -> Option<(String, f64)> {
    use kernel::{cross, dot, sub};
    let mut best: Option<(f64, usize)> = None;
    for (k, t) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize].map(f64::from));
        let (ab, ac) = (sub(b, a), sub(c, a));
        let normal = cross(ab, ac);
        let slope = dot(dir, normal);
        // 視線と平行な三角形には当たらない(大きさによらないよう、面積と視線の長さで比べる)
        if slope.abs() <= 1e-12 * (dot(normal, normal) * dot(dir, dir)).sqrt() {
            continue;
        }
        let ao = sub(origin, a);
        let at = -dot(ao, normal) / slope;
        // 当たった点の、三角形の中の位置(重心座標)
        let turn = cross(ao, dir);
        let (v, w) = (-dot(ac, turn) / slope, dot(ab, turn) / slope);
        // となりの三角形との境目を通る視線を逃さない
        const RIM: f64 = 1e-9;
        if v < -RIM || w < -RIM || v + w > 1.0 + RIM {
            continue;
        }
        if at > from && best.is_none_or(|(b, _)| at < b) {
            best = Some((at, k));
        }
    }
    best.map(|(at, k)| {
        let face = mesh.triangle_faces.get(k).copied().unwrap_or(0);
        (crate::section::face_name(mesh, face), at)
    })
}

#[cfg(test)]
#[path = "face_trace_tests.rs"]
mod tests;
