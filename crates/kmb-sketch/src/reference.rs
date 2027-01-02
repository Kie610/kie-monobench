//! ボディの角・辺・円の中心と原点を、スケッチの平面へ写す(投影)。
//!
//! 画面はこれで既存の形を下に描き、吸い付く先と寸法の相手にする。計算の時は
//! [`refresh_projections`] が、スケッチに写した要素の位置を元の形から取り直す。

use crate::model::{Entity, ProjectionSource, Sketch};
use kmb_core::{FeatureId, Kernel, Plane, ShapeHandle};

type P2 = [f64; 2];
type P3 = [f64; 3];
use kmb_core::kernel::{dot, sub};
use std::collections::{BTreeMap, BTreeSet};

/// スケッチの平面へ写した、参照できる形の 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct RefItem {
    pub source: ProjectionSource,
    pub shape: RefShape,
}

/// 写した形(スケッチの平面の座標、mm)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RefShape {
    Point(P2),
    Line(P2, P2),
    /// 円、または `arc` があれば (始点, 終点) の反時計回りの円弧
    Circle {
        center: P2,
        radius: f64,
        arc: Option<(P2, P2)>,
    },
}

/// 作業軸を平面へ正射影する。表示範囲の両端を使い、垂直な軸は通る点になる。
pub fn datum_axis_ref(
    axis: kmb_interchange::DatumAxis,
    feature: FeatureId,
    plane: &Plane,
) -> Result<RefItem, String> {
    if !axis
        .at
        .into_iter()
        .chain(axis.dir)
        .chain(axis.span)
        .all(f64::is_finite)
        || dot(axis.dir, axis.dir) < 1e-20
        || axis.span[1] <= axis.span[0]
    {
        return Err(format!(
            "作業軸 {} の位置・向き・表示範囲が不正です。軸を直してから投影してください",
            feature.0
        ));
    }
    let [a, b] = axis.ends().map(|p| plane.to_local(p));
    if !a.into_iter().chain(b).all(f64::is_finite) {
        return Err(format!("作業軸 {} の投影を計算できません", feature.0));
    }
    let shape = if (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-9 {
        RefShape::Point(plane.to_local(axis.at))
    } else {
        RefShape::Line(a, b)
    };
    Ok(RefItem {
        source: ProjectionSource::DatumAxis { feature },
        shape,
    })
}

/// 原点の参照(スケッチの原点。XY・YZ・ZX と古い面のスケッチでは世界の原点を写した点、新しい
/// 面のスケッチでは面の角。[`crate::FaceOrigin`])。
pub fn origin_ref(plane: &Plane) -> RefItem {
    RefItem {
        source: ProjectionSource::Origin,
        shape: RefShape::Point(plane.to_local(plane.origin)),
    }
}

/// 位置を数えるための丸め(0.1 µm)
fn key(p: P3) -> (i64, i64, i64) {
    let r = |v: f64| (v * 1e4).round() as i64;
    (r(p[0]), r(p[1]), r(p[2]))
}

fn key2(p: P2) -> (i64, i64) {
    let r = |v: f64| (v * 1e4).round() as i64;
    (r(p[0]), r(p[1]))
}

/// ボディ `shape`(機能 `feature` の `body`)の角・辺・円の中心を、平面 `plane` へ写す。
/// まっすぐな辺は写した長さが 0 でないもの、円の辺は軸が平面の法線に平行なものだけ
/// (斜めの円は楕円になるので写さない)。同じ位置に写る角は、平面に近い方を残す。
pub fn body_refs(
    kernel: &dyn Kernel,
    feature: FeatureId,
    shape: ShapeHandle,
    plane: &Plane,
) -> Vec<RefItem> {
    refs_of(kernel, feature, shape, plane, true)
}

/// [`body_refs`] の辺と円の中心を、同じ位置に写る物を 1 つにまとめずに全部(面の縁を写す時に、
/// 平面から遠い面の辺も要る)。角は含めない。
pub fn body_edge_refs(
    kernel: &dyn Kernel,
    feature: FeatureId,
    shape: ShapeHandle,
    plane: &Plane,
) -> Vec<RefItem> {
    let mut out: Vec<RefItem> = refs_of(kernel, feature, shape, plane, false)
        .into_iter()
        .filter(|r| !matches!(r.source, ProjectionSource::Vertex { .. }))
        .collect();
    // ロフトの端の面などは、まっすぐな辺や円の辺も曲がった辺として来る(両側が平面と、それに垂直な円筒の
    // 面でないため)。折れ線が直線か平面に平行な円に乗る物だけを線と円弧に戻し、ほかは今まで通り写さない
    for e in kernel.curve_edges(shape).unwrap_or_default() {
        out.extend(curve_refs(&e, feature, plane));
    }
    // 平面に垂直な面の縁の円は、写すと重なる線にする(面の縁が欠けない)
    out.extend(flat_circle_refs(kernel, feature, shape, plane));
    out
}

/// 曲がった辺の折れ線がまっすぐなら線、平面に平行な円に乗れば円弧(と中心)に写す。どちらでもなければ空。
/// 乗っているかの許容は辺の大きさに [`CURVE_FIT`] を掛けた値(寸法に比例させ、大きさで外れ方が変わらない)。
pub(crate) fn curve_refs(
    e: &kmb_core::EdgeInfo,
    feature: FeatureId,
    plane: &Plane,
) -> Vec<RefItem> {
    let pts = &e.curve;
    if pts.len() < 2 {
        return vec![];
    }
    let size = pts
        .iter()
        .map(|p| {
            let d = sub(*p, pts[0]);
            dot(d, d).sqrt()
        })
        .fold(0.0, f64::max);
    if size < 1e-9 {
        return vec![];
    }
    let tol = size * CURVE_FIT;
    let source = || ProjectionSource::Edge {
        feature,
        faces: e.faces.clone(),
    };
    let (a3, b3) = (pts[0], pts[pts.len() - 1]);
    // まっすぐか: どの点も両端を結ぶ線から tol 以内
    let chord = sub(b3, a3);
    let len = dot(chord, chord).sqrt();
    if len > tol
        && pts.iter().all(|p| {
            let d = sub(*p, a3);
            let t = dot(d, chord) / len;
            (dot(d, d) - t * t).max(0.0).sqrt() <= tol
        })
    {
        let (a, b) = (plane.to_local(a3), plane.to_local(b3));
        if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6 {
            return vec![];
        }
        return vec![RefItem {
            source: source(),
            shape: RefShape::Line(a, b),
        }];
    }
    // 平面に垂直な面の上の曲線: 写すと 1 本の線に重なるので、その線にする
    let local: Vec<P2> = pts.iter().map(|p| plane.to_local(*p)).collect();
    if let Some((a, b)) = flat_span(&local, tol) {
        return vec![RefItem {
            source: source(),
            shape: RefShape::Line(a, b),
        }];
    }
    // 円か: どの点も平面から同じ高さで、平面の上で 1 つの円に乗る(斜めの円は楕円になるので写さない)
    let n = plane.normal();
    let h0 = dot(sub(a3, plane.origin), n);
    if pts
        .iter()
        .any(|p| (dot(sub(*p, plane.origin), n) - h0).abs() > tol)
    {
        return vec![];
    }
    let k = local.len();
    if k < 3 {
        return vec![];
    }
    let (p0, p1, p2) = (local[0], local[k / 3], local[(2 * k) / 3]);
    let Some(center) = crate::draw::circumcenter(p0, p1, p2) else {
        return vec![];
    };
    let r = |p: P2| (p[0] - center[0]).hypot(p[1] - center[1]);
    let radius = r(p0);
    if local.iter().any(|p| (r(*p) - radius).abs() > tol) {
        return vec![];
    }
    let (a, b) = (local[0], local[k - 1]);
    let arc = if (a[0] - b[0]).hypot(a[1] - b[1]) <= tol {
        None
    } else {
        // 折れ線の曲がる向きが反時計回りなら a から b へ
        let turn = (p1[0] - p0[0]) * (p2[1] - p1[1]) - (p1[1] - p0[1]) * (p2[0] - p1[0]);
        Some(if turn > 0.0 { (a, b) } else { (b, a) })
    };
    vec![
        RefItem {
            source: source(),
            shape: RefShape::Circle {
                center,
                radius,
                arc,
            },
        },
        RefItem {
            source: ProjectionSource::Center {
                feature,
                faces: e.faces.clone(),
            },
            shape: RefShape::Point(center),
        },
    ]
}

/// 曲がった辺の折れ線が直線・円に乗っているとみなす外れの、辺の大きさに対する比。カーネルの折れ線は
/// 曲線の上の点なので、丸めの誤差より大きく、作図の寸法の桁より十分小さい値にする。
const CURVE_FIT: f64 = 1e-7;

/// 平面へ写した点 `pts` がどれも 1 本の直線から `tol` 以内に乗るなら、その両端(写した長さが 0 なら `None`)。
/// 平面に垂直な面の上の曲線は、写すとこの線に重なる。
pub(crate) fn flat_span(pts: &[P2], tol: f64) -> Option<(P2, P2)> {
    let d2 = |p: P2, q: P2| (p[0] - q[0]).hypot(p[1] - q[1]);
    let far = |from: P2| {
        pts.iter()
            .copied()
            .max_by(|a, b| d2(from, *a).total_cmp(&d2(from, *b)))
    };
    let p = far(*pts.first()?)?;
    let q = far(p)?;
    let len = d2(p, q);
    if len < 1e-6 {
        return None;
    }
    let u = [(q[0] - p[0]) / len, (q[1] - p[1]) / len];
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for r in pts {
        let v = [r[0] - p[0], r[1] - p[1]];
        if (v[0] * u[1] - v[1] * u[0]).abs() > tol {
            return None;
        }
        let t = v[0] * u[0] + v[1] * u[1];
        lo = lo.min(t);
        hi = hi.max(t);
    }
    let at = |t: f64| [p[0] + u[0] * t, p[1] + u[1] * t];
    Some((at(lo), at(hi)))
}

/// 軸が平面に平行な円・円弧の辺(平面に垂直な面の上にある)を写すと重なる線の両端。円弧の向きと
/// 回る角から、法線と軸の両方に垂直な向きの上の、いちばん手前と奥を求める。
fn flat_arc_span(
    e: &kmb_core::EdgeInfo,
    arc: &kmb_core::ArcEdge,
    plane: &Plane,
) -> Option<(P2, P2)> {
    let n = plane.normal();
    let d = kmb_core::kernel::cross(n, arc.axis);
    let dl = dot(d, d).sqrt();
    if dl < 1e-9 {
        return None;
    }
    let d = [d[0] / dl, d[1] / dl, d[2] / dl];
    let al = dot(arc.axis, arc.axis).sqrt();
    let axis = [arc.axis[0] / al, arc.axis[1] / al, arc.axis[2] / al];
    let s = sub(e.a, arc.center);
    let w = kmb_core::kernel::cross(axis, s);
    // 始点から角 t 回った点の、向き d の上の位置は A cos t + B sin t
    let (ca, cb) = (dot(s, d), dot(w, d));
    let along = |t: f64| ca * t.cos() + cb * t.sin();
    let sweep = arc.sweep;
    let full =
        (sweep.abs() - std::f64::consts::TAU).abs() < 1e-6 || sweep.abs() > std::f64::consts::TAU;
    let (lo, hi) = if full {
        let r = ca.hypot(cb);
        (-r, r)
    } else {
        let (t0, t1) = if sweep >= 0.0 {
            (0.0, sweep)
        } else {
            (sweep, 0.0)
        };
        let mut ts = vec![t0, t1];
        // 端のほか、いちばん手前・奥になる角(A cos t + B sin t の山と谷)が範囲に入れば足す
        let peak = cb.atan2(ca);
        for k in -3..=3 {
            let t = peak + k as f64 * std::f64::consts::PI;
            if t > t0 && t < t1 {
                ts.push(t);
            }
        }
        let vals: Vec<f64> = ts.into_iter().map(along).collect();
        (
            vals.iter().copied().fold(f64::INFINITY, f64::min),
            vals.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        )
    };
    if hi - lo < 1e-6 {
        return None;
    }
    let at = |t: f64| {
        plane.to_local([
            arc.center[0] + d[0] * t,
            arc.center[1] + d[1] * t,
            arc.center[2] + d[2] * t,
        ])
    };
    Some((at(lo), at(hi)))
}

fn refs_of(
    kernel: &dyn Kernel,
    feature: FeatureId,
    shape: ShapeHandle,
    plane: &Plane,
    merge: bool,
) -> Vec<RefItem> {
    let mut edges = kernel.edges(shape).unwrap_or_default();
    edges.extend(kernel.arc_edges(shape).unwrap_or_default());
    let n = plane.normal();
    let height = |p: P3| dot(sub(p, plane.origin), n).abs();
    let full = |e: &kmb_core::EdgeInfo| {
        e.arc
            .is_some_and(|a| (a.sweep.abs() - std::f64::consts::TAU).abs() < 1e-6)
    };
    // 角: 辺の端の位置ごとに、そこへ来る辺の面を集める(一周の円の継ぎ目は角にしない)
    let mut corners: BTreeMap<(i64, i64, i64), (P3, BTreeSet<String>)> = BTreeMap::new();
    for e in edges.iter().filter(|e| !full(e)) {
        for p in [e.a, e.b] {
            let c = corners.entry(key(p)).or_insert((p, BTreeSet::new()));
            c.1.extend(e.faces.iter().cloned());
        }
    }
    let mut out = Vec::new();
    let mut seen: BTreeMap<(i64, i64), (f64, usize)> = BTreeMap::new();
    for (p, faces) in corners.into_values() {
        let q = plane.to_local(p);
        let h = height(p);
        let item = RefItem {
            source: ProjectionSource::Vertex {
                feature,
                faces: faces.into_iter().collect(),
            },
            shape: RefShape::Point(q),
        };
        match seen.get(&key2(q)) {
            Some(&(h0, i)) if h < h0 - 1e-9 => {
                out[i] = item;
                seen.insert(key2(q), (h, i));
            }
            Some(_) => {}
            None => {
                seen.insert(key2(q), (h, out.len()));
                out.push(item);
            }
        }
    }
    // 写した線(両端の位置)ごとに、平面からの高さと out の何番目か
    type Ends = ((i64, i64), (i64, i64));
    let mut lines: BTreeMap<Ends, (f64, usize)> = BTreeMap::new();
    for e in &edges {
        let faces = e.faces.clone();
        match e.arc {
            None => {
                let (a, b) = (plane.to_local(e.a), plane.to_local(e.b));
                if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6 {
                    continue;
                }
                // 上下の面の同じ形の辺は同じ線に写るので、平面に近い方を残す
                let k = if key2(a) <= key2(b) {
                    (key2(a), key2(b))
                } else {
                    (key2(b), key2(a))
                };
                let h = height(e.a).max(height(e.b));
                let item = RefItem {
                    source: ProjectionSource::Edge { feature, faces },
                    shape: RefShape::Line(a, b),
                };
                match lines.get(&k).filter(|_| merge) {
                    Some(&(h0, i)) if h < h0 - 1e-9 => {
                        out[i] = item;
                        lines.insert(k, (h, i));
                    }
                    Some(_) => {}
                    None => {
                        lines.insert(k, (h, out.len()));
                        out.push(item);
                    }
                }
            }
            Some(arc) => {
                let along = dot(arc.axis, n);
                if along.abs() < 1.0 - 1e-6 {
                    continue;
                }
                let center = plane.to_local(arc.center);
                let ends = if full(e) {
                    None
                } else {
                    // 軸が法線と同じ向きで正に回るなら a から b へ反時計回り
                    let (a, b) = (plane.to_local(e.a), plane.to_local(e.b));
                    Some(if (along > 0.0) == (arc.sweep > 0.0) {
                        (a, b)
                    } else {
                        (b, a)
                    })
                };
                out.push(RefItem {
                    source: ProjectionSource::Edge {
                        feature,
                        faces: faces.clone(),
                    },
                    shape: RefShape::Circle {
                        center,
                        radius: arc.radius,
                        arc: ends,
                    },
                });
                out.push(RefItem {
                    source: ProjectionSource::Center { feature, faces },
                    shape: RefShape::Point(center),
                });
            }
        }
    }
    out
}

/// 軸がスケッチの平面に平行な円・円弧の辺(平面に垂直な面の縁)を、写すと重なる線と中心の点にする。
/// 面の縁を写す時と、投影の道具で押す先に使う。シルエットの元([`body_refs`])には入れない(外形の
/// 参照番号を変えない)。
pub fn flat_circle_refs(
    kernel: &dyn Kernel,
    feature: FeatureId,
    shape: ShapeHandle,
    plane: &Plane,
) -> Vec<RefItem> {
    let n = plane.normal();
    let mut out = Vec::new();
    for e in kernel.arc_edges(shape).unwrap_or_default() {
        let Some(arc) = e.arc else { continue };
        if dot(arc.axis, n).abs() > 1e-6 * dot(arc.axis, arc.axis).sqrt() {
            continue;
        }
        let Some((a, b)) = flat_arc_span(&e, &arc, plane) else {
            continue;
        };
        out.push(RefItem {
            source: ProjectionSource::Edge {
                feature,
                faces: e.faces.clone(),
            },
            shape: RefShape::Line(a, b),
        });
        out.push(RefItem {
            source: ProjectionSource::Center {
                feature,
                faces: e.faces,
            },
            shape: RefShape::Point(plane.to_local(arc.center)),
        });
    }
    out
}

/// 写した要素の位置を、元の形から取り直す。`refs` は元の形を写したもの
/// ([`origin_ref`] と [`body_refs`])。元が見つからない要素(辺が消えた時など)は、
/// 前の位置のまま残し、その要素を返す(画面で「参照が切れた」と知らせる)。
/// ボディの角・辺は面の名前で指すので、同じ 2 つの面が 2 度出会う所(円柱を横切る溝の底と側面など)では
/// 同じ名前の辺・角が幾つもある。その時は、写した要素の今の位置にはっきり近い物へ当て、決まらなければ
/// 切れた参照にする([`assign`])。
pub fn refresh_projections(sketch: &mut Sketch, refs: &[RefItem]) -> Vec<crate::EntityId> {
    place_projections(sketch, refs).0
}

/// 写した要素のうち、元の形の位置に置けなかった物。端の点を分け合う要素の行き先が食い違った(元の辺が
/// となり合わなくなった・片方の元の辺だけが無くなった)時にできる。
#[derive(Default)]
pub(crate) struct Torn {
    pub entities: BTreeSet<crate::EntityId>,
    /// 食い違った端の点
    pub points: BTreeSet<crate::EntityId>,
}

/// [`refresh_projections`] の中身。元の形が見つからなかった要素と、元の形の位置に置けなかった要素を返す。
fn place_projections(sketch: &mut Sketch, refs: &[RefItem]) -> (Vec<crate::EntityId>, Torn) {
    let whole = split_sources(sketch, refs);
    let all: Vec<RefItem>;
    let refs = if whole.is_empty() {
        refs
    } else {
        all = refs.iter().cloned().chain(whole).collect();
        &all
    };
    let mut lost = Vec::new();
    // 写した要素ごとの、点を置くべき位置(元の形が無ければ写した時の位置)
    let mut wanted: Vec<(crate::EntityId, crate::EntityId, P2)> = Vec::new();
    // 位置で見分ける時は、ほかの写しが端の点を動かす前の位置で比べる(当てる形を先に全部決める)
    let matched = assign(sketch, refs);
    for pr in &sketch.projections {
        if !matched.contains_key(&pr.entity)
            && let Some(e) = sketch.entity(pr.entity)
        {
            let ids = e.points().into_iter();
            wanted.extend(ids.map(|id| (pr.entity, id, point_of(sketch, id))));
        }
    }
    for pr in sketch.projections.clone() {
        let Some(&item) = matched.get(&pr.entity) else {
            lost.push(pr.entity);
            continue;
        };
        let mut place = |sketch: &mut Sketch, id: crate::EntityId, at: P2| {
            sketch.set_point(id, at[0], at[1]);
            wanted.push((pr.entity, id, at));
        };
        let Some(entity) = sketch.entity(pr.entity).cloned() else {
            continue;
        };
        match (entity, item.shape) {
            (Entity::Point { id, .. }, RefShape::Point(p)) => place(sketch, id, p),
            (Entity::Line { a, b, .. }, RefShape::Line(p, q)) => {
                // 辺の向きが変わっても端が入れ替わらないよう、端の角の名前で当てる。名前で決まらない時
                // だけ、今の位置に近い向きで当てる(線の向きに線の長さより大きく動くと、近さは両方の
                // 当て方で同じになり決まらない)
                let (pa, pb) = (point_of(sketch, a), point_of(sketch, b));
                let d = |u: P2, v: P2| (u[0] - v[0]).hypot(u[1] - v[1]);
                let named = end_order(sketch, &pr, [a, b], [p, q], refs);
                let (p, q) = if named.unwrap_or_else(|| d(pa, p) + d(pb, q) <= d(pa, q) + d(pb, p))
                {
                    (p, q)
                } else {
                    (q, p)
                };
                place(sketch, a, p);
                place(sketch, b, q);
            }
            (
                Entity::Circle { id, center, .. },
                RefShape::Circle {
                    center: c, radius, ..
                },
            ) => {
                place(sketch, center, c);
                for e in &mut sketch.entities {
                    if let Entity::Circle {
                        id: i, radius: r, ..
                    } = e
                        && *i == id
                    {
                        *r = radius;
                    }
                }
            }
            (
                Entity::Arc {
                    center, start, end, ..
                },
                RefShape::Circle {
                    center: c,
                    arc: Some((s, e)),
                    ..
                },
            ) => {
                place(sketch, center, c);
                place(sketch, start, s);
                place(sketch, end, e);
            }
            _ => lost.push(pr.entity),
        }
    }
    let mut torn = Torn::default();
    for (entity, point, at) in wanted {
        let now = point_of(sketch, point);
        if (now[0] - at[0]).hypot(now[1] - at[1]) > SAME_PLACE {
            torn.entities.insert(entity);
            torn.points.insert(point);
        }
    }
    (lost, torn)
}

/// 同じ位置と見なす目印の点の間の距離(mm)
const SAME_PLACE: f64 = 1e-6;

impl RefShape {
    /// 形の目印の点: 点はその点、線分は中点、円は中心、円弧は弧の真ん中。同じ名前の辺が幾つもある時に、
    /// どれの写しかを位置で見分けるのに使う。
    fn anchor(&self) -> P2 {
        match *self {
            RefShape::Point(p) => p,
            RefShape::Line(a, b) => [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            RefShape::Circle {
                center, arc: None, ..
            } => center,
            RefShape::Circle {
                center,
                radius,
                arc: Some((s, e)),
            } => arc_middle(center, radius, s, e),
        }
    }
}

/// 中心 `c`・半径 `r` の、`s` から `e` へ反時計回りの円弧の真ん中の点。
fn arc_middle(c: P2, r: f64, s: P2, e: P2) -> P2 {
    let a0 = (s[1] - c[1]).atan2(s[0] - c[0]);
    let a1 = (e[1] - c[1]).atan2(e[0] - c[0]);
    let sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
    let sweep = if sweep < 1e-12 {
        std::f64::consts::TAU
    } else {
        sweep
    };
    let m = a0 + sweep / 2.0;
    [c[0] + r * m.cos(), c[1] + r * m.sin()]
}

/// スケッチの写した要素 `id` の目印の点([`RefShape::anchor`] と同じ決め方)。
fn entity_anchor(sketch: &Sketch, id: crate::EntityId) -> Option<P2> {
    Some(match sketch.entity(id)? {
        Entity::Point { x, y, .. } => [*x, *y],
        Entity::Line { a, b, .. } => {
            let (p, q) = (point_of(sketch, *a), point_of(sketch, *b));
            [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
        }
        Entity::Circle { center, .. } => point_of(sketch, *center),
        Entity::Arc {
            center, start, end, ..
        } => {
            let (c, s) = (point_of(sketch, *center), point_of(sketch, *start));
            let r = (s[0] - c[0]).hypot(s[1] - c[1]);
            arc_middle(c, r, s, point_of(sketch, *end))
        }
        _ => return None,
    })
}

/// 元の辺か角が見つからない写しのうち、まわりの面が溝などで切れ端に分かれただけの物の、分かれる前の形。
/// 分かれた辺は、切れ端がどれも同じ直線に並ぶ時だけ、端から端までの 1 本と見なす。角は、合う物が
/// 1 つだけの時に使う。
fn split_sources(sketch: &Sketch, refs: &[RefItem]) -> Vec<RefItem> {
    use ProjectionSource::{Edge, Vertex};
    let mut out: Vec<RefItem> = Vec::new();
    for pr in &sketch.projections {
        if refs.iter().chain(&out).any(|r| r.source.same(&pr.source)) {
            continue;
        }
        let pieces = || {
            refs.iter().filter(|r| match (&r.source, &pr.source) {
                (
                    Edge { feature, faces },
                    Edge {
                        feature: f,
                        faces: was,
                    },
                ) => feature == f && crate::origin::split_from(faces, was),
                (
                    Vertex { feature, faces },
                    Vertex {
                        feature: f,
                        faces: was,
                    },
                ) => feature == f && crate::origin::split_from(faces, was),
                _ => false,
            })
        };
        let shape = match &pr.source {
            Vertex { .. } => {
                let mut hit = pieces();
                hit.next().filter(|_| hit.next().is_none()).map(|r| r.shape)
            }
            _ => one_line(pieces().map(|r| &r.shape)),
        };
        out.extend(shape.map(|shape| RefItem {
            source: pr.source.clone(),
            shape,
        }));
    }
    out
}

/// 同じ直線に並ぶ線分の、端から端まで。線分でない物や直線から外れる物があれば `None`。
pub(crate) fn one_line<'a>(shapes: impl Iterator<Item = &'a RefShape>) -> Option<RefShape> {
    let mut points = Vec::new();
    for s in shapes {
        let RefShape::Line(a, b) = s else {
            return None;
        };
        points.extend([*a, *b]);
    }
    let (&a, &b) = (points.first()?, points.get(1)?);
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    let (mut lo, mut hi) = ((0.0, a), (len, b));
    for p in points {
        let v = [p[0] - a[0], p[1] - a[1]];
        if (v[0] * dir[1] - v[1] * dir[0]).abs() > SAME_PLACE {
            return None;
        }
        let t = v[0] * dir[0] + v[1] * dir[1];
        if t < lo.0 {
            lo = (t, p);
        }
        if t > hi.0 {
            hi = (t, p);
        }
    }
    Some(RefShape::Line(lo.1, hi.1))
}

/// 写した要素ごとに、当てる元の形を決める。元の名前の形が 1 つ(同じ位置に重なる物、円弧の切れ端の
/// 中心などは 1 つと数える)ならそれを当てる。位置の違う物が幾つもあれば、同じ名前の写しの組と形の組の
/// うち、今の位置どうしが近い組から順に 1 対 1 で当てる。近さが並んで決まらない写しと、余った写しには
/// 当てない(別の辺へ黙って移らず、切れた参照として知らせる)。
fn assign<'a>(sketch: &Sketch, refs: &'a [RefItem]) -> BTreeMap<crate::EntityId, &'a RefItem> {
    let d = |u: P2, v: P2| (u[0] - v[0]).hypot(u[1] - v[1]);
    let mut out = BTreeMap::new();
    let mut done: BTreeSet<crate::EntityId> = BTreeSet::new();
    for pr in &sketch.projections {
        if done.contains(&pr.entity) {
            continue;
        }
        let found: Vec<&RefItem> = refs.iter().filter(|r| r.source.same(&pr.source)).collect();
        let Some(&first) = found.first() else {
            continue;
        };
        let anchor = first.shape.anchor();
        if found
            .iter()
            .all(|r| d(r.shape.anchor(), anchor) <= SAME_PLACE)
        {
            out.insert(pr.entity, first);
            done.insert(pr.entity);
            continue;
        }
        let group: Vec<(crate::EntityId, Option<P2>)> = sketch
            .projections
            .iter()
            .filter(|o| o.source.same(&pr.source))
            .map(|o| (o.entity, entity_anchor(sketch, o.entity)))
            .collect();
        let mut pairs: Vec<(f64, crate::EntityId, usize)> = group
            .iter()
            .filter_map(|(e, at)| Some((*e, (*at)?)))
            .flat_map(|(e, at)| {
                found
                    .iter()
                    .enumerate()
                    .map(move |(i, r)| (d(r.shape.anchor(), at), e, i))
            })
            .collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used = BTreeSet::new();
        for &(dist, e, i) in &pairs {
            if done.contains(&e) || used.contains(&i) {
                continue;
            }
            done.insert(e);
            // 別の形も同じ近さなら決めない
            let tie = pairs.iter().any(|&(x, f, j)| {
                f == e
                    && j != i
                    && !used.contains(&j)
                    && (x - dist).abs() <= SAME_PLACE
                    && d(found[j].shape.anchor(), found[i].shape.anchor()) > SAME_PLACE
            });
            if !tie {
                used.insert(i);
                out.insert(e, found[i]);
            }
        }
        done.extend(group.iter().map(|(e, _)| *e));
    }
    out
}

/// 写した辺の端 `ends` を、新しい位置 `at` のどちらへ当てるか(`Some(true)` なら順のまま)。端の角は、
/// そこで交わる面の名前で見分ける: スケッチでは端の点を分け合うほかの写した辺・角の元の面、新しい形では
/// その位置に端のある同じボディの辺と角の面(どちらも辺自身の 2 つの面を除く)。名前で決まらなければ無し。
fn end_order(
    sketch: &Sketch,
    pr: &crate::Projection,
    ends: [crate::EntityId; 2],
    at: [P2; 2],
    refs: &[RefItem],
) -> Option<bool> {
    let ProjectionSource::Edge { feature, faces } = &pr.source else {
        return None;
    };
    let corner = |src: &ProjectionSource| -> Vec<String> {
        match src {
            ProjectionSource::Vertex { feature: f, faces } if f == feature => faces.clone(),
            ProjectionSource::Edge { feature: f, faces } if f == feature => faces.to_vec(),
            _ => vec![],
        }
    };
    let own = |names: BTreeSet<String>| -> BTreeSet<String> {
        names.into_iter().filter(|n| !faces.contains(n)).collect()
    };
    // スケッチの端の点を使うほかの写した要素の面
    let old = |point: crate::EntityId| {
        own(sketch
            .projections
            .iter()
            .filter(|o| o.entity != pr.entity)
            .filter(|o| {
                o.entity == point
                    || sketch
                        .entity(o.entity)
                        .is_some_and(|e| e.points().contains(&point))
            })
            .flat_map(|o| corner(&o.source))
            .collect())
    };
    // 新しい形でその位置に端がある辺・角の面
    let near = |u: P2, v: P2| (u[0] - v[0]).hypot(u[1] - v[1]) < 1e-6;
    let new = |p: P2| {
        own(refs
            .iter()
            .filter(|r| match r.shape {
                RefShape::Point(x) => near(x, p),
                RefShape::Line(x, y) => near(x, p) || near(y, p),
                RefShape::Circle { .. } => false,
            })
            .flat_map(|r| corner(&r.source))
            .collect())
    };
    ends_keep_order(&ends.map(old), &at.map(new))
}

/// 辺の前の端 `old` を、取り直した端 `new` へ順のまま当てるか(`Some(false)` なら入れ替える)。どちらも、
/// 端の角で交わる面の名前(辺自身の 2 つの面は除く)。名前で決まらなければ無し。
pub fn ends_keep_order(old: &[BTreeSet<String>; 2], new: &[BTreeSet<String>; 2]) -> Option<bool> {
    let shared = |x: &BTreeSet<String>, y: &BTreeSet<String>| x.intersection(y).count();
    let keep = shared(&old[0], &new[0]) + shared(&old[1], &new[1]);
    let swap = shared(&old[0], &new[1]) + shared(&old[1], &new[0]);
    (keep != swap).then_some(keep > swap)
}

/// 写した要素を元の形から取り直した時に、元の形と合わなかった物。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Refreshed {
    /// 元の形が見つからない要素
    pub lost: Vec<crate::EntityId>,
    /// `lost` のうち、端の点を分け合うほかの写した要素と一緒に動いた要素(ほかは前の位置のまま)
    pub dragged: Vec<crate::EntityId>,
    /// 元の形は見つかったが、端の点を分け合うほかの写した要素に合わせたので、元の形から離れた要素
    pub strayed: Vec<crate::EntityId>,
}

/// 投影の固定目標と寸法を替え、更新前の形から近い解へ付いて行く。
/// 形を保って解けなければ理由を返し、渡されたスケッチを変更しない。
pub fn refresh_projections_with_values(
    sketch: &mut Sketch,
    refs: &[RefItem],
    values: &std::collections::HashMap<crate::ConstraintId, f64>,
) -> Result<Refreshed, String> {
    let before = sketch.clone();
    let (lost, torn) = place_projections(sketch, refs);
    if let Err(reason) = crate::solver::follow_projection_targets(&before, sketch, values, &torn) {
        *sketch = before;
        return Err(reason);
    }
    let (dragged, strayed) = torn.entities.into_iter().partition(|e| lost.contains(e));
    Ok(Refreshed {
        lost,
        dragged,
        strayed,
    })
}

fn point_of(sketch: &Sketch, id: crate::EntityId) -> P2 {
    match sketch.entity(id) {
        Some(Entity::Point { x, y, .. }) => [*x, *y],
        _ => [0.0, 0.0],
    }
}

impl Sketch {
    /// 参照 `item` を写した要素。ボディの角・辺・中心は、同じ名前の物が幾つもあり得る(同じ 2 つの面が
    /// 2 度出会う所)ので、名前が同じで位置も同じ写しだけをその写しと見なす。
    pub fn projection_of(&self, item: &RefItem) -> Option<crate::EntityId> {
        let by_place = matches!(
            item.source,
            ProjectionSource::Vertex { .. }
                | ProjectionSource::Edge { .. }
                | ProjectionSource::Center { .. }
        );
        let anchor = item.shape.anchor();
        self.projections
            .iter()
            .filter(|p| p.source.same(&item.source))
            .find(|p| {
                !by_place
                    || entity_anchor(self, p.entity)
                        .is_some_and(|a| (a[0] - anchor[0]).hypot(a[1] - anchor[1]) <= SAME_PLACE)
            })
            .map(|p| p.entity)
    }

    /// 参照 `item` をスケッチに写す(補助線として足し、投影として記録する)。
    /// 同じ元を写した要素が既にあれば、それを返す。点は、写した位置に既にある写した点を使い回す。
    pub fn add_projection(&mut self, item: &RefItem) -> crate::EntityId {
        self.add_projection_as(item, true)
    }

    /// [`Self::add_projection`] の補助線にするかを選べる形(交差の線は輪郭に使うので補助線にしない)。
    /// 断面の線の端は、同じボディの断面の線とだけ点を分け合う(角の投影とは、ボディの形が
    /// 変わると位置がずれるため)。
    pub fn add_projection_as(&mut self, item: &RefItem, construction: bool) -> crate::EntityId {
        if let Some(entity) = self.projection_of(item) {
            return entity;
        }
        let section = |src: &ProjectionSource| matches!(src, ProjectionSource::Section { .. });
        let mine = section(&item.source);
        let point = |s: &mut Sketch, p: P2| -> crate::EntityId {
            // 写した点で、断面は断面とだけ点を共有する。独立して動く作業軸は、別の元の点を使い回さない。
            // 位置の近い点だけを確かめる(辺の多いボディを写すたびに、写した要素を全部たどらない)
            let fits = |s: &Sketch, id: crate::EntityId| {
                let users: BTreeSet<crate::EntityId> = s
                    .entities
                    .iter()
                    .filter(|e| e.id() == id || e.points().contains(&id))
                    .map(|e| e.id())
                    .collect();
                let mut from = s
                    .projections
                    .iter()
                    .filter(|pr| users.contains(&pr.entity))
                    .peekable();
                from.peek().is_some()
                    && from.all(|pr| {
                        section(&pr.source) == mine
                            && ((pr.source.datum_axis().is_none()
                                && item.source.datum_axis().is_none())
                                || pr.source.same(&item.source))
                    })
            };
            let near = s.entities.iter().find_map(|e| match e {
                Entity::Point { id, x, y } if (x - p[0]).hypot(y - p[1]) < 1e-6 && fits(s, *id) => {
                    Some(*id)
                }
                _ => None,
            });
            near.unwrap_or_else(|| s.add_point(p[0], p[1]))
        };
        let id = match item.shape {
            RefShape::Point(p) => point(self, p),
            RefShape::Line(a, b) => {
                let (pa, pb) = (point(self, a), point(self, b));
                let l = self.add_line(pa, pb);
                self.set_construction(l, construction);
                l
            }
            RefShape::Circle {
                center,
                radius,
                arc,
            } => {
                let c = point(self, center);
                let e = match arc {
                    None => self.add_circle(c, radius),
                    Some((s, e)) => {
                        let (ps, pe) = (point(self, s), point(self, e));
                        self.add_arc(c, ps, pe)
                    }
                };
                self.set_construction(e, construction);
                e
            }
        };
        self.projections.push(crate::Projection {
            entity: id,
            source: item.source.clone(),
        });
        id
    }
}

/// 別のスケッチから写せる要素の出力の型の名前(K8)。
pub const ITEMS_TYPE: &str = "sketch.items@1";

/// スケッチの要素(線分・円・円弧・単独の点)を、そのスケッチの平面の座標で並べた物(`items`
/// スロット)。後のスケッチが、寸法や拘束の相手に写すのに使う(K8)。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SketchItems {
    pub plane: Plane,
    pub items: Vec<SketchItem>,
}

/// スケッチの要素 1 つ(平面の座標、mm)。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SketchItem {
    pub entity: crate::EntityId,
    pub shape: ItemShape,
}

/// 要素の形。円弧は中心のまわりに反時計回りに (始点, 終点)。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemShape {
    Point { at: P2 },
    Line { a: P2, b: P2 },
    Circle { center: P2, radius: f64 },
    Arc { center: P2, start: P2, end: P2 },
}

impl kmb_core::Payload for SketchItems {
    const TYPE: &'static str = ITEMS_TYPE;
}

/// 解いた形の、写せる要素(線分・円・円弧と、線や円に使っていない点)。
pub fn sketch_items(sketch: &Sketch, sol: &crate::Solution, plane: Plane) -> SketchItems {
    let at = |id: &crate::EntityId| sol.points.get(id).copied();
    let used: BTreeSet<crate::EntityId> = sketch
        .entities
        .iter()
        .filter(|e| !matches!(e, Entity::Point { .. }))
        .flat_map(|e| e.points())
        .collect();
    let items = sketch
        .entities
        .iter()
        .filter_map(|e| {
            let shape = match e {
                Entity::Point { id, .. } if !used.contains(id) => ItemShape::Point { at: at(id)? },
                Entity::Line { a, b, .. } => ItemShape::Line {
                    a: at(a)?,
                    b: at(b)?,
                },
                Entity::Circle { id, center, .. } => ItemShape::Circle {
                    center: at(center)?,
                    radius: *sol.radii.get(id)?,
                },
                Entity::Arc {
                    center, start, end, ..
                } => ItemShape::Arc {
                    center: at(center)?,
                    start: at(start)?,
                    end: at(end)?,
                },
                _ => return None,
            };
            Some(SketchItem {
                entity: e.id(),
                shape,
            })
        })
        .collect();
    SketchItems { plane, items }
}

/// 別のスケッチ `feature` の要素を、平面 `plane` へ写した参照。円と円弧は、平面が平行な時だけ
/// (斜めだと楕円になるので写さない)。
pub fn sketch_refs(items: &SketchItems, feature: FeatureId, plane: &Plane) -> Vec<RefItem> {
    let to = |p: P2| plane.to_local(items.plane.to_world(p));
    let facing = dot(items.plane.normal(), plane.normal());
    let parallel = (facing.abs() - 1.0).abs() < 1e-9;
    items
        .items
        .iter()
        .filter_map(|it| {
            let shape = match it.shape {
                ItemShape::Point { at } => RefShape::Point(to(at)),
                ItemShape::Line { a, b } => {
                    let (a, b) = (to(a), to(b));
                    if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9 {
                        return None;
                    }
                    RefShape::Line(a, b)
                }
                ItemShape::Circle { center, radius } if parallel => RefShape::Circle {
                    center: to(center),
                    radius,
                    arc: None,
                },
                ItemShape::Arc { center, start, end } if parallel => {
                    let (s, e) = (to(start), to(end));
                    let c = to(center);
                    RefShape::Circle {
                        center: c,
                        radius: (s[0] - c[0]).hypot(s[1] - c[1]),
                        // 裏から見ると回る向きが逆になる
                        arc: Some(if facing > 0.0 { (s, e) } else { (e, s) }),
                    }
                }
                _ => return None,
            };
            Some(RefItem {
                source: ProjectionSource::Sketch {
                    feature,
                    item: it.entity,
                },
                shape,
            })
        })
        .collect()
}
