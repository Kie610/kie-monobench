//! 解いたスケッチから、押し出しや回転に使う閉じた輪郭を取り出す。

use crate::curve::{Shape, shape_bounds};
use crate::geom::{cross, dist, sub};
use crate::{Entity, EntityId, Sketch, Solution};
use kmb_core::kernel::{
    Curves, EdgeCurve, Nurbs2, P2, Plane, Profile, ProfileEdge, ProfileFace, ProfileFaces,
    ProfileLoop, Region, Segment, arc_sweep, canonical_loop, merge_regions, natural_key,
    point_in_polygon, polygon_area,
};
use std::collections::HashMap;
use std::rc::Rc;

/// 補助線でない線分・円弧・円を、平面の上の区間にする(スケッチの順)。
fn drawn_segments(sketch: &Sketch, sol: &Solution) -> Vec<(EntityId, Segment)> {
    entity_segments(sketch, sol, false)
}

/// 楕円・スプライン・円錐曲線の元の形。近似の区間から作った輪郭の辺に添える。
struct Source {
    name: String,
    shape: Shape,
    nurbs: Nurbs2,
}

/// 近似の区間が近づけている元の曲線と、その区間の曲線のパラメータの範囲。
#[derive(Clone)]
struct Span {
    src: Rc<Source>,
    lo: f64,
    hi: f64,
}

impl Span {
    /// 区間 `seg`(この範囲の近似か、その一部)を近づけている曲線の部分。
    fn edge_curve(&self, seg: &Segment) -> EdgeCurve {
        let shape = &self.src.shape;
        let t = |p: P2| shape.nurbs_param(shape.param_near(p, self.lo, self.hi));
        EdgeCurve {
            name: self.src.name.clone(),
            curve: self.src.nurbs.clone(),
            closed: shape.closed(),
            t0: t(seg.start_point()),
            t1: t(seg.end_point()),
        }
    }
}

/// 補助線でない線を、元の曲線を添えた区間にする(スケッチの順)。
fn drawn_spans(sketch: &Sketch, sol: &Solution) -> (Vec<(EntityId, Segment)>, Vec<Option<Span>>) {
    entity_spans(sketch, sol, false).into_iter().unzip()
}

/// 線分・円弧・円を、平面の上の区間にする(スケッチの順)。`construction` なら補助線も含める。
/// 楕円・スプライン・円錐曲線は、線分と円弧の並び(バイアーク。許容差
/// [`crate::ARC_TOLERANCE`])にして、同じ要素の番号で続けて入れる(CNC の G2/G3 にそのまま使える)。
/// ほかの線の端と、ほかの線との交点が曲線の上にあれば、近似の線もその点をちょうど通るように
/// そこで区切る(近似の線と曲線の隔たりのせいで、曲線の途中に付けた端が離れて見えないように)。
pub fn entity_segments(
    sketch: &Sketch,
    sol: &Solution,
    construction: bool,
) -> Vec<(EntityId, Segment)> {
    entity_spans(sketch, sol, construction)
        .into_iter()
        .map(|(e, _)| e)
        .collect()
}

/// [`entity_segments`] の、自由曲線の区間に元の曲線を添えた物。
fn entity_spans(
    sketch: &Sketch,
    sol: &Solution,
    construction: bool,
) -> Vec<((EntityId, Segment), Option<Span>)> {
    let used = |e: &Entity| construction || !e.is_construction();
    // 線の端(閉じていない線の両端)と、自由曲線とほかの線の交点。自分の端は曲線の範囲の端なので、
    // 区切りには足されない
    let mut marks: Vec<P2> = Vec::new();
    if sketch
        .entities
        .iter()
        .any(|e| used(e) && crate::curve::is_free(e))
    {
        for e in sketch.entities.iter().filter(|e| used(e)) {
            if let Some(shape) = sketch.solved_shape(sol, e.id())
                && !shape.closed()
            {
                let (lo, hi) = shape.domain();
                marks.push(shape.at(lo));
                marks.push(shape.at(hi));
            }
        }
        for (p, a, b) in sketch.free_curve_crossings(sol) {
            if [a, b].iter().all(|id| sketch.entity(*id).is_some_and(used)) {
                marks.push(p);
            }
        }
    }
    let through = |shape: &Shape| -> Vec<f64> {
        let Some([lo, hi]) = shape_bounds(shape) else {
            return Vec::new();
        };
        marks
            .iter()
            .filter(|p| (0..2).all(|k| p[k] >= lo[k] - EPS && p[k] <= hi[k] + EPS))
            .filter_map(|p| {
                let (t, d) = shape.closest(*p);
                (d < EPS).then_some(t)
            })
            .collect()
    };
    let pt = |id: &EntityId| sol.points.get(id).copied();
    let mut out = Vec::new();
    for e in &sketch.entities {
        match e {
            Entity::Line {
                id,
                a,
                b,
                construction: c,
            } if construction || !c => {
                if let (Some(a), Some(b)) = (pt(a), pt(b)) {
                    out.push(((*id, Segment::Line { a, b }), None));
                }
            }
            Entity::Arc {
                id,
                center,
                start,
                end,
                construction: c,
            } if construction || !c => {
                if let (Some(c), Some(s), Some(t)) = (pt(center), pt(start), pt(end)) {
                    let radius = (s[0] - c[0]).hypot(s[1] - c[1]);
                    let arc = Segment::Arc {
                        center: c,
                        radius,
                        start: (s[1] - c[1]).atan2(s[0] - c[0]),
                        end: (t[1] - c[1]).atan2(t[0] - c[0]),
                    };
                    out.push(((*id, arc), None));
                }
            }
            Entity::Circle {
                id,
                center,
                construction: c,
                ..
            } if construction || !c => {
                if let (Some(c), Some(r)) = (pt(center), sol.radii.get(id)) {
                    let circle = Segment::Circle {
                        center: c,
                        radius: *r,
                    };
                    out.push(((*id, circle), None));
                }
            }
            Entity::Ellipse { id, .. } | Entity::Spline { id, .. } | Entity::Conic { id, .. }
                if construction || !e.is_construction() =>
            {
                let Some(shape) = sketch.solved_shape(sol, *id) else {
                    continue;
                };
                let pieces = shape.segments_through(crate::curve::ARC_TOLERANCE, &through(&shape));
                let src = shape.nurbs().map(|nurbs| {
                    Rc::new(Source {
                        name: format!("e{}", id.0),
                        shape: shape.clone(),
                        nurbs,
                    })
                });
                out.extend(pieces.into_iter().map(|(seg, lo, hi)| {
                    let span = src.as_ref().map(|src| Span {
                        src: src.clone(),
                        lo,
                        hi,
                    });
                    ((*id, seg), span)
                }));
            }
            _ => {}
        }
    }
    out
}

/// 補助線でない線を全部(閉じていなくてもよい)。彫刻など、線をなぞる加工に渡す。
pub fn curves_of(sketch: &Sketch, sol: &Solution, plane: Plane) -> Curves {
    Curves {
        plane,
        segments: drawn_segments(sketch, sol)
            .into_iter()
            .map(|(_, s)| s)
            .collect(),
    }
}

/// 補助線でない線分・円弧・円を交点で分け、閉じた領域を探す。
/// 1 つ目の値は押し出しなどの既定の輪郭(重なった形は合わせ、入れ子の形は偶奇で穴にする)、
/// 2 つ目はどの領域にも使われない線(途切れた線など)の名前。
pub fn profile_of(sketch: &Sketch, sol: &Solution, plane: Plane) -> (Profile, Vec<String>) {
    let (segs, spans) = drawn_spans(sketch, sol);
    let a = Arrangement::with_curves(&segs, &spans);
    let filled: Vec<&Region> = a
        .faces
        .iter()
        .filter(|f| f.filled)
        .map(|f| &f.region)
        .collect();
    (
        Profile {
            plane,
            regions: merge_regions(&filled),
        },
        a.unused,
    )
}

/// 平面の上の区間 `segs`(名前は要素の番号)から、既定の輪郭と 1 つずつ選べる領域を作る。
/// 2D スケッチ以外(3D スケッチの平らな輪など)が、2D スケッチと同じ拾い方で輪郭を出すのに使う。
pub fn regions_of_segments(segs: &[(EntityId, Segment)], plane: Plane) -> (Profile, ProfileFaces) {
    let a = Arrangement::with_curves(segs, &vec![None; segs.len()]);
    let filled: Vec<&Region> = a
        .faces
        .iter()
        .filter(|f| f.filled)
        .map(|f| &f.region)
        .collect();
    let profile = Profile {
        plane,
        regions: merge_regions(&filled),
    };
    let faces = ProfileFaces {
        plane,
        faces: named(a.faces),
    };
    (profile, faces)
}

/// 線 `segs` で仕切られた一番小さな領域のうち、中の点が `target` のどれかに入る物を合わせた形の縁。
/// 重なった形の内側の線を除き、残る所は元の線分・円弧のまま(交点で分けて)返す。文字の輪のように、
/// 重なる輪をどう塗るかが別に決まっている時に使う。
pub fn outline_within(segs: &[(EntityId, Segment)], target: &[Region]) -> Vec<Segment> {
    let a = Arrangement::with_curves(segs, &vec![None; segs.len()]);
    let kept: Vec<&Region> = a
        .faces
        .iter()
        .map(|f| &f.region)
        .filter(|r| interior_point(r).is_some_and(|p| target.iter().any(|t| region_contains(t, p))))
        .collect();
    merge_regions(&kept)
        .into_iter()
        .flat_map(|r| std::iter::once(r.outer).chain(r.holes))
        .flat_map(|l| l.edges)
        .map(|e| e.segment)
        .collect()
}

/// 選べる領域にする。同じ線に囲まれた領域どうしは、名前に側の印を付けて見分ける
/// ([`kmb_interchange::region_name`])。
fn named(faces: Vec<Face>) -> Vec<ProfileFace> {
    let plain: Vec<(&str, &Region)> = faces.iter().map(|f| (f.key.as_str(), &f.region)).collect();
    let names = kmb_interchange::region_name::names_with_sides(&plain);
    faces
        .into_iter()
        .zip(names)
        .map(|(f, key)| ProfileFace {
            key,
            region: f.region,
        })
        .collect()
}

/// 線で囲まれた一番小さな領域の全部(押し出しで 1 つずつ選べる)。写した線(面の縁など)は、描いた線に
/// 触れる物では描いた線の囲む領域を割らない([`keep_drawn_whole`])。
pub fn faces_of(sketch: &Sketch, sol: &Solution, plane: Plane) -> ProfileFaces {
    let (segs, spans) = drawn_spans(sketch, sol);
    let a = Arrangement::with_curves(&segs, &spans);
    ProfileFaces {
        plane,
        faces: named(keep_drawn_whole(sketch, &segs, &spans, a.faces)),
    }
}

/// 写した線(投影)のうち、描いた線に触れる物(つながった写した線のまとまりごとに見る)は、描いた線が
/// 囲む領域を割らない。面に置いたスケッチは面の縁を押し出せる輪郭として写すので、縁をまたいで描いた形が
/// 縁で分かれ、描いた形の一部しか選べなくなるのを防ぐ。描いた線の囲みの外では写した線も領域を作る
/// (面の残りや、縁から縁へ引いた線で分けた面を選べる)。描いた線に触れない写した線(描いた四角の中の
/// 穴の縁など)は、描いた線と同じに領域を割る。
fn keep_drawn_whole(
    sketch: &Sketch,
    segs: &[(EntityId, Segment)],
    spans: &[Option<Span>],
    all: Vec<Face>,
) -> Vec<Face> {
    let projected: std::collections::BTreeSet<EntityId> =
        sketch.projections.iter().map(|p| p.entity).collect();
    let is_projected = |i: usize| projected.contains(&segs[i].0);
    let touch = |i: usize, j: usize| {
        let (s, t) = (&segs[i].1, &segs[j].1);
        crossings(s, t)
            .into_iter()
            .any(|p| param_on(s, p).is_some() && param_on(t, p).is_some())
    };
    let n = segs.len();
    let (mine, drawn): (Vec<usize>, Vec<usize>) = (0..n).partition(|&i| is_projected(i));
    if mine.is_empty() || drawn.is_empty() {
        return all;
    }
    // 写した線を、触れ合う物どうしのまとまりにする
    let mut group: Vec<usize> = (0..n).collect();
    fn root(g: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while g[r] != r {
            r = g[r];
        }
        g[i] = r;
        r
    }
    for (k, &i) in mine.iter().enumerate() {
        for &j in &mine[k + 1..] {
            if touch(i, j) {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    let roots: Vec<usize> = (0..n).map(|i| root(&mut group, i)).collect();
    let attached: std::collections::BTreeSet<usize> = mine
        .iter()
        .filter(|&&i| drawn.iter().any(|&j| touch(i, j)))
        .map(|&i| roots[i])
        .collect();
    if attached.is_empty() {
        return all;
    }
    let keep: Vec<usize> = (0..n)
        .filter(|&i| !is_projected(i) || !attached.contains(&roots[i]))
        .collect();
    let ks: Vec<(EntityId, Segment)> = keep.iter().map(|&i| segs[i].clone()).collect();
    let kp: Vec<Option<Span>> = keep.iter().map(|&i| spans[i].clone()).collect();
    let mut out = Arrangement::with_curves(&ks, &kp).faces;
    let whole = out.len();
    // 描いた線(と触れない写した線)の囲みの外の領域は、写した線を含めて分けた物を使う
    for f in all {
        let inside = interior_point(&f.region)
            .is_some_and(|p| out[..whole].iter().any(|g| region_contains(&g.region, p)));
        if !inside {
            out.push(f);
        }
    }
    out.sort_by_key(|f| {
        f.region
            .outer
            .edges
            .iter()
            .map(|e| natural_key(&e.name))
            .min()
    });
    out
}

/// 領域の内側の点。高さを変えた横の線で領域を切り、いちばん長く中を通る区間の真ん中を使う(縁から
/// 離れた点なので、折れ線の粗さで内外を取り違えない)。
pub fn interior_point(r: &Region) -> Option<P2> {
    let loops: Vec<Vec<P2>> = std::iter::once(&r.outer)
        .chain(&r.holes)
        .map(|l| l.polyline())
        .collect();
    let ys = loops[0].iter().map(|p| p[1]);
    let lo = ys.clone().fold(f64::MAX, f64::min);
    let hi = ys.fold(f64::MIN, f64::max);
    if hi.partial_cmp(&lo) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    for frac in [0.5137, 0.3119, 0.7243, 0.1733, 0.8597] {
        let y = lo + (hi - lo) * frac;
        let mut xs: Vec<f64> = Vec::new();
        for l in &loops {
            for k in 0..l.len() {
                let (p, q) = (l[k], l[(k + 1) % l.len()]);
                if (p[1] <= y) != (q[1] <= y) {
                    xs.push(p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        let best = xs
            .as_chunks::<2>()
            .0
            .iter()
            .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
        if let Some(w) = best
            && w[1] - w[0] > 1e-9
        {
            return Some([(w[0] + w[1]) / 2.0, y]);
        }
    }
    None
}

/// 点 `p` が領域の中(外周の中で、穴の外)か。
fn region_contains(r: &Region, p: P2) -> bool {
    point_in_polygon(p, &r.outer.polyline())
        && !r.holes.iter().any(|h| point_in_polygon(p, &h.polyline()))
}

/// 閉じていない輪郭の端(どの線ともつながらない線の端)の位置。補助線は数えない。押し出せない理由を図の上の印で見せるのに使う。
pub fn open_ends_of(sketch: &Sketch, sol: &Solution) -> Vec<[f64; 2]> {
    let (segs, spans) = drawn_spans(sketch, sol);
    Arrangement::with_curves(&segs, &spans).open_ends
}

/// 点を同じとみなす距離(mm)。
const EPS: f64 = 1e-6;
/// 線の端と交点を 1 つの頂点にまとめる距離(mm)。
const JOIN: f64 = EPS * 10.0;
const TAU: f64 = std::f64::consts::TAU;

/// 交点で分けた区間 1 つ。`from`・`to` は頂点の番号(切れ目のない円は `None`)。
struct Piece {
    name: String,
    /// 名前の並び(スケッチの順、区間の順)
    segment: Segment,
    /// 同じ区間を描いた要素の名前。輪郭に使われた重複を未使用とは数えない。
    sources: Vec<String>,
    ends: Option<(usize, usize)>,
    alive: bool,
    /// 楕円・スプライン・円錐曲線を近づけた区間なら、その元の曲線
    curve: Option<Span>,
}

struct Face {
    key: String,
    region: Region,
    filled: bool,
}

/// 線を交点で分けた図(頂点・区間・領域)。
struct Arrangement {
    faces: Vec<Face>,
    unused: Vec<String>,
    /// どの線ともつながらない端(押し出せない理由の目印)
    open_ends: Vec<P2>,
}

/// 円の中心・半径と、円弧なら範囲(始まりの角度・中心角)。
type CircleOf = (P2, f64, Option<(f64, f64)>);

/// 円(中心・半径)と、円弧なら範囲(始まりの角度・中心角)。
fn circle_of(s: &Segment) -> Option<CircleOf> {
    match s {
        Segment::Line { .. } => None,
        Segment::Arc {
            center,
            radius,
            start,
            end,
        } => Some((*center, *radius, Some((*start, arc_sweep(*start, *end))))),
        Segment::Circle { center, radius } => Some((*center, *radius, None)),
    }
}

/// 区間の上の点 `p` の位置(線分は 0〜1、円弧は始まりからの角度、円は 0〜2π の角度)。
/// 区間の上になければ `None`。
fn param_on(s: &Segment, p: P2) -> Option<f64> {
    match s {
        Segment::Line { a, b } => {
            let d = sub(*b, *a);
            let len2 = d[0] * d[0] + d[1] * d[1];
            if len2 < EPS * EPS {
                return None;
            }
            let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2;
            let len = len2.sqrt();
            let off = cross(d, sub(p, *a)).abs() / len;
            (off < EPS && t > -EPS / len && t < 1.0 + EPS / len).then(|| t.clamp(0.0, 1.0))
        }
        _ => {
            let (c, r, range) = circle_of(s)?;
            if (dist(p, c) - r).abs() > EPS {
                return None;
            }
            let ang = (p[1] - c[1]).atan2(p[0] - c[0]);
            match range {
                None => Some(ang.rem_euclid(TAU)),
                Some((start, sweep)) => {
                    let mut o = (ang - start).rem_euclid(TAU);
                    let tol = EPS / r.max(EPS);
                    if o > TAU - tol {
                        o = 0.0;
                    }
                    (o < sweep + tol).then(|| o.min(sweep))
                }
            }
        }
    }
}

/// 2 つの区間の交点の候補(区間の上にあるかは後で確かめる)。
fn crossings(s: &Segment, t: &Segment) -> Vec<P2> {
    let mut out = Vec::new();
    // 端点が相手の上にある(T 字のつながり、重なった線)
    for e in [s, t] {
        if !matches!(e, Segment::Circle { .. }) {
            out.push(e.start_point());
            out.push(e.end_point());
        }
    }
    match (circle_of(s), circle_of(t)) {
        (None, None) => {
            let (Segment::Line { a: a1, b: b1 }, Segment::Line { a: a2, b: b2 }) = (s, t) else {
                return out;
            };
            let (d1, d2) = (sub(*b1, *a1), sub(*b2, *a2));
            let den = cross(d1, d2);
            if den.abs() > 1e-12 {
                let u = cross(sub(*a2, *a1), d2) / den;
                out.push([a1[0] + d1[0] * u, a1[1] + d1[1] * u]);
            }
        }
        (Some((c, r, _)), None) | (None, Some((c, r, _))) => {
            let Segment::Line { a, b } = (if circle_of(s).is_none() { s } else { t }) else {
                return out;
            };
            let d = sub(*b, *a);
            let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if len < EPS {
                return out;
            }
            let u = [d[0] / len, d[1] / len];
            let k = (c[0] - a[0]) * u[0] + (c[1] - a[1]) * u[1];
            let foot = [a[0] + u[0] * k, a[1] + u[1] * k];
            let h = dist(foot, c);
            if (h - r).abs() < EPS && h > EPS {
                // 接する所は 1 点にする。丸めの分だけ食い込むと、2 つの交点の間に細い切れ端ができる
                let k = (1.0 + r / h) / 2.0;
                out.push([c[0] + (foot[0] - c[0]) * k, c[1] + (foot[1] - c[1]) * k]);
            } else if h <= r + EPS {
                let w = (r * r - h * h).max(0.0).sqrt();
                out.push([foot[0] + u[0] * w, foot[1] + u[1] * w]);
                out.push([foot[0] - u[0] * w, foot[1] - u[1] * w]);
            }
        }
        (Some((c1, r1, _)), Some((c2, r2, _))) => {
            let d = dist(c1, c2);
            if d > EPS && d <= r1 + r2 + EPS && d >= (r1 - r2).abs() - EPS {
                let u = [(c2[0] - c1[0]) / d, (c2[1] - c1[1]) / d];
                // 外と中のどちらから接する所も 1 点にする(2 つの円の上の点の真ん中)
                let touch = [(r1, d - r2), (r1, d + r2), (-r1, d - r2)]
                    .into_iter()
                    .find(|(p, q)| (p - q).abs() < EPS);
                if let Some((p, q)) = touch {
                    let k = (p + q) / 2.0;
                    out.push([c1[0] + u[0] * k, c1[1] + u[1] * k]);
                    return out;
                }
                let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
                let h = (r1 * r1 - a * a).max(0.0).sqrt();
                let m = [c1[0] + u[0] * a, c1[1] + u[1] * a];
                out.push([m[0] - u[1] * h, m[1] + u[0] * h]);
                out.push([m[0] + u[1] * h, m[1] - u[0] * h]);
            }
        }
    }
    out
}

/// 区間の位置 `a`〜`b` の部分。
fn part(s: &Segment, a: f64, b: f64) -> Segment {
    match s {
        Segment::Line { a: p, b: q } => {
            let at = |t: f64| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
            Segment::Line { a: at(a), b: at(b) }
        }
        Segment::Arc {
            center,
            radius,
            start,
            ..
        } => Segment::Arc {
            center: *center,
            radius: *radius,
            start: start + a,
            end: start + b,
        },
        Segment::Circle { center, radius } => Segment::Arc {
            center: *center,
            radius: *radius,
            start: a,
            end: b,
        },
    }
}

/// 区間の真ん中の点。
fn middle(s: &Segment) -> P2 {
    match circle_of(s) {
        Some((_, _, Some((_, sweep)))) => part(s, sweep / 2.0, sweep).start_point(),
        Some((_, _, None)) => part(s, TAU / 2.0, TAU).start_point(),
        None => {
            let (a, b) = (s.start_point(), s.end_point());
            [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
        }
    }
}

/// 区間の長さ(mm)。
fn segment_length(s: &Segment) -> f64 {
    match s {
        Segment::Line { a, b } => dist(*a, *b),
        Segment::Arc {
            radius, start, end, ..
        } => radius * arc_sweep(*start, *end),
        Segment::Circle { radius, .. } => TAU * radius,
    }
}

/// 向きを除いて、位置と範囲が同じ区間か。同じ端の反対側の弧は別に扱う。
fn same_segment(a: &Segment, b: &Segment) -> bool {
    let close = |a, b| dist(a, b) < EPS;
    match (a, b) {
        (Segment::Line { a, b }, Segment::Line { a: c, b: d }) => {
            (close(*a, *c) && close(*b, *d)) || (close(*a, *d) && close(*b, *c))
        }
        _ => {
            let (Some((a_center, a_radius, a_range)), Some((b_center, b_radius, b_range))) =
                (circle_of(a), circle_of(b))
            else {
                return false;
            };
            if !close(a_center, b_center) || (a_radius - b_radius).abs() >= EPS {
                return false;
            }
            let a_sweep = a_range.map_or(TAU, |(_, sweep)| sweep);
            let b_sweep = b_range.map_or(TAU, |(_, sweep)| sweep);
            if (a_sweep - b_sweep).abs() * a_radius.max(b_radius) >= EPS {
                return false;
            }
            (a_sweep - TAU).abs() * a_radius < EPS && (b_sweep - TAU).abs() * b_radius < EPS
                || close(a.start_point(), b.start_point()) && close(a.end_point(), b.end_point())
        }
    }
}

/// 2 つの輪が、同じ輪郭を 2 度描いた物か(どこでも [`crate::ARC_TOLERANCE`] より近い)。
fn same_outline(a: &ProfileLoop, b: &ProfileLoop) -> bool {
    let near = |from: &ProfileLoop, to: &ProfileLoop| {
        from.polyline().into_iter().all(|p| {
            to.edges
                .iter()
                .any(|e| e.segment.distance(p) < crate::ARC_TOLERANCE)
        })
    };
    near(a, b) && near(b, a)
}

/// 端どうしが `tol` より近くでつながって閉じた線の並び(区間の番号と、逆向きにたどるか)。頂点がどれも
/// 2 本の線をつなぐ物だけを輪にする(枝分かれは見ない)。円は 1 本で 1 つの輪。
fn closed_loops(segs: &[(EntityId, Segment)], tol: f64) -> Vec<Vec<(usize, bool)>> {
    let mut out = Vec::new();
    // 端の点(近い点は 1 つ)
    let mut ends: Vec<P2> = Vec::new();
    let mut at = |p: P2| match ends.iter().position(|q| dist(*q, p) < tol) {
        Some(k) => k,
        None => {
            ends.push(p);
            ends.len() - 1
        }
    };
    let mut edges: Vec<(usize, usize, usize)> = Vec::new();
    for (i, (_, s)) in segs.iter().enumerate() {
        if matches!(s, Segment::Circle { .. }) {
            out.push(vec![(i, false)]);
        } else {
            edges.push((i, at(s.start_point()), at(s.end_point())));
        }
    }
    let mut meet: Vec<Vec<usize>> = vec![Vec::new(); ends.len()];
    for (k, &(_, a, b)) in edges.iter().enumerate() {
        meet[a].push(k);
        meet[b].push(k);
    }
    let mut used = vec![false; edges.len()];
    for start in 0..edges.len() {
        let v0 = edges[start].1;
        let (mut e, mut v) = (start, v0);
        let mut path = Vec::new();
        let closed = loop {
            if used[e] {
                break false;
            }
            used[e] = true;
            let (i, a, b) = edges[e];
            path.push((i, a != v));
            let next = if a == v { b } else { a };
            if meet[next].len() != 2 {
                break false;
            }
            if next == v0 {
                break true;
            }
            let Some(&k) = meet[next].iter().find(|&&k| k != e) else {
                break false;
            };
            (e, v) = (k, next);
        };
        if closed {
            out.push(path);
        }
    }
    out
}

/// たどる向きの折れ線(終わりの点は入れない)。
fn walked(s: &Segment, back: bool) -> Vec<P2> {
    let mut line = s.polyline(64);
    if back {
        line.push(s.end_point());
        line.reverse();
        line.pop();
    }
    line
}

/// 同じ輪郭を 2 度描いた閉じた輪([`same_outline`])の、落とす方の区間。名前が自然順で先の輪を残す。ほかの線が
/// つながる輪は落とさない(両方につながっていれば、どちらも残す)。
fn drawn_again(segs: &[(EntityId, Segment)], names: &[String]) -> Vec<bool> {
    let mut drop = vec![false; segs.len()];
    struct Loop {
        members: Vec<usize>,
        outline: ProfileLoop,
        low: P2,
        high: P2,
        dropped: bool,
    }
    let mut loops: Vec<Loop> = closed_loops(segs, EPS)
        .into_iter()
        .map(|path| {
            let edges: Vec<ProfileEdge> = path
                .iter()
                .map(|&(i, reversed)| ProfileEdge {
                    curve: None,
                    name: String::new(),
                    segment: segs[i].1.clone(),
                    reversed,
                })
                .collect();
            let outline = ProfileLoop { edges };
            let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in outline.polyline() {
                for k in 0..2 {
                    low[k] = low[k].min(p[k]);
                    high[k] = high[k].max(p[k]);
                }
            }
            let mut members: Vec<usize> = path.into_iter().map(|(i, _)| i).collect();
            members.sort_unstable();
            Loop {
                members,
                outline,
                low,
                high,
                dropped: false,
            }
        })
        .collect();
    loops.sort_by_cached_key(|l| l.members.iter().map(|&i| natural_key(&names[i])).min());
    // 箱の隅が離れていれば、同じ輪郭ではない(折れ線の粗さの分だけ広く見る)
    let near_box = |a: &Loop, b: &Loop| {
        let size = dist(a.low, a.high);
        let tol = crate::ARC_TOLERANCE * 2.0 + size * 1e-2;
        dist(a.low, b.low) < tol && dist(a.high, b.high) < tol
    };
    // `l` に、`l` と `other` のほかの線の端が乗っているか
    let joined = |l: &Loop, other: &Loop| {
        segs.iter().enumerate().any(|(i, (_, s))| {
            !matches!(s, Segment::Circle { .. })
                && l.members.binary_search(&i).is_err()
                && other.members.binary_search(&i).is_err()
                && [s.start_point(), s.end_point()]
                    .into_iter()
                    .any(|p| l.outline.edges.iter().any(|e| e.segment.distance(p) < JOIN))
        })
    };
    for i in 0..loops.len() {
        for j in i + 1..loops.len() {
            if loops[i].dropped {
                break;
            }
            if loops[j].dropped
                || !near_box(&loops[i], &loops[j])
                || !same_outline(&loops[i].outline, &loops[j].outline)
            {
                continue;
            }
            let gone = if !joined(&loops[j], &loops[i]) {
                j
            } else if !joined(&loops[i], &loops[j]) {
                i
            } else {
                continue;
            };
            loops[gone].dropped = true;
            for &m in &loops[gone].members {
                drop[m] = true;
            }
        }
    }
    drop
}

/// 円弧 `s` の両端を `a`・`b` にした円弧。中心をいちばん近い所へ動かす。端どうしが近い大きな円弧の
/// ように、端の動きより大きく形が変わる時は、中心と半径を変えずに範囲だけを合わせる。
fn with_ends(s: &Segment, a: P2, b: P2) -> Segment {
    let Some((c, r, Some((_, sweep)))) = circle_of(s) else {
        return match s {
            Segment::Line { .. } => Segment::Line { a, b },
            _ => s.clone(),
        };
    };
    let moved = dist(s.start_point(), a).max(dist(s.end_point(), b));
    let around = |center: P2, radius: f64| {
        let angle = |p: P2| (p[1] - center[1]).atan2(p[0] - center[0]);
        let start = angle(a);
        let turn = (angle(b) - start).rem_euclid(TAU);
        // 元の中心角にいちばん近い回り方
        let turn = if turn - sweep > std::f64::consts::PI {
            turn - TAU
        } else if sweep - turn > std::f64::consts::PI {
            turn + TAU
        } else {
            turn
        };
        Segment::Arc {
            center,
            radius,
            start,
            end: start + turn,
        }
    };
    let chord = sub(b, a);
    let len2 = chord[0] * chord[0] + chord[1] * chord[1];
    if len2 > 0.0 {
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let k = ((c[0] - m[0]) * chord[0] + (c[1] - m[1]) * chord[1]) / len2;
        let center = [c[0] - chord[0] * k, c[1] - chord[1] * k];
        let fitted = around(center, dist(center, a));
        if dist(middle(&fitted), middle(s)) <= 4.0 * moved && arc_length_ok(&fitted) {
            return fitted;
        }
    }
    around(c, r)
}

/// 円弧の中心角が 0 より大きく 1 周までか。
fn arc_length_ok(s: &Segment) -> bool {
    matches!(s, Segment::Arc { start, end, .. } if end > start && end - start <= TAU)
}

/// 円弧 `s` と `t` が重なる長さ(`t` の円の上で測る)。
fn shared_length(s: &Segment, t: &Segment) -> f64 {
    let (Some((_, _, sr)), Some((_, r, tr))) = (circle_of(s), circle_of(t)) else {
        return 0.0;
    };
    let ((sa, sw), (ta, tw)) = (sr.unwrap_or((0.0, TAU)), tr.unwrap_or((0.0, TAU)));
    if sw >= TAU || tw >= TAU {
        return r * sw.min(tw);
    }
    // `s` の始まりを `t` の始まりから測り、1 周ずらした範囲とも重ねる
    let o = (sa - ta).rem_euclid(TAU);
    let part = |lo: f64| (tw.min(lo + sw) - lo.max(0.0)).max(0.0);
    r * (part(o) + part(o - TAU))
}

/// 円弧 `s` を、ほぼ重なる長い方の `t` に乗せるか。円がどこでも近似の許容差より近くて一部が重なるか、
/// 同じ側へ曲がる `s` の全体が `t` から近似の許容差より離れない時。
fn lies_on(s: &Segment, t: &Segment) -> bool {
    let (Some((c, r, range)), Some((d, q, _))) = (circle_of(s), circle_of(t)) else {
        return false;
    };
    let tol = crate::ARC_TOLERANCE;
    if dist(c, d) + (r - q).abs() < tol {
        return shared_length(s, t) > tol;
    }
    let Some((start, sweep)) = range else {
        return false;
    };
    // 中心から中心への向きと、その反対で、円の隔たりがいちばん大きくなる
    let toward = (d[1] - c[1]).atan2(d[0] - c[0]);
    let mid = middle(s);
    dist(mid, d) > EPS
        && (mid[0] - c[0]) * (mid[0] - d[0]) + (mid[1] - c[1]) * (mid[1] - d[1]) > 0.0
        && [0.0, sweep / 2.0, sweep]
            .into_iter()
            .chain([toward, toward + TAU / 2.0].map(|a| (a - start).rem_euclid(TAU)))
            .filter(|&o| o <= sweep)
            .all(|o| t.distance(part(s, o, sweep.max(o)).start_point()) < tol)
}

/// ほぼ重なる円と円弧を、長い方の円に乗せる。端の点が動くので、そこにつながる線の端も動かす。乗せた後は
/// ちょうど重なる区間になり、間に細い切れ端や薄い壁ができない。曲線を近づけた円弧(`spans`)は動かさない
/// (短い円弧が、曲線の触れるだけの円に乗ってしまう)。
fn seat_arcs(segs: &mut [(EntityId, Segment)], spans: &[Option<Span>], names: &[String]) {
    let mut order: Vec<usize> = (0..segs.len())
        .filter(|&i| spans[i].is_none() && circle_of(&segs[i].1).is_some())
        .collect();
    order.sort_by(|&a, &b| {
        let len = |i: usize| segment_length(&segs[i].1);
        len(b)
            .total_cmp(&len(a))
            .then_with(|| natural_key(&names[a]).cmp(&natural_key(&names[b])))
    });
    let mut seats: Vec<usize> = Vec::new();
    // 乗せた円弧の端(乗せた先の番号と位置)。ほかの円弧の端が近ければ同じ点にし、間に短い切れ端を残さない
    let mut posts: Vec<(usize, P2)> = Vec::new();
    for i in order {
        let s = segs[i].1.clone();
        let Some(&seat) = seats.iter().find(|&&t| lies_on(&s, &segs[t].1)) else {
            seats.push(i);
            continue;
        };
        let t = segs[seat].1.clone();
        let Some((center, radius, _)) = circle_of(&t) else {
            continue;
        };
        if matches!(s, Segment::Circle { .. }) {
            segs[i].1 = t;
            continue;
        }
        if !matches!(t, Segment::Circle { .. }) {
            posts.extend([(seat, t.start_point()), (seat, t.end_point())]);
        }
        let near = posts.clone();
        // `t` の円の上のいちばん近い点。`t` に乗せた円弧や `t` の端が近ければその端
        let onto = |p: P2| {
            let post = near.iter().filter(|(k, _)| *k == seat).map(|(_, e)| *e);
            let post = post.min_by(|a, b| dist(*a, p).total_cmp(&dist(*b, p)));
            if let Some(e) = post.filter(|e| dist(*e, p) < crate::ARC_TOLERANCE) {
                return e;
            }
            let far = dist(p, center);
            let k = radius / far;
            [
                center[0] + (p[0] - center[0]) * k,
                center[1] + (p[1] - center[1]) * k,
            ]
        };
        let (a, b) = (s.start_point(), s.end_point());
        let (na, nb) = (onto(a), onto(b));
        posts.extend([(seat, na), (seat, nb)]);
        if dist(a, na).max(dist(b, nb)) < 1e-9 && dist(middle(&s), onto(middle(&s))) < 1e-9 {
            continue;
        }
        let angle = |p: P2| (p[1] - center[1]).atan2(p[0] - center[0]);
        let sweep = segment_length(&s) / circle_of(&s).map_or(1.0, |(_, r, _)| r);
        let turn = (angle(nb) - angle(na)).rem_euclid(TAU);
        let turn = if sweep - turn > TAU / 2.0 {
            turn + TAU
        } else {
            turn
        };
        if turn <= 0.0 || (turn - sweep).abs() > TAU / 4.0 {
            seats.push(i);
            continue;
        }
        segs[i].1 = Segment::Arc {
            center,
            radius,
            start: angle(na),
            end: angle(na) + turn,
        };
        for (k, (_, other)) in segs.iter_mut().enumerate() {
            if k == i || k == seat || matches!(other, Segment::Circle { .. }) {
                continue;
            }
            let carried = |p: P2| {
                if dist(p, a) < JOIN {
                    na
                } else if dist(p, b) < JOIN {
                    nb
                } else if s.distance(p) < JOIN {
                    onto(p)
                } else {
                    p
                }
            };
            let (p, q) = (other.start_point(), other.end_point());
            let (np, nq) = (carried(p), carried(q));
            if np != p || nq != q {
                *other = with_ends(other, np, nq);
            }
        }
    }
}

/// 同じ 2 つの頂点をつなぎ、頂点をまとめる距離より離れない区間か。頂点が 1 つにまとまるので、間に
/// 領域は作れない。別の区間として残すと同じ向きの半辺が 2 本になり、輪郭をたどる順が決まらない。
fn same_piece(a: &Piece, b: &Piece) -> bool {
    let turned = |(p, q)| (q, p);
    match (a.ends, b.ends) {
        (Some(e), Some(f)) if e == f || e == turned(f) => {
            dist(middle(&a.segment), middle(&b.segment)) < JOIN
        }
        (None, None) => match (circle_of(&a.segment), circle_of(&b.segment)) {
            (Some((c, r, _)), Some((d, q, _))) => dist(c, d) + (r - q).abs() < JOIN,
            _ => false,
        },
        _ => false,
    }
}

/// 半辺の出ていく向き(角度、0〜2π)と、曲がり具合(左へ曲がるほど大きい)。
fn leaving(s: &Segment, forward: bool) -> (f64, f64) {
    let (ang, curv) = match (s, forward) {
        (Segment::Line { a, b }, true) => ((b[1] - a[1]).atan2(b[0] - a[0]), 0.0),
        (Segment::Line { a, b }, false) => ((a[1] - b[1]).atan2(a[0] - b[0]), 0.0),
        (Segment::Arc { radius, start, .. }, true) => {
            (start + std::f64::consts::FRAC_PI_2, 1.0 / radius)
        }
        (Segment::Arc { radius, end, .. }, false) => {
            (end - std::f64::consts::FRAC_PI_2, -1.0 / radius)
        }
        (Segment::Circle { .. }, _) => (0.0, 0.0),
    };
    let mut a = ang.rem_euclid(TAU);
    if a > TAU - 1e-9 {
        a = 0.0;
    }
    (a, curv)
}

/// 頂点に来る区間(向きの順。元の線の番号の並び)が、交わらずに触れるだけか。同じ線の 2 つの区間を 1 本と
/// 見て、残りが 2 つならそれも 1 本と見る。組が決まらなければ `false`。
fn meets_without_crossing(around: &[&[usize]]) -> bool {
    let n = around.len();
    let mut strand: Vec<Option<usize>> = vec![None; n];
    let mut rest = Vec::new();
    for i in 0..n {
        let mates: Vec<usize> = (0..n)
            .filter(|&j| j != i && around[i].iter().any(|s| around[j].contains(s)))
            .collect();
        match mates[..] {
            [] => rest.push(i),
            [j] => strand[i] = Some(i.min(j)),
            _ => return false,
        }
    }
    match rest[..] {
        [] => {}
        [i, j] => (strand[i], strand[j]) = (Some(i), Some(i)),
        _ => return false,
    }
    // 1 周する間に、開いた物から順に閉じれば交わらない
    let mut open = Vec::new();
    for s in strand {
        if open.last() == Some(&s) {
            open.pop();
        } else {
            open.push(s);
        }
    }
    open.is_empty()
}

/// 描いた閉じた輪(端どうしでつながって閉じた線の並びと円)と、成分の外まわりの入れ子。重なって交わる
/// 輪(重なる 2 つの座金の形など)は線がつながって 1 つの成分になり、成分の入れ子では内側の円の島まで
/// 塗ってしまうので、領域の中の点を囲む輪の入れ子のいちばん深い段数で塗るかを決める(奇数の段を塗る)。
struct Nesting {
    /// 描いた輪(折れ線・面積の大きさ・属する成分)
    drawn: Vec<(Vec<P2>, f64, usize)>,
    /// `drawn` と同じ順の、輪の区間と、逆向きにたどるか
    edges: Vec<Vec<(Segment, bool)>>,
    /// 描いた区間ごとの、属する成分と、描いた輪の一部か
    parts: Vec<(Option<usize>, bool)>,
    /// 成分の外まわり(成分の番号・折れ線)
    outers: Vec<(usize, Vec<P2>)>,
}

impl Nesting {
    fn new(
        segs: &[(EntityId, Segment)],
        names: &[String],
        pieces: &[Piece],
        mut comp: impl FnMut(&Piece, usize) -> usize,
    ) -> Nesting {
        // 区間 i の属する成分(生きている区間のどれか)
        let comp_of_seg: Vec<Option<usize>> = names
            .iter()
            .map(|name| {
                let prefix = format!("{name}.");
                pieces.iter().enumerate().find_map(|(k, p)| {
                    (p.alive
                        && p.sources
                            .iter()
                            .any(|s| s == name || s.starts_with(&prefix)))
                    .then(|| comp(p, k))
                })
            })
            .collect();
        let mut drawn = Vec::new();
        let mut loops: Vec<Vec<(Segment, bool)>> = Vec::new();
        let mut looped = vec![false; segs.len()];
        for path in closed_loops(segs, JOIN) {
            let Some(c) = comp_of_seg[path[0].0] else {
                continue;
            };
            let pts: Vec<P2> = path
                .iter()
                .flat_map(|&(i, back)| walked(&segs[i].1, back))
                .collect();
            if pts.len() < 3 || path.iter().any(|&(i, _)| comp_of_seg[i] != Some(c)) {
                continue;
            }
            for &(i, _) in &path {
                looped[i] = true;
            }
            drawn.push((pts.clone(), polygon_area(&pts).abs(), c));
            loops.push(
                path.into_iter()
                    .map(|(i, back)| (segs[i].1.clone(), back))
                    .collect(),
            );
        }
        Nesting {
            drawn,
            edges: loops,
            parts: comp_of_seg.into_iter().zip(looped).collect(),
            outers: Vec::new(),
        }
    }

    /// 成分 `comp` の、触れ合う輪に囲まれた点 `p` が、どの輪の中でもないか(穴どうしが触れて囲んだ所)。
    /// `between` は、輪の内と外を線をまたぐたびに入れ替えて数えた時に外になるか(数えられなければ
    /// `None`)。輪が角の点で触れて 1 本ずつたどれない時に使う。`cut` はほかの線で分けられた区間か。
    fn between_loops(
        &self,
        p: P2,
        comp: usize,
        between: Option<bool>,
        cut: impl Fn(usize) -> bool,
    ) -> bool {
        if between == Some(false)
            || self
                .drawn
                .iter()
                .zip(&self.edges)
                .any(|((_, _, c), l)| *c == comp && winding(p, l) != 0)
        {
            return false;
        }
        let mut loose = (0..self.parts.len())
            .filter(|&i| self.parts[i].0 == Some(comp) && !self.parts[i].1)
            .peekable();
        loose.peek().is_none() || between == Some(true) && !loose.any(cut)
    }

    fn with_outers(mut self, outers: Vec<(usize, Vec<P2>)>) -> Nesting {
        self.outers = outers;
        self
    }

    /// 点 `p`(成分 `comp` の領域の中)を塗るか。描いた輪が交わって重ならなければ、成分の入れ子と
    /// 同じ答えなので `None`(成分の入れ子の数え方を使う)。
    fn filled(&self, p: P2, comp: usize) -> Option<bool> {
        let around: Vec<&(Vec<P2>, f64, usize)> = self
            .drawn
            .iter()
            .filter(|(l, _, _)| point_in_polygon(p, l))
            .collect();
        // 描いた輪が交わる(どちらも相手を囲まない)組が無ければ、成分の入れ子の数え方を使う
        let crossing = around.iter().enumerate().any(|(k, a)| {
            around[k + 1..]
                .iter()
                .any(|b| !inside(&a.0, &b.0, b.1) && !inside(&b.0, &a.0, a.1))
        });
        if !crossing {
            return None;
        }
        let mut loops: Vec<(&[P2], f64)> = around.iter().map(|(l, a, _)| (&l[..], *a)).collect();
        // 自分の成分の描いた輪が点を囲まなければ、成分の外まわりを自分の囲みとして数える
        let own = around.iter().any(|(_, _, c)| *c == comp);
        for (c, l) in &self.outers {
            if (*c != comp || !own) && point_in_polygon(p, l) {
                loops.push((l, polygon_area(l).abs()));
            }
        }
        // 大きい順に並べ、囲む輪の入れ子のいちばん深い段数(大きい輪が小さい輪を囲む時だけ段が増える)
        loops.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut depth = vec![1usize; loops.len()];
        for j in 0..loops.len() {
            for k in 0..j {
                if loops[k].1 > loops[j].1 * (1.0 + 1e-9) + 1e-9
                    && inside(loops[j].0, loops[k].0, loops[k].1)
                {
                    depth[j] = depth[j].max(depth[k] + 1);
                }
            }
        }
        Some(depth.into_iter().max().unwrap_or(1) % 2 == 1)
    }
}

/// 区間の輪 `l`(逆向きにたどるかの印つき)が点 `p` のまわりを回る数(0 なら外)。自分と交わる輪の
/// 真ん中も中と数える。円弧は折れ線で近づけず、弦と、弦と弧の間に分けて数える(ほぼ重なる 2 つの円の
/// 間のような細い所でも、内と外を取り違えない)。
pub fn winding(p: P2, l: &[(Segment, bool)]) -> i32 {
    l.iter()
        .map(|(s, back)| {
            let (a, b) = (s.start_point(), s.end_point());
            let right = cross(sub(b, a), sub(p, a)) < 0.0;
            let chord = match (a[1] <= p[1], b[1] <= p[1]) {
                (true, false) if !right => 1,
                (false, true) if right => -1,
                _ => 0,
            };
            let turn = match circle_of(s) {
                Some((c, r, None)) => i32::from(dist(p, c) < r),
                Some((c, r, Some(_))) => chord + i32::from(right && dist(p, c) < r),
                None => chord,
            };
            if *back { -turn } else { turn }
        })
        .sum()
}

/// 輪 `inner` が輪 `outer`(面積 `outer_area`)の中にあるか(縁の上の点は中とみなす)。
fn inside(inner: &[P2], outer: &[P2], outer_area: f64) -> bool {
    let tol = EPS * 100.0 + outer_area.sqrt() * 1e-3;
    inner.iter().all(|&q| {
        point_in_polygon(q, outer)
            || (0..outer.len()).any(|k| {
                let (a, b) = (outer[k], outer[(k + 1) % outer.len()]);
                Segment::Line { a, b }.distance(q) < tol
            })
    })
}

impl Arrangement {
    #[cfg(test)]
    fn new(segs: &[(EntityId, Segment)]) -> Arrangement {
        Arrangement::with_curves(segs, &vec![None; segs.len()])
    }

    /// 区間 `segs` と、区間ごとの元の曲線 `spans`(同じ数)から作る。
    fn with_curves(all: &[(EntityId, Segment)], spans: &[Option<Span>]) -> Arrangement {
        // 区間の名前。1 つの要素が何区間にもなる(自由曲線の近似)なら、`e5.0`、`e5.1` と番号を付ける
        let mut count: HashMap<EntityId, usize> = HashMap::new();
        for (id, _) in all {
            *count.entry(*id).or_default() += 1;
        }
        let mut seen: HashMap<EntityId, usize> = HashMap::new();
        let names: Vec<String> = all
            .iter()
            .map(|(id, _)| {
                if count[id] > 1 {
                    let k = seen.entry(*id).or_default();
                    *k += 1;
                    format!("e{}.{}", id.0, *k - 1)
                } else {
                    format!("e{}", id.0)
                }
            })
            .collect();
        // 2 度描いた輪は 1 つにし、ほぼ重なる円と円弧は同じ円に乗せてから、交点を探す
        let again = drawn_again(all, &names);
        let keep = |i: &usize| !again[*i];
        let mut segs: Vec<(EntityId, Segment)> = (0..all.len())
            .filter(keep)
            .map(|i| all[i].clone())
            .collect();
        let spans: Vec<Option<Span>> = (0..all.len())
            .filter(keep)
            .map(|i| spans[i].clone())
            .collect();
        let names: Vec<String> = (0..all.len())
            .filter(keep)
            .map(|i| names[i].clone())
            .collect();
        seat_arcs(&mut segs, &spans, &names);
        let segs = &segs[..];
        let n = segs.len();
        // 交点と端点を、区間ごとの位置にする
        let mut cuts: Vec<Vec<P2>> = vec![Vec::new(); n];
        for (i, (_, s)) in segs.iter().enumerate() {
            if !matches!(s, Segment::Circle { .. }) {
                cuts[i].push(s.start_point());
                cuts[i].push(s.end_point());
            }
        }
        for i in 0..n {
            for j in i + 1..n {
                for p in crossings(&segs[i].1, &segs[j].1) {
                    if param_on(&segs[i].1, p).is_some() && param_on(&segs[j].1, p).is_some() {
                        cuts[i].push(p);
                        cuts[j].push(p);
                    }
                }
            }
        }
        // 頂点(近い点は 1 つにまとめる)
        let mut verts: Vec<P2> = Vec::new();
        let mut vid = |p: P2| -> usize {
            if let Some(k) = verts.iter().position(|q| dist(*q, p) < JOIN) {
                k
            } else {
                verts.push(p);
                verts.len() - 1
            }
        };
        let mut pieces: Vec<Piece> = Vec::new();
        for (i, (_, s)) in segs.iter().enumerate() {
            let mut at: Vec<(f64, usize)> = cuts[i]
                .iter()
                .filter_map(|p| Some((param_on(s, *p)?, vid(*p))))
                .collect();
            at.sort_by(|a, b| a.0.total_cmp(&b.0));
            at.dedup_by(|b, a| a.1 == b.1);
            let mut parts: Vec<(Segment, usize, usize)> = Vec::new();
            match s {
                Segment::Circle { .. } => {
                    if at.len() > 1 && at[0].1 == at[at.len() - 1].1 {
                        at.pop();
                    }
                    for k in 0..at.len() {
                        let (a, va) = at[k];
                        let (b, vb) = if k + 1 < at.len() {
                            at[k + 1]
                        } else {
                            (at[0].0 + TAU, at[0].1)
                        };
                        parts.push((part(s, a, b), va, vb));
                    }
                }
                _ => {
                    for w in at.windows(2) {
                        parts.push((part(s, w[0].0, w[1].0), w[0].1, w[1].1));
                    }
                }
            }
            let name = names[i].clone();
            if matches!(s, Segment::Circle { .. }) && parts.is_empty() {
                pieces.push(Piece {
                    sources: vec![name.clone()],
                    name,
                    segment: s.clone(),
                    ends: None,
                    alive: true,
                    curve: spans[i].clone(),
                });
            } else if parts.len() == 1 && !matches!(s, Segment::Circle { .. }) {
                // 切れ目のない線分・円弧は、そのままの形と名前にする
                let (_, va, vb) = parts.pop().expect("1 つある");
                pieces.push(Piece {
                    sources: vec![name.clone()],
                    name,
                    segment: s.clone(),
                    ends: Some((va, vb)),
                    alive: true,
                    curve: spans[i].clone(),
                });
            } else {
                for (k, (seg, va, vb)) in parts.into_iter().enumerate() {
                    let name = format!("{name}.{k}");
                    pieces.push(Piece {
                        sources: vec![name.clone()],
                        name,
                        segment: seg,
                        ends: Some((va, vb)),
                        alive: true,
                        curve: spans[i].clone(),
                    });
                }
            }
        }

        // 許容差の近さは推移しないため、代表の名前と形を自然順で先に固定する。
        pieces.sort_by_cached_key(|p| natural_key(&p.name));
        // 同じ位置の区間を半辺として二重に数えない。
        let mut unique: Vec<Piece> = Vec::new();
        for p in pieces {
            match unique
                .iter()
                .position(|q| same_segment(&p.segment, &q.segment) || same_piece(&p, q))
            {
                Some(i) => unique[i].sources.extend(p.sources),
                None => unique.push(p),
            }
        }
        let mut pieces = unique;
        // 重複の端が作った切れ目に別の線が来なければ、区間をつなぎ直す。
        // 本当の交差や分岐は残し、そこから順に番号を付けるので領域の名前も保てる。
        let has_duplicates = pieces.iter().any(|p| p.sources.len() > 1);
        for ((_, original), name) in segs.iter().zip(&names).filter(|_| has_duplicates) {
            let prefix = format!("{name}.");
            let belongs = |p: &Piece| p.name == *name || p.name.starts_with(&prefix);
            let parts: Vec<_> = pieces.iter().filter(|p| belongs(p)).collect();
            if parts.is_empty() || !parts.iter().any(|p| p.sources.len() > 1) {
                continue;
            }
            let length: f64 = parts.iter().map(|p| segment_length(&p.segment)).sum();
            if (length - segment_length(original)).abs() > EPS * parts.len() as f64 {
                continue;
            }
            let mut degree = vec![0usize; verts.len()];
            for p in &pieces {
                if let Some((a, b)) = p.ends {
                    degree[a] += 1;
                    degree[b] += 1;
                }
            }
            let mut groups = Vec::new();
            let mut rest = Vec::new();
            for p in pieces {
                if belongs(&p) {
                    groups.push(p);
                } else {
                    rest.push(p);
                }
            }
            groups.sort_by(|a, b| {
                param_on(original, a.segment.start_point())
                    .unwrap_or(0.0)
                    .total_cmp(&param_on(original, b.segment.start_point()).unwrap_or(0.0))
            });
            loop {
                let n = groups.len();
                let joined = (0..n).find_map(|i| {
                    let j = (i + 1) % n;
                    if i == j || j == 0 && !matches!(original, Segment::Circle { .. }) {
                        return None;
                    }
                    let (Some((a, at)), Some((from, b))) = (groups[i].ends, groups[j].ends) else {
                        return None;
                    };
                    if at != from || degree[at] != 2 {
                        return None;
                    }
                    let start = param_on(original, groups[i].segment.start_point())?;
                    let end = match original {
                        Segment::Line { .. } => param_on(original, groups[j].segment.end_point())?,
                        _ => {
                            start
                                + (segment_length(&groups[i].segment)
                                    + segment_length(&groups[j].segment))
                                    / circle_of(original)?.1
                        }
                    };
                    Some((i, j, part(original, start, end), (a, b)))
                });
                let Some((i, j, segment, ends)) = joined else {
                    break;
                };
                let mut sources = std::mem::take(&mut groups[j].sources);
                groups[i].sources.append(&mut sources);
                groups[i].segment = segment;
                groups[i].ends = Some(ends);
                groups.remove(j);
            }
            groups.sort_by(|a, b| {
                param_on(original, a.segment.start_point())
                    .unwrap_or(0.0)
                    .total_cmp(&param_on(original, b.segment.start_point()).unwrap_or(0.0))
            });
            let whole = groups.len() == 1
                && same_segment(&groups[0].segment, original)
                // 円に戻すと頂点が無くなる。接する別の線がある頂点は円弧の端として残す。
                && (!matches!(original, Segment::Circle { .. })
                    || groups[0].ends.is_none_or(|(a, b)| a == b && degree[a] == 2));
            for (i, p) in groups.iter_mut().enumerate() {
                if whole {
                    p.name = name.clone();
                    p.segment = original.clone();
                    if matches!(original, Segment::Circle { .. }) {
                        p.ends = None;
                    }
                } else {
                    p.name = format!("{name}.{i}");
                }
            }
            rest.extend(groups);
            pieces = rest;
        }

        // 行き止まりの区間(片方の端がどこにもつながらない)を、なくなるまで外す
        let mut degree = vec![0usize; verts.len()];
        for p in &pieces {
            if let Some((a, b)) = p.ends {
                degree[a] += 1;
                degree[b] += 1;
            }
        }
        // 1 本の線しか来ない頂点が、閉じていない輪郭の端(交点で分けた後なので、
        // 別の線の途中に乗った端はつながっているとみなす)
        let open_ends: Vec<P2> = verts
            .iter()
            .zip(&degree)
            .filter(|(_, d)| **d == 1)
            .map(|(p, _)| *p)
            .collect();
        loop {
            let mut changed = false;
            for p in pieces.iter_mut().filter(|p| p.alive) {
                if let Some((a, b)) = p.ends
                    && (degree[a] < 2 || degree[b] < 2)
                {
                    p.alive = false;
                    degree[a] -= 1;
                    degree[b] -= 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // 端がまとめた頂点から離れた区間は、端を頂点に合わせる。離れたままだと、ほとんど重なる
        // 平行な 2 本が同じ頂点に来た時にどちらが左か決まらず、輪郭の区間どうしもつながらない
        for p in pieces.iter_mut().filter(|p| p.alive) {
            if let Some((va, vb)) = p.ends {
                let (a, b) = (verts[va], verts[vb]);
                let off = dist(p.segment.start_point(), a).max(dist(p.segment.end_point(), b));
                if off > EPS / 2.0 {
                    p.segment = with_ends(&p.segment, a, b);
                }
            }
        }

        // 半辺: 区間 k の順向きが 2k、逆向きが 2k+1。頂点ごとに出ていく向きで並べる
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
        for (k, p) in pieces.iter().enumerate().filter(|(_, p)| p.alive) {
            if let Some((a, b)) = p.ends {
                out[a].push(2 * k);
                out[b].push(2 * k + 1);
            }
        }
        let dir = |h: usize| leaving(&pieces[h / 2].segment, h.is_multiple_of(2));
        for list in &mut out {
            list.sort_by(|&x, &y| {
                let (ax, cx) = dir(x);
                let (ay, cy) = dir(y);
                if (ax - ay).abs() > 1e-9 {
                    ax.total_cmp(&ay)
                } else {
                    cx.total_cmp(&cy)
                }
            });
        }
        let head = |h: usize| {
            let (a, b) = pieces[h / 2].ends.expect("つながった区間");
            if h.is_multiple_of(2) { b } else { a }
        };
        // h の次: 着いた頂点で、h を逆にたどる半辺の 1 つ時計回り側(領域を左に見てたどる)
        let next = |h: usize| {
            let v = head(h);
            let list = &out[v];
            let i = list
                .iter()
                .position(|&x| x == h ^ 1)
                .expect("逆の半辺がある");
            list[(i + list.len() - 1) % list.len()]
        };
        let edge = |h: usize| ProfileEdge {
            curve: pieces[h / 2]
                .curve
                .as_ref()
                .map(|c| c.edge_curve(&pieces[h / 2].segment)),
            name: pieces[h / 2].name.clone(),
            segment: pieces[h / 2].segment.clone(),
            reversed: h % 2 == 1,
        };

        // 輪郭をたどる。区間ごとのつながり(成分)も覚える
        let mut comp_of_vert: Vec<usize> = (0..verts.len()).collect();
        fn root(c: &mut [usize], mut v: usize) -> usize {
            while c[v] != v {
                c[v] = c[c[v]];
                v = c[v];
            }
            v
        }
        for p in pieces.iter().filter(|p| p.alive) {
            if let Some((a, b)) = p.ends {
                let (ra, rb) = (root(&mut comp_of_vert, a), root(&mut comp_of_vert, b));
                comp_of_vert[ra] = rb;
            }
        }
        // (輪郭, 成分の番号)
        let mut cycles: Vec<(ProfileLoop, usize)> = Vec::new();
        let mut seen = vec![false; pieces.len() * 2];
        // 半辺の属する輪郭と、輪郭の半辺
        let mut cycle_of = vec![usize::MAX; pieces.len() * 2];
        let mut halves: Vec<Vec<usize>> = Vec::new();
        for (k, p) in pieces.iter().enumerate() {
            if !p.alive {
                continue;
            }
            if p.ends.is_none() {
                // 切れ目のない円: 内側(反時計回り)と外側(時計回り)
                let comp = verts.len() + k;
                for rev in [false, true] {
                    cycles.push((
                        ProfileLoop {
                            edges: vec![ProfileEdge {
                                curve: p.curve.as_ref().map(|c| c.edge_curve(&p.segment)),
                                name: p.name.clone(),
                                segment: p.segment.clone(),
                                reversed: rev,
                            }],
                        },
                        comp,
                    ));
                    halves.push(Vec::new());
                }
                continue;
            }
            for h0 in [2 * k, 2 * k + 1] {
                if seen[h0] {
                    continue;
                }
                let mut edges = Vec::new();
                let mut around = Vec::new();
                let mut h = h0;
                while !seen[h] {
                    seen[h] = true;
                    cycle_of[h] = cycles.len();
                    around.push(h);
                    edges.push(edge(h));
                    h = next(h);
                }
                halves.push(around);
                let comp = root(&mut comp_of_vert, head(h0));
                cycles.push((ProfileLoop { edges }, comp));
            }
        }

        let polys: Vec<Vec<P2>> = cycles.iter().map(|(l, _)| l.polyline()).collect();
        let areas: Vec<f64> = polys.iter().map(|p| polygon_area(p)).collect();
        let tiny = 1e-9;
        // 成分の外まわり(時計回りの輪郭)
        let outer_of: HashMap<usize, usize> = (0..cycles.len())
            .filter(|&i| areas[i] < -tiny)
            .map(|i| (cycles[i].1, i))
            .collect();
        let mut faces: Vec<(usize, Vec<ProfileLoop>)> = (0..cycles.len())
            .filter(|&i| areas[i] > tiny)
            .map(|i| (i, vec![cycles[i].0.clone()]))
            .collect();
        // 外まわりは、それを囲むいちばん小さな領域(別の成分)の穴にする
        let mut parent_of: HashMap<usize, usize> = HashMap::new();
        for (&comp, &i) in &outer_of {
            let probe = polys[i][0];
            let parent = faces
                .iter()
                .map(|(f, _)| *f)
                .filter(|&f| cycles[f].1 != comp && point_in_polygon(probe, &polys[f]))
                .min_by(|&a, &b| areas[a].total_cmp(&areas[b]));
            if let Some(p) = parent
                && let Some((_, loops)) = faces.iter_mut().find(|(f, _)| *f == p)
            {
                loops.push(cycles[i].0.clone());
                parent_of.insert(comp, p);
            }
        }
        let nesting = Nesting::new(segs, &names, &pieces, |p: &Piece, k: usize| match p.ends {
            Some((a, _)) => root(&mut comp_of_vert, a),
            None => verts.len() + k,
        })
        .with_outers(
            outer_of
                .iter()
                .map(|(&c, &i)| (c, polys[i].clone()))
                .collect(),
        );
        // 線をまたぐたびに内と外を入れ替えた時に、成分の外まわりの外と同じ側になる輪郭。
        // 入れ替えが食い違う成分(3 本の線が出会う所のある物)は `None`
        let mut outside: Vec<Option<bool>> = vec![None; cycles.len()];
        for &o in outer_of.values() {
            let mut side: HashMap<usize, bool> = HashMap::from([(o, true)]);
            let mut todo = vec![o];
            let mut fits = true;
            while let Some(c) = todo.pop() {
                for &h in &halves[c] {
                    let (to, want) = (cycle_of[h ^ 1], !side[&c]);
                    let got = *side.entry(to).or_insert_with(|| {
                        todo.push(to);
                        want
                    });
                    fits &= got == want;
                }
            }
            if fits {
                for (c, s) in side {
                    outside[c] = Some(s);
                }
            }
        }
        // ほかの領域の中にある成分の、触れ合う輪に囲まれ、どの輪の中でもない領域
        let cut = |i: usize| {
            let prefix = format!("{}.", names[i]);
            let from = |s: &String| *s == names[i] || s.starts_with(&prefix);
            let made = |p: &&Piece| p.alive && p.sources.iter().any(from);
            pieces.iter().filter(made).count() > 1
        };
        let between: Vec<bool> = (0..cycles.len())
            .map(|i| {
                let alone = Region {
                    outer: cycles[i].0.clone(),
                    holes: Vec::new(),
                };
                areas[i] > tiny
                    && parent_of.contains_key(&cycles[i].1)
                    && interior_point(&alone)
                        .is_some_and(|p| nesting.between_loops(p, cycles[i].1, outside[i], cut))
            })
            .collect();
        // 閉じた輪が点で触れ合うだけの成分。輪が交わらないので、線をまたぐたびに内と外が入れ替わる
        let touching: std::collections::HashSet<usize> = {
            let source = |name: &str| {
                let at = |n: &str| names.iter().position(|m| m == n);
                at(name).or_else(|| at(name.rsplit_once('.')?.0))
            };
            let from: Vec<Vec<usize>> = pieces
                .iter()
                .map(|p| p.sources.iter().filter_map(|s| source(s)).collect())
                .collect();
            let mut only: HashMap<usize, bool> = HashMap::new();
            for (v, list) in out.iter().enumerate().filter(|(_, l)| l.len() > 2) {
                let comp = root(&mut comp_of_vert, v);
                let kinds: Vec<&[usize]> = list.iter().map(|h| &from[h / 2][..]).collect();
                *only.entry(comp).or_insert(true) &= meets_without_crossing(&kinds);
            }
            only.into_iter()
                .filter(|&(c, only)| {
                    only && outer_of.get(&c).is_some_and(|&o| outside[o] == Some(true))
                })
                .map(|(c, _)| c)
                .collect()
        };
        // 外の成分の無い、触れ合う輪に囲まれてどの輪の中でもない領域は、輪の中と同じに塗る
        let gap: Vec<bool> = (0..cycles.len())
            .map(|i| {
                let alone = Region {
                    outer: cycles[i].0.clone(),
                    holes: Vec::new(),
                };
                let comp = cycles[i].1;
                areas[i] > tiny
                    && touching.contains(&comp)
                    && !parent_of.contains_key(&comp)
                    && interior_point(&alone)
                        .is_some_and(|p| nesting.between_loops(p, comp, outside[i], cut))
            })
            .collect();
        // 領域 `f` を塗るか。`base` は、その成分の輪の中を塗るか
        let paint = |f: usize, base: bool| {
            if touching.contains(&cycles[f].1) {
                gap[f] || base == (outside[f] == Some(false))
            } else {
                between[f] || base
            }
        };
        // 成分の輪の中を塗るか。塗る領域の中の成分は穴、塗らない領域の中の成分は島。外の成分と同じ
        // 輪郭を 2 度描いた成分は、外の成分と同じに塗る
        let base_of = |mut comp: usize| {
            let mut chain = Vec::new();
            while let Some(&f) = parent_of.get(&comp) {
                chain.push((comp, f));
                comp = cycles[f].1;
            }
            let mut base = true;
            for (inner, f) in chain.into_iter().rev() {
                let outer = cycles[f].1;
                let twice = same_outline(&cycles[outer_of[&inner]].0, &cycles[outer_of[&outer]].0);
                base = if twice { base } else { !paint(f, base) };
            }
            base
        };
        let mut out_faces: Vec<Face> = faces
            .into_iter()
            .map(|(i, loops)| {
                let mut names: Vec<&str> = loops
                    .iter()
                    .flat_map(|l| &l.edges)
                    .map(|e| e.name.as_str())
                    .collect();
                names.sort_by_key(|n| natural_key(n));
                names.dedup();
                let key = names.join("+");
                let mut it = loops.into_iter();
                let outer = canonical_loop(it.next().expect("外周がある"), true);
                let mut holes: Vec<ProfileLoop> = it.map(|l| canonical_loop(l, false)).collect();
                holes.sort_by_key(|h| h.edges.iter().map(|e| natural_key(&e.name)).min());
                let region = Region { outer, holes };
                let comp = cycles[i].1;
                let alone = touching.contains(&comp) && !parent_of.contains_key(&comp);
                let filled = interior_point(&region)
                    .filter(|_| !between[i] && !alone)
                    .and_then(|p| nesting.filled(p, comp))
                    .unwrap_or_else(|| paint(i, base_of(comp)));
                Face {
                    key,
                    region,
                    filled,
                }
            })
            .collect();
        out_faces.sort_by_key(|f| {
            f.region
                .outer
                .edges
                .iter()
                .map(|e| natural_key(&e.name))
                .min()
        });
        let mut unused: Vec<String> = Vec::new();
        let mut ids: Vec<EntityId> = segs.iter().map(|(id, _)| *id).collect();
        ids.dedup();
        // 2 度描いた輪の線は、残した輪で使っている
        ids.retain(|id| !again.iter().zip(all).any(|(a, (k, _))| *a && k == id));
        for id in ids {
            let name = format!("e{}", id.0);
            let used = pieces.iter().any(|p| {
                p.alive
                    && p.sources
                        .iter()
                        .any(|s| s == &name || s.starts_with(&format!("{name}.")))
            });
            if !used {
                unused.push(name);
            }
        }
        Arrangement {
            faces: out_faces,
            unused,
            open_ends,
        }
    }
}

#[cfg(test)]
#[path = "region_shape_tests.rs"]
mod region_shape_tests;
#[cfg(test)]
#[path = "thin_profile_tests.rs"]
mod thin_profile_tests;

#[cfg(test)]
mod duplicate_tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    fn line(id: u32, a: P2, b: P2) -> (EntityId, Segment) {
        (EntityId(id), Segment::Line { a, b })
    }

    fn circle(id: u32) -> (EntityId, Segment) {
        (
            EntityId(id),
            Segment::Circle {
                center: [0.0, 0.0],
                radius: 5.0,
            },
        )
    }

    fn arc(id: u32, start: f64, end: f64) -> (EntityId, Segment) {
        (
            EntityId(id),
            Segment::Arc {
                center: [0.0, 0.0],
                radius: 5.0,
                start,
                end,
            },
        )
    }

    fn signature(segs: &[(EntityId, Segment)]) -> Vec<(String, Region, bool)> {
        let a = Arrangement::new(segs);
        assert!(a.open_ends.is_empty(), "{:?}", a.open_ends);
        assert!(a.unused.is_empty(), "{:?}", a.unused);
        a.faces
            .into_iter()
            .map(|f| (f.key, f.region, f.filled))
            .collect()
    }

    #[test]
    fn duplicate_circle_keeps_the_naturally_first_name_even_when_drawn_later() {
        let want = signature(&[circle(2)]);
        assert_eq!(signature(&[circle(10), circle(2)]), want);
        assert_eq!(signature(&[circle(2), circle(10)]), want);
        assert_eq!(want[0].0, "e2");
    }

    #[test]
    fn a_reversed_duplicate_line_does_not_change_the_outline_or_its_keys() {
        let base = vec![
            line(2, [0.0, 0.0], [20.0, 0.0]),
            line(3, [20.0, 0.0], [20.0, 10.0]),
            line(4, [20.0, 10.0], [0.0, 10.0]),
            line(5, [0.0, 10.0], [0.0, 0.0]),
        ];
        let mut doubled = base.clone();
        doubled.extend(
            base.iter()
                .enumerate()
                .map(|(i, (_, s))| line(i as u32 + 20, s.end_point(), s.start_point())),
        );
        assert_eq!(signature(&doubled), signature(&base));
    }

    #[test]
    fn duplicate_arcs_are_merged_but_opposite_semicircles_are_not() {
        let base = [arc(2, 0.0, PI), arc(3, PI, TAU)];
        assert!(!same_segment(&base[0].1, &base[1].1));
        assert_eq!(
            signature(&[
                base[0].clone(),
                base[1].clone(),
                arc(20, 0.0, PI),
                arc(21, PI, TAU)
            ]),
            signature(&base)
        );
        assert_eq!(signature(&base).len(), 1);
    }

    #[test]
    fn an_overlapping_part_of_a_line_preserves_real_intersections_and_region_keys() {
        for split in [false, true] {
            let mut base = vec![
                line(2, [0.0, 0.0], [20.0, 0.0]),
                line(3, [20.0, 0.0], [20.0, 10.0]),
                line(4, [20.0, 10.0], [0.0, 10.0]),
                line(5, [0.0, 10.0], [0.0, 0.0]),
            ];
            if split {
                base.push(line(6, [10.0, 0.0], [10.0, 10.0]));
            }
            let mut doubled = base.clone();
            doubled.push(line(20, [5.0, 0.0], [15.0, 0.0]));
            assert_eq!(signature(&doubled), signature(&base), "分割={split}");
        }
    }

    #[test]
    fn an_overlapping_arc_preserves_a_circle_and_its_real_intersections() {
        for split in [false, true] {
            let mut base = vec![circle(2)];
            if split {
                base.push(line(3, [-5.0, 0.0], [5.0, 0.0]));
            }
            let mut doubled = base.clone();
            doubled.push(arc(20, FRAC_PI_2 / 2.0, PI + FRAC_PI_2 / 2.0));
            assert_eq!(signature(&doubled), signature(&base), "分割={split}");
        }
    }

    #[test]
    fn a_duplicate_circle_keeps_a_real_tangent_vertex_and_region_names() {
        let base = vec![
            circle(2),
            line(3, [5.0, 0.0], [10.0, 0.0]),
            line(4, [10.0, 0.0], [10.0, 5.0]),
            line(5, [10.0, 5.0], [5.0, 5.0]),
            line(6, [5.0, 5.0], [5.0, 0.0]),
        ];
        let want = signature(&base);
        let mut doubled = base;
        doubled.push(circle(20));
        assert_eq!(signature(&doubled), want);
    }

    #[test]
    fn near_duplicate_representatives_do_not_depend_on_insertion_order() {
        let a = line(10, [0.0, 0.0], [10.0, 0.0]);
        let b = line(2, [0.0, EPS * 0.9], [10.0, EPS * 0.9]);
        let c = line(20, [0.0, EPS * 1.8], [10.0, EPS * 1.8]);
        let mut results = Vec::new();
        for order in [
            [a.clone(), b.clone(), c.clone()],
            [c.clone(), a.clone(), b.clone()],
            [b.clone(), c.clone(), a.clone()],
            [a.clone(), c.clone(), b.clone()],
            [b.clone(), a.clone(), c.clone()],
            [c.clone(), b.clone(), a.clone()],
        ] {
            let arrangement = Arrangement::new(&order);
            assert!(arrangement.faces.is_empty());
            results.push((arrangement.open_ends.len(), arrangement.unused.len()));
        }
        assert!(results.iter().all(|r| *r == (2, 3)), "{results:?}");
    }

    #[test]
    fn nearby_distinct_curves_are_not_deduplicated() {
        let a = circle(2).1;
        let b = Segment::Circle {
            center: [EPS * 2.0, 0.0],
            radius: 5.0,
        };
        assert!(!same_segment(&a, &b));
        let a = line(2, [0.0, 0.0], [10.0, 0.0]).1;
        let b = line(3, [0.0, EPS * 2.0], [10.0, EPS * 2.0]).1;
        assert!(!same_segment(&a, &b));
    }
    #[test]
    fn duplicating_an_internal_divider_keeps_the_same_two_regions() {
        let base = vec![
            line(1, [0.0, 0.0], [20.0, 0.0]),
            line(2, [20.0, 0.0], [20.0, 10.0]),
            line(3, [20.0, 10.0], [0.0, 10.0]),
            line(4, [0.0, 10.0], [0.0, 0.0]),
            line(5, [10.0, 0.0], [10.0, 10.0]),
        ];
        let want = signature(&base);
        assert_eq!(want.len(), 2);
        let mut duplicate = base;
        duplicate.push(line(20, [10.0, 10.0], [10.0, 0.0]));
        assert_eq!(signature(&duplicate), want);
    }

    #[test]
    fn touching_regions_keep_two_separate_names() {
        let first = vec![
            line(1, [0.0, 0.0], [10.0, 0.0]),
            line(2, [10.0, 0.0], [10.0, 10.0]),
            line(3, [10.0, 10.0], [0.0, 10.0]),
            line(4, [0.0, 10.0], [0.0, 0.0]),
        ];
        let second = vec![
            line(5, [10.0, 10.0], [20.0, 10.0]),
            line(6, [20.0, 10.0], [20.0, 20.0]),
            line(7, [20.0, 20.0], [10.0, 20.0]),
            line(8, [10.0, 20.0], [10.0, 10.0]),
        ];
        let mut both = first.clone();
        both.extend(second.clone());
        let together = signature(&both);
        assert_eq!(together.len(), 2, "1点だけ接する領域を結合しない");
        let names = |items: Vec<(String, Region, bool)>| {
            items
                .into_iter()
                .map(|(key, _, _)| key)
                .collect::<std::collections::BTreeSet<_>>()
        };
        let expected = names(signature(&first))
            .union(&names(signature(&second)))
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(names(together), expected);
    }
}
