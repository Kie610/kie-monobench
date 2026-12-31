//! 線が点ほどに潰れる図と、付けると必ず潰れる選び方を見分ける。寸法・拘束を付ける前に断り、
//! 理由を出すのに使う。保存形式と `sketch.solution@1` は変えない(診断は計算結果だけ)。

use crate::model::{ConstraintKind as K, Entity, EntityId, Sketch};
use crate::solver::{Solution, solve};
use kmb_core::{WarningArg, WarningMessage};
use kmb_sketch_solver::ConstraintId;
pub use kmb_sketch_solver::system::{COLLAPSE_MM, FAR_MM};
use std::collections::{BTreeMap, HashMap};

/// 解いた形 `sol` で、線が点に・円や円弧の半径が [`COLLAPSE_MM`] 未満に潰れた要素と、
/// 座標が非有限か [`FAR_MM`] を超えた点の番号(要素の順)。点どうしの距離 0(一致)は支持済み
/// なので数えない。
pub fn collapsed(sketch: &Sketch, sol: &Solution) -> Vec<EntityId> {
    let at = |id: &EntityId| sol.points.get(id).copied();
    let span = |a: &EntityId, b: &EntityId| match (at(a), at(b)) {
        (Some(p), Some(q)) => Some((q[0] - p[0]).hypot(q[1] - p[1])),
        _ => None,
    };
    let small = |d: Option<f64>| d.is_some_and(|d| d.is_nan() || d < COLLAPSE_MM);
    sketch
        .entities
        .iter()
        .filter(|e| match e {
            Entity::Point { id, .. } => at(id).is_some_and(|p| {
                !(p[0].is_finite()
                    && p[1].is_finite()
                    && p[0].abs() <= FAR_MM
                    && p[1].abs() <= FAR_MM)
            }),
            Entity::Line { a, b, .. } => small(span(a, b)),
            Entity::Circle { id, .. } => small(sol.radii.get(id).copied()),
            Entity::Arc { center, start, .. } => small(span(center, start)),
            Entity::Ellipse {
                center,
                major,
                minor,
                ..
            } => small(span(center, major)) || small(span(center, minor)),
            Entity::Spline { .. } | Entity::Conic { .. } => false,
        })
        .map(Entity::id)
        .collect()
}

/// 要素の種類の言葉の鍵(訳の引数)と、訳が無い時の日本語。
fn kind_of(sketch: &Sketch, id: EntityId) -> (&'static str, &'static str) {
    match sketch.entity(id) {
        Some(Entity::Point { .. }) => ("point", "点"),
        Some(Entity::Line { .. }) => ("line", "線"),
        Some(Entity::Circle { .. }) => ("circle", "円"),
        Some(Entity::Arc { .. }) => ("arc", "円弧"),
        Some(Entity::Ellipse { .. }) => ("ellipse", "楕円"),
        _ => ("curve", "曲線"),
    }
}

fn message(id: &str, args: &[(&str, String)], fallback: String) -> WarningMessage {
    WarningMessage {
        id: id.into(),
        args: args
            .iter()
            .map(|(k, v)| ((*k).to_string(), WarningArg::Text(v.clone())))
            .collect::<BTreeMap<_, _>>(),
        fallback,
    }
}

/// 要素 `id` が潰れる・飛ぶので付けない、という理由。
pub fn collapse_reason(sketch: &Sketch, id: EntityId) -> WarningMessage {
    let (kind, word) = kind_of(sketch, id);
    if kind == "point" {
        return message(
            "feature-sketch-refuse-far",
            &[("entity", id.to_string())],
            format!("点 {id} が遠くへ飛ぶので付けません"),
        );
    }
    message(
        "feature-sketch-refuse-collapse",
        &[("kind", kind.into()), ("entity", id.to_string())],
        format!("{word} {id} が点になるので付けません"),
    )
}

/// 0 以下の値では形にならない寸法を付けない、という理由。
pub(crate) fn not_positive(kind: &K) -> WarningMessage {
    let value = kind.value().unwrap_or_default().trim().to_string();
    let fallback = format!("弧長 {value} は 0 より大きい値ではないので付けません");
    message(
        "feature-sketch-refuse-arc-length",
        &[("value", value)],
        fallback,
    )
}

impl Sketch {
    /// 拘束 `kind` を付けると、値によらず必ず潰れる・意味の無い選び方なら、その理由。
    /// 同じ線・円を 2 つ選ぶ平行・直角・等しい・同一直線上・角度・同心・接する円、
    /// 同じ線の両端の一致、線の端をその線自身の中点・線上にする組。
    pub fn degenerate_why(&self, kind: &K) -> Option<WarningMessage> {
        let ends = |line: EntityId| match self.entity(line) {
            Some(Entity::Line { a, b, .. }) => Some((*a, *b)),
            _ => None,
        };
        match kind {
            K::Parallel { a, b }
            | K::Perpendicular { a, b }
            | K::Equal { a, b }
            | K::Collinear { a, b }
            | K::Angle { a, b, .. }
            | K::Concentric { a, b }
            | K::TangentCircles { a, b }
                if a == b =>
            {
                let (kind, word) = kind_of(self, *a);
                Some(message(
                    "feature-sketch-refuse-same",
                    &[("kind", kind.into()), ("entity", a.to_string())],
                    format!("同じ{word} {a} を 2 つ選んでいるので付けません"),
                ))
            }
            K::Coincident { a, b } => self.entities.iter().find_map(|e| match e {
                Entity::Line { id, a: p, b: q, .. } if (p == a && q == b) || (p == b && q == a) => {
                    Some(collapse_reason(self, *id))
                }
                _ => None,
            }),
            K::Midpoint { point, line } => ends(*line)
                .filter(|(p, q)| p == point || q == point)
                .map(|_| collapse_reason(self, *line)),
            K::PointOnLine { point, line } => ends(*line)
                .filter(|(p, q)| p == point || q == point)
                .map(|_| {
                    message(
                        "feature-sketch-refuse-own-end",
                        &[("point", point.to_string()), ("line", line.to_string())],
                        format!("点 {point} は線 {line} 自身の端なので付けません"),
                    )
                }),
            _ => None,
        }
    }
}

/// 線 `line` が、全長の補助線を持つ長穴([`Sketch::add_overall_slot`])の辺か。両端の円弧に接していて、
/// その円弧の中心が両方とも、円弧の上に端がある 1 本の線に乗っている。
fn side_of_overall_slot(sketch: &Sketch, line: EntityId) -> bool {
    let caps = |line: EntityId| {
        sketch.constraints.iter().filter_map(move |c| match c.kind {
            K::Tangent { line: l, circle } if l == line => Some(circle),
            _ => None,
        })
    };
    let has = |k: K| sketch.constraints.iter().any(|c| c.kind == k);
    let spans = |circle: EntityId, line: EntityId, tips: [EntityId; 2]| {
        let center = match sketch.entity(circle) {
            Some(Entity::Arc { center, .. }) => *center,
            _ => return false,
        };
        has(K::PointOnLine {
            point: center,
            line,
        }) && tips
            .into_iter()
            .any(|point| has(K::PointOnCircle { point, circle }))
    };
    caps(line).count() == 2
        && sketch.entities.iter().any(|e| match e {
            Entity::Line { id, a, b, .. } => caps(line).all(|c| spans(c, *id, [*a, *b])),
            _ => false,
        })
}

/// `after`(スケッチ `sketch` を解いた形)で初めて潰れた・飛んだ要素か、初めて
/// 裏返った線があれば、その最初の物の理由。直す前の形 `old` のスケッチに無い要素は見ない。
fn newly(
    (old_sketch, old): (&Sketch, &Solution),
    sketch: &Sketch,
    after: &Solution,
) -> Option<WarningMessage> {
    let first = |now: Vec<EntityId>, was: Vec<EntityId>| {
        now.into_iter()
            .find(|id| old_sketch.entity(*id).is_some() && !was.contains(id))
    };
    if let Some(id) = first(collapsed(sketch, after), collapsed(old_sketch, old)) {
        return Some(collapse_reason(sketch, id));
    }
    let line = first(after.folded.clone(), old.folded.clone())?;
    Some(if side_of_overall_slot(sketch, line) {
        message(
            "feature-sketch-refuse-short-slot",
            &[],
            "長穴の全長が幅より短くなるので付けません".into(),
        )
    } else {
        message(
            "feature-sketch-refuse-fold",
            &[("entity", line.to_string())],
            format!("円弧につながる線 {line} が裏返る大きさなので付けません"),
        )
    })
}

/// 解けなかった形で、理由が線の裏返りでない物。解けない理由は別の確かめで出す。
fn unsolved(sol: &Solution) -> bool {
    matches!(sol.status, crate::SolveStatus::Inconsistent { .. }) && sol.folded.is_empty()
}

/// 拘束 `candidate`(寸法なら値 `value`。長さは mm、角度は rad)を今の形に足すと、
/// 必ず潰れる選び方か([`Sketch::degenerate_why`])、解いた形で前は無事だった線・円が点に
/// 潰れる・点が遠くへ飛ぶ・円弧につながる線が裏返るなら、その理由。前から潰れていた要素は数えない(開いた図を止めない)。
/// 足すと解けなくなる場合は、解けない理由の側で知らせるのでここでは `None`。
pub fn refusal(
    sketch: &Sketch,
    values: &HashMap<ConstraintId, f64>,
    candidate: &K,
    value: Option<f64>,
) -> Option<WarningMessage> {
    if let Some(why) = sketch.degenerate_why(candidate) {
        return Some(why);
    }
    let before = solve(sketch, values).ok()?;
    let mut s = sketch.clone();
    s.adopt_solution(&before);
    let id = s.add_constraint(candidate.clone());
    let mut values = values.clone();
    if let Some(v) = value {
        values.insert(id, v);
    }
    let after = solve(&s, &values).ok()?;
    if unsolved(&after) {
        return None;
    }
    newly((sketch, &before), &s, &after)
}

/// 直す前の `before` と直した後の `after`(それぞれの寸法の値で解く)を比べ、前は無事だった
/// 要素が潰れた・飛んだ、円弧につながる線が裏返ったなら、その理由。要素を消す・新しく足す変更は、両方にある要素だけを見る。
/// どちらかが解けなければ `None`(解けない理由は別の確かめで出す)。
pub fn collapse_after(
    before: &Sketch,
    before_values: &HashMap<ConstraintId, f64>,
    after: &Sketch,
    after_values: &HashMap<ConstraintId, f64>,
) -> Option<WarningMessage> {
    let old = solve(before, before_values).ok()?;
    let new = solve(after, after_values).ok()?;
    if unsolved(&new) {
        return None;
    }
    newly((before, &old), after, &new)
}

#[cfg(test)]
#[path = "collapse_tests.rs"]
mod tests;
