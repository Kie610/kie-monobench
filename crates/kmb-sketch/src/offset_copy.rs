//! 楕円・スプライン・円錐曲線のオフセットの写しを、元の曲線と距離に付いて来させる。
//!
//! 写しの点は解く変数にしない。元とほかの形を解いてから、元の曲線を距離だけずらした点で写しを
//! 作り直し、写しを据えたまま、写しにつながる線や拘束を解く([`solve_copies`])。その解きで元が
//! 動けば作り直しからやり直し、落ち着かなければ止める。
//!
//! 写しの点の数は、元の形が変わって足りなくなれば増える。始めと終わりの点の番号は変わらず、
//! そこに付いた拘束は残る。途中の点は作り直すので、拘束を付けられない。

use crate::curve::Shape;
use crate::free_offset::{self, Span, shifted};
use crate::geom::{add, cross, dot, len, scale, sub};
use crate::model::{ConstraintId, ConstraintKind as K, Entity, EntityId, OffsetPart, Sketch};
use crate::solver::{SketchError, Solution, SolveStatus};
use crate::{PatternAxis, PatternCenter, PatternDef};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

type P2 = [f64; 2];

/// 作り直した写しの点が、据えて解いた時の位置と同じと見なす差(mm)。
const SETTLED: f64 = 1e-6;

/// 写しの作り直しと解きを繰り返す回数の上限。写しにつながる線が元を動かす時だけ 2 回目が要る。
const ROUNDS: usize = 8;

const SEAM_TURNED: &str = "元の曲線の継ぎ目の形が変わり、写しの角の作り方が合わなくなりました。オフセットを作り直してください";
const SOURCE_GONE: &str = "元の曲線が形になりません";
const OPENED: &str = "元の曲線の閉じ方が変わりました。オフセットを作り直してください";
const POINTS_HELD: &str = "写しの点を増やさないと滑らかに表せませんが、鏡像・パターンなどが写しの点を使っています。使っている物を消すか、距離を小さくしてください";
const RESTLESS: &str = "写しにつながる拘束が元の曲線を動かし続けるため、写しの位置が決まりません。写しに付けた拘束を外してください";

/// 解いた後の写し。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopyFit {
    /// 元から離した距離(mm)
    pub gap: f64,
    /// 保存してある点より多くの点で作り直した時の、写しが通る点の全部(同じ数なら空)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<P2>,
}

/// 元に付いて来る写しの 1 本([`OffsetPart::Free`])。
#[derive(Clone, Copy, Debug)]
pub(crate) struct FreeCopy {
    pub group: ConstraintId,
    pub from: EntityId,
    pub to: EntityId,
    outward: bool,
    gap: f64,
}

/// ずらした線の端のでき方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joint {
    /// 閉じた曲線
    Closed,
    /// 端の開いた曲線
    Open,
    /// 継ぎ目の両側が 1 つの点でつながる
    Joined,
    /// 継ぎ目で角になる曲線を、角の開く側へずらした(両端の間に角を作る)
    Corner,
}

/// ずらした線が通る点。
pub(crate) struct Placed {
    pub joint: Joint,
    pub points: Vec<P2>,
}

/// 始まりと終わりが同じ所にある開いた曲線か(継ぎ目で角になる閉じた輪郭)。
pub(crate) fn has_seam(shape: &Shape) -> bool {
    let (lo, hi) = shape.domain();
    !shape.closed() && len(sub(shape.at(lo), shape.at(hi))) <= 1e-9 * shape.size().max(1.0)
}

/// 曲線を、たどる向きの左へずらす時の側。`outward` は閉じた曲線なら外、開いた曲線なら左。
fn left_of(shape: &Shape, outward: bool) -> bool {
    if shape.closed() {
        (area(shape) < 0.0) == outward
    } else {
        outward
    }
}

/// 折れ線にして測った、囲む面積の 2 倍(反時計回りなら正)。
pub(crate) fn area(shape: &Shape) -> f64 {
    let p: Vec<P2> = shape
        .polyline(1e-3 * shape.size().max(1.0))
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    (0..p.len())
        .map(|i| cross(p[i], p[(i + 1) % p.len()]))
        .sum()
}

/// 曲線 `shape` を左へ `shift`(負なら右へ)ずらした線の、通る点。`count` 等分から始める。
pub(crate) fn place(shape: &Shape, shift: f64, count: usize) -> Result<Placed, &'static str> {
    let (lo, hi) = shape.domain();
    let through = |lo: f64, hi: f64, ring: bool| {
        let span = Span {
            lo,
            hi,
            closed: shape.closed(),
            ring,
        };
        free_offset::points(shape, shift, &span, count)
    };
    let placed = |joint, points| Ok(Placed { joint, points });
    if shape.closed() {
        return placed(Joint::Closed, through(lo, hi, false)?);
    }
    if !has_seam(shape) {
        return placed(Joint::Open, through(lo, hi, false)?);
    }
    let (t_in, t_out) = (shape.tangent(hi), shape.tangent(lo));
    let turn = cross(t_in, t_out);
    let join = |mut pts: Vec<P2>, p: P2| {
        let last = pts.len() - 1;
        (pts[0], pts[last]) = (p, p);
        pts
    };
    // なめらかな継ぎ目: 両側の端は同じ所に来る
    if turn.abs() < 1e-9 && dot(t_in, t_out) > 0.0 {
        let m = scale(
            add(shifted(shape, shift, lo), shifted(shape, shift, hi)),
            0.5,
        );
        return placed(Joint::Joined, join(through(lo, hi, true)?, m));
    }
    // ずらす向きと曲がる向きが逆なら、ずらすと開く角
    if turn * shift < 0.0 {
        return placed(Joint::Corner, through(lo, hi, false)?);
    }
    // ずらすと重なる角: 継ぎ目の両側が交わる所を探して、そこまで詰める
    let size = shape.size().max(1.0);
    let Some((ta, tb)) = crate::freeform::seam_crossing(shape, shift, size) else {
        return Err(crate::freeform::SEAM_GONE);
    };
    let p = shifted(shape, shift, ta);
    placed(Joint::Joined, join(through(ta, tb, true)?, p))
}

impl Sketch {
    /// 元に付いて来る写し。元が別の写しなら、その写しの後に並べる。
    pub(crate) fn free_copies(&self) -> Vec<FreeCopy> {
        let mut rest: Vec<FreeCopy> = vec![];
        for c in &self.constraints {
            let K::Offset { parts } = &c.kind else {
                continue;
            };
            rest.extend(parts.iter().filter_map(|p| match *p {
                OffsetPart::Free {
                    from,
                    to,
                    outward,
                    gap,
                } => Some(FreeCopy {
                    group: c.id,
                    from,
                    to,
                    outward,
                    gap,
                }),
                _ => None,
            }));
        }
        let mut out: Vec<FreeCopy> = vec![];
        while !rest.is_empty() {
            let waits: BTreeSet<EntityId> = rest.iter().map(|c| c.to).collect();
            let (ready, later): (Vec<_>, Vec<_>) =
                rest.into_iter().partition(|c| !waits.contains(&c.from));
            if ready.is_empty() {
                // 互いを元にする壊れた文書: 並べようが無いのでそのまま渡す
                out.extend(later);
                break;
            }
            out.extend(ready);
            rest = later;
        }
        out
    }

    /// 元に付いて来る写しの点(据えて解く)。
    pub fn copy_points(&self) -> BTreeSet<EntityId> {
        self.free_copies()
            .iter()
            .filter_map(|c| self.entity(c.to))
            .flat_map(Entity::points)
            .collect()
    }

    /// 元に付いて来る写しの、端でない点。元が変わると作り直すので、拘束を付けたり線をつないだり
    /// できない(画面は選ぶ候補に出さない)。
    pub fn copy_inner_points(&self) -> BTreeSet<EntityId> {
        self.free_copies()
            .iter()
            .flat_map(|c| self.inner_points(c.to))
            .collect()
    }

    fn inner_points(&self, spline: EntityId) -> Vec<EntityId> {
        match self.entity(spline) {
            Some(Entity::Spline { points, closed, .. }) if *closed => points.clone(),
            Some(Entity::Spline { points, .. }) if points.len() > 2 => {
                points[1..points.len() - 1].to_vec()
            }
            _ => vec![],
        }
    }

    /// 写しの途中の点に付けた拘束があれば、その誤り。鏡像の写しが持つ対称は、点の並びの順に
    /// 結ぶので許す。
    pub(crate) fn check_copy_constraints(&self) -> Result<(), SketchError> {
        let inner = self.copy_inner_points();
        for c in &self.constraints {
            if matches!(c.kind, K::Symmetric { .. } | K::SymmetricPairs { .. }) {
                continue;
            }
            if let Some(p) = crate::refs(&c.kind).into_iter().find(|p| inner.contains(p)) {
                return Err(SketchError::CopyPoint {
                    owner: c.id,
                    target: p,
                });
            }
        }
        Ok(())
    }

    /// 写し `to` の途中の点を、写しのほかに使っている物があるか(あれば点の数を変えられない)。
    fn inner_points_used(&self, to: EntityId) -> bool {
        let inner: BTreeSet<EntityId> = self.inner_points(to).into_iter().collect();
        self.entities
            .iter()
            .any(|e| e.id() != to && e.points().iter().any(|p| inner.contains(p)))
            || self
                .constraints
                .iter()
                .any(|c| crate::refs(&c.kind).iter().any(|p| inner.contains(p)))
            || self.patterns.iter().any(|p| p.def.entities().contains(&to))
    }

    /// 写し `to` を、通る点の並び `pts` に作り直す。両端の点の番号は保ち、途中の点は今ある物から
    /// 使い、足りなければ足し、余れば消す。
    fn set_copy_points(&mut self, to: EntityId, pts: &[P2]) {
        let Some(Entity::Spline {
            points: old,
            closed,
            ..
        }) = self.entity(to).cloned()
        else {
            return;
        };
        let last = (!closed).then(|| old[old.len() - 1]);
        let head = if closed {
            &old[..]
        } else {
            &old[..old.len() - 1]
        };
        let want = pts.len() - usize::from(!closed);
        let mut new: Vec<EntityId> = head.iter().copied().take(want).collect();
        while new.len() < want {
            new.push(self.add_point(0.0, 0.0));
        }
        let gone: BTreeSet<EntityId> = head.iter().copied().skip(want).collect();
        new.extend(last);
        for (id, p) in new.iter().zip(pts) {
            self.set_point(*id, p[0], p[1]);
        }
        for e in &mut self.entities {
            if let Entity::Spline { id, points, .. } = e
                && *id == to
            {
                *points = new.clone();
            }
        }
        self.entities.retain(|e| !gone.contains(&e.id()));
    }

    /// スプライン `id` の点の、保存されている位置。
    fn spline_positions(&self, id: EntityId) -> Vec<P2> {
        match self.entity(id) {
            Some(Entity::Spline { points, .. }) => {
                points.iter().filter_map(|p| self.pos(*p)).collect()
            }
            _ => vec![],
        }
    }

    fn set_copy_gap(&mut self, copy: EntityId, value: f64) {
        for c in &mut self.constraints {
            let K::Offset { parts } = &mut c.kind else {
                continue;
            };
            for p in parts {
                if let OffsetPart::Free { to, gap, .. } = p
                    && *to == copy
                {
                    *gap = value;
                }
            }
        }
    }

    /// 解いた後の写しを、保存する形へ写す([`Sketch::adopt_solution`])。
    pub(crate) fn adopt_copies(&mut self, copies: &BTreeMap<EntityId, CopyFit>) {
        for (id, fit) in copies {
            self.set_copy_gap(*id, fit.gap);
            if !fit.points.is_empty() && !self.inner_points_used(*id) {
                self.set_copy_points(*id, &fit.points);
            }
        }
    }

    /// 写しの元からの距離。同じまとまりの寸法があればその値、線分や円の写しがあれば解けた
    /// 位置で測った距離、どちらも無ければ保存してある距離。
    fn copy_gap(&self, copy: &FreeCopy, values: &HashMap<ConstraintId, f64>) -> f64 {
        let parts = self.constraints.iter().find_map(|c| match &c.kind {
            K::Offset { parts } if c.id == copy.group => Some(parts),
            _ => None,
        });
        let Some(parts) = parts else {
            return copy.gap;
        };
        self.copy_dims(parts)
            .find_map(|id| values.get(&id).copied())
            .or_else(|| self.offset_gap(parts))
            .unwrap_or(copy.gap)
    }

    /// まとまり `parts` の写しの距離を決めている寸法。
    pub(crate) fn copy_dims<'a>(
        &'a self,
        parts: &'a [OffsetPart],
    ) -> impl Iterator<Item = ConstraintId> + 'a {
        self.constraints
            .iter()
            .filter(|c| !c.reference)
            .filter(|c| match c.kind {
                K::CurveDistance { curve, other, .. } => parts.iter().any(
                    |p| matches!(p, OffsetPart::Free { from, to, .. } if (*from, *to) == (curve, other)),
                ),
                _ => false,
            })
            .map(|c| c.id)
    }

    /// まとまり `group` の写しの距離を決めている寸法があるか(線分や円の写しと組の時は、ある物とする。
    /// その距離の決まり方は、解いた側の自由度に出る)。
    fn has_gap_dim(&self, group: ConstraintId) -> bool {
        self.constraints.iter().any(|c| match &c.kind {
            K::Offset { parts } if c.id == group => {
                self.copy_dims(parts).next().is_some() || self.offset_gap(parts).is_some()
            }
            _ => false,
        })
    }

    /// 保存してある、写し `other` の元 `curve` からの距離。写しでなければ `None`。
    pub(crate) fn stored_gap(&self, curve: EntityId, other: EntityId) -> Option<f64> {
        self.free_copies()
            .iter()
            .find(|c| (c.from, c.to) == (curve, other))
            .map(|c| c.gap)
    }

    /// 写しの距離の寸法を引く 2 点(元の曲線の上、写しの真ん中の点)。解けた位置で取る。
    pub fn copy_distance_points(
        &self,
        sol: Option<&Solution>,
        curve: EntityId,
        other: EntityId,
    ) -> Option<(P2, P2)> {
        let shape = |id| match sol {
            Some(s) => self.solved_shape(s, id),
            None => self.shape(id),
        };
        let (from, to) = (shape(curve)?, shape(other)?);
        let (lo, hi) = to.domain();
        let q = to.at(0.5 * (lo + hi));
        Some((from.at(from.closest(q).0), q))
    }

    /// 写しの作り直しに使う形を除いたスケッチと、写しのほかにも除いた物があるか。除くのは、写しと、
    /// 写しの点を使う図形と、それらを指す拘束(どれも、作り直した写しを据えてから解く)。
    pub(crate) fn without_copies(&self) -> (Sketch, bool) {
        let mut gone = self.copy_points();
        gone.extend(self.free_copies().iter().map(|c| c.to));
        let own = gone.len();
        gone.extend(
            self.entities
                .iter()
                .filter(|e| e.points().iter().any(|p| gone.contains(p)))
                .map(Entity::id)
                .collect::<Vec<_>>(),
        );
        let mut attached = gone.len() > own;
        let mut s = self.clone();
        s.entities.retain(|e| !gone.contains(&e.id()));
        s.constraints.retain_mut(|c| {
            let touches = match &mut c.kind {
                K::Offset { parts } => {
                    let all = parts.len();
                    parts.retain(|p| !p.refs().iter().any(|r| gone.contains(r)));
                    return !parts.is_empty() || all == 0;
                }
                K::CurveDistance { other, .. } if gone.contains(other) => return false,
                K::Pattern { pattern } => self.pattern_uses(*pattern, &gone),
                k => crate::refs(k).iter().any(|r| gone.contains(r)),
            };
            attached |= touches;
            !touches
        });
        s.projections.retain(|p| !gone.contains(&p.entity));
        s.centerlines.retain(|c| !gone.contains(c));
        (s, attached)
    }

    fn pattern_uses(&self, id: crate::PatternId, gone: &BTreeSet<EntityId>) -> bool {
        let Some(p) = self.pattern(id) else {
            return false;
        };
        let frame = match &p.def {
            PatternDef::Circular(c) => {
                matches!(c.center, PatternCenter::Point(q) if gone.contains(&q))
            }
            PatternDef::Rectangular(r) => r
                .directions
                .iter()
                .any(|d| matches!(d.axis, PatternAxis::Line(l) if gone.contains(&l))),
        };
        frame
            || p.copies
                .iter()
                .flat_map(|c| c.entities.iter().chain(&c.from))
                .any(|e| gone.contains(e))
    }

    /// 消える曲線 `gone` が測っている写しの距離の寸法を、同じまとまりの残る写しへ移す
    /// (残った写しが距離の寸法を失わないように)。
    pub(crate) fn rehome_copy_dims(&mut self, gone: &BTreeSet<EntityId>) {
        let alive = |p: &OffsetPart| match *p {
            OffsetPart::Free { from, to, .. } if !gone.contains(&from) && !gone.contains(&to) => {
                Some((from, to))
            }
            _ => None,
        };
        let mut moves = vec![];
        for c in &self.constraints {
            if let K::Offset { parts } = &c.kind
                && let Some(pair) = parts.iter().find_map(alive)
            {
                moves.extend(self.copy_dims(parts).map(|id| (id, pair)));
            }
        }
        for (id, pair) in moves {
            if let Some(c) = self.constraints.iter_mut().find(|c| c.id == id)
                && let K::CurveDistance { curve, other, .. } = &mut c.kind
                && (gone.contains(curve) || gone.contains(other))
            {
                (*curve, *other) = pair;
                (c.at, c.label) = (None, None);
            }
        }
    }

    /// 元に付いて来る関係の無くなった組を測る、写しの距離の寸法を消す(その寸法は関係の側で
    /// 効くので、残すと解けない)。
    pub(crate) fn drop_loose_copy_dims(&mut self) {
        let pairs: Vec<_> = self.free_copies().iter().map(|c| (c.from, c.to)).collect();
        self.constraints.retain(|c| match c.kind {
            K::CurveDistance { curve, other, .. } => pairs.contains(&(curve, other)),
            _ => true,
        });
    }

    /// 解けた位置だけを写す(札や長さ 0 の線の控えは変えない)。
    pub(crate) fn take_positions(&mut self, sol: &Solution) {
        for e in &mut self.entities {
            match e {
                Entity::Point { id, x, y } => {
                    if let Some(p) = sol.points.get(id) {
                        [*x, *y] = *p;
                    }
                }
                Entity::Circle { id, radius, .. } => {
                    if let Some(r) = sol.radii.get(id) {
                        *radius = *r;
                    }
                }
                _ => {}
            }
        }
    }

    /// 同じ番号の要素の、保存されている位置と半径を `other` から写す。
    pub(crate) fn take_stored(&mut self, other: &Sketch) {
        for e in &mut self.entities {
            match (other.entity(e.id()), e) {
                (Some(Entity::Point { x, y, .. }), Entity::Point { x: px, y: py, .. }) => {
                    (*px, *py) = (*x, *y);
                }
                (Some(Entity::Circle { radius, .. }), Entity::Circle { radius: r, .. }) => {
                    *r = *radius
                }
                _ => {}
            }
        }
    }

    /// 写しを除いて解いた `sol` で、どの写しも保存してある位置のままか。
    pub(crate) fn copies_stay(&self, sol: &Solution, values: &HashMap<ConstraintId, f64>) -> bool {
        let mut s = self.clone();
        s.take_positions(sol);
        self.free_copies().iter().all(|c| {
            s.place_copy(c, s.copy_gap(c, values)).is_ok_and(|points| {
                let held = s.spline_positions(c.to);
                held.len() == points.len()
                    && held
                        .iter()
                        .zip(&points)
                        .all(|(a, b)| len(sub(*a, *b)) <= SETTLED)
            })
        })
    }

    /// 写し `copy` を今の元の形から求める。
    fn place_copy(&self, copy: &FreeCopy, gap: f64) -> Result<Vec<P2>, &'static str> {
        let shape = self.shape(copy.from).ok_or(SOURCE_GONE)?;
        let Some(Entity::Spline { points, closed, .. }) = self.entity(copy.to) else {
            return Err(SOURCE_GONE);
        };
        let side = if left_of(&shape, copy.outward) {
            1.0
        } else {
            -1.0
        };
        let count = points.len() - usize::from(!closed);
        let placed = place(&shape, side * gap, count)?;
        let joined = !closed && points[0] == points[points.len() - 1];
        match placed.joint {
            Joint::Closed if !closed => Err(OPENED),
            Joint::Open | Joint::Corner | Joint::Joined if *closed => Err(OPENED),
            Joint::Joined if !joined => Err(SEAM_TURNED),
            Joint::Open | Joint::Corner if joined => Err(SEAM_TURNED),
            _ if placed.points.len() != points.len() && self.inner_points_used(copy.to) => {
                Err(POINTS_HELD)
            }
            _ => Ok(placed.points),
        }
    }
}

type Solved = Result<Solution, SketchError>;

/// 写しのあるスケッチを解く。まず `first` で写しを除いた形を解き、元の曲線から写しを作り直して
/// 据え、`whole` で全体を解く。写しにつながる線が元を動かした時は、作り直しから繰り返す。
/// `first` には、写しのほかにも除いた物があるか(写しに線や拘束がつながっているか)も渡す。
pub(crate) fn solve_copies(
    sketch: &Sketch,
    values: &HashMap<ConstraintId, f64>,
    first: &dyn Fn(&Sketch, bool) -> Solved,
    whole: &dyn Fn(&Sketch) -> Solved,
) -> Solved {
    sketch.check_copy_constraints()?;
    let (base, attached) = sketch.without_copies();
    let start = first(&base, attached)?;
    let mut work = sketch.clone();
    work.take_positions(&start);
    if matches!(start.status, SolveStatus::Inconsistent { .. }) {
        // 元の形が解けないので写しは作り直さない
        let mut sol = whole(&work)?;
        if !matches!(sol.status, SolveStatus::Inconsistent { .. }) {
            (sol.status, sol.max_residual) = (start.status, start.max_residual);
        }
        return Ok(back(sketch, sol, &[]));
    }
    let copies = sketch.free_copies();
    let mut iterations = start.iterations;
    let mut last: Option<Solution> = None;
    for _ in 0..ROUNDS {
        let mut moved: f64 = 0.0;
        let mut placed = vec![];
        for c in &copies {
            let gap = work.copy_gap(c, values);
            let points = match work.place_copy(c, gap) {
                Ok(p) => p,
                Err(why) => return stop(sketch, &work, c.group, why, whole),
            };
            let held = work.spline_positions(c.to);
            moved = moved.max(if held.len() == points.len() {
                let gaps = held.iter().zip(&points).map(|(a, b)| len(sub(*a, *b)));
                gaps.fold(0.0, f64::max)
            } else {
                f64::INFINITY
            });
            work.set_copy_points(c.to, &points);
            work.set_copy_gap(c.to, gap);
            placed.push((*c, gap, points));
        }
        if moved <= SETTLED
            && let Some(sol) = last
        {
            return Ok(back(sketch, sol, &placed));
        }
        let mut sol = whole(&work)?;
        iterations += sol.iterations;
        sol.iterations = iterations;
        if matches!(sol.status, SolveStatus::Inconsistent { .. }) {
            return Ok(back(sketch, sol, &placed));
        }
        work.take_positions(&sol);
        last = Some(sol);
    }
    let group = copies.first().map_or(ConstraintId(0), |c| c.group);
    stop(sketch, &work, group, RESTLESS, whole)
}

/// 作り直せない写しを保存してある位置に残し、まとまり `group` を満たせない拘束として理由を付ける。
fn stop(
    sketch: &Sketch,
    work: &Sketch,
    group: ConstraintId,
    why: &str,
    whole: &dyn Fn(&Sketch) -> Solved,
) -> Solved {
    let mut shown = sketch.clone();
    let kept = sketch.copy_points();
    for e in &sketch.entities {
        match (e, work.entity(e.id())) {
            (Entity::Point { id, .. }, Some(Entity::Point { x, y, .. })) if !kept.contains(id) => {
                shown.set_point(*id, *x, *y);
            }
            _ => {}
        }
    }
    let mut sol = whole(&shown)?;
    sol.status = SolveStatus::Inconsistent {
        conflicting: vec![group],
    };
    sol.offset_fault = Some(why.to_string());
    Ok(back(sketch, sol, &[]))
}

/// 作り直した写しで解いた結果を、`sketch` の要素の結果に直す。点の数が変わった写しは、通る点の
/// 全部を [`CopyFit`] に入れ、保存してある途中の点は写しの上に並べる。
fn back(sketch: &Sketch, mut sol: Solution, placed: &[(FreeCopy, f64, Vec<P2>)]) -> Solution {
    for (c, gap, points) in placed {
        let Some(Entity::Spline {
            points: ids,
            closed,
            ..
        }) = sketch.entity(c.to)
        else {
            continue;
        };
        let ends = usize::from(!closed);
        let (have, want) = (ids.len() - ends, points.len() - ends);
        for (i, id) in ids.iter().enumerate() {
            sol.points.insert(*id, points[i * want / have]);
        }
        sol.copies.insert(
            c.to,
            CopyFit {
                gap: *gap,
                points: if have == want { vec![] } else { points.clone() },
            },
        );
    }
    let known: BTreeSet<EntityId> = sketch.entities.iter().map(Entity::id).collect();
    sol.points.retain(|id, _| known.contains(id));
    sol.fixed.retain(|id| known.contains(id));
    // 写しは据えて解くので、いつも決まった物として出る。元が動けるなら写しも動ける
    for c in sketch.free_copies() {
        if let Some(e) = sketch.entity(c.to) {
            let free = !sol.fixed.contains(&c.from) || !sketch.has_gap_dim(c.group);
            for id in e.points().into_iter().chain([c.to]) {
                if free {
                    sol.fixed.remove(&id);
                } else {
                    sol.fixed.insert(id);
                }
            }
        }
    }
    sol
}

#[cfg(test)]
#[path = "offset_copy_tests.rs"]
mod tests;
