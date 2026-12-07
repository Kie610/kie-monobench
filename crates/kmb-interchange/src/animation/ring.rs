//! 輪になる機構(四節リンク・スライダクランクなど)を、速い表示でも閉じたまま動かす口。
//!
//! 輪を閉じるジョイント(組立のモジュール kmb-asm の機能)は、再計算で輪を閉じた後に、輪の形
//! ([`RingPlan`])を出力 [`RING_PLAN_SLOT`] に出す。アニメーション・部品を引く操作・モーション
//! スタディの速い表示([`super::joint_poses`])は再計算をしないので、動かす側のジョイントの値を
//! 変えた時に、この形を解き手([`RingSolver`]。kmb-asm が `Registry::provide` で渡す)に渡して
//! 輪で決まるジョイントの値を出し、輪の部品を閉じた位置へ動かす。
//!
//! 解き手は、再計算で閉じた今の値から、動かす側の値を少しずつ進めて解く(前の位置からの動きが
//! いちばん小さい所を採るので、四節リンクを 1 回転させても交差した形へ飛ばない)。届かない値では、
//! 閉じる所まで進めた値で止まる(機構が止まる所で止まって見える)。

use kmb_core::kernel::{self as k, Matrix4, P3};
use kmb_core::{DocumentData, FeatureId, FeatureStatus, RecomputeReport, Value};
use serde::{Deserialize, Serialize};

/// [`RingPlan`] の出力の型。
pub const RING_PLAN_TYPE: &str = "core.ring_plan@1";
/// [`RingPlan`] を出す出力の名前(輪を閉じるジョイントが出す)。
pub const RING_PLAN_SLOT: &str = "ring_plan";

/// 1 つの動き(回る軸か、動く向き)。`origin` は回る軸の通る点(動く向きでは使わない)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RingAxis {
    /// 真なら向きに沿って動く(値は mm)、偽なら軸のまわりに回る(値はラジアン)
    pub slide: bool,
    pub origin: P3,
    pub axis: P3,
}

impl RingAxis {
    pub fn turn(origin: P3, axis: P3) -> RingAxis {
        RingAxis {
            slide: false,
            origin,
            axis,
        }
    }

    pub fn slide(axis: P3) -> RingAxis {
        RingAxis {
            slide: true,
            origin: [0.0; 3],
            axis,
        }
    }

    /// 行列 `m`(回して動かすだけの物)で動かした先の軸。
    pub fn moved(&self, m: &Matrix4) -> RingAxis {
        RingAxis {
            slide: self.slide,
            origin: if self.slide {
                self.origin
            } else {
                k::transform_point(m, self.origin)
            },
            axis: dir(m, self.axis),
        }
    }

    /// 値 `v` だけ動かす行列。
    pub fn motion(&self, v: f64) -> Matrix4 {
        if self.slide {
            k::translation(k::scale(k::normalize(self.axis), v))
        } else {
            k::rotation(self.origin, self.axis, v)
        }
    }
}

fn dir(m: &Matrix4, d: P3) -> P3 {
    let mut out = [0.0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        *o = m[i][0] * d[0] + m[i][1] * d[1] + m[i][2] * d[2];
    }
    out
}

/// 輪の中のジョイント 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RingJoint {
    pub joint: FeatureId,
    /// このジョイントの動きの、[`RingPlan::axes`] の番号の範囲 `start..end`
    pub start: usize,
    pub end: usize,
    /// 今の様子(出力 `drive`)で値を出す動きの、`start` からの番号(固定は無し)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<usize>,
    /// 値を決める側(動かす側か、連動するジョイント)。偽なら値は輪で決まる
    #[serde(default)]
    pub driver: bool,
}

/// 輪を閉じるジョイントが再計算で閉じた輪の形。軸はどれも、輪の根を今の置き場所に置いて、輪の
/// ジョイントの値を全部 0 にした位置(基準の位置)の世界座標。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RingPlan {
    /// 輪のジョイントの動き(動きが 2 つ以上のジョイントは 2 つ以上並ぶ)
    pub axes: Vec<RingAxis>,
    /// `axes` ごとの今の(閉じた)値
    pub values: Vec<f64>,
    /// 輪のジョイント(B の側、C の側の順。どちらも根の側から)
    pub joints: Vec<RingJoint>,
    /// 土台の部品 B を動かす `axes` の番号(根の側から順)
    pub side_b: Vec<usize>,
    /// 動く部品 C を動かす `axes` の番号(根の側から順)
    pub side_c: Vec<usize>,
    /// 閉じるジョイントの B の側の原点(基準の位置。列が X・Y・Z・原点)
    pub frame_b: Matrix4,
    /// 閉じるジョイントの C の側の原点(基準の位置)
    pub frame_c: Matrix4,
    /// 閉じるジョイントの動き(閉じるジョイントの原点の座標)
    pub closing: Vec<RingAxis>,
    /// 閉じるジョイントの今の値(`closing` ごと)
    pub closing_values: Vec<f64>,
    /// 向きの食い違いを mm にそろえる長さ(輪の大きさの目安)
    pub size: f64,
}

impl RingPlan {
    pub fn to_value(&self) -> Value {
        Value::Custom {
            type_key: RING_PLAN_TYPE.into(),
            data: serde_json::to_value(self).unwrap_or_default(),
        }
    }

    pub fn from_value(v: &Value) -> Option<RingPlan> {
        match v {
            Value::Custom { type_key, data } if type_key == RING_PLAN_TYPE => {
                serde_json::from_value(data.clone()).ok()
            }
            _ => None,
        }
    }

    /// 輪のジョイントか。
    pub fn has(&self, joint: FeatureId) -> bool {
        self.joints.iter().any(|j| j.joint == joint)
    }

    /// 輪のジョイント `joint` が値を決める側か(輪の外のジョイントは `None`)。
    pub fn drives(&self, joint: FeatureId) -> Option<bool> {
        self.joints
            .iter()
            .find(|j| j.joint == joint)
            .map(|j| j.driver)
    }

    /// ジョイント `joints` の動きの番号(`axes` の順)。
    pub fn axes_of(&self, joints: &[FeatureId]) -> Vec<usize> {
        self.joints
            .iter()
            .filter(|j| joints.contains(&j.joint))
            .flat_map(|j| j.start..j.end)
            .collect()
    }

    /// 値 `values` の時の、動き `idx`(根の側から順)で動く部品の基準の位置からの動き。
    pub fn side_motion(&self, idx: &[usize], values: &[f64]) -> Matrix4 {
        idx.iter().fold(k::IDENTITY, |m, i| {
            k::mat_mul(&m, &self.axes[*i].motion(values[*i]))
        })
    }

    /// 動き `idx` で動く部品の、今の値の位置から値 `values` の位置への動き(世界座標)。
    pub fn delta(&self, idx: &[usize], values: &[f64]) -> Matrix4 {
        k::mat_mul(
            &self.side_motion(idx, values),
            &k::rigid_inverse(&self.side_motion(idx, &self.values)),
        )
    }
}

/// 輪の解き手。kmb-asm が名乗る(kmb-interchange は数値の解き方を持たない層なので、口だけを置く)。
pub trait RingSolve: Send + Sync {
    /// 輪 `plan` を、値を決めた動き `drive`(`axes` ごと。`None` は輪で決める)で閉じた値
    /// (`axes` ごと)。今の値から少しずつ進め、閉じなくなる所があればその手前で止めた値
    /// (動かす側の値もそこまで)。今の値でも閉じなければ `None`。
    fn close(&self, plan: &RingPlan, drive: &[Option<f64>]) -> Option<Vec<f64>>;
}

/// [`RingSolve`] を `Registry::provide` で渡す入れ物。
pub struct RingSolver(pub Box<dyn RingSolve>);

/// 文書の輪(輪を閉じるジョイントと、その輪の形。タイムラインの順)。
pub fn plans(data: &DocumentData, report: &RecomputeReport) -> Vec<(FeatureId, RingPlan)> {
    data.features
        .iter()
        .filter_map(|f| match report.feature(f.id)? {
            FeatureStatus::Ok { outputs, .. } => {
                Some((f.id, RingPlan::from_value(outputs.get(RING_PLAN_SLOT)?)?))
            }
            _ => None,
        })
        .collect()
}
