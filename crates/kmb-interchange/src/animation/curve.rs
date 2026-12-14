//! 連動の曲線([`super::Lead::curve`])。連動元の回る角(ラジアン)から、この値を比でなく機構の式で
//! 決める。無ければ今までの 1 次式(比)のまま。
//!
//! 機構の機能(ゼネバ車・がんぎ車・カウントホイールのボディ、カム、自在継手)が自分の諸元から曲線を
//! 作って出力 [`LEAD_CURVE_OUTPUT`] に出し、ジョイントの「連動の形を決める機構」がそれを読む。
//! 曲線はどれも、連動元が 0 の時に 0(置いた形のまま)で、連動元の角だけで決まる純関数。
//!
//! - ゼネバ: 駆動車の角 θ(ピンがゼネバ車の中心を向く時を 0)で、係合の間は
//!   tan φ = sin θ / (C/R − cos θ)、係合の外は止まる。駆動車 1 回りで 360° / 溝の数 送る。
//!   置いた形は止まりの真ん中(ピンがゼネバ車から遠い側、θ = 180°)。
//! - 段送り: 連動元が `period` 進むごとに、表の次の量だけ進む。進むのは区切りの始めの 1/4 の間で、
//!   サイクロイドの法則でつなぐ(端は止まり)。表の 0 は止まる区切り。がんぎ車は振り子の 1 往復
//!   (連動元 1 回り)で 1 歯(半歯ずつ 2 回)、カウントホイールは 1 打(連動元 1 回り)ごとに 1 打の角
//!   進み、打つ数ごとに 1 回り止まる。
//! - カム: 諸元の変位の線図(区間ごとに古典の運動の法則)で、カムの角から従節の変位を補間する。
//! - 自在継手: 出力の角は tan θ₂ = tan θ₁ / cos β(θ₁ は入力のヨークのピンが 2 本の軸の平面にある時を
//!   0)。十字は入力のヨークに乗って回り、入力のピンの軸のまわりに tan ψ = tan β sin θ₁ だけ振れる
//!   (十字のピンの軸が両方のヨークのピンの軸に直角のまま)。
//!
//! 逆向き(連動する側の値から連動元を決める)は解かない。止まりの区間や上がり下がりで連動元の角が
//! 1 つに決まらないため、理由を出して断る([`LeadCurve::reverse_refusal`])。

use crate::gear::{
    CamSegment, CamSpec, CouplingKind, CouplingSpec, Follower, GearKind, GearSpec, Mechanism,
    MotionLaw, cam_displacement,
};
use kmb_core::Payload;
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// 連動の曲線を出す出力の名前。
pub const LEAD_CURVE_OUTPUT: &str = "lead_curve";
/// 段送りで、区切りのうち進む間の割合(残りは止まる)。
pub const STEP_MOVE: f64 = 0.25;

/// 連動元の角から決まる、この値の形。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LeadCurve {
    /// ゼネバ車(連動元は駆動車)
    Geneva {
        slots: u32,
        /// 駆動車の軸からピンの中心まで
        drive_radius: f64,
        /// ゼネバ車と駆動車の軸の間
        center_distance: f64,
        /// 連動元が 0 の時の駆動車の角(ピンがゼネバ車の中心を向く時を 0)
        #[serde(default)]
        start: f64,
    },
    /// 段送り(がんぎ車・カウントホイール)
    Steps {
        /// 1 つの区切りの連動元の角
        period: f64,
        /// 区切りごとに進む量(繰り返す)。0 は止まる区切り
        steps: Vec<f64>,
        /// 連動元が 0 の時の、区切りの並びの中の角
        #[serde(default)]
        start: f64,
    },
    /// カムの従節(連動元はカム)
    Cam {
        segments: Vec<CamSegment>,
        /// 真なら直動の従節(値は mm。スライダのジョイント)、偽なら揺動(ラジアン)
        #[serde(default)]
        slide: bool,
    },
    /// 自在継手の出力の軸か十字(連動元は入力の軸)
    Universal {
        /// 2 つの軸の交わる角
        shaft_angle: f64,
        /// 真なら十字の振れ(入力のピンの軸のまわり)、偽なら出力の軸の角
        #[serde(default)]
        cross: bool,
    },
}

impl Payload for LeadCurve {
    const TYPE: &'static str = "core.lead_curve@1";
}

impl LeadCurve {
    /// 歯車の諸元から(ゼネバ車・がんぎ車・カウントホイール。ほかは `None`)。
    pub fn from_gear(spec: &GearSpec) -> Option<Self> {
        match (spec.kind, &spec.mechanism) {
            (
                GearKind::Geneva,
                Some(Mechanism::Geneva {
                    slots,
                    drive_radius,
                    center_distance,
                }),
            ) => Some(LeadCurve::Geneva {
                slots: *slots,
                drive_radius: *drive_radius,
                center_distance: *center_distance,
                // 置いた形は止まりの真ん中(ピンがゼネバ車から遠い側)
                start: PI,
            }),
            (GearKind::EscapeWheel, _) if spec.teeth > 0 => Some(LeadCurve::Steps {
                period: PI,
                steps: vec![PI / spec.teeth as f64],
                start: 0.0,
            }),
            (
                GearKind::CountWheel,
                Some(Mechanism::CountWheel {
                    counts,
                    strike_angle,
                }),
            ) => {
                let mut steps = Vec::new();
                for c in counts {
                    steps.extend(std::iter::repeat_n(*strike_angle, *c as usize));
                    steps.push(0.0);
                }
                Some(LeadCurve::Steps {
                    period: TAU,
                    steps,
                    start: 0.0,
                })
            }
            _ => None,
        }
    }

    /// カムの諸元から。
    pub fn from_cam(spec: &CamSpec) -> Self {
        LeadCurve::Cam {
            segments: spec.segments.clone(),
            slide: spec.follower == Follower::Translating,
        }
    }

    /// 自在継手の諸元から(出力の軸。クラッチは `None`)。
    pub fn from_coupling(spec: &CouplingSpec) -> Option<Self> {
        (spec.kind == CouplingKind::UniversalJoint).then_some(LeadCurve::Universal {
            shaft_angle: spec.shaft_angle,
            cross: false,
        })
    }

    /// 使う人に見せる名前。
    pub fn label(&self) -> &'static str {
        match self {
            LeadCurve::Geneva { .. } => "ゼネバ車",
            LeadCurve::Steps { .. } => "段送り",
            LeadCurve::Cam { .. } => "カム",
            LeadCurve::Universal { cross: false, .. } => "自在継手",
            LeadCurve::Universal { cross: true, .. } => "自在継手の十字",
        }
    }

    /// 値が長さ(スライダのジョイント)か。偽なら角(回転のジョイント)。
    pub fn slide(&self) -> bool {
        matches!(self, LeadCurve::Cam { slide: true, .. })
    }

    /// 曲線の値が使えるか。使えなければ理由。
    pub fn check(&self) -> Result<(), String> {
        let ok = |c: bool, why: &str| if c { Ok(()) } else { Err(why.to_string()) };
        match self {
            LeadCurve::Geneva {
                slots,
                drive_radius,
                center_distance,
                ..
            } => {
                ok(*slots >= 3, "ゼネバ車の溝は 3 つ以上にしてください")?;
                ok(
                    *drive_radius > 0.0 && drive_radius < center_distance,
                    "ゼネバ車の駆動車のピンの半径は、軸の間より小さい正の値にしてください",
                )
            }
            LeadCurve::Steps { period, steps, .. } => {
                ok(*period > 0.0, "段送りの区切りの角が 0 以下です")?;
                ok(!steps.is_empty(), "段送りの表が空です")
            }
            LeadCurve::Cam { segments, .. } => ok(
                segments.iter().map(|s| s.span).sum::<f64>() > 0.0,
                "カムの変位の線図の区間の角の和が 0 です",
            ),
            LeadCurve::Universal { shaft_angle, .. } => ok(
                shaft_angle.abs() < FRAC_PI_2 - 1e-6,
                "自在継手の交わる角は 90° より小さくしてください",
            ),
        }
    }

    /// 連動元の角 `x`(ラジアン)の時の値(内部の単位)。連動元が 0 の時は 0。
    pub fn at(&self, x: f64) -> f64 {
        match self {
            LeadCurve::Geneva { start, .. } | LeadCurve::Steps { start, .. } => {
                self.shape(x + start) - self.shape(*start)
            }
            _ => self.shape(x) - self.shape(0.0),
        }
    }

    /// 曲線そのもの(連動元の角を始めの角で動かさない)。
    fn shape(&self, x: f64) -> f64 {
        match self {
            LeadCurve::Geneva {
                slots,
                drive_radius,
                center_distance,
                ..
            } => geneva(*slots, drive_radius / center_distance, x),
            LeadCurve::Steps { period, steps, .. } => stepped(*period, steps, x),
            LeadCurve::Cam { segments, .. } => cam_displacement(segments, x),
            LeadCurve::Universal { shaft_angle, cross } => {
                if *cross {
                    // 十字の振れ: tan ψ = tan β sin θ₁(1 回りで元に戻る)
                    (shaft_angle.sin() * x.sin()).atan2(shaft_angle.cos())
                } else {
                    universal_output(*shaft_angle, x)
                }
            }
        }
    }

    /// 連動する側の値から連動元を決めない理由(使う人に見せる文)。
    pub fn reverse_refusal(&self) -> String {
        match self {
            LeadCurve::Geneva { .. } | LeadCurve::Steps { .. } => format!(
                "{}の連動は、止まっている間の連動元の角が 1 つに決まらないので、連動する側からは動かせません(連動元のジョイントを動かしてください)",
                self.label()
            ),
            LeadCurve::Cam { .. } => "カムの連動は、同じ変位になるカムの角が 2 つ以上あるので、従節の側からは動かせません(カムのジョイントを動かしてください)".into(),
            LeadCurve::Universal { .. } => format!(
                "{}の値は入力の軸の角から決まるので、こちらからは動かせません(入力の軸のジョイントを動かしてください)",
                self.label()
            ),
        }
    }
}

/// ゼネバ車の角(駆動車の角 `x`。0 はピンがゼネバ車の中心を向く時)。係合の間は
/// tan φ = sin θ / (C/R − cos θ)、係合の外は止まる。駆動車 1 回りで 2π / 溝の数。
/// R/C が溝の数に合っていない形でも、係合の終わりでちょうど半ピッチになるよう係合の間を縮める。
fn geneva(slots: u32, rc: f64, x: f64) -> f64 {
    let half = PI / slots.max(1) as f64;
    let rc = rc.clamp(1e-9, 1.0 - 1e-9);
    let enter = rc.acos();
    let raw = |t: f64| t.sin().atan2(1.0 / rc - t.cos());
    let scale = half / raw(enter);
    let t = x + PI;
    let k = (t / TAU).floor();
    let local = t - k * TAU - PI;
    let phi = if local.abs() <= enter {
        raw(local) * scale
    } else {
        half * local.signum()
    };
    k * 2.0 * half + phi
}

/// 段送り。連動元が `period` 進むごとに表の次の量だけ、区切りの始めの [`STEP_MOVE`] の間に進む。
fn stepped(period: f64, steps: &[f64], x: f64) -> f64 {
    if steps.is_empty() || period <= 0.0 {
        return 0.0;
    }
    let len = steps.len() as f64;
    let total: f64 = steps.iter().sum();
    let n = (x / period).floor();
    let u = x / period - n;
    let cycles = (n / len).floor();
    let i = ((n - cycles * len) as usize).min(steps.len() - 1);
    let before: f64 = steps[..i].iter().sum();
    let moved = if u >= STEP_MOVE {
        1.0
    } else {
        MotionLaw::Cycloidal.ratio(u / STEP_MOVE)
    };
    cycles * total + before + steps[i] * moved
}

/// 自在継手の出力の角(tan θ₂ = tan θ₁ / cos β)。1 回りごとに入力と同じ角に戻り、途中で飛ばない。
fn universal_output(shaft_angle: f64, input: f64) -> f64 {
    let turns = (input / TAU).floor();
    let a = input - turns * TAU;
    let b = a.sin().atan2(a.cos() * shaft_angle.cos());
    turns * TAU + b.rem_euclid(TAU)
}

#[cfg(test)]
#[path = "curve_tests.rs"]
mod tests;
