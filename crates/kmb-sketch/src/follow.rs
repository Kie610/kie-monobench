//! 図を動かす時に一緒に動かす物と、動かせないので離す物を決める([`Sketch::move_with`] から使う)。

use crate::arrange::remap;
use crate::edit::{refs, uses};
use crate::geom::{len, sub};
use crate::model::{ConstraintId, ConstraintKind as K, Entity, EntityId, Sketch};
use crate::modify::{Links, Transform};
use std::collections::{BTreeMap, BTreeSet};

/// 写した点から離した結果。
#[derive(Default)]
pub(crate) struct Released {
    /// 離した先の、写した点
    pub(crate) points: Vec<EntityId>,
    /// 消した一致の拘束
    pub(crate) dropped: Vec<ConstraintId>,
}

impl Sketch {
    /// 写した点(原点・ボディの角など)は計算のたびに元の形の所へ戻るので、つないだまま動かすと、
    /// つないだ所だけが残って形が歪む。`xf` で動く写した点から、選んだ `ids` を離す: 点を共有して
    /// いれば選んだ側に別の点を作り、一致の拘束なら消す。選んだ中だけを測る寸法と拘束は、新しい点へ
    /// 付け替えて残す。写した要素そのものは `ids` から外す。
    pub(crate) fn release_projected(
        &mut self,
        ids: &mut Vec<EntityId>,
        xf: &Transform,
        links: Links,
    ) -> Released {
        let mut out = Released::default();
        let projected = self.projected_points();
        ids.retain(|id| {
            !projected.contains(id) && !self.projections.iter().any(|p| p.entity == *id)
        });
        let leaves = |s: &Sketch, p: EntityId| {
            projected.contains(&p) && s.pos(p).is_some_and(|w| len(sub(xf.apply(w), w)) > 1e-9)
        };
        let shared: Vec<EntityId> = self
            .points_of(ids)
            .into_iter()
            .filter(|p| leaves(self, *p))
            .collect();
        let inside = self.closure(ids);
        let mut to: BTreeMap<EntityId, EntityId> =
            self.entities.iter().map(|e| (e.id(), e.id())).collect();
        for p in &shared {
            let Some(at) = self.pos(*p) else { continue };
            let n = self.add_point(at[0], at[1]);
            to.insert(*p, n);
        }
        let moved: BTreeSet<EntityId> = ids.iter().copied().collect();
        for e in &mut self.entities {
            if e.is_curve() && moved.contains(&e.id()) {
                *e = e.with_points(e.id(), &|p| to[&p]);
            }
        }
        for c in &mut self.constraints {
            let r = refs(&c.kind);
            if r.iter().any(|p| shared.contains(p))
                && r.iter().all(|p| inside.contains(p))
                && let Some(kind) = remap(&c.kind, &to)
            {
                c.kind = kind;
            }
        }
        out.points.extend(shared);
        // 一致の拘束で写した点につながる点
        let mut reach = self.points_of(ids);
        if links == Links::Follow {
            let tied = self.tied_points(&reach, &projected);
            reach.extend(tied);
        }
        let mut held = vec![];
        for c in &self.constraints {
            if let K::Coincident { a, b } = c.kind {
                for (p, q) in [(a, b), (b, a)] {
                    if reach.contains(&p) && leaves(self, q) {
                        held.push((c.id, q));
                    }
                }
            }
        }
        for (id, q) in held {
            out.dropped.push(id);
            if !out.points.contains(&q) {
                out.points.push(q);
            }
        }
        self.constraints.retain(|c| !out.dropped.contains(&c.id));
        out
    }

    /// 写した点と、写した曲線の使う点。
    fn projected_points(&self) -> BTreeSet<EntityId> {
        self.projections
            .iter()
            .filter_map(|p| self.entity(p.entity))
            .flat_map(|e| match e {
                Entity::Point { id, .. } => vec![*id],
                e => uses(e),
            })
            .collect()
    }

    /// 一致の拘束をたどって `from` につながる点(`from` と `stop` は含めず、`stop` の先もたどらない)。
    fn tied_points(&self, from: &BTreeSet<EntityId>, stop: &BTreeSet<EntityId>) -> Vec<EntityId> {
        let mut set = from.clone();
        let mut out = vec![];
        loop {
            let before = out.len();
            for c in &self.constraints {
                let K::Coincident { a, b } = c.kind else {
                    continue;
                };
                for (p, q) in [(a, b), (b, a)] {
                    if set.contains(&p)
                        && !stop.contains(&q)
                        && matches!(self.entity(q), Some(Entity::Point { .. }))
                        && set.insert(q)
                    {
                        out.push(q);
                    }
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// 選んだ `ids` を動かす時に、選んでいなくても一緒に動かす物。残すと解き直しで形が歪む。
    ///
    /// - 一致の拘束でつながる点
    /// - 両端が動く曲線と、その中の点(角を丸めた円弧の中心など)
    /// - 元の曲線が全部動くオフセットの写し
    /// - 動く曲線の上か中点に拘束され、ほかの動かない形が使っていない点(中心から描いた長方形の
    ///   中心や、寸法のために残した丸める前の角)
    ///
    /// 固定した点と写した点は動かさない。
    pub(crate) fn carried(&self, ids: &[EntityId]) -> Vec<EntityId> {
        let mut still = self.projected_points();
        still.extend(self.constraints.iter().filter_map(|c| match c.kind {
            K::Fix { point } => Some(point),
            _ => None,
        }));
        let mut set = self.closure(ids);
        let mut out = self.tied_points(&set, &self.projected_points());
        set.extend(out.iter().copied());
        loop {
            let mut found: BTreeSet<EntityId> = BTreeSet::new();
            // `new` を使う `but` のほかの曲線も、動く点だけを使うか
            let only_moved = |new: &[EntityId], but: EntityId| {
                self.entities
                    .iter()
                    .filter(|e| e.id() != but && !set.contains(&e.id()))
                    .map(uses)
                    .filter(|u| u.iter().any(|p| new.contains(p)))
                    .all(|u| u.iter().all(|p| set.contains(p) || new.contains(p)))
            };
            for e in &self.entities {
                if let Some((a, b)) = e.ends()
                    && a != b
                    && !set.contains(&e.id())
                    && set.contains(&a)
                    && set.contains(&b)
                    && !self.projections.iter().any(|p| p.entity == e.id())
                {
                    let new: Vec<EntityId> =
                        uses(e).into_iter().filter(|p| !set.contains(p)).collect();
                    if !new.iter().any(|p| still.contains(p)) && only_moved(&new, e.id()) {
                        found.insert(e.id());
                        found.extend(new);
                    }
                }
            }
            // 元が全部動くオフセットの写し。残すと、元の反対の側へ回り込むことがある
            for c in &self.constraints {
                let K::Offset { parts } = &c.kind else {
                    continue;
                };
                let made: BTreeSet<EntityId> = parts.iter().flat_map(|p| p.made()).collect();
                let mut from = parts
                    .iter()
                    .flat_map(|p| p.refs())
                    .filter(|r| !made.contains(r))
                    .peekable();
                if from.peek().is_some() && from.all(|r| set.contains(&r)) {
                    let made: Vec<EntityId> = made.into_iter().collect();
                    found.extend(
                        self.closure(&made)
                            .into_iter()
                            .filter(|p| !set.contains(p) && !still.contains(p)),
                    );
                }
            }
            // 動く曲線の上にある点。互いに補助線でつながる点(向かい合う角など)は、まとめて見る
            let mut on: Vec<EntityId> = self
                .constraints
                .iter()
                .filter_map(|c| match c.kind {
                    K::PointOnLine { point, line } | K::Midpoint { point, line } => {
                        Some((point, line))
                    }
                    K::PointOnCircle { point, circle } => Some((point, circle)),
                    K::PointOnCurve { point, curve } => Some((point, curve)),
                    _ => None,
                })
                .filter(|(p, c)| set.contains(c) && !set.contains(p) && !still.contains(p))
                .map(|(p, _)| p)
                .collect();
            loop {
                let before = on.len();
                let held: BTreeSet<EntityId> = self
                    .entities
                    .iter()
                    .filter(|e| !set.contains(&e.id()))
                    .map(uses)
                    .filter(|u| !u.iter().all(|p| set.contains(p) || on.contains(p)))
                    .flatten()
                    .collect();
                on.retain(|p| !held.contains(p));
                if on.len() == before {
                    break;
                }
            }
            found.extend(on);
            if found.is_empty() {
                return out;
            }
            set.extend(found.iter().copied());
            out.extend(found);
        }
    }
}
