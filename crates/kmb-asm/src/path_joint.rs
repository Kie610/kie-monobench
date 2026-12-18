//! 経路に沿って動くジョイント(`asm.path_joint@1`)と、クラッチで連動を入り切りする操作。
//!
//! 経路に沿って動くジョイントは、巻き掛け(鎖・ベルト・ロープ)の諸元が出す経路(ピッチ線、
//! [`BeltDrive::path`])の上を、鎖の環やベルトの印のボディを運ぶ。値は経路の上の距離(mm)で、値 0 の時が
//! 作った位置。閉じた経路では周を回る。環が何個も並ぶ時は、ボディごとに置いた距離(ずらし)を持ち、
//! 1 つの値で全部を動かす(環ごとにジョイントを作らない。[`Along`])。鎖の環は両端のローラーが経路に
//! 載ったまま進む(弦は鎖のピッチ)。
//!
//! 車の回転に合わせる時は、車を回す回転のジョイントを連動元にし、距離 = 車の回る角 × ピッチ円の半径に
//! する。向きは、経路が車に巻き付く向き([`BeltWheel::forward`])とジョイントの軸の向きで決める。
//! アニメーションとモーション スタディはほかの連動と同じ道([`anim::joint_poses_over`])で動かす。
//!
//! 機能の種類を新しく足したので、この種類を知らない前のアプリは、このジョイントとその下流だけを
//! 誤りにして文書を開き、データはそのまま書き戻す(ジョイントのデータの形は変えない)。
//!
//! クラッチで入り切りする操作は、クラッチの出力の軸を回すジョイントを入力の軸のジョイントに同じ
//! 速さで連動させ、クラッチの動く側を動かすスライダの値で入り切りする([`anim::LeadGate`])。しきい値は
//! 動く側が入りの向きに入りの量の半分だけ動いた所(歯が半分かみ合う所)。

use crate::anim::drives;
use crate::joint::{DriveBy, JOINT, Joint, JointKind};
use kmb_cad::{Exprs, body_of, expr_refs, kernel_err, length, output, parse, rename};
use kmb_core::kernel::{self as k};
use kmb_core::{
    Context, Descriptor, Edit, EvalCtx, EvalError, Feature, FeatureId, Field, Gesture, Handle,
    HandleChoice, InputRef, Outcome, Outputs, Payload, Problem, ProblemKind, RefKind, Registry,
    Value, category, moved_slot,
};
use kmb_interchange::animation::{self as anim, Along, DRIVE_SLOT, Drive};
use kmb_interchange::gear::{
    BELT_DRIVE_OUTPUT, BeltDrive, COUPLING_OUTPUT, CouplingKind, CouplingSpec,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const PATH_JOINT: &str = "asm.path_joint@1";
/// 操作「経路に沿って動かす」の ID。
pub const PATH_JOINT_ADD: &str = "asm.path_joint";
/// 操作「クラッチで入り切りする」の ID。
pub const CLUTCH_LINK: &str = "asm.clutch_link";

fn zero_mm() -> String {
    "0 mm".into()
}

/// 例: `{"belt": 7, "bodies": [7, 8, 9], "wheel_joint": 12, "wheel": 3}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathJoint {
    /// 経路を出す巻き掛けの機能
    pub belt: FeatureId,
    /// 経路に沿って動かすボディ(このジョイントの手前で受け継いだ機能)
    pub bodies: Vec<FeatureId>,
    /// 経路の上の距離(車に連動しない時)
    #[serde(default = "zero_mm")]
    pub distance: String,
    /// 連動する車を回す回転のジョイント
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel_joint: Option<FeatureId>,
    /// 連動する車(巻き掛けに掛けた車のボディの機能)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel: Option<FeatureId>,
    /// 進む向きを逆にする
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
}

impl Exprs for PathJoint {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        vec![&mut self.distance]
    }
}

impl PathJoint {
    fn belt_drive(&self, ctx: &EvalCtx<'_>) -> Result<BeltDrive, EvalError> {
        BeltDrive::from_value(ctx.output(self.belt, BELT_DRIVE_OUTPUT)?).ok_or_else(|| {
            EvalError::InvalidData(format!("機能 {} は巻き掛けではありません", self.belt))
        })
    }

    /// 車の回転に合わせる連動(距離 = 車の回る角 × ピッチ円の半径)。連動しなければ `None`。
    fn lead(&self, ctx: &EvalCtx<'_>, belt: &BeltDrive) -> Result<Option<anim::Lead>, EvalError> {
        let Some(joint) = self.wheel_joint else {
            return Ok(None);
        };
        let bad = |m: String| Err(EvalError::InvalidData(m));
        let leader: Drive = match ctx.output(joint, DRIVE_SLOT)? {
            Value::Custom { type_key, data } if type_key == anim::DRIVE_TYPE => {
                serde_json::from_value(data.clone())
                    .map_err(|e| EvalError::InvalidData(e.to_string()))?
            }
            _ => return bad(format!("連動元 {joint} は回転のジョイントではありません")),
        };
        if leader.slide {
            return bad(format!(
                "連動元 {joint} はスライダです(車を回す回転のジョイントを選んでください)"
            ));
        }
        let Some(w) = belt
            .wheels
            .iter()
            .find(|w| Some(FeatureId(w.feature)) == self.wheel)
            .or_else(|| belt.wheels.first().filter(|_| self.wheel.is_none()))
        else {
            return bad(format!(
                "車 {} は巻き掛けに掛けた車ではありません",
                self.wheel.map_or(0, |w| w.0)
            ));
        };
        // 車がジョイントの軸のまわりに正に回ると、巻き付いた所は車の軸のまわりに右ねじの向きに進む
        let along_axis = k::dot(leader.axis, k::normalize(w.spec.axis.direction)) >= 0.0;
        let mut sign = if along_axis == w.forward { 1.0 } else { -1.0 };
        if self.flip {
            sign = -sign;
        }
        Ok(Some(anim::Lead::one(joint, sign * w.spec.pitch_radius)))
    }
}

impl Feature for PathJoint {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut v: Vec<InputRef> = self.bodies.iter().map(|b| output(*b, "body")).collect();
        v.push(output(self.belt, BELT_DRIVE_OUTPUT));
        if let Some(j) = self.wheel_joint {
            v.push(output(j, DRIVE_SLOT));
        }
        for i in expr_refs(self)? {
            if !v.contains(&i) {
                v.push(i);
            }
        }
        Ok(v)
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        if self.bodies.is_empty() {
            return Err(EvalError::InvalidData("動かすボディがありません".into()));
        }
        let belt = self.belt_drive(ctx)?;
        let Some(path) = belt.path.clone() else {
            return Err(EvalError::InvalidData(
                "巻き掛けに経路がありません(巻き掛けを作り直してください)".into(),
            ));
        };
        path.check().map_err(EvalError::InvalidData)?;
        // ボディごとの、値 0 の時の経路の上の距離(ボディの外形の箱の真ん中にいちばん近い所)
        let mut offsets = Vec::with_capacity(self.bodies.len());
        for b in &self.bodies {
            let h = body_of(ctx, *b)?;
            let (lo, hi) = ctx.kernel().bounds(h).map_err(kernel_err)?;
            offsets.push(path.nearest(k::scale(k::add(lo, hi), 0.5)));
        }
        let along = Along {
            path,
            chord: belt.pitch(),
            offsets,
        };
        let lead = self.lead(ctx, &belt)?;
        let value = match &lead {
            Some(l) => {
                let leader = |j: FeatureId| match ctx.output(j, DRIVE_SLOT) {
                    Ok(Value::Custom { data, .. }) => serde_json::from_value::<Drive>(data.clone())
                        .ok()
                        .map(|d| d.value),
                    _ => None,
                };
                l.value(leader)
                    .ok_or_else(|| EvalError::InvalidData("連動元の値がありません".into()))?
            }
            None => length(ctx, &self.distance, "距離")?,
        };
        let mut out = Outputs::new();
        for (i, b) in self.bodies.iter().enumerate() {
            let m = along.carry(i, 0.0, value);
            if m != k::IDENTITY {
                let src = body_of(ctx, *b)?;
                let h = ctx.kernel().transform(src, &m, "").map_err(kernel_err)?;
                out.insert(moved_slot(*b), Value::Shape(h));
            }
        }
        let first = along.offsets.first().copied().unwrap_or(0.0);
        let (origin, axis) = along.path.at(first + value);
        let drive = Drive {
            slide: true,
            origin,
            axis,
            value,
            min: None,
            max: None,
            bodies: self.bodies.clone(),
            dofs: Vec::new(),
            lead,
            along: Some(along),
        };
        out.insert(DRIVE_SLOT.into(), drive.to_value());
        Ok(out)
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        rename(self, old, new)
    }
}

pub fn descriptor() -> Descriptor {
    Descriptor::new(PATH_JOINT, category::SOLID, "経路のジョイント")
        .role(kmb_interchange::role::kind::JOINT)
        .menu("組立")
        .icon("joint")
        .hint("鎖の環やベルトの印のボディを、巻き掛けの経路に沿って動かす。値は経路の上の距離")
        .aliases("けいろ 経路 くさり 鎖 べると ベルト ろーぷ ロープ おくり 送り chain belt path")
        .field(
            Field::output("belt", "巻き掛け", BELT_DRIVE_OUTPUT)
                .help("経路(ピッチ線)を出す巻き掛け"),
        )
        .field(
            Field::pick("bodies", "動かすボディ", &[RefKind::Body], 1, None)
                .help("経路に沿って動かすボディ(鎖の環・ベルトの印)。ボディごとに、作った位置の経路の上の距離を覚える"),
        )
        .field(
            Field::expr("distance", "距離")
                .length()
                .help("経路の上の距離。0 の時が作った位置で、閉じた経路では周を回る"),
        )
        .field(
            Field::opt_output("wheel_joint", "連動する車のジョイント", DRIVE_SLOT)
                .help("車を回す回転のジョイント。選ぶと距離 = 車の回る角 × ピッチ円の半径になる"),
        )
        .field(
            Field::opt_output("wheel", "連動する車", kmb_interchange::GEAR_OUTPUT)
                .help("巻き掛けに掛けた車のうち、ジョイントが回す車(空なら 1 つ目の車)"),
        )
        .field(Field::bool("flip", "進む向きを反転").help("経路の上を逆の向きに進める"))
        .no_raw_editor()
}

pub fn register(reg: &mut Registry) {
    reg.register_described(descriptor(), |d| Ok(Box::new(parse::<PathJoint>(d)?)));
}

/// 巻き掛けの機能 `belt` のボディ以外の出力からボディを作る機能(環ごとのボディにした鎖の、2 つ目からの
/// 環。タイムラインの順)。巻き掛けのボディを読んで形を変える機能は入らない。
fn readers_of(cx: &Context<'_>, belt: FeatureId) -> Vec<FeatureId> {
    cx.data
        .features
        .iter()
        .filter(|f| !f.suppressed && f.id != belt)
        .filter(|f| matches!(cx.output(f.id, "body"), Some(Value::Shape(_))))
        .filter(|f| {
            cx.registry
                .instantiate(&f.type_id, &f.data)
                .and_then(|r| r.ok())
                .and_then(|x| x.inputs().ok())
                .is_some_and(|ins| {
                    ins.iter().any(|i| {
                        matches!(i, InputRef::Output { feature, slot }
                            if *feature == belt && slot != "body")
                    })
                })
        })
        .map(|f| f.id)
        .collect()
}

/// 手順: 巻き掛けを 1 つ選ぶ。
pub fn handles(cx: &Context<'_>) -> Vec<Handle> {
    let mut h = crate::gear_mesh::belt_handles(cx);
    if let Some(first) = h.first_mut() {
        first.label = "経路に沿って動かす巻き掛けの車のピッチ円をクリック".into();
    }
    h
}

/// 経路に沿って動かす。引数: `belt`(巻き掛け)、`bodies`(動かすボディ。省くと鎖の環のボディ全部)、
/// `joint`(連動する車の回転のジョイント。省くと掛けた車を回すジョイントのうち最初の物。無ければ
/// 距離で動かす)、`flip`。
pub fn run(cx: &Context<'_>) -> Result<Outcome, Problem> {
    let belt = cx
        .arg("belt")
        .and_then(|v| v.as_u64())
        .map(FeatureId)
        .ok_or("巻き掛け(belt)を選んでいません")?;
    let (_, belt_name, d) = crate::gear_mesh::belts(cx)
        .into_iter()
        .find(|(id, _, _)| *id == belt)
        .ok_or_else(|| {
            Problem::new(
                ProblemKind::Input,
                format!("機能 {} は巻き掛けではありません", belt.0),
            )
        })?;
    if d.path.is_none() {
        return Err("巻き掛けに経路がありません(巻き掛けを作り直してください)".into());
    }
    let bodies: Vec<FeatureId> = match cx.arg("bodies").and_then(|v| v.as_array()) {
        Some(list) => list
            .iter()
            .map(|v| {
                v.as_u64()
                    .map(FeatureId)
                    .ok_or("ボディ(bodies)は機能の番号で並べてください")
            })
            .collect::<Result<_, _>>()?,
        None => {
            let links = readers_of(cx, belt);
            if d.links == 0 {
                return Err(Problem::new(
                    ProblemKind::Input,
                    "ベルトとロープは、印にするボディ(bodies)を選んでください(ベルト全体は動かして見せません)",
                ));
            }
            if links.is_empty() {
                return Err(Problem::new(
                    ProblemKind::Input,
                    "鎖の環が 1 つのボディです。巻き掛けの「環ごとのボディ」を入れ、右クリックの「鎖の環を別のボディに分ける」で環を分けてください",
                ));
            }
            std::iter::once(belt).chain(links).collect()
        }
    };
    if bodies.is_empty() {
        return Err("動かすボディがありません".into());
    }
    let flip = cx.arg("flip").and_then(|v| v.as_bool()).unwrap_or(false);
    // 連動する車のジョイント
    let list = drives(cx);
    let chosen = match cx.arg("joint").and_then(|v| v.as_u64()).map(FeatureId) {
        Some(j) => {
            let (_, _, jd) = list.iter().find(|(id, _, _)| *id == j).ok_or_else(|| {
                Problem::from(format!("機能 {} は回転のジョイントではありません", j.0))
            })?;
            let w = wheel_turned(cx, &d, jd).ok_or_else(|| {
                Problem::new(
                    ProblemKind::Input,
                    format!("ジョイント {} は巻き掛けの車を回していません", j.0),
                )
            })?;
            Some((j, w))
        }
        None => list
            .iter()
            .filter(|(_, _, jd)| !jd.slide)
            .find_map(|(j, _, jd)| wheel_turned(cx, &d, jd).map(|w| (*j, w))),
    };
    let data = PathJoint {
        belt,
        bodies,
        distance: zero_mm(),
        wheel_joint: chosen.map(|(j, _)| j),
        wheel: chosen.map(|(_, w)| w),
        flip,
    };
    let label = format!(
        "{belt_name} の経路に沿って動かす{}",
        if chosen.is_some() {
            "(車の回転に連動)"
        } else {
            ""
        }
    );
    log::info!("{label}");
    Ok(Outcome::Change {
        label: label.clone(),
        edits: vec![Edit::Insert {
            type_id: PATH_JOINT.into(),
            name: "経路のジョイント".into(),
            data: serde_json::to_value(&data).map_err(|e| e.to_string())?,
        }],
    })
}

/// ジョイント `d` が回す、巻き掛けの車(車のボディの機能)。
fn wheel_turned(cx: &Context<'_>, belt: &BeltDrive, d: &Drive) -> Option<FeatureId> {
    if d.slide {
        return None;
    }
    let roots: Vec<FeatureId> = d
        .bodies
        .iter()
        .map(|b| kmb_core::body_root(cx.data, cx.registry, *b))
        .collect();
    belt.wheels
        .iter()
        .map(|w| FeatureId(w.feature))
        .find(|w| roots.contains(&kmb_core::body_root(cx.data, cx.registry, *w)))
}

/// 文書の中のクラッチ(タイムラインの順): (機能, 名前, 諸元)。
pub fn clutches(cx: &Context<'_>) -> Vec<(FeatureId, String, CouplingSpec)> {
    cx.data
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .filter_map(|f| {
            let s = CouplingSpec::from_value(cx.output(f.id, COUPLING_OUTPUT)?)?;
            matches!(
                s.kind,
                CouplingKind::DogClutch | CouplingKind::FrictionClutch
            )
            .then(|| (f.id, f.name.clone(), s))
        })
        .collect()
}

/// 手順: クラッチ、シフトのスライダ、入力の軸のジョイント、出力の軸のジョイントをクリック。
pub fn clutch_handles(cx: &Context<'_>) -> Vec<Handle> {
    let mut c = Handle::new("clutch", "クラッチの軸の線をクリック", Gesture::Choice);
    for (id, name, s) in clutches(cx) {
        let a = s.input.origin;
        c.choices.push(HandleChoice {
            value: json!(id.0),
            label: name,
            outline: vec![vec![
                a,
                k::add(a, k::scale(k::normalize(s.input.direction), 40.0)),
            ]],
            group: 0,
            sized: false,
            color: Some([230, 140, 30]),
        });
    }
    let step = |key: &str, text: &str, slide: bool| {
        let mut h = Handle::new(key, text, Gesture::Choice);
        for (id, name, d) in drives(cx).into_iter().filter(|(_, _, d)| d.slide == slide) {
            let half = k::scale(d.axis, 40.0);
            h.choices.push(HandleChoice {
                value: json!(id.0),
                label: name,
                outline: vec![vec![k::sub(d.origin, half), k::add(d.origin, half)]],
                group: 0,
                sized: false,
                color: Some([230, 140, 30]),
            });
        }
        h
    };
    vec![
        c,
        step(
            "shift",
            "クラッチの動く側を動かすスライダの軸の線をクリック",
            true,
        ),
        step(
            "joint",
            "入力の軸を回す回転のジョイントの軸の線をクリック",
            false,
        ),
        step(
            "other",
            "出力の軸を回す回転のジョイントの軸の線をクリック",
            false,
        ),
    ]
}

/// クラッチで入り切りする。引数: `clutch`(クラッチの機能)、`shift`(動く側を動かすスライダ)、
/// `joint`(入力の軸の回転のジョイント)、`other`(出力の軸の回転のジョイント。タイムラインで後ろ)。
pub fn run_clutch(cx: &Context<'_>) -> Result<Outcome, Problem> {
    let id = |key: &str, what: &str| {
        cx.arg(key)
            .and_then(|v| v.as_u64())
            .map(FeatureId)
            .ok_or_else(|| Problem::from(format!("{what}({key})を選んでいません")))
    };
    let clutch = id("clutch", "クラッチ")?;
    let shift = id("shift", "シフトのスライダ")?;
    let (lead, follow) = (
        id("joint", "入力の軸のジョイント")?,
        id("other", "出力の軸のジョイント")?,
    );
    let (_, clutch_name, spec) = clutches(cx)
        .into_iter()
        .find(|(f, _, _)| *f == clutch)
        .ok_or_else(|| {
            Problem::new(
                ProblemKind::Input,
                format!("機能 {} はクラッチではありません", clutch.0),
            )
        })?;
    if lead == follow || shift == lead || shift == follow {
        return Err(
            "同じジョイントです(シフト・入力・出力に別のジョイントを選んでください)".into(),
        );
    }
    let list = drives(cx);
    let find = |j: FeatureId| {
        list.iter().find(|(id, _, _)| *id == j).ok_or_else(|| {
            Problem::from(format!(
                "機能 {} は回転かスライダのジョイントではありません",
                j.0
            ))
        })
    };
    let (_, shift_name, shift_drive) = find(shift)?;
    let (_, lead_name, lead_drive) = find(lead)?;
    let (_, follow_name, follow_drive) = find(follow)?;
    if !shift_drive.slide {
        return Err(Problem::new(
            ProblemKind::Input,
            format!(
                "「{shift_name}」はスライダではありません(クラッチの動く側を軸の向きに動かすスライダを選んでください)"
            ),
        ));
    }
    if lead_drive.slide || follow_drive.slide {
        return Err(Problem::new(
            ProblemKind::Input,
            "入力の軸と出力の軸は回転のジョイントにしてください",
        ));
    }
    let at = |j: FeatureId| cx.data.index_of(j).unwrap_or(usize::MAX);
    if at(follow) < at(lead) || at(follow) < at(shift) {
        return Err(Problem::new(
            ProblemKind::Input,
            format!(
                "出力の軸の「{follow_name}」がタイムラインで入力の軸かシフトより前にあります(出力の軸は 2 つの値を読むので、後ろに置いてください)"
            ),
        ));
    }
    let entry = cx
        .data
        .feature(follow)
        .filter(|e| e.type_id == JOINT)
        .ok_or("ジョイントではありません")?;
    let mut j: Joint = serde_json::from_value(entry.data.clone()).map_err(|e| e.to_string())?;
    if j.kind != JointKind::Revolute {
        return Err(format!("「{follow_name}」は回転のジョイントではありません").into());
    }
    if j.drive_by == DriveBy::Link {
        return Err(format!(
            "「{follow_name}」はもうほかのジョイントに連動しています。先に「値の決め方」を「値で動かす」に戻してください"
        )
        .into());
    }
    // 動く側は入力の軸の向きと逆へ入りの量だけ動くと入る。スライダの値 0 が作った位置(切り)
    let engage = k::scale(k::normalize(spec.input.direction), -1.0);
    let toward = if k::dot(shift_drive.axis, engage) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let half = spec.engage_travel / 2.0;
    // 入力と出力は同じ向きに同じ速さで回る
    let same = k::dot(lead_drive.axis, follow_drive.axis) >= 0.0;
    j.drive_by = DriveBy::Link;
    j.link_joint = Some(lead);
    j.link_lead.clear();
    j.link_follow.clear();
    j.link_flip = !same;
    j.link_joint2 = None;
    j.link_lead2.clear();
    j.link_follow2.clear();
    j.link_mech = None;
    j.link_cross = false;
    j.link_gate = Some(shift);
    j.link_gate_at = format!("{:.6} mm", toward * half);
    j.link_gate_below = toward < 0.0;
    let label = format!(
        "{follow_name} を {lead_name} に連動({clutch_name} で入り切り、{shift_name} が {:.3} mm 動くと入る)",
        toward * half
    );
    log::info!("{label}");
    Ok(Outcome::Change {
        label,
        edits: vec![Edit::SetData {
            id: follow,
            data: serde_json::to_value(&j).map_err(|e| e.to_string())?,
        }],
    })
}
