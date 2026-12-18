//! 輪を閉じるジョイント(`asm.closing_joint@1`)。
//!
//! 四節リンクやスライダクランクのように部品が輪になってつながる時、輪の最後の 1 か所を、土台から
//! 順に置く木の枝(ジョイント)ではなくこの機能でつなぐ。位置のままのジョイントの操作で、動かす
//! 部品がもう別のジョイントで動いている時(輪になる時)は、自動でこれになる([`find`])。
//!
//! - 作る時に輪を見つけてデータに持つ: 輪の根(土台の部品 B と動く部品 C を両方動かす前の
//!   ジョイント、`follows`)、根から B・C へ向かう輪のジョイント(`side_b`・`side_c`、根の側から順)、
//!   値を決めるジョイント(`drivers`。輪でいちばん先に作った動くジョイントと、連動するジョイント)、
//!   輪のジョイントで動くボディ(`riders`)。
//! - 計算では、輪のジョイントの動きを作った位置(値が全部 0)の座標で読み
//!   ([`crate::joint::JointAxes`])、輪の根の今の置き場所へ運んで [`closing::close`] で解く。値を
//!   決めたジョイントはその値のまま、ほかの輪のジョイントの値(輪で決まる値)と、閉じるジョイントの
//!   値を解く。輪は作った位置(値が全部 0)で閉じている物として、駆動する値を 0 から少しずつ進める。
//! - 前の機能を書き換えない: 輪のジョイントは自分の式の値で部品を置き、この機能が各ボディを、解いた
//!   値の位置との差で動かす(剛性グループと同じ。コアの [`kmb_core::MOVED`])。輪で決まる
//!   ジョイントの式の値は解き始めの値になる(閉じる形が 2 つある時に、どちらを採るか)。消すと元の
//!   木の動きに戻る。
//! - 輪のジョイントの今の様子(出力 `drive`)は、解いた値と動いた軸に置き換える(後ろの連動・
//!   ジョイントの一覧が読む)。
//! - 後ろのジョイントの土台が輪の部品の時は、その `follows` にこの機能も入れ([`crate::rigid::movers`])、
//!   出力 `transform` のうち、その部品を動かす輪のジョイントの組の差を掛ける([`RingMoves::pick`])。
//! - 閉じない時(届かない寸法・動けない位置・2 つ以上の駆動の食い違い)は、黙って近くに置かずに
//!   誤りにする。輪の部品は前のジョイントの位置のままで、下流だけが誤りになる。

use crate::closing::{self, Gap, Ring, closing_axes};
use crate::joint::{
    AXES_SLOT, DriveBy, Frame, JointAxes, JointKind, KINDS, apply_dir, attached_inputs,
    follows_pose, moved_value, mul, perpendicular, rigid_inverse,
};
use crate::part::{Attached, Part, attached_to, heir_before};
use crate::{JOINT, Joint, rigid};
use kmb_cad::{body_of, kernel_err, output, parse};
use kmb_core::kernel::{self as k, Matrix4, P3};
use kmb_core::{
    Context, Descriptor, Edit, EvalCtx, EvalError, Feature, FeatureId, Field, InputRef, Outcome,
    Outputs, Registry, Value, add_warnings, body_root, category, moved_output_slot, moved_slot,
};
use kmb_interchange::animation::DRIVE_SLOT;
use kmb_interchange::animation::ring::{
    RING_PLAN_SLOT, RingJoint, RingPlan, RingSolve, RingSolver,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const CLOSING_JOINT: &str = "asm.closing_joint@1";
/// 出力 `transform` の型(輪のジョイントの組ごとの、輪を閉じた位置との差)。
pub const RING_MOVES_TYPE: &str = "asm.ring_moves@1";
/// 輪を閉じた値の出力の名前と型(ジョイントの一覧と、後の表示が読む)。
pub const RING_SLOT: &str = "ring";
pub const RING_TYPE: &str = "asm.ring_values@1";

/// 例: `{"kind": "revolute", "moving": {"kind": "body", "root": 9}, "base": {"kind": "body",
/// "root": 6}, "frame": {...}, "base_frame": {...}, "side_b": [20, 21], "side_c": [22],
/// "drivers": [20], "riders": [{"body": 5, "with": [20]}, {"body": 6, "with": [20, 21]},
/// {"body": 9, "with": [22]}]}`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosingJoint {
    /// つないだ所で動ける向き(ジョイントと同じ種類)
    #[serde(default)]
    pub kind: JointKind,
    /// 動く部品 C
    pub moving: Part,
    /// 土台の部品 B(`None` なら地面)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Part>,
    /// つないだ所の原点(C の作った位置の座標。C を動かすジョイントの値が全部 0 の時)
    pub frame: Frame,
    /// 同じ原点の、B の作った位置の座標
    pub base_frame: Frame,
    /// 輪の根を動かす前のジョイント・剛性グループ(B と C を両方動かす物。タイムラインの順)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follows: Vec<FeatureId>,
    /// 輪の根から B へ向かう輪のジョイント(根の側から順)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub side_b: Vec<FeatureId>,
    /// 輪の根から C へ向かう輪のジョイント(根の側から順)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub side_c: Vec<FeatureId>,
    /// 値を決める輪のジョイント(作った時に決めた物。輪でいちばん先に作った値で動かすジョイントと、
    /// 連動するジョイント。今の値を決める側は [`ClosingJoint::drivers_with`])
    pub drivers: Vec<FeatureId>,
    /// 欄「動かす側のジョイント」で選んだ、値で動かす輪のジョイント(空なら `drivers`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<FeatureId>,
    /// 輪のジョイントで動くボディ(作った時の最後の機能)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub riders: Vec<Rider>,
}

/// 輪のジョイントで動くボディ 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rider {
    pub body: FeatureId,
    /// このボディを動かす輪のジョイント(どちらかの側の、根の側から順)
    pub with: Vec<FeatureId>,
    /// ボディと一緒に動かす作業物とスケッチ
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attached: Vec<Attached>,
}

/// 出力 `transform`: 輪のジョイントの組ごとの、輪を閉じた位置との差(世界座標)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RingMoves {
    /// 輪のジョイント全部
    pub joints: Vec<FeatureId>,
    pub moves: Vec<RingMove>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RingMove {
    /// この差で動く部品を動かす輪のジョイント
    pub with: Vec<FeatureId>,
    pub transform: Matrix4,
}

impl RingMoves {
    pub fn to_value(&self) -> Value {
        Value::Custom {
            type_key: RING_MOVES_TYPE.into(),
            data: json!(self),
        }
    }

    pub fn from_value(v: &Value) -> Option<RingMoves> {
        match v {
            Value::Custom { type_key, data } if type_key == RING_MOVES_TYPE => {
                serde_json::from_value(data.clone()).ok()
            }
            _ => None,
        }
    }

    /// 土台の置き場所に `follows` を掛ける部品の差: `follows` に入っている輪のジョイントの組と
    /// 同じ組の差。輪の部品でなければ(組が空なら)単位行列。
    pub fn pick(&self, follows: &[FeatureId]) -> Option<Matrix4> {
        let mine: Vec<FeatureId> = self
            .joints
            .iter()
            .filter(|j| follows.contains(j))
            .copied()
            .collect();
        if mine.is_empty() {
            return Some(k::IDENTITY);
        }
        self.moves
            .iter()
            .find(|m| m.with.len() == mine.len() && m.with.iter().all(|j| mine.contains(j)))
            .map(|m| m.transform)
    }
}

/// 出力 `ring`: 輪を閉じた値(内部の単位)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RingValues {
    /// 輪のジョイントごとの値([`JointAxes::axes`] の順)
    pub joints: Vec<(FeatureId, Vec<f64>)>,
    /// 閉じるジョイントの値([`closing_axes`] の順)
    pub closing: Vec<f64>,
    /// 輪だけでは決まらない動きのある輪のジョイント
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undetermined: Vec<FeatureId>,
}

impl RingValues {
    pub fn from_value(v: &Value) -> Option<RingValues> {
        match v {
            Value::Custom { type_key, data } if type_key == RING_TYPE => {
                serde_json::from_value(data.clone()).ok()
            }
            _ => None,
        }
    }
}

/// 輪の解き手に渡す形と、輪のジョイントごとの `ring.axes` の番号の範囲。
struct Built {
    ring: Ring,
    /// (ジョイント, B の側なら 0・C の側なら 1, `ring.axes` の番号の範囲, 読んだ動き)
    joints: Vec<(FeatureId, usize, std::ops::Range<usize>, JointAxes)>,
    /// 文書の値(輪のジョイントの式の値。`ring.axes` の順)
    doc: Vec<f64>,
}

fn moved_frame(m: &Matrix4, f: &Frame) -> Frame {
    Frame {
        origin: k::transform_point(m, f.origin),
        z: apply_dir(m, f.z),
        x: apply_dir(m, f.x),
    }
}

fn near_identity(m: &Matrix4) -> bool {
    (0..4).all(|i| (0..4).all(|j| (m[i][j] - k::IDENTITY[i][j]).abs() < 1e-12))
}

impl ClosingJoint {
    fn ring_joints(&self) -> impl Iterator<Item = &FeatureId> {
        self.side_b.iter().chain(&self.side_c)
    }

    /// 輪の解き手に渡す形。輪のジョイントの動きは、根の側から順に、前の輪のジョイントの合わせる
    /// 動きを掛けた座標で読み、輪の根の今の置き場所 `root` へ運ぶ。
    fn build(
        &self,
        ctx: &EvalCtx<'_>,
        root: &Matrix4,
        drivers: &[FeatureId],
    ) -> Result<Built, EvalError> {
        let (mut axes, mut drive, mut start, mut doc) = (vec![], vec![], vec![], vec![]);
        let mut joints = Vec::new();
        let mut sides: [Vec<usize>; 2] = Default::default();
        let mut ends = [k::IDENTITY; 2];
        for (s, side) in [&self.side_b, &self.side_c].into_iter().enumerate() {
            let mut to = *root;
            for j in side {
                let a = JointAxes::from_value(ctx.output(*j, AXES_SLOT)?).ok_or_else(|| {
                    EvalError::InvalidData(format!("輪の中の {j} はジョイントではありません"))
                })?;
                let n = axes.len();
                let driven = drivers.contains(j);
                for (x, v) in a.axes.iter().zip(&a.values) {
                    axes.push(x.moved(&to));
                    doc.push(*v);
                    drive.push(driven.then_some(*v));
                    start.push(if driven { 0.0 } else { *v });
                    sides[s].push(axes.len() - 1);
                }
                to = mul(&to, &a.place);
                joints.push((*j, s, n..axes.len(), a));
            }
            ends[s] = to;
        }
        let frame = moved_frame(&ends[0], &self.base_frame);
        let frame_c = moved_frame(&ends[1], &self.frame);
        // 向きの食い違いを mm にそろえる長さ: 回る軸の点と原点の広がり
        let pts: Vec<P3> = axes
            .iter()
            .filter(|a| !a.slide)
            .map(|a| a.origin)
            .chain([frame.origin, frame_c.origin])
            .collect();
        let mut size: f64 = 0.0;
        for a in &pts {
            for b in &pts {
                let d = k::sub(*a, *b);
                size = size.max(k::dot(d, d).sqrt());
            }
        }
        let [side_b, side_c] = sides;
        Ok(Built {
            ring: Ring {
                axes,
                drive,
                start,
                side_b,
                side_c,
                frame,
                frame_c,
                closing: closing_axes(self.kind),
                size: size.max(1.0),
            },
            joints,
            doc,
        })
    }

    /// 今の値を決める輪のジョイント。`info` は輪のジョイントの (動くか, 値の決め方が「輪で決まる」か,
    /// 連動するか)。
    ///
    /// - 値で動かす側: 欄「動かす側のジョイント」で選んだ物、空なら作った時に決めた物(連動しない物)。
    ///   値の決め方を「輪で決まる」にしたジョイントは外す。1 つも残らなければ、「輪で決まる」でない
    ///   動くジョイントのうち、いちばん先に作った物。
    /// - 連動するジョイントは、いつも値を決める側(値は連動元から決まる)。
    pub fn drivers_with(
        &self,
        info: impl Fn(FeatureId) -> Option<(bool, bool, bool)>,
    ) -> Vec<FeatureId> {
        let ring: Vec<FeatureId> = self.ring_joints().copied().collect();
        let linked = |j: &FeatureId| info(*j).is_some_and(|(_, _, l)| l);
        let free = |j: &FeatureId| info(*j).is_some_and(|(m, r, l)| m && !r && !l);
        let mut own: Vec<FeatureId> = match self.driver.filter(|d| ring.contains(d)) {
            Some(d) => vec![d],
            None => self
                .drivers
                .iter()
                .filter(|j| !linked(j))
                .copied()
                .collect(),
        };
        own.retain(|j| free(j));
        if own.is_empty() {
            // タイムラインの機能の番号は作った順に増える
            own.extend(ring.iter().filter(|j| free(j)).min().copied());
        }
        own.extend(ring.iter().filter(|j| linked(j)).copied());
        own
    }

    fn not_closed(&self, g: Gap, drivers: &[FeatureId]) -> EvalError {
        let how = format!(
            "離れ {:.1} mm・向きの食い違い {:.1} 度",
            g.distance, g.angle_deg
        );
        if g.reached <= 0.0 {
            return EvalError::InvalidData(format!(
                "輪が閉じません({how})。作った位置(輪のジョイントの値が 0)で、つないだ所が離れています"
            ));
        }
        let names: Vec<String> = drivers.iter().map(|d| d.to_string()).collect();
        EvalError::InvalidData(format!(
            "輪が閉じません({how})。動かす側のジョイント {} を決めた値の {:.0}% まで動かした所で閉じなくなりました(寸法が届かない値か、動けない位置です)",
            names.join("・"),
            g.reached * 100.0
        ))
    }
}

impl Feature for ClosingJoint {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut v: Vec<InputRef> = self
            .follows
            .iter()
            .map(|j| output(*j, "transform"))
            .collect();
        v.extend(self.ring_joints().map(|j| output(*j, AXES_SLOT)));
        v.extend(self.riders.iter().map(|r| output(r.body, "body")));
        for r in &self.riders {
            v.extend(attached_inputs(&r.attached));
        }
        Ok(v)
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        // 輪のジョイントの (動くか, 輪で決まるか, 連動するか)
        let info = |j: FeatureId| {
            let a = JointAxes::from_value(ctx.output(j, AXES_SLOT).ok()?)?;
            let linked = a.drive.as_ref().is_some_and(|d| d.lead.is_some());
            Some((!a.axes.is_empty(), a.by_ring, linked))
        };
        let drivers = self.drivers_with(info);
        if drivers.is_empty() {
            return Err(EvalError::InvalidData(
                "輪の値を決めるジョイントがありません(輪のジョイントのどれかの値の決め方を「値で動かす」にしてください)".into(),
            ));
        }
        let root = follows_pose(&self.follows, |j| ctx.output(j, "transform").ok())
            .map_err(|j| EvalError::InvalidData(format!("{j} の動きが読めません")))?;
        let built = self.build(ctx, &root, &drivers)?;
        let ring = &built.ring;
        let closed = closing::close(ring).map_err(|g| self.not_closed(g, &drivers))?;
        // 文書の値で置かれた位置から、解いた値の位置への差(世界座標)
        let delta = |idx: &[usize]| {
            mul(
                &ring.side_motion(idx, &closed.values),
                &rigid_inverse(&ring.side_motion(idx, &built.doc)),
            )
        };
        let axes_of = |with: &[FeatureId]| -> Vec<usize> {
            built
                .joints
                .iter()
                .filter(|(j, ..)| with.contains(j))
                .flat_map(|(_, _, r, _)| r.clone())
                .collect()
        };
        let mut out = Outputs::new();
        let mut warnings = Vec::new();
        let mut moves: Vec<RingMove> = Vec::new();
        for r in &self.riders {
            let m = delta(&axes_of(&r.with));
            if !near_identity(&m) {
                let h = ctx
                    .kernel()
                    .transform(body_of(ctx, r.body)?, &m, "")
                    .map_err(kernel_err)?;
                out.insert(moved_slot(r.body), Value::Shape(h));
                for a in &r.attached {
                    for slot in &a.slots {
                        if let Some(v) = moved_value(ctx.output(a.feature, slot)?, &m) {
                            out.insert(moved_output_slot(a.feature, slot), v);
                        }
                    }
                }
            }
            if !moves.iter().any(|x| x.with == r.with) {
                moves.push(RingMove {
                    with: r.with.clone(),
                    transform: m,
                });
            }
        }
        // 輪のジョイントの今の様子: 値は解いた値、軸は前の輪のジョイントで動いた先
        let mut values = Vec::new();
        for (n, (j, s, range, a)) in built.joints.iter().enumerate() {
            let before: Vec<FeatureId> = built.joints[..n]
                .iter()
                .filter(|(_, s2, ..)| s2 == s)
                .map(|(j2, ..)| *j2)
                .collect();
            let mut with = before.clone();
            with.push(*j);
            values.push((*j, closed.values[range.clone()].to_vec()));
            let (Some(mut d), Some(main)) = (a.drive.clone(), a.main) else {
                continue;
            };
            let (pre, all) = (delta(&axes_of(&before)), delta(&axes_of(&with)));
            d.value = closed.values[range.start + main];
            d.origin = k::transform_point(&all, d.origin);
            d.axis = apply_dir(&pre, d.axis);
            for f in &mut d.dofs {
                f.origin = k::transform_point(&pre, f.origin);
                f.axis = apply_dir(&pre, f.axis);
            }
            if !drivers.contains(j)
                && (d.min.is_some_and(|l| d.value < l - 1e-9)
                    || d.max.is_some_and(|h| d.value > h + 1e-9))
            {
                warnings.push(format!(
                    "輪で決まる {j} の値が、そのジョイントの下限と上限の範囲の外です"
                ));
            }
            out.insert(moved_output_slot(*j, DRIVE_SLOT), d.to_value());
        }
        let undetermined: Vec<FeatureId> = built
            .joints
            .iter()
            .filter(|(_, _, r, _)| closed.undetermined.iter().any(|i| r.contains(i)))
            .map(|(j, ..)| *j)
            .collect();
        if !undetermined.is_empty() {
            let names: Vec<String> = undetermined.iter().map(|j| j.to_string()).collect();
            warnings.push(format!(
                "輪だけでは決まらない動きがあります({})。前の位置から動きのいちばん小さい所に置きました",
                names.join("・")
            ));
        }
        out.insert(
            "transform".into(),
            RingMoves {
                joints: self.ring_joints().copied().collect(),
                moves,
            }
            .to_value(),
        );
        out.insert(
            RING_SLOT.into(),
            Value::Custom {
                type_key: RING_TYPE.into(),
                data: json!(RingValues {
                    joints: values,
                    closing: closed.closing.clone(),
                    undetermined,
                }),
            },
        );
        out.insert(
            RING_PLAN_SLOT.into(),
            plan(&built, &closed, &drivers).to_value(),
        );
        add_warnings(&mut out, warnings);
        Ok(out)
    }
}

/// 速い表示が輪を閉じ直すのに使う輪の形(kmb-interchange の型)。
fn plan(built: &Built, closed: &closing::Closed, drivers: &[FeatureId]) -> RingPlan {
    let r = &built.ring;
    RingPlan {
        axes: r.axes.clone(),
        values: closed.values.clone(),
        joints: built
            .joints
            .iter()
            .map(|(j, _, range, a)| RingJoint {
                joint: *j,
                start: range.start,
                end: range.end,
                main: a.main,
                driver: drivers.contains(j),
            })
            .collect(),
        side_b: r.side_b.clone(),
        side_c: r.side_c.clone(),
        frame_b: r.frame.matrix(),
        frame_c: r.frame_c.matrix(),
        closing: r.closing.clone(),
        closing_values: closed.closing.clone(),
        size: r.size,
    }
}

fn frame_of(m: &Matrix4) -> Frame {
    let col = |j: usize| [m[0][j], m[1][j], m[2][j]];
    Frame {
        origin: col(3),
        z: col(2),
        x: col(0),
    }
}

/// 速い表示の輪の解き手([`RingSolve`])。再計算と同じ [`closing`] の解き方で、今の値から解き始める。
struct Solver;

impl RingSolve for Solver {
    fn close(&self, plan: &RingPlan, drive: &[Option<f64>]) -> Option<Vec<f64>> {
        if drive.len() != plan.axes.len() || plan.values.len() != plan.axes.len() {
            return None;
        }
        let ring = Ring {
            axes: plan.axes.clone(),
            drive: drive.to_vec(),
            start: plan.values.clone(),
            side_b: plan.side_b.clone(),
            side_c: plan.side_c.clone(),
            frame: frame_of(&plan.frame_b),
            frame_c: frame_of(&plan.frame_c),
            closing: plan.closing.clone(),
            size: plan.size,
        };
        closing::close_as_far(&ring, &plan.closing_values).map(|c| c.values)
    }
}

pub fn descriptor() -> Descriptor {
    Descriptor::new(CLOSING_JOINT, category::SOLID, "輪を閉じるジョイント")
        .role(kmb_interchange::role::kind::JOINT)
        .icon("joint")
        .hint("輪になってつながる部品(四節リンク・スライダクランクなど)の、輪の最後のつなぎ。輪の中で値を決めていないジョイントの値を、輪が閉じるように決める")
        .aliases("わをとじる 輪を閉じる わ 輪 りんく リンク よんせつ 四節 くらんく クランク すらいだくらんく スライダクランク じょいんと ジョイント loop closing joint")
        .field(Field::choice("kind", "種類", KINDS).help(
            "つないだ所で動ける向き。回転は軸のまわりに回り、スライダは軸の向きに動く(ジョイントと同じ)",
        ))
        .field(
            Field::opt_output("driver", "動かす側のジョイント", DRIVE_SLOT).help(
                "輪の中で値を決めるジョイント。ほかの輪のジョイントの値は輪で決まる。空なら輪でいちばん先に作ったジョイント",
            ),
        )
        .no_raw_editor()
}

pub fn register(reg: &mut Registry) {
    reg.register_described(descriptor(), |d| Ok(Box::new(parse::<ClosingJoint>(d)?)));
    reg.provide(std::sync::Arc::new(RingSolver(Box::new(Solver))));
}

/// 輪の中のジョイント `id` の欄に出す要約: 値が輪で決まるなら、輪を閉じた今の値と動かす側の
/// ジョイント(欄の値は解き始めの値なので、今の値はここで読む)。値の決め方が「輪で決まる」なのに
/// 輪の中に無ければ、欄の値で動かすこと。
pub fn summary(cx: &Context<'_>, id: FeatureId) -> Option<String> {
    let name = |f: FeatureId| cx.data.feature(f).map_or(String::new(), |e| e.name.clone());
    let closings = closing_data(cx);
    let Some((cid, c)) = closings
        .iter()
        .find(|(_, c)| c.ring_joints().any(|j| *j == id))
    else {
        let marked = joints(cx)
            .iter()
            .any(|(j, d)| *j == id && d.drive_by == DriveBy::Ring);
        return marked.then(|| {
            "値の決め方は「輪で決まる」ですが、輪を閉じるジョイントがありません。欄の値の位置に置きます".into()
        });
    };
    let drivers = drivers_of(cx, c);
    if drivers.contains(&id) {
        return Some(format!("輪を動かす側({} が輪を閉じる)", name(*cid)));
    }
    let now = kmb_interchange::animation::drive_of(cx.report, id).map_or_else(String::new, |d| {
        if d.slide {
            format!("。今 {:.3} mm", d.value)
        } else {
            format!("。今 {:.3} deg", d.value.to_degrees())
        }
    });
    let by: Vec<String> = drivers.iter().map(|d| name(*d)).collect();
    Some(format!(
        "輪で決まる{now}(動かす側: {}。替えるには {} の「動かす側のジョイント」)",
        by.join("・"),
        name(*cid)
    ))
}

/// 閉じるジョイント `c` の、今の値を決める輪のジョイント([`ClosingJoint::drivers_with`])。
pub fn drivers_of(cx: &Context<'_>, c: &ClosingJoint) -> Vec<FeatureId> {
    let js = joints(cx);
    c.drivers_with(|id| {
        let (_, j) = js.iter().find(|(j, _)| *j == id)?;
        Some((
            j.kind != JointKind::Rigid,
            j.drive_by == DriveBy::Ring,
            j.linked().is_some(),
        ))
    })
}

/// ジョイント `id` が、輪の中で値が輪で決まるジョイントか(抑制していない輪を閉じるジョイントの輪の中で、
/// 値を決める側でない)。
pub fn by_ring(cx: &Context<'_>, id: FeatureId) -> bool {
    closing_data(cx)
        .iter()
        .any(|(_, c)| c.ring_joints().any(|j| *j == id) && !drivers_of(cx, c).contains(&id))
}

/// 文書の輪を閉じるジョイント(抑制していない物)とそのデータ(タイムラインの順)。
pub fn closing_data(cx: &Context<'_>) -> Vec<(FeatureId, ClosingJoint)> {
    cx.data
        .features
        .iter()
        .filter(|f| f.type_id == CLOSING_JOINT && !f.suppressed)
        .filter_map(|f| {
            Some((
                f.id,
                serde_json::from_value::<ClosingJoint>(f.data.clone()).ok()?,
            ))
        })
        .collect()
}

fn joints(cx: &Context<'_>) -> Vec<(FeatureId, Joint)> {
    cx.data
        .features
        .iter()
        .filter(|f| f.type_id == JOINT && !f.suppressed)
        .filter_map(|f| Some((f.id, serde_json::from_value::<Joint>(f.data.clone()).ok()?)))
        .collect()
}

fn moved_roots(cx: &Context<'_>, j: &Joint) -> Vec<FeatureId> {
    j.bodies
        .iter()
        .map(|b| body_root(cx.data, cx.registry, *b))
        .collect()
}

/// 部品の木の根: 地面か、ジョイントで動かないボディ(最初に作った機能)。
#[derive(Debug, PartialEq)]
enum Anchor {
    Ground,
    Bodies(Vec<FeatureId>),
}

/// ボディ `roots` の部品を動かす前のジョイントを土台の側へたどった、木の根。
fn anchor(cx: &Context<'_>, roots: &[FeatureId], depth: usize) -> Anchor {
    let mut roots = roots.to_vec();
    roots.sort();
    let movers = rigid::movers(cx, &roots);
    let js = joints(cx);
    let groups = rigid::group_data(cx);
    // 動かす物のどれか 1 つの土台をたどる(同じ木の中なら、どれをたどっても同じ根に着く)。剛性グループは
    // グループを動かす前のジョイントをたどる
    let first = movers.iter().find_map(|id| {
        js.iter()
            .find(|(j, _)| j == id)
            .map(|(_, j)| j.base.clone())
            .or_else(|| {
                let (_, g) = groups.iter().find(|(g, _)| g == id)?;
                g.follows
                    .iter()
                    .find_map(|f| js.iter().find(|(j, _)| j == f).map(|(_, j)| j.base.clone()))
            })
    });
    match first {
        // 輪がもう閉じていない古い文書などで、たどる先が尽きない時は、そこを根と見る
        _ if depth > 64 => Anchor::Bodies(roots),
        None => Anchor::Bodies(roots),
        Some(None) => Anchor::Ground,
        Some(Some(b)) => anchor(cx, &b.roots(cx.data), depth + 1),
    }
}

/// 部品 `moving` を部品 `base`(なければ地面)に、軸 `at`(点と向き。今の位置の世界座標)でつなぐと
/// 輪になるなら、その輪を閉じるジョイント。輪にならなければ `None`。
///
/// 輪になるのは、動かす部品と土台が同じ根(地面か、ジョイントで動かないボディ)から出ていて、動かす部品が
/// 土台を動かさないジョイントでもう動いているか、土台が動かす部品の先にある時。B と C を根から動かす
/// 前のジョイントをたどり、両方を動かす物を輪の根、残りを 2 本の枝(輪のジョイント)にする。動かす
/// 部品の根が別のボディなら輪ではなく、動かす部品の木を新しい土台につなぐ(ふつうのジョイント)。
pub(crate) fn find(
    cx: &Context<'_>,
    moving: &Part,
    base: Option<&Part>,
    at: (P3, P3),
) -> Result<Option<ClosingJoint>, String> {
    let data = cx.data;
    let mroots = moving.roots(data);
    let broots = base.map_or_else(Vec::new, |b| b.roots(data));
    let mc = rigid::movers(cx, &mroots);
    let mb = if broots.is_empty() {
        Vec::new()
    } else {
        rigid::movers(cx, &broots)
    };
    let common: Vec<FeatureId> = mc.iter().filter(|j| mb.contains(j)).copied().collect();
    let side_c: Vec<FeatureId> = mc.iter().filter(|j| !common.contains(j)).copied().collect();
    let side_b: Vec<FeatureId> = mb.iter().filter(|j| !common.contains(j)).copied().collect();
    // 2 本の枝が同じ根(地面か、ジョイントで動かないボディ)から出ていなければ輪ではない(動かす部品の
    // 木を、新しい土台の下へ付け替えるだけ)
    let same_root =
        anchor(cx, &mroots, 0) == base.map_or(Anchor::Ground, |_| anchor(cx, &broots, 0));
    if !same_root || (side_c.is_empty() && side_b.is_empty()) {
        return Ok(None);
    }
    let js = joints(cx);
    let joint = |id: &FeatureId| js.iter().find(|(j, _)| j == id).map(|(_, j)| j);
    let name_of = |id: FeatureId| data.feature(id).map_or(String::new(), |e| e.name.clone());
    for j in side_b.iter().chain(&side_c) {
        if joint(j).is_none() {
            return Err(format!(
                "輪の中に {} があります。輪はジョイントだけでつないだ物を閉じられます(剛性グループや、別の輪で決まる部品を間に挟まないでください)",
                name_of(*j)
            ));
        }
    }
    // 根の側から順: 輪のジョイントのうち、そのジョイントの動く部品を動かす物の数が少ない順
    let at_index = |id: FeatureId| data.index_of(id).unwrap_or(usize::MAX);
    let root_first = |side: Vec<FeatureId>| -> Vec<FeatureId> {
        let depth = |id: &FeatureId| {
            let mine = joint(id).map_or_else(Vec::new, |j| j.moving.roots(data));
            side.iter()
                .filter(|s| {
                    let moved = joint(s).map_or_else(Vec::new, |j| moved_roots(cx, j));
                    mine.iter().any(|r| moved.contains(r))
                })
                .count()
        };
        let mut v = side.clone();
        v.sort_by_key(|id| (depth(id), at_index(*id)));
        v
    };
    let (side_b, side_c) = (root_first(side_b), root_first(side_c));
    let all: Vec<FeatureId> = side_b.iter().chain(&side_c).copied().collect();
    let first = all
        .iter()
        .filter(|id| joint(id).is_some_and(|j| j.kind != JointKind::Rigid && j.linked().is_none()))
        .min_by_key(|id| at_index(**id))
        .copied()
        .ok_or("輪の中に、値で動かすジョイントがありません(固定か、連動するジョイントだけです)")?;
    let mut drivers = vec![first];
    drivers.extend(
        all.iter()
            .filter(|id| joint(id).is_some_and(|j| j.linked().is_some()))
            .copied(),
    );
    // 輪のジョイントで動くボディと、それを動かす輪のジョイント
    let mut seen: Vec<FeatureId> = Vec::new();
    let mut riders = Vec::new();
    for side in [&side_b, &side_c] {
        for id in side {
            for r in joint(id).map_or_else(Vec::new, |j| moved_roots(cx, j)) {
                if seen.contains(&r) {
                    continue;
                }
                seen.push(r);
                let body = heir_before(data, cx.registry, cx.report, r, None);
                riders.push(Rider {
                    body,
                    with: side
                        .iter()
                        .filter(|s| joint(s).is_some_and(|j| moved_roots(cx, j).contains(&r)))
                        .copied()
                        .collect(),
                    attached: attached_to(data, cx.registry, cx.report, &[body]),
                });
            }
        }
    }
    // つないだ所の原点を、B と C それぞれの作った位置の座標へ戻す
    let world = Frame {
        origin: at.0,
        z: k::normalize(at.1),
        x: perpendicular(at.1),
    };
    let back = |ids: &[FeatureId]| rigid_inverse(&crate::Links::pose(cx, ids));
    let c = ClosingJoint {
        kind: JointKind::Revolute,
        moving: moving.clone(),
        base: base.cloned(),
        frame: moved_frame(&back(&mc), &world),
        base_frame: moved_frame(&back(&mb), &world),
        follows: common,
        side_b,
        side_c,
        drivers,
        riders,
        driver: None,
    };
    log::info!(
        "輪になるので、輪を閉じるジョイントにする(輪のジョイント B の側 {}・C の側 {}、値を決める物 {}、動くボディ {})",
        c.side_b.len(),
        c.side_c.len(),
        c.drivers.len(),
        c.riders.len()
    );
    Ok(Some(c))
}

/// 輪を閉じるジョイント `c` を足す変更(前の機能は直さない)。
pub(crate) fn insert(cx: &Context<'_>, c: &ClosingJoint) -> Result<Outcome, kmb_core::Problem> {
    let name = crate::joint_name(cx);
    Ok(Outcome::Change {
        label: format!("{name} を作成"),
        edits: vec![Edit::Insert {
            type_id: CLOSING_JOINT.into(),
            name,
            data: serde_json::to_value(c).map_err(|e| e.to_string())?,
        }],
    })
}
