//! 機構の動きを結ぶ。ゼネバ車・がんぎ車・カウントホイール・カム・自在継手の機能が出す連動の曲線
//! ([`LeadCurve`]、出力 [`LEAD_CURVE_OUTPUT`])で、動く側のジョイントを連動元のジョイントに結ぶ。
//!
//! つなぎは動く側のジョイントのデータに持つ(`drive_by: link`・`link_joint`・`link_mech`・`link_cross`・
//! `link_flip`。[`crate::Joint`])。比の欄は使わず、連動元の回る角から機構の式で値を決める。値は
//! 曲線の諸元を機構の機能から読み直すので、機構の寸法を変えると連動も変わる。アニメーション・
//! モーション スタディは比の連動と同じ [`kmb_interchange::animation::Lead::value`] で動かす。
//!
//! 向き: ゼネバ車は駆動車と逆の向きに回るので、2 つのジョイントの軸の向きから反転を決める。自在継手の
//! 出力の軸は、ジョイントの軸と継手の入力・出力の軸の向きから決める。ほかは連動元と同じ向きで、
//! `flip` で逆にする。

use crate::anim::drives;
use crate::joint::{DriveBy, JOINT, Joint, JointKind};
use kmb_core::kernel::{self as k, P3};
use kmb_core::{
    Context, Edit, FeatureId, Gesture, Handle, HandleChoice, Outcome, Payload, Problem, ProblemKind,
};
use kmb_interchange::animation::{LEAD_CURVE_OUTPUT, LeadCurve};
use kmb_interchange::gear::{CAM_OUTPUT, COUPLING_OUTPUT, CamSpec, CouplingSpec};
use kmb_interchange::{GEAR_OUTPUT, GearAxis, GearSpec};
use serde_json::json;
use std::f64::consts::TAU;

/// 操作の ID。
pub const MECH_LINK: &str = "asm.mech_link";

/// 文書の中の、連動の曲線を出す機構(タイムラインの順): (機能, 名前, 曲線)。
pub fn mechanisms(cx: &Context<'_>) -> Vec<(FeatureId, String, LeadCurve)> {
    cx.data
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .filter_map(|f| {
            let c = LeadCurve::from_value(cx.output(f.id, LEAD_CURVE_OUTPUT)?)?;
            Some((f.id, f.name.clone(), c))
        })
        .collect()
}

/// 軸 `a` のまわりの半径 `r` の円。
fn circle(a: &GearAxis, r: f64) -> Vec<P3> {
    let d = k::normalize(a.direction);
    let x = k::normalize(a.reference);
    let y = k::cross(d, x);
    (0..=72)
        .map(|i| {
            let t = TAU * i as f64 / 72.0;
            k::add(
                a.origin,
                k::add(k::scale(x, r * t.cos()), k::scale(y, r * t.sin())),
            )
        })
        .collect()
}

/// 機構を選ぶ候補の線(歯車はピッチ円、カムは基礎円、自在継手は 2 本の軸)。
fn outline(cx: &Context<'_>, id: FeatureId) -> Vec<Vec<P3>> {
    if let Some(s) = cx.output(id, GEAR_OUTPUT).and_then(GearSpec::from_value) {
        return vec![circle(&s.axis, s.pitch_radius.max(1.0))];
    }
    if let Some(s) = cx.output(id, CAM_OUTPUT).and_then(CamSpec::from_value) {
        return vec![circle(&s.axis, s.base_radius.max(1.0))];
    }
    if let Some(s) = cx
        .output(id, COUPLING_OUTPUT)
        .and_then(CouplingSpec::from_value)
    {
        let line = |a: &GearAxis| {
            vec![
                a.origin,
                k::add(a.origin, k::scale(k::normalize(a.direction), 40.0)),
            ]
        };
        return vec![line(&s.input), line(&s.output)];
    }
    Vec::new()
}

/// 手順: 機構の線、連動元のジョイントの軸の線、動く側のジョイントの軸の線をクリック。
pub fn handles(cx: &Context<'_>) -> Vec<Handle> {
    let mut mech = Handle::new(
        "mechanism",
        "機構(ゼネバ車・がんぎ車・カウントホイール・カム・自在継手)の線をクリック",
        Gesture::Choice,
    );
    for (id, name, c) in mechanisms(cx) {
        mech.choices.push(HandleChoice {
            value: json!(id.0),
            label: format!("{name}({})", c.label()),
            outline: outline(cx, id),
            group: 0,
            sized: false,
            color: Some([230, 140, 30]),
        });
    }
    let step = |key: &str, text: &str| {
        let mut h = Handle::new(key, text, Gesture::Choice);
        for (id, name, d) in drives(cx) {
            let half = k::scale(d.axis, 40.0);
            h.choices.push(HandleChoice {
                value: json!(id.0),
                label: format!("{name}({})", if d.slide { "スライダ" } else { "回転" }),
                outline: vec![vec![k::sub(d.origin, half), k::add(d.origin, half)]],
                group: 0,
                sized: false,
                color: Some([230, 140, 30]),
            });
        }
        h
    };
    vec![
        mech,
        step(
            "joint",
            "連動元のジョイントの軸の線をクリック(駆動車・カム・入力の軸を回す回転のジョイント)",
        ),
        step("other", "動く側のジョイントの軸の線をクリック"),
    ]
}

/// 機構の動きを結ぶ。引数: `mechanism`(機構の機能)、`joint`(連動元)、`other`(動く側)、`cross`
/// (自在継手の十字を動かす)、`flip`(向きを逆にする)。
pub fn run(cx: &Context<'_>) -> Result<Outcome, Problem> {
    let id = |key: &str, what: &str| {
        cx.arg(key)
            .and_then(|v| v.as_u64())
            .map(FeatureId)
            .ok_or_else(|| Problem::from(format!("{what}({key})を選んでいません")))
    };
    let mech = id("mechanism", "機構")?;
    let (lead, follow) = (
        id("joint", "連動元のジョイント")?,
        id("other", "動く側のジョイント")?,
    );
    let cross = cx.arg("cross").and_then(|v| v.as_bool()).unwrap_or(false);
    let flip = cx.arg("flip").and_then(|v| v.as_bool()).unwrap_or(false);
    let (_, mech_name, curve) = mechanisms(cx)
        .into_iter()
        .find(|(f, _, _)| *f == mech)
        .ok_or_else(|| {
            Problem::from(format!(
                "機能 {} は連動の形を決める機構(ゼネバ車・がんぎ車・カウントホイール・カム・自在継手)ではありません",
                mech.0
            ))
        })?;
    if lead == follow {
        return Err("同じジョイントです(別のジョイントを選んでください)".into());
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
    let (_, lead_name, lead_drive) = find(lead)?;
    let (_, follow_name, follow_drive) = find(follow)?;
    let at = |j: FeatureId| cx.data.index_of(j).unwrap_or(usize::MAX);
    if at(follow) < at(lead) {
        return Err(Problem::new(
            ProblemKind::Input,
            format!(
                "動く側の「{follow_name}」がタイムラインで連動元の「{lead_name}」より前にあります(動く側は連動元の値を読むので、後ろに置いてください)"
            ),
        ));
    }
    let entry = cx
        .data
        .feature(follow)
        .filter(|e| e.type_id == JOINT)
        .ok_or("ジョイントではありません")?;
    let mut j: Joint = serde_json::from_value(entry.data.clone()).map_err(|e| e.to_string())?;
    if !matches!(j.kind, JointKind::Revolute | JointKind::Slider) {
        return Err(format!(
            "「{follow_name}」は動きが 2 つ以上の種類なので連動できません(回転かスライダにしてください)"
        )
        .into());
    }
    if j.drive_by == DriveBy::Link {
        return Err(format!(
            "「{follow_name}」はもうほかのジョイントに連動しています。先に「値の決め方」を「値で動かす」に戻してください"
        )
        .into());
    }
    // 向き
    let parallel = k::dot(lead_drive.axis, follow_drive.axis);
    let sign = match &curve {
        LeadCurve::Geneva { .. } => {
            if parallel >= 0.0 {
                -1.0
            } else {
                1.0
            }
        }
        LeadCurve::Universal { .. } if !cross => cx
            .output(mech, COUPLING_OUTPUT)
            .and_then(CouplingSpec::from_value)
            .map_or(1.0, |s| {
                let i = k::dot(lead_drive.axis, k::normalize(s.input.direction));
                let o = k::dot(follow_drive.axis, k::normalize(s.output.direction));
                if i * o >= 0.0 { 1.0 } else { -1.0 }
            }),
        _ => 1.0,
    };
    let sign = if flip { -sign } else { sign };
    j.drive_by = DriveBy::Link;
    j.link_joint = Some(lead);
    j.link_mech = Some(mech);
    j.link_cross = cross;
    j.link_flip = sign < 0.0;
    j.link_lead.clear();
    j.link_follow.clear();
    j.link_joint2 = None;
    j.link_lead2.clear();
    j.link_follow2.clear();
    let label = format!(
        "{follow_name} を {lead_name} に連動({mech_name} の{}{})",
        if cross { "十字" } else { "動き" },
        if sign < 0.0 { "、逆の向き" } else { "" }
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
