//! つながった端: 曲線の端どうしが 1 つの角を作るかを決める所。連なり選び([`Sketch::chain_of`])・
//! オフセット・角の丸めと面取りは、どれもここの答えを使う。
//!
//! 端がつながっているのは、同じ点を使う時、一致の拘束で結ばれている時、別の点でも同じ位置にある時。
//! 端がつながっていない 2 本の線分は、[`Sketch::corner_of_lines`] で交わる所まで延ばすか切って角にする。

use crate::edit::{refs, uses};
use crate::ends::{SAME, tied_groups};
use crate::geom::{add, cross, dot, len, scale, sub};
use crate::model::{ConstraintKind as K, Entity, EntityId, Sketch};
use crate::solver::{Solution, SolveStatus};
use std::collections::{BTreeMap, BTreeSet};

/// つながった端の組。
pub(crate) struct Joints(BTreeMap<EntityId, EntityId>);

impl Joints {
    /// 点 `p` の組の代表(つながった端は同じ代表になる。どことも組でなければ `p`)。
    pub(crate) fn of(&self, p: EntityId) -> EntityId {
        let mut p = p;
        while let Some(q) = self.0.get(&p).copied().filter(|q| *q != p) {
            p = q;
        }
        p
    }

    /// 2 つの端がつながっているか。
    pub(crate) fn same(&self, p: EntityId, q: EntityId) -> bool {
        self.of(p) == self.of(q)
    }

    fn tie(&mut self, p: EntityId, q: EntityId) {
        let (p, q) = (self.of(p), self.of(q));
        if p != q {
            self.0.insert(p.max(q), p.min(q));
        }
    }
}

/// 2 本の線分から角を作れない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerRefusal {
    /// 補助線でない線分が 2 本そろっていない
    NotLines,
    /// 平行で交わらない
    Parallel,
    /// 延ばす・切ると、長さや両端の間の寸法、投影などの決まりを破る
    Held,
}

/// 角にするために替える端。
struct Reach {
    line: EntityId,
    end: EntityId,
    far: EntityId,
    /// 端がもう交わる所にある
    there: bool,
}

impl Sketch {
    /// 点の位置を `at` で読んで、つながった端を組にする。同じ曲線の両端は、位置が同じだけでは
    /// 組にしない(長さ 0 の線・一周する円弧)。
    pub(crate) fn joints(&self, at: impl Fn(EntityId) -> Option<[f64; 2]>) -> Joints {
        let mut out = Joints(tied_groups(self));
        let ends: Vec<(EntityId, EntityId)> =
            self.entities.iter().filter_map(Entity::ends).collect();
        let own: BTreeSet<(EntityId, EntityId)> =
            ends.iter().map(|(a, b)| (*a.min(b), *a.max(b))).collect();
        let points: BTreeSet<EntityId> = ends.iter().flat_map(|(a, b)| [*a, *b]).collect();
        let mut spots: Vec<([f64; 2], EntityId)> =
            points.iter().filter_map(|p| Some((at(*p)?, *p))).collect();
        spots.sort_by(|x, y| x.0[0].total_cmp(&y.0[0]));
        for (i, (p, a)) in spots.iter().enumerate() {
            for (q, b) in spots[i + 1..]
                .iter()
                .take_while(|(q, _)| q[0] - p[0] < SAME)
            {
                if len(sub(*p, *q)) < SAME && !own.contains(&(*a.min(b), *a.max(b))) {
                    out.tie(*a, *b);
                }
            }
        }
        out
    }

    /// 保存されている位置で見た、つながった端の組。
    pub(crate) fn stored_joints(&self) -> Joints {
        self.joints(|p| self.pos(p))
    }

    /// 点 `point` か、それとつながった端を使う線分(補助線は除く)。2 本なら丸め・面取りのできる角。
    pub fn lines_meeting_at(&self, sol: &Solution, point: EntityId) -> Vec<EntityId> {
        let joints = self.joints(|p| sol.points.get(&p).copied());
        self.entities
            .iter()
            .filter_map(|e| match e {
                Entity::Line {
                    id,
                    a,
                    b,
                    construction: false,
                } if joints.same(*a, point) || joints.same(*b, point) => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// 2 本の線分の角の点を返す。端がつながっていなければ、交わる所まで延ばすか切って、そこに角の
    /// 点を作る。`lines` は線分と、それを押した所。交わる所が線分の途中なら、押した側を残す。
    ///
    /// 替える前の端の点をほかの線や拘束が使っていれば、その点は動かさずに残し、線分がそこを通り
    /// 続ける拘束を付ける(つながりや寸法を失わない)。断る時はスケッチを変えない。
    /// 先に [`Sketch::adopt_solution`] で解いた位置を写しておく。
    pub fn corner_of_lines(
        &mut self,
        lines: [(EntityId, [f64; 2]); 2],
    ) -> Result<EntityId, CornerRefusal> {
        let before = self.clone();
        let made = self.meet(lines);
        if made.is_err() {
            *self = before;
        }
        made
    }

    fn meet(&mut self, lines: [(EntityId, [f64; 2]); 2]) -> Result<EntityId, CornerRefusal> {
        let ends = |id: EntityId| match self.entity(id) {
            Some(Entity::Line {
                a,
                b,
                construction: false,
                ..
            }) => Ok([*a, *b]),
            _ => Err(CornerRefusal::NotLines),
        };
        let (e1, e2) = (ends(lines[0].0)?, ends(lines[1].0)?);
        if lines[0].0 == lines[1].0 {
            return Err(CornerRefusal::NotLines);
        }
        let joints = self.stored_joints();
        if let Some(p) = e1.iter().find(|p| e2.iter().any(|q| joints.same(**p, *q))) {
            return Ok(*p);
        }
        let seg = |e: [EntityId; 2]| Some((self.pos(e[0])?, self.pos(e[1])?));
        let (Some((p, q)), Some((r, s))) = (seg(e1), seg(e2)) else {
            return Err(CornerRefusal::NotLines);
        };
        let (d, e) = (sub(q, p), sub(s, r));
        let size = len(d) * len(e);
        if size < SAME * SAME {
            return Err(CornerRefusal::NotLines);
        }
        let den = cross(d, e);
        // 丸め・面取りが角とみなす角度の下限と同じ
        if den.abs() / size < 1e-3 {
            return Err(CornerRefusal::Parallel);
        }
        let x = add(p, scale(d, cross(sub(r, p), e) / den));
        let reach = |k: usize, ends: [EntityId; 2], a: [f64; 2], d: [f64; 2]| {
            let param = |w: [f64; 2]| dot(sub(w, a), d) / dot(d, d);
            let (t, near) = (param(x), SAME / len(d));
            let at_start = if t <= near {
                true
            } else if t >= 1.0 - near {
                false
            } else {
                param(lines[k].1) > t
            };
            let (end, far) = if at_start {
                (ends[0], ends[1])
            } else {
                (ends[1], ends[0])
            };
            Reach {
                line: lines[k].0,
                end,
                far,
                there: t.abs() <= near || (t - 1.0).abs() <= near,
            }
        };
        let reaches = [reach(0, e1, p, d), reach(1, e2, r, e)];
        let moving = || reaches.iter().filter(|r| !r.there);
        if moving().any(|r| self.length_is_held(r)) {
            return Err(CornerRefusal::Held);
        }
        let before = self.clone();
        let corner = match reaches.iter().find(|r| r.there) {
            Some(r) => r.end,
            None => self.add_point(x[0], x[1]),
        };
        let mut kept = vec![];
        for r in moving() {
            self.replace_line_end(r.line, r.end, corner);
            let used = self.entities.iter().any(|e| uses(e).contains(&r.end))
                || self
                    .constraints
                    .iter()
                    .any(|c| refs(&c.kind).contains(&r.end))
                || self.projections.iter().any(|p| p.entity == r.end);
            if used {
                kept.push(self.add_constraint(K::PointOnLine {
                    point: r.end,
                    line: r.line,
                }));
            } else {
                self.entities.retain(|e| e.id() != r.end);
            }
        }
        // 相手の線の途中に乗せる拘束は、相手の端になれば要らない
        self.constraints.retain(|c| {
            !matches!(c.kind, K::PointOnLine { point, line }
                if point == corner && reaches.iter().any(|r| r.line == line))
        });
        self.settle_corner(&before, &kept)?;
        Ok(corner)
    }

    /// 線分の長さか両端の間が決まっていて、延ばすことも切ることもできないか。
    fn length_is_held(&self, r: &Reach) -> bool {
        let line = r.line;
        self.projections.iter().any(|p| p.entity == line)
            || self
                .patterns
                .iter()
                .any(|p| p.copies.iter().any(|c| c.entities.contains(&line)))
            || self.constraints.iter().any(|c| match &c.kind {
                K::Length { line: l, .. } | K::Midpoint { line: l, .. } => *l == line,
                K::Equal { a, b } => *a == line || *b == line,
                K::Polygon { sides, .. } => sides.contains(&line),
                k => {
                    k.value().is_some() && {
                        let used = refs(k);
                        used.contains(&r.end) && used.contains(&r.far)
                    }
                }
            })
    }

    /// 角を作った後も、寸法を変えずに解いた形が動かないかを確かめる。`kept` は足した拘束で、
    /// ほかの拘束で決まっていて余分なら外す。
    fn settle_corner(
        &mut self,
        before: &Sketch,
        kept: &[crate::ConstraintId],
    ) -> Result<(), CornerRefusal> {
        let values = before.measured_values(0.0);
        if crate::solve(before, &values).is_err() {
            // 作る前から解けないスケッチでは確かめられない
            return Ok(());
        }
        let sol = crate::solve(self, &values).map_err(|_| CornerRefusal::Held)?;
        let still = self.entities.iter().all(|e| match e {
            Entity::Point { id, x, y } => sol
                .points
                .get(id)
                .is_none_or(|p| len(sub(*p, [*x, *y])) < 1e-5),
            _ => true,
        });
        if !still {
            return Err(CornerRefusal::Held);
        }
        if let SolveStatus::OverConstrained { redundant } = &sol.status {
            self.constraints
                .retain(|c| !(kept.contains(&c.id) && redundant.contains(&c.id)));
        }
        Ok(())
    }

    /// 線分 `line` の端 `from` を点 `to` に替える。
    pub(crate) fn replace_line_end(&mut self, line: EntityId, from: EntityId, to: EntityId) {
        for e in &mut self.entities {
            if let Entity::Line { id, a, b, .. } = e
                && *id == line
            {
                if *a == from {
                    *a = to;
                } else if *b == from {
                    *b = to;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "joints_tests.rs"]
mod tests;
