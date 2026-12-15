//! 合わせるジョイントの原点の候補。
//!
//! クリックした面の上に候補を出し、クリックで選ぶ(取り方を先に切り替えずに、3 つの取り方の候補を
//! 一度に出す)。
//! - 単純: 面の中心、円の中心、頂点、辺の中点
//! - 2 面の間: この面と平行な、同じボディの面との真ん中(板の厚さの真ん中、溝の幅の真ん中)
//! - 2 辺の交点: 面の 2 本のまっすぐな辺を延ばした交点(角を丸めた・面取りした角の元の角)
//!
//! 円筒の面なら、両端の円の中心と軸の真ん中。原点の Z は面の外向き(円筒なら端の平らな面の外向き)、
//! X は辺の上の候補ならその辺の向き、ほかは面のいちばん長いまっすぐな辺の向き。
//! 「辺の向きを軸に」では、Z が辺の向き、X が面の外向きになる。
//!
//! 選んだ候補は [`Anchor`](面のボディ・生成履歴による面の名前・面の上の取り方の鍵)でも持つ。
//! ジョイントは計算のたびに同じ面の同じ取り方から原点を引き直す([`resolve`])ので、リンクした部品を
//! 元で直して最新にしても、同じ面に付いたまま動く。面が無くなった時は別の面に付け替えず誤りにする。
//!
//! クリックした面の部品のスケッチ(部品のボディの面や作業平面の上に描いた物)の点も候補に出す
//! ([`sketch_choices`])。原点はスケッチの平面の上の点で、Z はスケッチの平面の表の向き、X は平面の X。
//! スケッチの点は番号で持ち([`Anchor::point`])、スケッチや寸法を直すとジョイントも付いて行く。点が
//! 無くなった時は、別の点に付け替えず誤りにする。

use crate::joint::{Frame, perpendicular};
use kmb_core::kernel::{self as k, EdgeInfo, Kernel, P3, ShapeHandle};
use kmb_core::{Context, FacePick, FeatureId, HandleChoice, Payload, PointId, Points, Value};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// 原点の候補 1 つ(手順の候補の値)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapPick {
    /// クリックした面のボディ(最後の機能)
    pub feature: FeatureId,
    pub frame: Frame,
    /// 取り方の名前(「円の中心」「2 面の間」など)
    pub label: String,
    /// クリックした面の名前(生成履歴による名前。空なら原点を引き直さない)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub face: String,
    /// 面の上の取り方の鍵([`Anchor::key`])
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// スケッチの点を選んだ時の、スケッチと点の番号(`feature` はクリックした面のボディのまま。部品を
    /// 決めるのに使う)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<SketchPoint>,
}

/// スケッチの点(スケッチの機能と点の番号)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchPoint {
    pub sketch: FeatureId,
    pub point: PointId,
}

impl SnapPick {
    /// 原点を引き直す手がかり(スケッチの点か、面の名前と鍵。どれも無い時は無し)。
    pub fn anchor(&self) -> Option<Anchor> {
        if let Some(s) = self.sketch {
            return Some(Anchor {
                feature: s.sketch,
                face: String::new(),
                key: String::new(),
                point: Some(s.point),
            });
        }
        (!self.face.is_empty() && !self.key.is_empty()).then(|| Anchor {
            feature: self.feature,
            face: self.face.clone(),
            key: self.key.clone(),
            point: None,
        })
    }
}

/// ジョイントの原点を引き直す手がかり: 面のボディ、生成履歴による面の名前、面の上の取り方の鍵。
/// 鍵は取り方と、使った辺(両側の面の名前と、同じ組の何番目か)・面の名前で決まり、座標を含まない。
/// 位置のままのジョイントの軸(ボディの辺)では `face` を空にする。スケッチの点では `point` に点の番号を
/// 持ち、`feature` はスケッチ(`face`・`key` は空)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    /// 面のボディ(最後の機能)。`point` があればスケッチの機能
    pub feature: FeatureId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub face: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// スケッチ `feature` の点の番号(出力 `points` から引き直す)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<PointId>,
}

impl Anchor {
    /// 引き直すのに読む出力の名前(スケッチの点は `points`、面と辺は `body`)。
    pub fn slot(&self) -> &'static str {
        if self.point.is_some() {
            "points"
        } else {
            "body"
        }
    }
}

struct Found {
    point: P3,
    z: P3,
    x: P3,
    label: String,
    key: String,
}

/// 辺の鍵(両側の面の名前と、同じ組の辺の何番目か)。並びの順に。
pub fn edge_keys(edges: &[EdgeInfo]) -> Vec<String> {
    edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let n = edges[..i].iter().filter(|o| o.faces == e.faces).count();
            format!("{}|{}#{n}", e.faces[0], e.faces[1])
        })
        .collect()
}

fn near(a: P3, b: P3) -> bool {
    let d = k::sub(a, b);
    k::dot(d, d) < 1e-8
}

/// 面 `at` の上の原点の候補。
pub fn choices(cx: &Context<'_>, at: &FacePick) -> Vec<HandleChoice> {
    let Some(Value::Shape(h)) = cx.output(at.feature, "body") else {
        return Vec::new();
    };
    let Some((found, size)) = found(cx.kernel.as_ref(), *h, &at.face, false) else {
        return Vec::new();
    };
    // 同じ点と軸の向きは先に出た取り方だけ。同じ中点の面法線と辺方向は選び分ける。
    let mut out: Vec<Found> = Vec::new();
    for f in found {
        if !out
            .iter()
            .any(|o| near(o.point, f.point) && near(k::normalize(o.z), k::normalize(f.z)))
        {
            out.push(f);
        }
    }
    let r = (size * 0.03).clamp(0.3, 2.0);
    out.into_iter()
        .map(|f| {
            let pick = SnapPick {
                feature: at.feature,
                frame: Frame {
                    origin: f.point,
                    z: f.z,
                    x: f.x,
                },
                label: f.label.clone(),
                face: at.face.clone(),
                key: f.key,
                sketch: None,
            };
            HandleChoice {
                value: json!(pick),
                label: f.label,
                outline: marker(f.point, f.z, f.x, r),
                group: 0,
                sized: false,
                color: None,
            }
        })
        .collect()
}

/// スケッチの点 `p` の原点(点の位置、Z はスケッチの平面の表の向き、X は平面の X)。
fn point_frame(points: &Points, p: [f64; 2]) -> Frame {
    let plane = &points.plane;
    Frame {
        origin: plane.to_world(p),
        z: k::normalize(k::cross(plane.x_axis, plane.y_axis)),
        x: k::normalize(plane.x_axis),
    }
}

/// スケッチ `sketch` の点 `point` の原点を、スケッチの出力 `points`(`v`)から引き直す。スケッチや点が
/// 無い時は理由(別の点には付け替えない)。
pub fn resolve_point(
    v: Option<&Value>,
    sketch: FeatureId,
    point: PointId,
) -> Result<Frame, String> {
    let Some(points) = v.and_then(Points::from_value) else {
        return Err(format!(
            "スケッチ(機能 {})の点が読めません。原点を選び直してください",
            sketch.0
        ));
    };
    points
        .points
        .get(&point)
        .map(|p| point_frame(&points, *p))
        .ok_or_else(|| {
            format!(
                "スケッチ(機能 {})の点 {} が見つかりません(スケッチで消した)。別の点には付け替えません。原点を選び直してください",
                sketch.0, point.0
            )
        })
}

/// 面のボディ `body` の部品のスケッチ(部品のボディから作った物)の点の候補。値は [`SnapPick`]
/// (`feature` は `body`、`sketch` にスケッチと点の番号)。同じスケッチで同じ所にある点は 1 つだけ出す。
pub fn sketch_choices(cx: &Context<'_>, body: FeatureId) -> Vec<HandleChoice> {
    let r = match cx.output(body, "body") {
        Some(Value::Shape(h)) => cx.kernel.bounds(*h).map_or(1.0, |(lo, hi)| {
            (k::dot(k::sub(hi, lo), k::sub(hi, lo)).sqrt() * 0.03).clamp(0.3, 2.0)
        }),
        _ => 1.0,
    };
    let mut out = Vec::new();
    for a in crate::part::attached_to(cx.data, cx.registry, cx.report, &[body]) {
        if !a.slots.iter().any(|s| s == "points") {
            continue;
        }
        let Some(points) = cx.output(a.feature, "points").and_then(Points::from_value) else {
            continue;
        };
        let name = cx
            .data
            .feature(a.feature)
            .map_or_else(|| format!("機能 {}", a.feature.0), |f| f.name.clone());
        let mut seen: Vec<P3> = Vec::new();
        for (id, p) in &points.points {
            let frame = point_frame(&points, *p);
            if seen.iter().any(|q| near(*q, frame.origin)) {
                continue;
            }
            seen.push(frame.origin);
            let label = format!("スケッチ「{name}」の点 {}", id.0);
            let pick = SnapPick {
                feature: body,
                frame,
                label: label.clone(),
                face: String::new(),
                key: String::new(),
                sketch: Some(SketchPoint {
                    sketch: a.feature,
                    point: *id,
                }),
            };
            out.push(HandleChoice {
                value: json!(pick),
                label,
                outline: marker(frame.origin, frame.z, frame.x, r),
                group: 0,
                sized: false,
                color: None,
            });
        }
    }
    out
}

/// 形 `h` の面 `face` の上で、鍵 `key` の取り方の原点を引き直す。面か取り方が無い時は理由。
pub fn resolve(
    kernel: &dyn Kernel,
    h: ShapeHandle,
    face: &str,
    key: &str,
) -> Result<Frame, String> {
    let Some((found, _)) = found(kernel, h, face, true) else {
        return Err(format!(
            "面 {face} が見つかりません(元で消したか、作り直した)。別の面には付け替えません。面を選び直してジョイントを作り直してください"
        ));
    };
    found
        .into_iter()
        .find(|f| f.key == key)
        .map(|f| Frame {
            origin: f.point,
            z: f.z,
            x: f.x,
        })
        .ok_or_else(|| {
            format!(
                "面 {face} の上に、選んだ原点({key})が見つかりません(元で辺や面を変えた)。別の原点には付け替えません。原点を選び直してください"
            )
        })
}

/// ボディの辺の鍵(`arc:` は円の辺、`line:` はまっすぐな辺)と、その軸(点と向き)。円の辺は中心を通る
/// 軸、まっすぐな辺は辺の向き(位置のままのジョイントの軸の候補と同じ並び)。
pub fn edge_axes(kernel: &dyn Kernel, h: ShapeHandle) -> Vec<(String, P3, P3, EdgeInfo)> {
    let arcs: Vec<EdgeInfo> = kernel
        .arc_edges(h)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.arc.is_some())
        .collect();
    let lines: Vec<EdgeInfo> = kernel
        .edges(h)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !near(e.a, e.b))
        .collect();
    let mut out = Vec::new();
    for (e, key) in arcs.iter().zip(edge_keys(&arcs)) {
        let a = e.arc.expect("円の辺だけを残した");
        out.push((format!("arc:{key}"), a.center, a.axis, e.clone()));
    }
    for (e, key) in lines.iter().zip(edge_keys(&lines)) {
        out.push((
            format!("line:{key}"),
            e.a,
            k::normalize(k::sub(e.b, e.a)),
            e.clone(),
        ));
    }
    out
}

/// 形 `h` の、鍵 `key` の辺の軸(点と向き)を引き直す。無い時は理由。
pub fn resolve_edge(kernel: &dyn Kernel, h: ShapeHandle, key: &str) -> Result<(P3, P3), String> {
    edge_axes(kernel, h)
        .into_iter()
        .find(|(k, ..)| k == key)
        .map(|(_, p, a, _)| (p, a))
        .ok_or_else(|| {
            format!(
                "辺 {key} が見つかりません(元で消したか、作り直した)。別の辺には付け替えません。軸を選び直してジョイントを作り直してください"
            )
        })
}

/// 面 `face` の上の原点の候補(重なりを除く前)と、面の大きさ。`all` なら、同じ隔たりの 2 面の間も
/// 面ごとに出す(引き直す時は、選んだ時の面の鍵で探すため)。面が無いか点が無い時は `None`。
fn found(
    kernel: &dyn Kernel,
    h: ShapeHandle,
    face_name: &str,
    all: bool,
) -> Option<(Vec<Found>, f64)> {
    let faces = kernel.faces(h).unwrap_or_default();
    let face = faces.iter().find(|f| f.name == face_name)?;
    let on = |e: &EdgeInfo| e.faces.iter().any(|f| f == face_name);
    let straight: Vec<EdgeInfo> = kernel
        .edges(h)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| on(e) && !near(e.a, e.b))
        .collect();
    let arcs: Vec<EdgeInfo> = kernel
        .arc_edges(h)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| on(e) && e.arc.is_some())
        .collect();
    let (skeys, akeys) = (edge_keys(&straight), edge_keys(&arcs));
    // 面の外形の点(大きさと中心を見る)
    let mut pts: Vec<P3> = straight.iter().flat_map(|e| [e.a, e.b]).collect();
    pts.extend(arcs.iter().flat_map(|e| e.polyline(24)));
    if pts.is_empty() {
        return None;
    }
    let (lo, hi) = pts
        .iter()
        .fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), p| {
            (
                [0, 1, 2].map(|i| lo[i].min(p[i])),
                [0, 1, 2].map(|i| hi[i].max(p[i])),
            )
        });
    let size = k::dot(k::sub(hi, lo), k::sub(hi, lo)).sqrt();
    let mut found = Vec::new();
    match face.planar {
        Some(pf) => {
            let n = k::normalize(pf.normal);
            let flat = |p: P3| k::sub(p, k::scale(n, k::dot(k::sub(p, pf.point), n)));
            let dir = |e: &EdgeInfo| k::normalize(k::sub(e.b, e.a));
            let x = straight
                .iter()
                .max_by(|a, b| {
                    let len = |e: &EdgeInfo| k::dot(k::sub(e.b, e.a), k::sub(e.b, e.a));
                    len(a).total_cmp(&len(b))
                })
                .map_or_else(|| perpendicular(n), dir);
            let center = flat([0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0));
            let mut add = |point: P3, x: P3, label: String, key: String| {
                found.push(Found {
                    point,
                    z: n,
                    x,
                    label,
                    key,
                })
            };
            add(center, x, "面の中心".into(), "center".into());
            for (e, ek) in arcs.iter().zip(&akeys) {
                let a = e.arc.expect("円の辺だけを残した");
                add(
                    a.center,
                    x,
                    format!("円の中心(半径 {:.2} mm)", a.radius),
                    format!("arc:{ek}"),
                );
            }
            for (e, ek) in straight.iter().zip(&skeys) {
                add(e.a, dir(e), "頂点".into(), format!("start:{ek}"));
                add(e.b, dir(e), "頂点".into(), format!("end:{ek}"));
            }
            for (e, ek) in straight.iter().zip(&skeys) {
                add(
                    k::scale(k::add(e.a, e.b), 0.5),
                    dir(e),
                    "辺の中点".into(),
                    format!("mid:{ek}"),
                );
            }
            // 2 面の間: 平行な面との隔たりごとに 1 つ
            let mut gaps: Vec<f64> = Vec::new();
            for f in faces.iter().filter(|f| f.name != face_name) {
                let Some(q) = f.planar else { continue };
                if k::dot(k::normalize(q.normal), n).abs() < 1.0 - 1e-6 {
                    continue;
                }
                let gap = k::dot(k::sub(q.point, pf.point), n);
                if gap.abs() < 1e-6 || (!all && gaps.iter().any(|g| (g - gap).abs() < 1e-6)) {
                    continue;
                }
                gaps.push(gap);
                add(
                    k::add(center, k::scale(n, gap / 2.0)),
                    x,
                    format!("2 面の間({:.2} mm 離れた面との真ん中)", gap.abs()),
                    format!("between:{}", f.name),
                );
            }
            // 2 辺の交点: 延ばした交点が頂点でなく、面の近くにある物
            let verts: Vec<P3> = straight.iter().flat_map(|e| [e.a, e.b]).collect();
            for (i, e1) in straight.iter().enumerate() {
                for (j, e2) in straight.iter().enumerate().skip(i + 1) {
                    let (d1, d2) = (dir(e1), dir(e2));
                    let c = k::cross(d1, d2);
                    let cc = k::dot(c, c);
                    if cc < 1e-10 {
                        continue;
                    }
                    // e1.a + s d1 = e2.a + t d2 の s(同じ平面の上の 2 直線)
                    let w = k::sub(e2.a, e1.a);
                    let s = k::dot(k::cross(w, d2), c) / cc;
                    let q = k::add(e1.a, k::scale(d1, s));
                    if verts.iter().any(|v| near(*v, q))
                        || k::dot(k::sub(q, center), k::sub(q, center)).sqrt() > size
                    {
                        continue;
                    }
                    add(
                        q,
                        d1,
                        "2 辺の交点".into(),
                        format!("cross:{}:{}", skeys[i], skeys[j]),
                    );
                }
            }
            // 辺の向きを Z にし、面の外向きを X にして、辺のまわりの回転と辺に沿う移動を選べる。
            found.extend(straight.iter().zip(&skeys).map(|(e, ek)| Found {
                point: k::scale(k::add(e.a, e.b), 0.5),
                z: dir(e),
                x: n,
                label: "辺の向きを軸に(中点)".into(),
                key: format!("along:{ek}"),
            }));
        }
        None => {
            // 円筒の面: 端の円の中心(Z は端の平らな面の外向き)と、その真ん中
            let normal_of = |name: &str| {
                faces
                    .iter()
                    .find(|f| f.name == name)
                    .and_then(|f| f.planar)
                    .map(|p| k::normalize(p.normal))
            };
            let mut ends: Vec<(P3, P3, &String)> = Vec::new();
            for (e, ek) in arcs.iter().zip(&akeys) {
                let a = e.arc.expect("円の辺だけを残した");
                if ends.iter().any(|(c, ..)| near(*c, a.center)) {
                    continue;
                }
                let z = normal_of(&e.faces[0]).unwrap_or_else(|| k::normalize(a.axis));
                ends.push((a.center, z, ek));
            }
            for (c, z, ek) in &ends {
                found.push(Found {
                    point: *c,
                    z: *z,
                    x: perpendicular(*z),
                    label: "円の中心(端)".into(),
                    key: format!("end:{ek}"),
                });
            }
            if let [(c1, z1, _), (c2, ..), ..] = ends[..] {
                found.push(Found {
                    point: k::scale(k::add(c1, c2), 0.5),
                    z: z1,
                    x: perpendicular(z1),
                    label: "軸の真ん中".into(),
                    key: "middle".into(),
                });
            }
        }
    }
    Some((found, size))
}

/// 候補の印: 点のまわりの小さな円(内側をクリックしても選べる)と、Z の向きの短い線。
fn marker(p: P3, z: P3, x: P3, r: f64) -> Vec<Vec<P3>> {
    let (z, x) = (k::normalize(z), k::normalize(x));
    let y = k::cross(z, x);
    let circle = (0..=16)
        .map(|i| {
            let t = i as f64 / 16.0 * std::f64::consts::TAU;
            k::add(
                p,
                k::add(k::scale(x, r * t.cos()), k::scale(y, r * t.sin())),
            )
        })
        .collect();
    vec![circle, vec![p, k::add(p, k::scale(z, r * 2.5))]]
}
