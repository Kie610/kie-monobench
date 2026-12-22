//! 歯車の端の面の、歯の並びと軸。歯の番号で名前の付く辺と角は、歯数を変えると軸のまわりに動くので、
//! 面に足す物(スケッチの原点・穴の位置の寸法・自動で写す縁)の基準には使わず、軸を使う。

use crate::body_move::{BODY_MOVE_OUTPUT, BodyMove};
use crate::gear::{GEAR_OUTPUT, GearKind, GearSpec};
use kmb_core::{Context, EdgeInfo, FeatureId, InputRef, Payload, Plane, Value};
use std::collections::{BTreeMap, BTreeSet};

/// 歯車の歯が縁に並ぶ、軸に直角な面。
#[derive(Debug, Clone, PartialEq)]
pub struct GearFace {
    /// 歯の並ぶ縁の辺(両側の面の名前)
    pub teeth: Vec<[String; 2]>,
    /// 軸を中心にした円の辺(両側の面の名前)と、その中心(世界座標)。軸の穴があれば軸の穴
    pub center: Option<([String; 2], [f64; 3])>,
}

impl GearFace {
    /// 両側の面が `faces` の辺が、歯の並ぶ縁の辺か(面の順は問わない)。
    pub fn is_tooth(&self, faces: &[String; 2]) -> bool {
        self.teeth.iter().any(|t| same(t, faces))
    }

    /// まわりの面が `faces` の角が、歯の並ぶ縁の上か。
    pub fn is_tooth_corner(&self, faces: &[String]) -> bool {
        self.teeth
            .iter()
            .any(|t| t.iter().all(|n| faces.contains(n)))
    }
}

fn same(a: &[String; 2], b: &[String; 2]) -> bool {
    a == b || (a[0] == b[1] && a[1] == b[0])
}

/// 軸の上・同じ円の上とみなす外れ(mm)
const ON_AXIS: f64 = 1e-4;

/// 位置を数えるための丸め(0.1 µm)
fn key(p: [f64; 2]) -> (i64, i64) {
    let r = |v: f64| (v * 1e4).round() as i64;
    (r(p[0]), r(p[1]))
}

/// 機能 `feature` のボディの面 `face` が、諸元([`GEAR_OUTPUT`])を宣言した歯車の軸に直角で、縁に歯が
/// 並んでいれば、その歯の辺と軸。歯の並びは、軸から同じ距離に歯数以上の角があることで見分ける(歯車の
/// 後に穴などを足したボディの面でも分かる)。歯車を動かした・写したボディは、動き([`BodyMove`])を軸にも
/// 掛けて見る。軸の無いラックは見ない。
pub fn gear_face(cx: &Context<'_>, feature: FeatureId, face: &str) -> Option<GearFace> {
    let mut specs = gears_in(cx, feature, &mut BTreeMap::new());
    specs.retain(|s| s.kind != GearKind::Rack);
    if specs.is_empty() {
        return None;
    }
    let Some(Value::Shape(body)) = cx.output(feature, "body") else {
        return None;
    };
    let normal = cx
        .kernel
        .faces(*body)
        .ok()?
        .into_iter()
        .find(|f| f.name == face)?
        .planar?
        .normal;
    let mut edges = cx.kernel.edges(*body).unwrap_or_default();
    edges.extend(cx.kernel.arc_edges(*body).unwrap_or_default());
    edges.extend(cx.kernel.curve_edges(*body).unwrap_or_default());
    edges.retain(|e| e.faces.iter().any(|n| n == face));
    specs
        .iter()
        .filter(|s| {
            let d = s.axis.direction;
            (0..3).map(|i| d[i] * normal[i]).sum::<f64>().abs() > 1.0 - 1e-9
        })
        .find_map(|s| {
            // 軸の通る点を原点にする(`from_point_normal` の原点は世界の原点を写した点)
            let plane = Plane {
                origin: s.axis.origin,
                ..Plane::from_point_normal(s.axis.origin, s.axis.direction)
            };
            teeth_around(&edges, &plane, s.teeth)
        })
}

/// 機能 `feature` のボディの元になった歯車の諸元(軸はそのボディの中での位置)。同じ機能へは何本もの道で
/// 着くので(面のスケッチと、そこから足した形など)、求めた答えを `known` に置いて 1 度だけたどる。
fn gears_in(
    cx: &Context<'_>,
    feature: FeatureId,
    known: &mut BTreeMap<FeatureId, Vec<GearSpec>>,
) -> Vec<GearSpec> {
    if let Some(s) = known.get(&feature) {
        return s.clone();
    }
    known.insert(feature, Vec::new());
    // 読むボディは、文書に入っている番号の後に足した機能の形のことがあるので、再計算が読んだ形で見る
    let read = |i: &InputRef| match cx.report.bodies.resolve(feature, i) {
        InputRef::Output { feature, .. } => Some(feature),
        _ => None,
    };
    let mut specs: Vec<GearSpec> = Vec::new();
    if let Some(v) = cx.output(feature, GEAR_OUTPUT) {
        specs.extend(GearSpec::from_value(v));
    } else if let Some(m) = cx
        .output(feature, BODY_MOVE_OUTPUT)
        .and_then(BodyMove::from_value)
    {
        let from = read(&InputRef::Output {
            feature: m.from,
            slot: "body".into(),
        });
        specs.extend(from.into_iter().flat_map(|f| gears_in(cx, f, known)));
        for s in &mut specs {
            s.axis.origin = m.point(s.axis.origin);
            s.axis.direction = m.direction(s.axis.direction);
            s.axis.reference = m.direction(s.axis.reference);
        }
    } else {
        let inputs = cx
            .data
            .feature(feature)
            .and_then(|f| cx.registry.instantiate(&f.type_id, &f.data)?.ok())
            .and_then(|f| f.inputs().ok())
            .unwrap_or_default();
        for f in inputs.iter().filter_map(read) {
            for s in gears_in(cx, f, known) {
                if !specs.contains(&s) {
                    specs.push(s);
                }
            }
        }
    }
    known.insert(feature, specs.clone());
    specs
}

/// 面の縁の辺 `edges` のうち、`plane` の原点を通る軸のまわりに歯が `count` 枚以上並ぶ縁。
fn teeth_around(edges: &[EdgeInfo], plane: &Plane, count: u32) -> Option<GearFace> {
    let ends: Vec<Option<[(i64, i64); 2]>> = edges
        .iter()
        .map(|e| {
            let [a, b] = [e.a, e.b].map(|p| key(plane.to_local(p)));
            (a != b).then_some([a, b])
        })
        .collect();
    let mut rings: BTreeMap<i64, BTreeSet<(i64, i64)>> = BTreeMap::new();
    for (e, ends) in edges.iter().zip(&ends) {
        for (p, k) in [e.a, e.b].into_iter().zip(ends.iter().flatten()) {
            let [x, y] = plane.to_local(p);
            // 同じ円の角が丸めの境目で 2 つの距離に分かれないよう、角の位置より粗く数える
            let r = (x.hypot(y) * 1e3).round() as i64;
            rings.entry(r).or_default().insert(*k);
        }
    }
    let mut reached: BTreeSet<(i64, i64)> = rings
        .into_values()
        .filter(|c| c.len() >= (count as usize).max(3))
        .flatten()
        .collect();
    if reached.is_empty() {
        return None;
    }
    // 歯の角からつながる辺が、歯の並ぶ縁
    loop {
        let before = reached.len();
        for [a, b] in ends.iter().flatten() {
            if reached.contains(a) || reached.contains(b) {
                reached.extend([*a, *b]);
            }
        }
        if reached.len() == before {
            break;
        }
    }
    let on_teeth = |ends: &Option<[(i64, i64); 2]>| ends.is_some_and(|[a, _]| reached.contains(&a));
    // 軸を中心にした円: 歯の縁の外にある物(軸の穴)のいちばん小さい円。無ければ歯の縁の円弧のうち
    // 名前の順で最初の物(1 枚目の歯は歯数を変えても残る。中心はどの円弧でも軸の上)
    let center = edges
        .iter()
        .zip(&ends)
        .filter_map(|(e, ends)| {
            let arc = e.arc?;
            let [x, y] = plane.to_local(arc.center);
            let tooth = on_teeth(ends);
            let size = if tooth { 0 } else { (arc.radius * 1e3) as i64 };
            (x.hypot(y) < ON_AXIS).then_some((tooth, size, &e.faces, arc.center))
        })
        .min_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)))
        .map(|(_, _, faces, at)| (faces.clone(), at));
    Some(GearFace {
        teeth: edges
            .iter()
            .zip(&ends)
            .filter(|(_, ends)| on_teeth(ends))
            .map(|(e, _)| e.faces.clone())
            .collect(),
        center,
    })
}
