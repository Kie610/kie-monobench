//! オフセットの元の線か写しの線を切る・消す時に、残る写しと元のつながりを保つ。
//!
//! オフセットの拘束は、ほかの関係で決まる関係を持たない([`OffsetPart`])。丸めた角の円弧の中心が
//! 元の角の点にある間や、元の線と円弧が接している間は、線分の平行と距離はそこから決まるので
//! 入っていない。元の線を切るとその決まり方が崩れるため、切る前に元と写しの組を読み取り、
//! 平行と距離を足してから切り、切った後の形で余分になった関係だけを外す。
//!
//! 残った元の線に付く写しはつながりを保つ。元の線が無くなった写しは、今の所に残して元との
//! 関係だけを外す。

use crate::geom::{cross, dot, len, sub};
use crate::model::{ConstraintId, ConstraintKind as K, Entity, EntityId, OffsetPart, Sketch};
use std::collections::BTreeSet;

/// 同じ位置・同じ距離とみなす差(mm)。解いた位置の誤差より大きく取る。
const SAME: f64 = 1e-6;

/// 切る線が載っていた線(切った後の片が同じ線の上にあるかを見る)。
enum Support {
    Line([f64; 2], [f64; 2]),
    Round(EntityId, f64),
}

/// 切る前に読み取ったオフセット。切った後に [`Sketch::offsets_settle`] へ渡す。
pub(crate) struct Touched {
    id: ConstraintId,
    /// 切る線の端が中心の、角を丸めた円弧(円弧、中心の点、切る線)
    corners: Vec<(EntityId, EntityId, Support)>,
}

impl Sketch {
    /// 曲線 `cut` を切る・消す直前に、それを元か写しとするオフセットの関係を整える。`next` は、切った
    /// 線の代わりになる線(無ければ `None`)。
    /// 返した物は、曲線を消した後に [`Sketch::offsets_settle`] へ渡す。
    pub(crate) fn offsets_prepare(
        &mut self,
        cut: &BTreeSet<EntityId>,
        next: &dyn Fn(&Sketch, EntityId) -> Option<EntityId>,
    ) -> Vec<Touched> {
        let groups: Vec<(ConstraintId, Vec<OffsetPart>)> = self
            .constraints
            .iter()
            .filter_map(|c| match &c.kind {
                K::Offset { parts } => Some((c.id, parts.clone())),
                _ => None,
            })
            .collect();
        let mut out = vec![];
        for (id, mut parts) in groups {
            let pairs = self.offset_pairs(&parts);
            let corners = self.cut_corners(&parts, cut);
            // 写しを切る時も、接する円弧だけで決まっていた線は、切るとその決まり方を失う
            let touched =
                |(from, to): &(EntityId, EntityId)| cut.contains(from) || cut.contains(to);
            if corners.is_empty() && !pairs.iter().any(touched) {
                continue;
            }
            let moved = |from: EntityId| -> Option<EntityId> {
                if !cut.contains(&from) {
                    return Some(from);
                }
                // 自分の写しを持つ線は、別の写しの元にしない
                next(self, from).filter(|n| !pairs.iter().any(|(f, _)| f == n))
            };
            // 平行と距離をそろえる(余分な物は切った後に外す)
            for &(from, to) in &pairs {
                if !matches!(self.entity(to), Some(Entity::Line { .. })) {
                    continue;
                }
                for p in [
                    OffsetPart::Parallel { from, to },
                    OffsetPart::Distance { from, to },
                ] {
                    if !parts.contains(&p) {
                        parts.push(p);
                    }
                }
            }
            for p in &mut parts {
                if let OffsetPart::Parallel { from, .. }
                | OffsetPart::Distance { from, .. }
                | OffsetPart::Radius { from, .. } = p
                    && let Some(n) = moved(*from)
                {
                    *from = n;
                }
            }
            let mut dims = self.moved_dims(&pairs, cut, &moved);
            dims.extend(self.moved_circle_dims(&pairs, cut, next));
            for c in &mut self.constraints {
                if c.id == id {
                    c.kind = K::Offset {
                        parts: parts.clone(),
                    };
                }
                if let Some((_, kind, placed)) = dims.iter().find(|d| d.0 == c.id) {
                    c.kind = kind.clone();
                    if !placed {
                        (c.at, c.label) = (None, None);
                    }
                }
            }
            out.push(Touched { id, corners });
        }
        out
    }

    /// 曲線を切った・消した後の形で、オフセットの余分な関係を外す。角でなくなった所の丸めの
    /// 円弧は、中心を元の端の点から離す(残った元の線の端を、写しを引きずらずに動かせる)。
    pub(crate) fn offsets_settle(&mut self, touched: Vec<Touched>) {
        for t in touched {
            for (arc, center, support) in t.corners {
                let ends = self.stored_joints();
                let ends_here = |e: &&Entity| {
                    e.id() != arc
                        && e.ends()
                            .is_some_and(|(a, b)| ends.same(a, center) || ends.same(b, center))
                };
                let shared = self.entities.iter().any(|e| ends_here(&e));
                let kept = self
                    .entities
                    .iter()
                    .filter(ends_here)
                    .any(|e| self.on_support(e, &support));
                if kept || !shared {
                    continue;
                }
                let Some(p) = self.pos(center) else { continue };
                let own = self.add_point(p[0], p[1]);
                for e in &mut self.entities {
                    if let Entity::Arc { id, center, .. } = e
                        && *id == arc
                    {
                        *center = own;
                    }
                }
            }
            self.drop_redundant_parts(t.id);
        }
    }

    /// 消す曲線 `old` と 1 本の線を分けた片で、`gone` に入らない物。切った時の拘束(端が線の上・
    /// 等しい半径)か、切った所の点の共有で見分ける(同じ直線の上にあるだけの線は選ばない)。
    pub(crate) fn sibling_piece(
        &self,
        old: EntityId,
        gone: &BTreeSet<EntityId>,
    ) -> Option<EntityId> {
        let support = self.support(old)?;
        let ends = |id: EntityId| self.entity(id).and_then(Entity::ends);
        let (a, b) = ends(old)?;
        let on = |p: EntityId, line: EntityId| {
            self.constraints.iter().any(
                |c| matches!(c.kind, K::PointOnLine { point, line: l } if point == p && l == line),
            )
        };
        self.entities
            .iter()
            .filter(|e| !gone.contains(&e.id()) && self.on_support(e, &support))
            .find(|e| {
                let Some((p, q)) = e.ends() else {
                    return false;
                };
                let shares = [p, q].iter().any(|x| *x == a || *x == b);
                match e {
                    Entity::Line { id, .. } => {
                        let tied =
                            |x: EntityId, y: EntityId, l: EntityId, m: (EntityId, EntityId)| {
                                [x, y].iter().all(|v| *v == m.0 || *v == m.1 || on(*v, l))
                            };
                        tied(p, q, old, (a, b)) || tied(a, b, *id, (p, q))
                    }
                    _ => {
                        shares
                            || self.constraints.iter().any(|c| {
                                matches!(c.kind, K::Equal { a, b }
                                    if (a, b) == (old, e.id()) || (b, a) == (old, e.id()))
                            })
                    }
                }
            })
            .map(Entity::id)
    }

    /// オフセットの元の曲線と写しの組。関係に書いてある組と、接する円弧だけで位置の決まる線分の組
    /// (丸めた角の中心か、隣の円弧の元と端を共有する、平行で同じ距離の線分が元)。
    pub(crate) fn offset_pairs(&self, parts: &[OffsetPart]) -> Vec<(EntityId, EntityId)> {
        let mut pairs: Vec<(EntityId, EntityId)> = vec![];
        for p in parts {
            if let OffsetPart::Parallel { from, to }
            | OffsetPart::Distance { from, to }
            | OffsetPart::Radius { from, to } = p
                && !pairs.contains(&(*from, *to))
            {
                pairs.push((*from, *to));
            }
        }
        let made: BTreeSet<EntityId> = parts.iter().flat_map(OffsetPart::made).collect();
        let Some(distance) = self.offset_gap(parts) else {
            return pairs;
        };
        let ends = self.stored_joints();
        for p in parts {
            let OffsetPart::Tangent { a, b } = p else {
                continue;
            };
            for (line, round) in [(*a, *b), (*b, *a)] {
                let Some(shape) = self.segment(line) else {
                    continue;
                };
                if pairs.iter().any(|(_, to)| *to == line) {
                    continue;
                }
                // 隣の円弧の元の側で、元の線分の端になる点
                let joints: Vec<EntityId> = if parts.contains(&OffsetPart::Corner { arc: round }) {
                    self.arc_center(round).into_iter().collect()
                } else {
                    pairs
                        .iter()
                        .filter(|(_, to)| *to == round)
                        .filter_map(|(from, _)| self.entity(*from)?.ends())
                        .flat_map(|(s, e)| [s, e])
                        .collect()
                };
                let from = self.entities.iter().find(|e| {
                    let Entity::Line { id, a, b, .. } = e else {
                        return false;
                    };
                    !made.contains(id)
                        && joints
                            .iter()
                            .any(|p| ends.same(*p, *a) || ends.same(*p, *b))
                        && self
                            .segment(*id)
                            .is_some_and(|s| beside(shape, s, distance))
                });
                if let Some(from) = from {
                    pairs.push((from.id(), line));
                }
            }
        }
        pairs
    }

    /// オフセットの今の距離。どの関係も同じ距離なので、測れる物 1 つから読む。
    pub(crate) fn offset_gap(&self, parts: &[OffsetPart]) -> Option<f64> {
        parts.iter().find_map(|p| match p {
            OffsetPart::Distance { from, to } => {
                let ((a, b), (p, _)) = (self.segment(*from)?, self.segment(*to)?);
                Some(cross(sub(b, a), sub(p, a)).abs() / len(sub(b, a)))
            }
            OffsetPart::Radius { from, to } => {
                Some((self.round_size(*from)? - self.round_size(*to)?).abs())
            }
            OffsetPart::Corner { arc } => self.round_size(*arc),
            _ => None,
        })
    }

    /// 角を丸めた円弧のうち、中心が `cut` のどれかの端にある物。
    fn cut_corners(
        &self,
        parts: &[OffsetPart],
        cut: &BTreeSet<EntityId>,
    ) -> Vec<(EntityId, EntityId, Support)> {
        let mut out = vec![];
        let ends = self.stored_joints();
        for p in parts {
            let OffsetPart::Corner { arc } = p else {
                continue;
            };
            let Some(center) = self.arc_center(*arc) else {
                continue;
            };
            let old = cut.iter().find(|id| {
                self.entity(**id)
                    .and_then(Entity::ends)
                    .is_some_and(|(a, b)| ends.same(a, center) || ends.same(b, center))
            });
            if let Some(support) = old.and_then(|id| self.support(*id)) {
                out.push((*arc, center, support));
            }
        }
        out
    }

    /// 元の曲線が消えるオフセットの距離の寸法の、新しい付け先(寸法、拘束、札の位置を保つか)。
    /// 代わりの元があればそこへ、無ければ残った組の 1 つへ移す。名前と式は変えない。
    fn moved_dims(
        &self,
        pairs: &[(EntityId, EntityId)],
        cut: &BTreeSet<EntityId>,
        moved: &dyn Fn(EntityId) -> Option<EntityId>,
    ) -> Vec<(ConstraintId, K, bool)> {
        let ends = |id: EntityId, p: EntityId| {
            self.entity(id)
                .and_then(Entity::ends)
                .is_some_and(|(a, b)| a == p || b == p)
        };
        // 寸法が測っている組の元
        let source = |k: &K| match k {
            K::PointLineDistance { point, line, .. } => pairs
                .iter()
                .find(|(from, to)| from == line && ends(*to, *point))
                .map(|p| p.0),
            K::CircleDistance { circle, other, .. } => pairs
                .iter()
                .find(|(f, t)| (f, t) == (circle, other) || (t, f) == (circle, other))
                .map(|p| p.0),
            _ => None,
        };
        let dims: Vec<_> = self
            .constraints
            .iter()
            .filter(|c| !c.reference)
            .filter_map(|c| Some((c, source(&c.kind)?)))
            .collect();
        let measured = dims.iter().any(|(_, from)| moved(*from).is_some());
        let mut out = vec![];
        for (c, from) in dims {
            if !cut.contains(&from) {
                continue;
            }
            if let Some(n) = moved(from) {
                let mut kind = c.kind.clone();
                match &mut kind {
                    K::PointLineDistance { line, .. } => *line = n,
                    K::CircleDistance { circle, other, .. } => {
                        *(if *circle == from { circle } else { other }) = n;
                    }
                    _ => {}
                }
                out.push((c.id, kind, true));
            } else if !measured && out.is_empty() {
                let value = c.kind.value().unwrap_or_default().to_string();
                if let Some(kind) = self.pair_dim(pairs, cut, value) {
                    out.push((c.id, kind, false));
                }
            }
        }
        out
    }

    /// 写しの円・円弧を切る時の、元との間の距離の寸法の、新しい付け先(切った後の片)。
    fn moved_circle_dims(
        &self,
        pairs: &[(EntityId, EntityId)],
        cut: &BTreeSet<EntityId>,
        next: &dyn Fn(&Sketch, EntityId) -> Option<EntityId>,
    ) -> Vec<(ConstraintId, K, bool)> {
        self.constraints
            .iter()
            .filter(|c| !c.reference)
            .filter_map(|c| {
                let mut kind = c.kind.clone();
                let K::CircleDistance { circle, other, .. } = &mut kind else {
                    return None;
                };
                let of = |from: EntityId, to: EntityId| {
                    cut.contains(&to) && !cut.contains(&from) && pairs.contains(&(from, to))
                };
                if of(*circle, *other) {
                    *other = next(self, *other)?;
                } else if of(*other, *circle) {
                    *circle = next(self, *circle)?;
                } else {
                    return None;
                }
                Some((c.id, kind, true))
            })
            .collect()
    }

    /// 元も写しも残る組の間の距離の寸法(線分の組を先に選ぶ)。
    fn pair_dim(
        &self,
        pairs: &[(EntityId, EntityId)],
        cut: &BTreeSet<EntityId>,
        value: String,
    ) -> Option<K> {
        let live = || {
            pairs
                .iter()
                .filter(|(from, to)| !cut.contains(from) && !cut.contains(to))
        };
        live()
            .find_map(|(from, to)| match self.entity(*to) {
                Some(Entity::Line { a, .. }) => Some(K::PointLineDistance {
                    point: *a,
                    line: *from,
                    value: value.clone(),
                }),
                _ => None,
            })
            .or_else(|| {
                live().next().map(|(from, to)| K::CircleDistance {
                    circle: *from,
                    other: *to,
                    far: false,
                    value: value.clone(),
                })
            })
    }

    fn segment(&self, id: EntityId) -> Option<([f64; 2], [f64; 2])> {
        match self.entity(id)? {
            Entity::Line { a, b, .. } => Some((self.pos(*a)?, self.pos(*b)?)),
            _ => None,
        }
    }

    fn arc_center(&self, id: EntityId) -> Option<EntityId> {
        match self.entity(id)? {
            Entity::Arc { center, .. } => Some(*center),
            _ => None,
        }
    }

    fn round_size(&self, id: EntityId) -> Option<f64> {
        match self.entity(id)? {
            Entity::Circle { radius, .. } => Some(*radius),
            Entity::Arc { center, start, .. } => {
                Some(len(sub(self.pos(*start)?, self.pos(*center)?)))
            }
            _ => None,
        }
    }

    fn support(&self, id: EntityId) -> Option<Support> {
        match self.entity(id)? {
            Entity::Line { .. } => self.segment(id).map(|(a, b)| Support::Line(a, b)),
            Entity::Arc { center, .. } | Entity::Circle { center, .. } => {
                Some(Support::Round(*center, self.round_size(id)?))
            }
            _ => None,
        }
    }

    /// 曲線 `e` が同じ線(直線か、同じ中心と半径の円)の上にあるか。
    fn on_support(&self, e: &Entity, support: &Support) -> bool {
        match (self.support(e.id()), support) {
            (Some(Support::Line(p, q)), Support::Line(a, b)) => {
                let d = sub(*b, *a);
                [p, q]
                    .iter()
                    .all(|x| cross(d, sub(*x, *a)).abs() <= SAME * len(d))
            }
            (Some(Support::Round(c, r)), Support::Round(center, radius)) => {
                c == *center && (r - radius).abs() < SAME
            }
            _ => false,
        }
    }
}

/// 線分 `copy` が、線分 `from` と平行で `distance` だけ離れているか。
fn beside(copy: ([f64; 2], [f64; 2]), from: ([f64; 2], [f64; 2]), distance: f64) -> bool {
    let d = sub(from.1, from.0);
    let gap = |p: [f64; 2]| cross(d, sub(p, from.0)) / len(d);
    let (g, h) = (gap(copy.0), gap(copy.1));
    dot(d, d) > 0.0 && (g - h).abs() < SAME && (g.abs() - distance).abs() < SAME
}
