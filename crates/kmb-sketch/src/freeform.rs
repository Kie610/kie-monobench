//! 楕円・スプライン・円錐曲線の作図([`Sketch::add_ellipse`]・[`Sketch::add_spline`]・
//! [`Sketch::add_conic`])と、トリム・オフセット。どれも保存されている座標(先に
//! [`Sketch::adopt_solution`] で解いた位置を写しておく)を元に要素と拘束を足す。

use crate::curve::{BSpline, Shape, conic_part, ellipse_minor_point};
use crate::free_offset::{self, Span, shifted};
use crate::geom::{add, cross, dot, len, scale, sub};
use crate::model::{Entity, EntityId, Sketch};
use crate::tools::Spot;

type P2 = [f64; 2];

/// 交点 1 つ(曲線のパラメータ、位置、交わった曲線)。
pub(crate) type Cut = (f64, P2, EntityId);

/// トリムで消す所。
pub(crate) enum Plan {
    /// まるごと消す(交点が足りない)
    Whole,
    /// 開いた曲線: 押した所の手前と先の交点(なければ端まで消す)
    Open { lo: Option<Cut>, hi: Option<Cut> },
    /// 閉じた曲線: 残すのは `keep_from` から進んで `keep_to` まで
    Closed { keep_from: Cut, keep_to: Cut },
}

/// 曲線 `shape` の `at` に近い区間を消す時の、残す所と消す所。
pub(crate) fn plan(shape: &Shape, cuts: &[(P2, EntityId)], at: P2) -> Plan {
    let (lo, hi) = shape.domain();
    let span = hi - lo;
    let tc = shape.closest(at).0;
    let mut ts: Vec<Cut> = cuts
        .iter()
        .map(|(p, by)| (shape.closest(*p).0, *p, *by))
        .collect();
    if shape.closed() {
        let rel = |t: f64| (t - tc).rem_euclid(span);
        ts.sort_by(|a, b| rel(a.0).total_cmp(&rel(b.0)));
        ts.dedup_by(|a, b| (rel(a.0) - rel(b.0)).abs() < 1e-9 * span || len(sub(a.1, b.1)) < 1e-9);
        if ts.len() < 2 {
            return Plan::Whole;
        }
        // 押した所から進んで最初の交点が残す所の始まり、戻って最初の交点が終わり
        return Plan::Closed {
            keep_from: ts[0],
            keep_to: ts[ts.len() - 1],
        };
    }
    let eps = 1e-6 * span;
    let inner: Vec<Cut> = ts
        .into_iter()
        .filter(|c| c.0 > lo + eps && c.0 < hi - eps)
        .collect();
    let lo_cut = inner
        .iter()
        .filter(|c| c.0 < tc)
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .copied();
    let hi_cut = inner
        .iter()
        .filter(|c| c.0 > tc)
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .copied();
    if lo_cut.is_none() && hi_cut.is_none() {
        return Plan::Whole;
    }
    Plan::Open {
        lo: lo_cut,
        hi: hi_cut,
    }
}

/// 節点を 0〜1 にそろえる(形は変わらない)。
fn normalized(mut s: BSpline) -> BSpline {
    let (a, b) = s.domain();
    let w = (b - a).max(1e-300);
    for k in &mut s.knots {
        *k = (*k - a) / w;
    }
    s
}

/// B スプラインの `t0`〜`t1`(閉じた曲線なら継ぎ目をまたいでよい)を、clamped な 1 本にする。
pub(crate) fn spline_part(s: &BSpline, closed: bool, t0: f64, t1: f64) -> Option<BSpline> {
    if !closed || t0 < t1 {
        return s.extract(t0, t1).map(normalized);
    }
    let (lo, hi) = s.domain();
    let a = s.extract(t0, hi);
    let b = s.extract(lo, t1);
    Some(normalized(match (a, b) {
        (Some(a), Some(b)) => BSpline::join(&a, &b),
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    }))
}

impl Sketch {
    /// 中心 `center`、長軸の端 `major` と、短軸の大きさを決める点 `minor_point`(長軸からの距離が
    /// 短半径)から楕円を描く。長軸と短軸の補助線(中心から各軸の端への線分)も
    /// 足す(楕円の次の 2 つの番号が長軸・短軸の補助線)。軸の補助線に水平・垂直や長さの寸法を
    /// 付ければ、向きと大きさが決まる。描けない(長さ 0)なら `None`。
    pub fn add_ellipse(
        &mut self,
        center: Spot,
        major: Spot,
        minor_point: [f64; 2],
    ) -> Option<EntityId> {
        let m = ellipse_minor_point(center.1, major.1, minor_point)?;
        if len(sub(major.1, center.1)) < 1e-6 || len(sub(m, center.1)) < 1e-6 {
            return None;
        }
        let c = self.spot(center);
        let a = self.spot(major);
        let b = self.add_point(m[0], m[1]);
        let id = self.add_entity(&Entity::Ellipse {
            id: EntityId(0),
            center: c,
            major: a,
            minor: b,
            ends: None,
            construction: false,
        });
        for end in [a, b] {
            let l = self.add_line(c, end);
            self.set_construction(l, true);
        }
        Some(id)
    }

    /// スプラインを描く。`control` が偽なら点 `points` を通るフィット点のスプライン、真なら
    /// 点を制御点とする 3 次(点が 3 つなら 2 次、2 つなら 1 次)の B スプライン。`closed` なら
    /// 閉じた(周期の)スプライン(最後の点が最初の点と同じなら、それは除く)。点が足りない
    /// (開いたものは 2 つ、閉じたものは 3 つ)か形にならなければ `None`。
    pub fn add_spline(&mut self, points: &[Spot], control: bool, closed: bool) -> Option<EntityId> {
        self.add_spline_degree(points, control, closed, 3)
    }

    /// [`Sketch::add_spline`] の、制御点のスプラインの次数を選べるもの(3 か 5)。点が次数より少なければ、点の数 - 1 の次数になる。フィット点のスプラインは
    /// 次数を使わない(3 次)。
    pub fn add_spline_degree(
        &mut self,
        points: &[Spot],
        control: bool,
        closed: bool,
        degree: u8,
    ) -> Option<EntityId> {
        let degree = if control { degree.max(1) } else { 3 };
        let mut pts: Vec<Spot> = points.to_vec();
        if closed && pts.len() > 1 {
            let (f, l) = (pts[0], pts[pts.len() - 1]);
            if (f.0.is_some() && f.0 == l.0) || len(sub(f.1, l.1)) < 1e-9 {
                pts.pop();
            }
        }
        let need = if closed { 3 } else { 2 };
        if pts.len() < need {
            return None;
        }
        let pos: Vec<P2> = pts.iter().map(|p| p.1).collect();
        Shape::spline(&pos, control, closed, degree, None)?;
        let ids: Vec<EntityId> = pts.into_iter().map(|p| self.spot(p)).collect();
        Some(self.add_entity(&Entity::Spline {
            id: EntityId(0),
            points: ids,
            control,
            closed,
            degree,
            knots: None,
            construction: false,
        }))
    }

    /// 始点 `start`・終点 `end` と、両端の接線が交わる点 `apex`、形の値 `rho`(0 < rho < 1)から
    /// 円錐曲線を描く。描けない(rho が範囲の外、頂点が両端を結ぶ線の上)なら `None`。
    pub fn add_conic(&mut self, start: Spot, end: Spot, apex: Spot, rho: f64) -> Option<EntityId> {
        let (s, e, a) = (start.1, end.1, apex.1);
        let chord = sub(e, s);
        if !(rho > 0.0 && rho < 1.0) || len(chord) < 1e-6 {
            return None;
        }
        if (cross(chord, sub(a, s)) / len(chord)).abs() < 1e-6 {
            return None;
        }
        let (s, e, a) = (self.spot(start), self.spot(end), self.spot(apex));
        Some(self.add_entity(&Entity::Conic {
            id: EntityId(0),
            start: s,
            end: e,
            apex: a,
            rho,
            construction: false,
        }))
    }

    /// 制御点 `ctrl` の B スプラインを、端の点を `first`・`last`(既にある点)にして足す。
    pub(crate) fn add_control_spline(
        &mut self,
        s: &BSpline,
        first: EntityId,
        last: EntityId,
        construction: bool,
    ) -> EntityId {
        let n = s.ctrl.len();
        let mut ids = vec![first];
        for c in &s.ctrl[1..n - 1] {
            ids.push(self.add_point(c[0], c[1]));
        }
        ids.push(last);
        self.add_entity(&Entity::Spline {
            id: EntityId(0),
            points: ids,
            control: true,
            closed: false,
            degree: s.degree as u8,
            knots: Some(s.knots.clone()),
            construction,
        })
    }

    /// 交点の位置に点を置き、交わった曲線の上に拘束する。
    pub(crate) fn cut_point(&mut self, c: &Cut) -> EntityId {
        let m = self.add_point(c.1[0], c.1[1]);
        self.attach(m, c.2);
        m
    }

    /// 楕円・スプライン・円錐曲線のトリム([`Sketch::trim`] から呼ぶ)。楕円は楕円弧に、
    /// スプラインは制御点のスプライン(節点挿入で形を変えずに分ける)に、円錐曲線は
    /// 円錐曲線(有理 2 次ベジエの分割)になる。分けた端は点にして、交わった曲線の上に拘束する。
    pub(crate) fn trim_free(&mut self, target: EntityId, at: P2, cuts: &[(P2, EntityId)]) -> bool {
        let (Some(e), Some(shape)) = (self.entity(target).cloned(), self.shape(target)) else {
            return false;
        };
        let constr = e.is_construction();
        let plan = plan(&shape, cuts, at);
        if matches!(plan, Plan::Whole) {
            self.remove_entities(&[target]);
            return true;
        }
        let mut pieces = vec![];
        match (&e, &shape, plan) {
            (
                Entity::Ellipse {
                    center,
                    major,
                    minor,
                    ..
                },
                _,
                Plan::Closed { keep_from, keep_to },
            ) => {
                let (s, t) = (self.cut_point(&keep_from), self.cut_point(&keep_to));
                pieces.push(self.ellipse_arc(*center, *major, *minor, s, t, constr));
            }
            (
                Entity::Ellipse {
                    center,
                    major,
                    minor,
                    ends: Some((s0, e0)),
                    ..
                },
                _,
                Plan::Open { lo, hi },
            ) => {
                if let Some(c) = lo {
                    let m = self.cut_point(&c);
                    pieces.push(self.ellipse_arc(*center, *major, *minor, *s0, m, constr));
                }
                if let Some(c) = hi {
                    let m = self.cut_point(&c);
                    pieces.push(self.ellipse_arc(*center, *major, *minor, m, *e0, constr));
                }
            }
            (
                Entity::Spline { .. },
                Shape::Spline { s, closed },
                Plan::Closed { keep_from, keep_to },
            ) => {
                let Some(part) = spline_part(s, *closed, keep_from.0, keep_to.0) else {
                    return false;
                };
                let (a, b) = (self.cut_point(&keep_from), self.cut_point(&keep_to));
                pieces.push(self.add_control_spline(&part, a, b, constr));
            }
            (Entity::Spline { points, .. }, Shape::Spline { s, .. }, Plan::Open { lo, hi }) => {
                let (dlo, dhi) = s.domain();
                let (first, last) = (points[0], points[points.len() - 1]);
                if let Some(c) = lo
                    && let Some(part) = s.extract(dlo, c.0).map(normalized)
                {
                    let m = self.cut_point(&c);
                    pieces.push(self.add_control_spline(&part, first, m, constr));
                }
                if let Some(c) = hi
                    && let Some(part) = s.extract(c.0, dhi).map(normalized)
                {
                    let m = self.cut_point(&c);
                    pieces.push(self.add_control_spline(&part, m, last, constr));
                }
            }
            (Entity::Conic { start, end, .. }, Shape::Conic { p, w }, Plan::Open { lo, hi }) => {
                // 手前の片は始点から交点まで、先の片は交点から終点まで
                for (c, before) in [(lo, true), (hi, false)] {
                    let Some(c) = c else { continue };
                    let (t0, t1) = if before { (0.0, c.0) } else { (c.0, 1.0) };
                    let Some((_, apex, _, rho)) = conic_part(*p, *w, t0, t1) else {
                        continue;
                    };
                    let m = self.cut_point(&c);
                    let a = self.add_point(apex[0], apex[1]);
                    let (s, t) = if before { (*start, m) } else { (m, *end) };
                    pieces.push(self.add_entity(&Entity::Conic {
                        id: EntityId(0),
                        start: s,
                        end: t,
                        apex: a,
                        rho,
                        construction: constr,
                    }));
                }
            }
            _ => return false,
        }
        if pieces.is_empty() {
            return false;
        }
        self.retarget_pieces(target, &pieces);
        self.replace_curve(target, pieces[0]);
        true
    }

    pub(crate) fn ellipse_arc(
        &mut self,
        center: EntityId,
        major: EntityId,
        minor: EntityId,
        s: EntityId,
        e: EntityId,
        construction: bool,
    ) -> EntityId {
        self.add_entity(&Entity::Ellipse {
            id: EntityId(0),
            center,
            major,
            minor,
            ends: Some((s, e)),
            construction,
        })
    }

    /// トリムで消える区間の折れ線([`Sketch::trim_preview`] から呼ぶ。座標は保存されている位置)。
    pub(crate) fn trim_free_preview(
        &self,
        target: EntityId,
        at: P2,
        cuts: &[(P2, EntityId)],
    ) -> Option<Vec<P2>> {
        let shape = self.shape(target)?;
        let (lo, hi) = shape.domain();
        let (a, b) = match plan(&shape, cuts, at) {
            Plan::Whole => (lo, hi),
            Plan::Open { lo: l, hi: h } => (l.map_or(lo, |c| c.0), h.map_or(hi, |c| c.0)),
            Plan::Closed { keep_from, keep_to } => {
                // 消すのは keep_to から進んで keep_from まで(押した所を通る)
                let mut b = keep_from.0;
                if b <= keep_to.0 {
                    b += hi - lo;
                }
                (keep_to.0, b)
            }
        };
        let n = 96;
        Some(
            (0..=n)
                .map(|i| shape.at(a + (b - a) * i as f64 / n as f64))
                .collect(),
        )
    }

    /// 楕円・スプライン・円錐曲線 `id` を距離 `distance` だけずらした、フィット点のスプライン
    /// (ずらした点を通る)を足す。折り返す・自分自身と交差する・滑らかな曲線で表せない時は、何も
    /// 足さずに理由を返す([`free_offset`])。閉じた曲線は閉じたスプラインにし、`outward` なら外へ、
    /// 開いた曲線はたどる向きの左へずらす。作った線を返す(形にならなければ空)。
    ///
    /// 始まりと終わりが同じ所にある開いた曲線(継ぎ目で角になる閉じた輪郭)は、閉じた曲線と
    /// 同じく外・内で側を決め、継ぎ目の角を線分と円弧の連なりの角と同じく扱って、閉じた 1 つの
    /// 輪郭にする([`Sketch::offset_seam`])。
    pub(crate) fn offset_free(
        &mut self,
        id: EntityId,
        distance: f64,
        outward: bool,
        round: bool,
    ) -> Result<Vec<EntityId>, &'static str> {
        let Some(shape) = self.shape(id) else {
            return Ok(vec![]);
        };
        let closed = shape.closed();
        let (lo, hi) = shape.domain();
        let seam = !closed && len(sub(shape.at(lo), shape.at(hi))) <= 1e-9 * shape.size().max(1.0);
        // 区切り(スプラインの節点、楕円の軸の端)ごとに数点ずつ取る
        let poly = shape.polyline(1e-3 * shape.size().max(1.0));
        let count = poly.len().clamp(12, 48);
        let area: f64 = {
            let p: Vec<P2> = poly.iter().map(|(_, p)| *p).collect();
            (0..p.len())
                .map(|i| cross(p[i], p[(i + 1) % p.len()]))
                .sum()
        };
        let left = if closed || seam {
            (area < 0.0) == outward
        } else {
            outward
        };
        let side = if left { 1.0 } else { -1.0 };
        let constr = self.is_construction(id);
        let made = if seam {
            self.offset_seam(id, &shape, side * distance, count, round)?
        } else {
            let span = Span {
                lo,
                hi,
                closed,
                ring: false,
            };
            let pts: Vec<Spot> = free_offset::points(&shape, side * distance, &span, count)?
                .into_iter()
                .map(|p| (None, p))
                .collect();
            self.add_spline(&pts, false, closed).into_iter().collect()
        };
        for m in &made {
            self.set_construction(*m, constr);
        }
        Ok(made)
    }

    /// 継ぎ目(始まりと終わりが同じ所)で角になる曲線 `shape`(要素 `id`)を、左へ `shift`
    /// (負なら右へ)ずらす。継ぎ目がなめらかなら両端を 1 つの点でつなぐ。ずらすと開く角(外の角)は、
    /// 両端の接線を延ばして交わる所で角を作り(`round` なら継ぎ目の点を中心とする円弧でつなぐ)、
    /// ずらすと重なる角(内の角)は、継ぎ目の両側が交わる所まで詰める。どれも端を共有して
    /// 閉じた 1 つの輪郭になる。
    fn offset_seam(
        &mut self,
        id: EntityId,
        shape: &Shape,
        shift: f64,
        count: usize,
        round: bool,
    ) -> Result<Vec<EntityId>, &'static str> {
        let (lo, hi) = shape.domain();
        let size = shape.size().max(1.0);
        // 作れるかを点を足す前に確かめる(断った時にスケッチを変えない)
        let through = |lo: f64, hi: f64, ring: bool| {
            let span = Span {
                lo,
                hi,
                closed: false,
                ring,
            };
            free_offset::points(shape, shift, &span, count)
        };
        let fit = |s: &mut Sketch, pts: Vec<P2>, first: EntityId, last: EntityId| {
            let end = pts.len() - 1;
            let pts: Vec<Spot> = pts
                .into_iter()
                .enumerate()
                .map(|(i, p)| match i {
                    0 => (Some(first), p),
                    i if i == end => (Some(last), p),
                    _ => (None, p),
                })
                .collect();
            s.add_spline(&pts, false, false)
        };
        let (t_in, t_out) = (shape.tangent(hi), shape.tangent(lo));
        let turn = cross(t_in, t_out);
        let (start, end) = (shifted(shape, shift, lo), shifted(shape, shift, hi));
        // なめらかな継ぎ目: 両側の端は同じ所に来る
        if turn.abs() < 1e-9 && dot(t_in, t_out) > 0.0 {
            let pts = through(lo, hi, true)?;
            let m = scale(add(start, end), 0.5);
            let x = self.add_point(m[0], m[1]);
            return Ok(fit(self, pts, x, x).into_iter().collect());
        }
        // ずらす向きと曲がる向きが逆なら、ずらすと開く角
        if turn * shift < 0.0 {
            let pts = through(lo, hi, false)?;
            let (b, a) = (
                self.add_point(start[0], start[1]),
                self.add_point(end[0], end[1]),
            );
            let Some(spline) = fit(self, pts, b, a) else {
                return Ok(vec![]);
            };
            let mut made = vec![spline];
            let seam_point = match self.entity(id) {
                Some(Entity::Spline { points, .. }) => points.first().copied(),
                _ => None,
            };
            if round && let Some(c) = seam_point {
                // 左へ曲がる角は、終わりから始まりへ反時計回りに回る
                made.push(if turn > 0.0 {
                    self.add_arc(c, a, b)
                } else {
                    self.add_arc(c, b, a)
                });
            } else {
                // 終わりの接線を先へ、始まりの接線を手前へ延ばして交わる所
                let gap = sub(start, end);
                let k = cross(gap, t_out) / turn;
                let x = add(end, scale(t_in, k));
                let x = self.add_point(x[0], x[1]);
                made.push(self.add_line(a, x));
                made.push(self.add_line(x, b));
            }
            return Ok(made);
        }
        // ずらすと重なる角: 継ぎ目の両側が交わる所を探して、そこまで詰める
        let Some((ta, tb)) = seam_crossing(shape, shift, size) else {
            return Err(SEAM_GONE);
        };
        let pts = through(ta, tb, true)?;
        let p = shifted(shape, shift, ta);
        let x = self.add_point(p[0], p[1]);
        Ok(fit(self, pts, x, x).into_iter().collect())
    }
}

/// 継ぎ目で角になる曲線を内へずらすと、継ぎ目の両側が交わらない(内に輪郭が残らない)。
pub(crate) const SEAM_GONE: &str = "内へずらしすぎて、継ぎ目の角の内側に輪郭が残りません";

/// 継ぎ目で角になる曲線をずらした線の、始まりの側と終わりの側が交わる所のパラメータ
/// (始まりの側 `ta` < 終わりの側 `tb`)。細かく取った折れ線で継ぎ目にいちばん近い交わりを
/// 見つけ、ずらした線の上で詰める。交わらなければ `None`。
fn seam_crossing(shape: &Shape, shift: f64, size: f64) -> Option<(f64, f64)> {
    const N: usize = 256;
    let (lo, hi) = shape.domain();
    let t = |i: usize| lo + (hi - lo) * i as f64 / N as f64;
    let pts: Vec<P2> = (0..=N).map(|i| shifted(shape, shift, t(i))).collect();
    // 線分 i(始まりの側の半分)と線分 j(終わりの側の半分)の交わりのうち、継ぎ目に近いもの
    let mut best: Option<(usize, f64, f64)> = None;
    for i in 0..N / 2 {
        for j in N / 2..N {
            let (p, r) = (pts[i], sub(pts[i + 1], pts[i]));
            let (q, s) = (pts[j], sub(pts[j + 1], pts[j]));
            let rs = cross(r, s);
            if rs.abs() < 1e-300 {
                continue;
            }
            let u = cross(sub(q, p), s) / rs;
            let v = cross(sub(q, p), r) / rs;
            if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                continue;
            }
            let far = i + (N - 1 - j);
            if best.is_none_or(|b| far < b.0) {
                best = Some((
                    far,
                    t(i) + (hi - lo) / N as f64 * u,
                    t(j) + (hi - lo) / N as f64 * v,
                ));
            }
        }
    }
    let (_, mut ta, mut tb) = best?;
    // ずらした線の上で、2 つの点が重なるように詰める(ニュートン法)
    let h = 1e-7 * (hi - lo);
    for _ in 0..30 {
        let f = sub(shifted(shape, shift, ta), shifted(shape, shift, tb));
        if len(f) < 1e-12 * size {
            break;
        }
        let da = scale(
            sub(shifted(shape, shift, ta + h), shifted(shape, shift, ta - h)),
            0.5 / h,
        );
        let db = scale(
            sub(shifted(shape, shift, tb + h), shifted(shape, shift, tb - h)),
            0.5 / h,
        );
        // da·x − db·y = −f
        let det = cross(da, scale(db, -1.0));
        if det.abs() < 1e-300 {
            break;
        }
        let x = cross(scale(f, -1.0), scale(db, -1.0)) / det;
        let y = cross(da, scale(f, -1.0)) / det;
        ta = (ta + x).clamp(lo, hi);
        tb = (tb + y).clamp(lo, hi);
    }
    (ta < tb).then_some((ta, tb))
}

#[cfg(test)]
#[path = "freeform_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "seam_offset_tests.rs"]
mod seam_offset_tests;
