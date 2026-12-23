//! 歯車の端の面の、歯の並びと軸。歯の番号で名前の付く辺と角は、歯数を変えると軸のまわりに動くので、
//! 面に足す物(スケッチの原点・穴の位置の寸法・自動で写す縁)の基準には使わず、軸を使う。

use crate::body_move::{BodyMoves, base_of, body_move_slot, moved_direction};
use crate::gear::{GEAR_OUTPUT, GearKind, GearSpec};
use kmb_core::kernel::{self as k, Matrix4};
use kmb_core::{Context, EdgeInfo, FeatureId, InputRef, Payload, Plane, ShapeHandle, Value};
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
/// 後に穴などを足したボディの面でも分かる)。動かした・写したボディや、部品を置いた場所の面は、形を置き直した
/// 行列([`kmb_core::Kernel::instance_of`])と写した動き([`BodyMoves`])を軸にも掛けて見る。軸の無い
/// ラックは見ない。1 枚の面に軸の違う歯車の歯が並び、どの軸か決まらなければ `None`。
pub fn gear_face(cx: &Context<'_>, feature: FeatureId, face: &str) -> Option<GearFace> {
    let at = (feature, "body".to_string());
    let mut specs = gears_in(cx, &at, &mut BTreeMap::new());
    specs.retain(|s| s.kind != GearKind::Rack);
    if specs.is_empty() {
        return None;
    }
    let Some(Value::Shape(body)) = cx.output(feature, "body") else {
        return None;
    };
    let (_, pose) = base_of(&**cx.kernel, *body);
    let specs: Vec<GearSpec> = specs.into_iter().filter_map(|s| moved(s, &pose)).collect();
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
    let gears = specs
        .iter()
        .filter(|s| k::dot(s.axis.direction, normal).abs() > 1.0 - 1e-9)
        .map(|s| {
            // 軸の通る点を原点にする(`from_point_normal` の原点は世界の原点を写した点)
            let plane = Plane {
                origin: s.axis.origin,
                ..Plane::from_point_normal(s.axis.origin, s.axis.direction)
            };
            (plane, s.teeth)
        });
    only_gear(&edges, gears)
}

/// 面の縁の辺 `edges` に歯が並ぶ歯車。`gears` は、面に直角な軸の歯車の、軸を原点にした平面と歯数。
/// 軸の違う歯車が 2 つ以上並んでいれば、どれを指したか決まらないので `None`。
fn only_gear(edges: &[EdgeInfo], gears: impl Iterator<Item = (Plane, u32)>) -> Option<GearFace> {
    let mut found = gears.filter_map(|(p, n)| Some((p.origin, teeth_around(edges, &p, n)?, p)));
    let (_, gear, plane) = found.next()?;
    let same_axis = |at: [f64; 3]| {
        let [x, y] = plane.to_local(at);
        x.hypot(y) < ON_AXIS
    };
    found.all(|(at, ..)| same_axis(at)).then_some(gear)
}

/// 機能の出力(機能と出力の名前)。
type Slot = (FeatureId, String);

/// 歯車の諸元を、軸を `m` で動かした物にする。向きごとに違う倍率で、軸に直角な円が円でなくなるか、
/// 軸に直角でなくなれば、歯車とみなさず `None`。
fn moved(mut s: GearSpec, m: &Matrix4) -> Option<GearSpec> {
    let (z, x) = (s.axis.direction, s.axis.reference);
    let [x, y, z] = [x, k::cross(z, x), z].map(|d| moved_direction(m, d));
    let size = k::dot(x, x);
    let near = |v: f64, of: f64| v.abs() < 1e-9 * of;
    let round = near(k::dot(x, y), size) && near(k::dot(y, y) - size, size);
    let square = |d| near(k::dot(d, z), (size * k::dot(z, z)).sqrt());
    if !(round && square(x) && square(y)) {
        return None;
    }
    s.axis.origin = k::transform_point(m, s.axis.origin);
    s.axis.direction = k::normalize(z);
    s.axis.reference = k::normalize(x);
    Some(s)
}

/// 出力 `at` の形の元と、元からの置き方。形でない出力(スケッチの輪郭など)は `None`。
fn placed(cx: &Context<'_>, at: &Slot) -> Option<(ShapeHandle, Matrix4)> {
    match cx.output(at.0, &at.1)? {
        Value::Shape(h) => Some(base_of(&**cx.kernel, *h)),
        _ => None,
    }
}

/// 出力 `at` のボディの元になった歯車の諸元。軸は、`at` の形の元(部品の位置などで置き直す前の形)の中での
/// 位置。同じ機能へは何本もの道で着くので(面のスケッチと、そこから足した形など)、求めた答えを `known` に
/// 置いて 1 度だけたどる。
fn gears_in(
    cx: &Context<'_>,
    at: &Slot,
    known: &mut BTreeMap<Slot, Vec<GearSpec>>,
) -> Vec<GearSpec> {
    if let Some(s) = known.get(at) {
        return s.clone();
    }
    known.insert(at.clone(), Vec::new());
    let feature = at.0;
    let mut specs: Vec<GearSpec> = Vec::new();
    if let Some(v) = cx.output(feature, GEAR_OUTPUT) {
        specs.extend(GearSpec::from_value(v));
    } else if let Some(BodyMoves(moves)) = cx
        .output(feature, &body_move_slot(&at.1))
        .and_then(BodyMoves::from_value)
    {
        for m in moves {
            let from = InputRef::Output {
                feature: m.from,
                slot: "body".into(),
            };
            let from = read(cx, feature, &from).map(|f| gears_in(cx, &f, known));
            let from = from.into_iter().flatten();
            specs.extend(from.filter_map(|s| moved(s, &m.matrix)));
        }
    } else {
        let here = placed(cx, at).map(|(base, _)| base);
        for f in sources(cx, at, here) {
            let there = placed(cx, &f);
            for s in gears_in(cx, &f, known) {
                // 読んだ形を置き直しただけなら、元の形は同じ。形を変えたなら、読んだ位置で変えている
                let s = match there {
                    Some((base, m)) if Some(base) != here => moved(s, &m),
                    _ => Some(s),
                };
                specs.extend(s.filter(|s| !specs.contains(s)));
            }
        }
    }
    known.insert(at.clone(), specs.clone());
    specs
}

/// 機能 `reader` が入力 `input` として読む出力。読むボディは、文書に入っている番号の後に足した機能の形の
/// ことがあるので、再計算が読んだ形で見る。
fn read(cx: &Context<'_>, reader: FeatureId, input: &InputRef) -> Option<Slot> {
    match cx.report.bodies.resolve(reader, input) {
        InputRef::Output { feature, slot } => Some((feature, slot)),
        _ => None,
    }
}

/// 出力 `at`(形の元は `here`)を作るのに読んだ出力。同じボディの別の置き場所(出現)の形は、元のボディの
/// 今の形を置き直した物なので、元のボディの形のうち、形の元が同じ物を挙げる。
fn sources(cx: &Context<'_>, at: &Slot, here: Option<ShapeHandle>) -> Vec<Slot> {
    let bodies = &cx.report.bodies;
    let line = bodies.body_of(at.0).and_then(|b| bodies.line(b));
    if let Some(of) = line.and_then(|l| l.of) {
        let states = bodies.line(of).map_or(&[][..], |l| &l.states);
        return states
            .iter()
            .rfind(|s| here.is_some() && placed(cx, s).map(|(base, _)| base) == here)
            .cloned()
            .into_iter()
            .collect();
    }
    let inputs = cx
        .data
        .feature(at.0)
        .and_then(|f| cx.registry.instantiate(&f.type_id, &f.data)?.ok())
        .and_then(|f| f.inputs().ok())
        .unwrap_or_default();
    inputs.iter().filter_map(|i| read(cx, at.0, i)).collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gear::GearAxis;

    /// 軸 `at` のまわりに、半径 10 と 8 の角を交互に `teeth` 組並べた縁。
    fn rim(at: [f64; 2], teeth: u32) -> Vec<EdgeInfo> {
        let corner = |i: u32| {
            let a = std::f64::consts::PI * f64::from(i) / f64::from(teeth);
            let r = if i.is_multiple_of(2) { 10.0 } else { 8.0 };
            [at[0] + r * a.cos(), at[1] + r * a.sin(), 0.0]
        };
        (0..2 * teeth)
            .map(|i| EdgeInfo {
                faces: ["top".into(), format!("{at:?}:{i}")],
                a: corner(i),
                b: corner((i + 1) % (2 * teeth)),
                convex: true,
                seam: Default::default(),
                arc: None,
                curve: Vec::new(),
            })
            .collect()
    }

    /// 確かめること: 大きさを変えた歯車の軸は、点を動かし、向きの長さを 1 に保つ。軸の向きだけ倍率が違えば
    /// 軸を保ち、軸に直角な向きで倍率が違うか、軸が倍率の向きに対して傾いていれば、歯車とみなさない。
    #[test]
    fn a_scaled_gear_keeps_its_axis_only_while_its_teeth_stay_round() {
        let spec = |direction, reference| GearSpec {
            axis: GearAxis {
                origin: [1.0, 2.0, 3.0],
                direction,
                reference,
            },
            ..serde_json::from_value(serde_json::json!({"kind": "external", "module": 1.0,
                "pressure_angle": 0.35, "teeth": 12, "pitch_radius": 6.0}))
            .unwrap()
        };
        let by = |s: [f64; 3]| {
            let mut m = k::translation([10.0, 0.0, 0.0]);
            (0..3).for_each(|i| m[i][i] = s[i]);
            m
        };
        let up = spec([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        for (s, origin) in [
            ([0.5; 3], [10.5, 1.0, 1.5]),
            ([2.0, 2.0, 0.5], [12.0, 4.0, 1.5]),
        ] {
            let want = GearAxis { origin, ..up.axis };
            assert_eq!(moved(up.clone(), &by(s)).unwrap().axis, want);
        }
        assert!(moved(up, &by([2.0, 1.0, 1.0])).is_none());
        let leaning = spec([0.6, 0.0, 0.8], [0.8, 0.0, -0.6]);
        assert!(moved(leaning.clone(), &by([2.0; 3])).is_some());
        assert!(moved(leaning, &by([1.0, 1.0, 2.0])).is_none());
    }

    /// 確かめること: 1 枚の面に歯車が 1 つか、同じ軸の歯車だけなら歯車とみなし、軸の違う 2 つの歯車の
    /// 歯がそろって並ぶと、どちらとも決めない。
    #[test]
    fn a_face_shared_by_gears_on_different_axes_is_left_undecided() {
        let axis = |x: f64| Plane {
            origin: [x, 0.0, 0.0],
            ..Plane::XY
        };
        let edges: Vec<EdgeInfo> = [rim([0.0, 0.0], 12), rim([30.0, 0.0], 12)].concat();
        let find = |gears: &[f64]| only_gear(&edges, gears.iter().map(|x| (axis(*x), 12)));
        assert_eq!(find(&[0.0]).unwrap().teeth.len(), 24);
        assert!(find(&[15.0, 30.0, 30.0]).is_some());
        assert!(find(&[0.0, 30.0]).is_none());
    }
}
