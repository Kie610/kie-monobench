//! 歯車の端の面の、歯の並びと軸。歯の番号で名前の付く辺と角は、歯数を変えると軸のまわりに動くので、
//! 面に足す物(スケッチの原点・穴の位置の寸法・自動で写す縁)の基準には使わず、軸を使う。

use crate::gear::{GEAR_OUTPUT, GearKind, GearSpec};
use kmb_core::{Context, EdgeInfo, FeatureId, Payload, Plane, Value};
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
/// 後に穴などを足したボディの面でも分かる)。歯車を後から動かしたボディと、軸の無いラックは見ない。
pub fn gear_face(cx: &Context<'_>, feature: FeatureId, face: &str) -> Option<GearFace> {
    let specs: Vec<GearSpec> = cx
        .data
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .filter_map(|f| GearSpec::from_value(cx.output(f.id, GEAR_OUTPUT)?))
        .filter(|s| s.kind != GearKind::Rack)
        .collect();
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
            let plane = Plane::from_point_normal(s.axis.origin, s.axis.direction);
            teeth_around(&edges, &plane, s.teeth)
        })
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
