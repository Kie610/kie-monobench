//! 穴の情報。穴の機能が出力 [`HOLE_OUTPUT`] に入れ、加工が穴あけの並びと寸法を決めるのに読む。
//!
//! 穴の面の名前の決まりもここに置く。穴の機能は、道具の面に点の番号の名前(まっすぐな穴は
//! `p<点の番号>`、ザグリは `p<点の番号>_counterbore`)を付ける([`edge_name`])。ボディの面の名前は
//! `f<機能の番号>:side:<名前>` になる(truck は円を 2 面に分けて `.a`・`.b`、面が分かれると
//! `#0` … が付く)。加工はこの名前で、部品の縦の穴のうちどれがその穴の機能のものかを見分ける
//! ([`hole_face`])。

use crate::body_move::{BodyHistory, carried_since, moved_cylinder};
use kmb_core::kernel::{Matrix4, P3, Plane};
use kmb_core::{Context, FeatureId, InputRef, Payload, ShapeHandle, Value};
use serde::{Deserialize, Serialize};

/// 穴の情報を入れる出力の名前。
pub const HOLE_OUTPUT: &str = "hole";

/// 穴の口の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    #[default]
    Simple,
    Counterbore,
    Countersink,
}

/// ネジとの関係。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tap {
    #[default]
    Simple,
    Clearance,
    Tapped,
}

/// 穴の機能 1 つの情報(寸法は mm とラジアン)。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct HoleInfo {
    #[serde(default)]
    pub kind: HoleKind,
    #[serde(default)]
    pub tap: Tap,
    /// ネジのサイズ(穴の機能で省いた時は空。読む側が既定の M3 にする)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// 指定したねじ部の長さ。空なら穴の深さ全体で、寸法は mm。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_depth: Option<f64>,
    /// 穴の径
    pub diameter: f64,
    /// 穴の数(同じ位置に重なった点は 1 つと数える)
    pub count: usize,
    /// 穴の軸の向き(長さ 1。大きさを変えたボディで、径と深さの倍率を分けるのに使う)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<P3>,
    /// ザグリの径と深さ(ザグリの穴だけ)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterbore: Option<(f64, f64)>,
    /// 皿の径と角度(頂角。皿の穴だけ)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub countersink: Option<(f64, f64)>,
}

impl Payload for HoleInfo {
    const TYPE: &'static str = "hole.info@1";
}

impl HoleInfo {
    /// ボディと一緒に行列 `m` で動かした穴の情報。大きさが変われば寸法を同じ倍率で変え、規格の呼びの
    /// 穴ではなくなるので、径だけの穴にする。穴が円でなくなれば `None`。軸の向きの無い情報は変えない。
    pub fn moved(&self, m: &Matrix4) -> Option<HoleInfo> {
        let mut h = self.clone();
        let Some(axis) = self.axis else {
            return Some(h);
        };
        let c = moved_cylinder(m, axis, Plane::from_point_normal([0.0; 3], axis).x_axis)?;
        h.axis = Some(c.axis);
        let same = |v: f64| (v - 1.0).abs() < 1e-9;
        if same(c.radial) && same(c.along) {
            return Some(h);
        }
        h.tap = Tap::Simple;
        h.size = None;
        h.thread_depth = None;
        h.diameter *= c.radial;
        h.counterbore = h
            .counterbore
            .map(|(d, deep)| (d * c.radial, deep * c.along));
        h.countersink = h.countersink.map(|(d, angle)| {
            let half = ((angle / 2.0).tan() * c.radial / c.along).atan();
            (d * c.radial, 2.0 * half)
        });
        Some(h)
    }
}

/// 穴のどの部分を削るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HolePart {
    /// 穴そのもの(V ビットならもみつけ)
    #[default]
    Wall,
    /// ザグリ(六角穴付きボルトの頭が沈む段)
    Counterbore,
    /// 皿の口(V ビットで皿の径まで面取りする)
    Countersink,
}

impl HolePart {
    pub fn label(self) -> &'static str {
        match self {
            HolePart::Wall => "穴",
            HolePart::Counterbore => "ザグリ",
            HolePart::Countersink => "皿の面取り",
        }
    }
}

/// 穴の道具の、点 `point` の部品 `piece`(`wall`・`counterbore` …)の面の名前。
/// まっすぐな穴(`wall`)は `p<点の番号>`、ほかは `p<点の番号>_<部品>`。
pub fn edge_name(point: u32, piece: &str) -> String {
    if piece == "wall" {
        format!("p{point}")
    } else {
        format!("p{point}_{piece}")
    }
}

/// 名前が、穴の点の面の名前(`p<点の番号>`)か。
pub fn is_point_name(name: &str) -> bool {
    name.strip_prefix('p')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// 穴の機能 `hole` が作ったボディの面の名前の頭(`f<番号>:side:p`)。
pub fn face_prefix(hole: FeatureId) -> String {
    format!("f{}:side:p", hole.0)
}

/// 面の名前 `face` が穴の機能 `hole` の面なら、その点の番号と部分。
pub fn hole_face(face: &str, hole: FeatureId) -> Option<(u32, HolePart)> {
    let rest = face.strip_prefix(&format!("f{}:side:", hole.0))?;
    let name = rest.split(['.', '#']).next()?;
    let (num, part) = match name.strip_suffix("_counterbore") {
        Some(n) => (n, HolePart::Counterbore),
        None => (name, HolePart::Wall),
    };
    let n: u32 = num.strip_prefix('p')?.parse().ok()?;
    Some((n, part))
}

/// 穴の機能 `hole` の情報 `info` を、そのボディの後の形 `to` の上で見る。`to` が穴の機能のボディの後の形で
/// なければ `None`、大きさを変えて円でなくなっていれば `Some(None)`。
///
/// 穴の寸法を読む加工は、画面の操作も経路の計算もこれを通し、今の形に合う寸法を使う。
pub fn info_on(
    cx: &impl BodyHistory,
    hole: FeatureId,
    info: &HoleInfo,
    to: ShapeHandle,
) -> Option<Option<HoleInfo>> {
    carried_since(cx, hole, to).map(|m| info.moved(&m))
}

/// 機能が読むボディの上での、穴の機能 1 つ。
pub struct HoleAt {
    /// そのボディに穴の面があるか(面の名前で見る)
    pub present: bool,
    /// そのボディでの寸法。穴を開けた後に大きさを変えて、円でなくなっていれば `None`
    pub info: Option<HoleInfo>,
}

/// 穴の機能 `hole` の情報 `info` を、機能 `reader` が読むボディ `body`(その手前での最新の形)で見る。
pub fn hole_at(
    cx: &Context<'_>,
    hole: FeatureId,
    info: HoleInfo,
    reader: FeatureId,
    body: FeatureId,
) -> HoleAt {
    let slot = |feature| InputRef::Output {
        feature,
        slot: "body".into(),
    };
    let shape = |input: &InputRef| match input {
        InputRef::Output { feature, slot } => match cx.output(*feature, slot)? {
            Value::Shape(h) => Some(*h),
            _ => None,
        },
        _ => None,
    };
    let Some(to) = shape(&cx.report.bodies.resolve(reader, &slot(body))) else {
        return HoleAt {
            present: false,
            info: Some(info),
        };
    };
    let prefix = face_prefix(hole);
    let present = cx
        .kernel
        .faces(to)
        .is_ok_and(|fs| fs.iter().any(|f| f.name.starts_with(&prefix)));
    HoleAt {
        present,
        info: info_on(cx, hole, &info, to).unwrap_or(Some(info)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hole_faces_are_matched_by_the_feature_and_the_point() {
        let h = FeatureId(12);
        assert_eq!(hole_face("f12:side:p5", h), Some((5, HolePart::Wall)));
        assert_eq!(hole_face("f12:side:p5.a", h), Some((5, HolePart::Wall)));
        assert_eq!(hole_face("f12:side:p7#1", h), Some((7, HolePart::Wall)));
        assert_eq!(
            hole_face("f12:side:p5_counterbore.b", h),
            Some((5, HolePart::Counterbore))
        );
        assert_eq!(hole_face("f13:side:p5", h), None);
        assert_eq!(hole_face("f12:side:e5", h), None);
        assert_eq!(hole_face("f12:side:countersink", h), None);
        assert_eq!(hole_face("f12:end", h), None);
        assert!(format!("f12:side:{}", edge_name(5, "wall")).starts_with(&face_prefix(h)));
        assert_eq!(
            hole_face(&format!("f12:side:{}", edge_name(5, "counterbore")), h),
            Some((5, HolePart::Counterbore))
        );
    }
    #[test]
    fn optional_thread_depth_keeps_the_legacy_hole_payload() {
        let old = serde_json::json!({"diameter":3.3, "count":1, "tap":"tapped"});
        let mut info: HoleInfo = serde_json::from_value(old).unwrap();
        assert_eq!(info.thread_depth, None);
        assert!(
            serde_json::to_value(&info)
                .unwrap()
                .get("thread_depth")
                .is_none()
        );
        info.thread_depth = Some(5.0);
        let restored: HoleInfo =
            serde_json::from_value(serde_json::to_value(&info).unwrap()).unwrap();
        assert_eq!(restored, info);
    }
}
