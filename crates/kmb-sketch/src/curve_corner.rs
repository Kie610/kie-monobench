//! 円弧・楕円弧・スプライン・円錐曲線の来る角のフィレット。2 本の曲線を半径だけ内へずらした線の
//! 交わる所が丸めの中心で、そこから両方の曲線へ下ろした所が接点になる。2 本とも線分の角は
//! [`Sketch::fillet_corner`] が式で直に求める。

use crate::curve::{P2, Shape};
use crate::edit::{refs, uses};
use crate::geom::{add, cross, dot, len, scale, sub};
use crate::model::{ConstraintKind as K, Entity, EntityId, Sketch};
use crate::solver::Solution;
use std::collections::BTreeSet;
use std::f64::consts::PI;

/// 角に来る曲線 1 本。
struct Arm {
    id: EntityId,
    /// 角にある端の点
    end: EntityId,
    /// 角が始点の側にあるか
    at_start: bool,
    shape: Shape,
}

impl Arm {
    /// 角を 0、反対の端を 1 とした所 `u` の、曲線のパラメータ。
    fn param(&self, u: f64) -> f64 {
        let (lo, hi) = self.shape.domain();
        if self.at_start {
            lo + u * (hi - lo)
        } else {
            hi - u * (hi - lo)
        }
    }

    fn at(&self, u: f64) -> P2 {
        self.shape.at(self.param(u))
    }

    /// 角から離れる向き。
    fn away(&self, u: f64) -> P2 {
        let t = self.shape.tangent(self.param(u));
        if self.at_start { t } else { scale(t, -1.0) }
    }

    /// 角から離れる向きの左へ `shift` ずらした点。
    fn shifted(&self, u: f64, shift: f64) -> P2 {
        let d = self.away(u);
        add(self.at(u), [-d[1] * shift, d[0] * shift])
    }
}

/// 丸めの円弧の置き方。
struct Round {
    center: P2,
    /// 両方の曲線の接点(角を 0、反対の端を 1 とした所)
    touch: [f64; 2],
    /// 中心が、1 本目を角から離れる向きに見て左にあるか
    left: bool,
}

/// 曲線を区切る数。角の近くほど細かく区切り、小さい半径でも交わる所を見落とさない。
const STEPS: usize = 128;

fn step(i: usize) -> f64 {
    let k = i as f64 / STEPS as f64;
    k * k
}

/// 2 本が角で折れ曲がっていれば、2 本目が 1 本目の左にあるか。まっすぐ・滑らかにつながる所と、
/// 折り返して重なる所は `None`。
fn bend(arms: &[Arm; 2]) -> Option<bool> {
    let (d, e) = (arms[0].away(0.0), arms[1].away(0.0));
    let angle = dot(d, e).clamp(-1.0, 1.0).acos();
    (1e-3..PI - 1e-3)
        .contains(&angle)
        .then(|| cross(d, e) > 0.0)
}

/// 半径 `r` の円弧を角にいちばん近い所へ置く。置けなければ `None`。
fn place(arms: &[Arm; 2], r: f64) -> Option<Round> {
    let left = bend(arms)?;
    let shift = if left { [r, -r] } else { [-r, r] };
    let line = |k: usize| -> Vec<P2> {
        (0..=STEPS)
            .map(|i| arms[k].shifted(step(i), shift[k]))
            .collect()
    };
    let (p, q) = (line(0), line(1));
    // ずらした折れ線どうしの交わりを、角に近い順に試す。曲線の曲がりが半径よりきつい所では、
    // ずらした線が折り返して、置けない所でも交わる
    let mut met: Vec<(usize, [f64; 2])> = vec![];
    for i in 0..STEPS {
        for j in 0..STEPS {
            let (d, e) = (sub(p[i + 1], p[i]), sub(q[j + 1], q[j]));
            let den = cross(d, e);
            if den.abs() < 1e-300 {
                continue;
            }
            let w = sub(q[j], p[i]);
            let (a, b) = (cross(w, e) / den, cross(w, d) / den);
            let on = -1e-9..=1.0 + 1e-9;
            if on.contains(&a) && on.contains(&b) {
                let at = |i: usize, a: f64| step(i) + (step(i + 1) - step(i)) * a;
                met.push((i + j, [at(i, a), at(j, b)]));
            }
        }
    }
    met.sort_by_key(|m| m.0);
    met.into_iter()
        .find_map(|(_, u)| settle(arms, r, shift, u))
        .map(|(center, touch)| Round {
            center,
            touch,
            left,
        })
}

/// ずらした曲線の交わりの見当 `u` を詰めて、中心と接点を返す。丸めを置けない交わりなら `None`。
fn settle(arms: &[Arm; 2], r: f64, shift: [f64; 2], mut u: [f64; 2]) -> Option<(P2, [f64; 2])> {
    // ずらした曲線の上で、2 つの点が重なるように詰める(ニュートン法)
    let gap = |u: [f64; 2]| {
        sub(
            arms[0].shifted(u[0], shift[0]),
            arms[1].shifted(u[1], shift[1]),
        )
    };
    let size = 1.0 + arms[0].shape.size() + arms[1].shape.size();
    for _ in 0..40 {
        let f = gap(u);
        if len(f) < 1e-13 * size {
            break;
        }
        let slope = |k: usize| {
            let h = 1e-6 * u[k].clamp(1e-3, 1.0);
            let (a, b) = ((u[k] - h).max(0.0), (u[k] + h).min(1.0));
            let (x, y) = (arms[k].shifted(a, shift[k]), arms[k].shifted(b, shift[k]));
            scale(sub(y, x), 1.0 / (b - a))
        };
        let (d, e) = (slope(0), slope(1));
        let den = cross(d, e);
        if den.abs() < 1e-300 {
            return None;
        }
        // d·x − e·y = −f
        let next = [
            (u[0] - cross(f, e) / den).clamp(0.0, 1.0),
            (u[1] - cross(f, d) / den).clamp(0.0, 1.0),
        ];
        if next == u {
            break;
        }
        u = next;
    }
    if len(gap(u)) > 1e-9 * size || u.iter().any(|u| !(1e-9..1.0 - 1e-6).contains(u)) {
        return None;
    }
    let center = arms[0].shifted(u[0], shift[0]);
    // 残す所が丸めの円の中へ入るなら、半径が曲線のくぼみに合わない
    let clear = (0..2).all(|k| {
        (0..=STEPS).all(|i| {
            let v = u[k] + (1.0 - u[k]) * step(i);
            len(sub(arms[k].at(v), center)) > r - 1e-7 * size
        })
    });
    clear.then_some((center, u))
}

impl Sketch {
    /// 点 `corner` とつながった端を持つ曲線(補助線は除く)がちょうど 2 本なら、その 2 本。
    fn curve_arms(&self, corner: EntityId) -> Option<[Arm; 2]> {
        let joints = self.stored_joints();
        let mut out = vec![];
        for e in self.entities.iter().filter(|e| !e.is_construction()) {
            let Some((a, b)) = e.ends() else { continue };
            let (start, end) = (joints.same(a, corner), joints.same(b, corner));
            if start && end {
                return None;
            }
            if start || end {
                out.push(Arm {
                    id: e.id(),
                    end: if start { a } else { b },
                    at_start: start,
                    shape: self.shape(e.id())?,
                });
            }
        }
        out.try_into().ok()
    }

    /// 点 `point` が、線分でない曲線を含む 2 本の折れ曲がった角か(フィレットで丸められる角。
    /// 線分どうしの角は [`Sketch::lines_meeting_at`])。
    pub fn is_curve_corner(&self, sol: &Solution, point: EntityId) -> bool {
        let mut s = self.clone();
        s.adopt_solution(sol);
        s.curve_arms(point).is_some_and(|arms| {
            bend(&arms).is_some() && arms.iter().any(|a| !matches!(a.shape, Shape::Line(..)))
        })
    }

    /// 曲線 `a` と `b` の端がつながった所の点(両端でつながっていれば `near` に近い方)。
    /// 保存されている座標で見る。
    pub fn joint_of(&self, a: EntityId, b: EntityId, near: [f64; 2]) -> Option<EntityId> {
        let joints = self.stored_joints();
        let (p, q) = (self.entity(a)?.ends()?, self.entity(b)?.ends()?);
        let far = |p: &EntityId| self.pos(*p).map_or(f64::INFINITY, |w| len(sub(w, near)));
        [p.0, p.1]
            .into_iter()
            .filter(|p| [q.0, q.1].iter().any(|q| joints.same(*p, *q)))
            .min_by(|x, y| far(x).total_cmp(&far(y)))
    }

    /// 角 `corner` を丸められる半径の上限(mm)。解いた座標を採ったスケッチで読む。
    pub fn fillet_limit(&self, corner: EntityId) -> Option<f64> {
        if let Some((r, _)) = self.corner_limits(corner) {
            return Some(r);
        }
        let arms = self.curve_arms(corner)?;
        bend(&arms)?;
        let mut r = arms[0].shape.size() + arms[1].shape.size();
        for _ in 0..40 {
            if place(&arms, r).is_some() {
                break;
            }
            r /= 2.0;
        }
        place(&arms, r)?;
        let (mut lo, mut hi) = (r, 2.0 * r);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if place(&arms, mid).is_some() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some(lo)
    }

    /// [`Sketch::fillet_corner`] の、線分でない曲線の来る角。作れなければスケッチを変えない。
    pub(crate) fn fillet_curves(
        &mut self,
        corner: EntityId,
        r: f64,
        value: &str,
    ) -> Option<EntityId> {
        let arms = self.curve_arms(corner)?;
        let round = place(&arms, r)?;
        let before = self.clone();
        let made = self.round_off(corner, &arms, &round, value);
        if made.is_none() {
            *self = before;
        }
        made
    }

    fn round_off(
        &mut self,
        corner: EntityId,
        arms: &[Arm; 2],
        round: &Round,
        value: &str,
    ) -> Option<EntityId> {
        let old: BTreeSet<EntityId> = [corner, arms[0].end, arms[1].end].into();
        let mut ends = vec![];
        let mut curves = vec![];
        for (arm, u) in arms.iter().zip(round.touch) {
            let at = arm.at(u);
            let to = self.add_point(at[0], at[1]);
            curves.push(self.shorten(arm, arm.param(u), to, &old)?);
            ends.push(to);
        }
        let center = self.add_point(round.center[0], round.center[1]);
        // 円弧は中心のまわりに反時計回り
        let arc = if round.left {
            self.add_arc(center, ends[1], ends[0])
        } else {
            self.add_arc(center, ends[0], ends[1])
        };
        for curve in &curves {
            let kind = match self.entity(*curve)? {
                Entity::Line { .. } => K::Tangent {
                    line: *curve,
                    circle: arc,
                },
                Entity::Arc { .. } => K::TangentCircles { a: *curve, b: arc },
                _ => K::TangentCurve { a: *curve, b: arc },
            };
            self.add_constraint(kind);
        }
        self.add_constraint(K::Radius {
            circle: arc,
            value: value.to_string(),
        });
        self.settle_old_corner(&old, &curves);
        Some(arc)
    }

    /// 曲線の角の側を `t` まで縮め、端を点 `to` に替える。縮めた曲線を返す。スプラインと円錐曲線は、
    /// 残る所と同じ形の新しい曲線に替わる。点 `keep` は、使われなくなっても消さない。
    fn shorten(
        &mut self,
        arm: &Arm,
        t: f64,
        to: EntityId,
        keep: &BTreeSet<EntityId>,
    ) -> Option<EntityId> {
        let e = self.entity(arm.id)?.clone();
        if matches!(e, Entity::Spline { .. } | Entity::Conic { .. }) {
            let (start, end) = e.ends()?;
            let (lo, hi) = arm.shape.domain();
            let new = if arm.at_start {
                self.piece(&e, &arm.shape, t, hi, to, end)
            } else {
                self.piece(&e, &arm.shape, lo, t, start, to)
            }?;
            self.retarget_pieces(arm.id, &[new]);
            self.replace_curve_keeping(arm.id, new, keep);
            return Some(new);
        }
        self.hand_over_projection(arm.id);
        self.span_lengths(arm.id);
        for e in &mut self.entities {
            if e.id() != arm.id {
                continue;
            }
            match e {
                Entity::Line { a: p, b: q, .. }
                | Entity::Arc {
                    start: p, end: q, ..
                }
                | Entity::Ellipse {
                    ends: Some((p, q)), ..
                } => *(if arm.at_start { p } else { q }) = to,
                _ => return None,
            }
        }
        // 弧長の寸法は、縮めた円弧には合わない
        self.constraints
            .retain(|c| !matches!(c.kind, K::ArcLength { arc, .. } if arc == arm.id));
        self.tie_to_guide(arm.id, arm.end, to);
        Some(arm.id)
    }

    /// 丸めて角でなくなった点 `old` のうち、使われていない物を消す。式や寸法が指す点は残し、延ばせば
    /// 角になる曲線(線分・円弧・楕円弧)の上に留める。スプラインと円錐曲線は先へ延ばせないので、
    /// その上には留めない。
    fn settle_old_corner(&mut self, old: &BTreeSet<EntityId>, curves: &[EntityId]) {
        let ties =
            |k: &K| matches!(k, K::Coincident { a, b } if old.contains(a) && old.contains(b));
        let kept: Vec<EntityId> = old
            .iter()
            .copied()
            .filter(|p| {
                self.entities.iter().any(|e| uses(e).contains(p))
                    || self.projections.iter().any(|q| q.entity == *p)
                    || self
                        .constraints
                        .iter()
                        .any(|c| refs(&c.kind).contains(p) && !ties(&c.kind))
            })
            .collect();
        let gone = |p: &EntityId| old.contains(p) && !kept.contains(p);
        self.constraints
            .retain(|c| !refs(&c.kind).iter().any(&gone));
        self.entities.retain(|e| !gone(&e.id()));
        let Some(first) = kept.first().copied() else {
            return;
        };
        for p in &kept[1..] {
            if !crate::ends::tied(self, first, *p) {
                self.add_constraint(K::Coincident { a: first, b: *p });
            }
        }
        for curve in curves {
            if !matches!(
                self.entity(*curve),
                Some(Entity::Spline { .. } | Entity::Conic { .. })
            ) {
                self.hold_old_corner(*curve, first);
            }
        }
    }
}

#[cfg(test)]
#[path = "curve_corner_tests.rs"]
mod tests;
