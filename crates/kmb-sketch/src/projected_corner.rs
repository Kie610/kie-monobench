//! 写した線の来る角を丸める・落とす時と、写した線を延ばす時に、写しと元の形のつながりを保つ。
//!
//! 写した線の端は、計算のたびに元の形の位置へ戻る。端を接点まで縮めたり、当てた相手まで延ばしたり
//! すると、戻した時に丸めが壊れたり相手が引かれて動いたりする。そこで、写しの役目を同じ端の点を使う
//! 補助線へ移し、端を動かす線は普通の線にして、新しい端をその補助線に乗せる。元の形が動くと補助線が
//! 動き、線も付いて行く。

use crate::geom::{cross, len, sub};
use crate::model::{ConstraintKind as K, Entity, EntityId, Sketch};
use crate::solver::determined_by;

/// 同じ直線・円に乗っているとみなす差(mm)。解いた位置の誤差より大きく取る。
const SAME: f64 = 1e-6;

impl Sketch {
    /// 写した線 `curve` の端を動かす前に呼び、写しの役目を補助線へ移す。写した線でなければ何もしない。
    pub(crate) fn hand_over_projection(&mut self, curve: EntityId) {
        if !self.is_projected(curve) {
            return;
        }
        let Some(e) = self.entity(curve).cloned() else {
            return;
        };
        let guide = self.add_entity(&e);
        self.set_construction(guide, true);
        for p in &mut self.projections {
            if p.entity == curve {
                p.entity = guide;
            }
        }
    }

    /// `curve` が乗っている写した線分・円弧のうち、`corner` を端に持つか、`corner` を拘束で
    /// 乗せてある物。
    fn guide_at(&self, curve: EntityId, corner: EntityId) -> Option<EntityId> {
        let pos = |p: EntityId| self.pos(p);
        self.projections.iter().map(|p| p.entity).find(|guide| {
            let Some(g) = self.entity(*guide) else {
                return false;
            };
            if *guide == curve
                || !(g.ends().is_some_and(|(a, b)| a == corner || b == corner)
                    || self.tied_on(corner, *guide))
            {
                return false;
            }
            match (g, self.entity(curve)) {
                (Entity::Line { a, b, .. }, Some(Entity::Line { a: p, b: q, .. })) => {
                    let (Some(a), Some(b), Some(p), Some(q)) = (pos(*a), pos(*b), pos(*p), pos(*q))
                    else {
                        return false;
                    };
                    let d = sub(b, a);
                    [p, q]
                        .iter()
                        .all(|w| cross(d, sub(*w, a)).abs() <= SAME * len(d))
                }
                (Entity::Arc { center, .. }, Some(Entity::Arc { center: c, .. })) => center == c,
                _ => false,
            }
        })
    }

    /// 点 `p` を線分・円弧 `curve` に乗せる拘束があるか。
    fn tied_on(&self, p: EntityId, curve: EntityId) -> bool {
        self.constraints.iter().any(|c| {
            matches!(c.kind,
                K::PointOnLine { point, line: on } | K::PointOnCircle { point, circle: on }
                    if point == p && on == curve)
        })
    }

    /// 曲線 `curve` が乗っている写した線(写しの役目を移した補助線)。両端のどちらからでも探す。
    pub(crate) fn guide_of(&self, curve: EntityId) -> Option<EntityId> {
        let (a, b) = self.entity(curve)?.ends()?;
        self.guide_at(curve, a).or_else(|| self.guide_at(curve, b))
    }

    /// 点 `p` を写した線 `guide` に乗せる拘束。今の拘束で既に乗っていれば `None`。
    pub(crate) fn tie_needed(&self, p: EntityId, guide: EntityId) -> Option<K> {
        let kind = match self.entity(guide)? {
            Entity::Line { .. } => K::PointOnLine {
                point: p,
                line: guide,
            },
            Entity::Arc { .. } => K::PointOnCircle {
                point: p,
                circle: guide,
            },
            _ => return None,
        };
        let known = determined_by(self, &self.measured_values(0.0), &kind, None);
        (!matches!(known, Ok(Some(_)))).then_some(kind)
    }

    /// 写した線 `guide` に乗る線を、ほかの線の端の点 `p` まで延ばす時に、その点を分け合ってよいか。
    /// 元の形と一緒に動ける点か、`guide` の端の点なら分け合う。位置の決まった点を分け合うと、元の形を
    /// 動かした時に満たせない拘束になる。
    pub(crate) fn can_share_end(&self, p: EntityId, guide: EntityId) -> bool {
        self.entity(guide)
            .and_then(Entity::ends)
            .is_some_and(|(a, b)| a == p || b == p)
            || self.tie_needed(p, guide).is_some()
    }

    /// 縮めた線 `curve` の新しい端 `to` を、角 `corner` から出る写した線に乗せる。
    pub(crate) fn tie_to_guide(&mut self, curve: EntityId, corner: EntityId, to: EntityId) {
        let Some(guide) = self.guide_at(curve, corner) else {
            return;
        };
        let fixed = self.projected_parts().0;
        match self.entity(curve).cloned() {
            Some(Entity::Line { .. }) => {
                self.add_constraint(K::PointOnLine {
                    point: to,
                    line: guide,
                });
            }
            // 中心と反対の端が写しの点なら、半径はもう決まっている
            Some(Entity::Arc { start, end, .. })
                if ![start, end].iter().any(|p| *p != to && fixed.contains(p)) =>
            {
                self.add_constraint(K::PointOnCircle {
                    point: to,
                    circle: guide,
                });
            }
            _ => {}
        }
    }

    /// 縮めた線 `curve` の延長に残した角の点 `corner` を留める。写した線に乗る線は、その線が角を
    /// 通るので要らない。
    pub(crate) fn hold_old_corner(&mut self, curve: EntityId, corner: EntityId) {
        if self.entity(curve).is_some() && self.guide_at(curve, corner).is_none() {
            self.attach(corner, curve);
        }
    }
}
