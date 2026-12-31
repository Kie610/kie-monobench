//! オフセット: つながった線分と円弧を、距離だけずらして写す。線分は平行に、円弧は同じ中心で
//! 半径を変え、隣どうしの交わる所で角を作る。円は同心の円を足す。

use crate::geom::{Curve, EPS, add, angle_of, cross, dot, intersect, len, scale, sub};
use crate::joints::Joints;
use crate::model::{ConstraintKind as K, Entity, EntityId, OffsetPart, Sketch};
use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

/// 連なりの 1 つ(線分か円弧)と、たどる向き。
#[derive(Clone, Copy, Debug)]
struct Step {
    id: EntityId,
    /// たどる始まりと終わりの点
    from: EntityId,
    to: EntityId,
    /// 円弧を時計回りにたどる(円弧は反時計回りに持つので、終点から始点へ)
    reversed: bool,
}

/// ずらした形(延ばして交点を求める)。
#[derive(Clone, Copy, Debug)]
enum Shifted {
    Line([f64; 2], [f64; 2]),
    Arc { center: [f64; 2], radius: f64 },
}

impl Shifted {
    /// 延ばした形(線分は十分に長い線分、円弧は円)。
    fn extended(&self) -> Curve {
        match *self {
            Shifted::Line(p, q) => {
                let d = sub(q, p);
                Curve::Seg(sub(p, scale(d, 1e6)), add(q, scale(d, 1e6)))
            }
            Shifted::Arc { center, radius } => Curve::Arc(center, radius, 0.0, TAU),
        }
    }
}

/// ずらすと無くなる時に、飛ばして両隣をつないでよい線分・円弧の長さ(mm)。読み込んだ図や編集で
/// 残る、見えないほど短い曲線のために輪郭の全部を断らない。これより長い曲線が無くなる時は断る
/// (見えている辺を黙って消さない)。
const SHORT_MM: f64 = 0.05;

/// 曲がりの正弦がこれより小さい角(約 6°)は、丸めを選んでも円弧を入れず、辺を延ばしてつなぐ。延ばした
/// 角と丸めた角の差は、ずらす距離の 0.13% までで見分けられない。ボディの丸めの縁を写した線と円弧は、
/// 接していても数度ずれていて、円弧を入れると、丸めの半径を変えた時にその円弧が裏返って付いて行けない。
const STRAIGHT_ON: f64 = 0.1;

/// オフセットを断った理由(画面の知らせに出す)。
pub(crate) const RADIUS_GONE: &str = "内へずらすと円・円弧の半径が 0 以下になります";
pub(crate) const LINE_FLIPS: &str = "内へずらしすぎて線分が裏返ります(始まりと終わりが入れ替わる)";
pub(crate) const ARC_FLIPS: &str =
    "内へずらしすぎて円弧が裏返ります(両端が入れ替わり、遠回りの円弧になる)";
pub(crate) const FREE_FOLDS: &str =
    "内へずらしすぎて曲線が折り返します(曲がりのきつい所の半径より小さい距離にしてください)";
pub(crate) const FREE_CROSSES: &str = "ずらした曲線が自分自身と交差します(距離を小さくするか、曲線を交差の手前で分けてからずらしてください)";
pub(crate) const FREE_ROUGH: &str =
    "ずらした曲線を滑らかな曲線で表せません(距離を小さくしてください)";
/// 作った時の知らせ: 3 本以上の線が 1 点で会うので、全部を 1 つの連なりにはできない。
pub const OFFSET_BRANCHES: &str = "3 本以上の線が 1 点で会うため、外周(閉じていなければ真っすぐ続く線)を 1 つにつなぎ、残りの線は別にずらしました";

impl Sketch {
    /// 選んだ線分・円弧・円を、距離 `value`(式。形を作る時は `distance` mm)だけずらした写しを作る。
    /// 端でつながった線分と円弧は 1 つの連なりとして写し、隣どうしは交わる所でつなぐ。
    /// `outward` が真なら、閉じた輪郭の外へ(開いた連なりなら、たどる向きの左へ)ずらす。
    /// 角を丸めるなら [`Sketch::offset_corners`]。
    pub fn offset(
        &mut self,
        ids: &[EntityId],
        distance: f64,
        value: &str,
        outward: bool,
    ) -> Vec<EntityId> {
        self.offset_corners(ids, distance, value, outward, false)
    }

    /// [`Sketch::offset`] の角の作り方を選べるもの。`round` が真なら、ずらすと開く角(外の角)を、
    /// 元の角の点を中心に距離を半径とする円弧でつなぐ(角の点から等距離)。偽なら辺を延ばして
    /// 交わる所で角を作る。
    ///
    /// 拘束: 写した線全部に 1 つのオフセットの拘束([`ConstraintKind::Offset`])を付け、距離は
    /// 代表の寸法 1 つ(式 `value`)で決める。線分は元と平行で同じ距離、円・円弧は元の中心を
    /// 使って半径が距離だけ違い、元で接していた所は写しも接する。どの関係も同じ距離を使うので、
    /// 寸法を変えると全部が付いて来る(寸法を消しても同じ距離の関係は残る)。
    /// 作った曲線を返す(内へずらして半径が 0 以下になる連なりは作らない)。
    pub fn offset_corners(
        &mut self,
        ids: &[EntityId],
        distance: f64,
        value: &str,
        outward: bool,
        round: bool,
    ) -> Vec<EntityId> {
        self.offset_corners_why(ids, distance, value, outward, round)
            .0
    }

    /// [`Sketch::offset_corners`] と同じに作り、作らなかった物があればその理由も返す
    /// (画面が「オフセットできませんでした」の後に出す。黙って作らないことをしない)。
    /// 作れて理由が無い時でも、分かれ目があって 1 つの連なりにできなかったなら
    /// [`OFFSET_BRANCHES`] を返す(画面が知らせに出す)。
    pub fn offset_corners_why(
        &mut self,
        ids: &[EntityId],
        distance: f64,
        value: &str,
        outward: bool,
        round: bool,
    ) -> (Vec<EntityId>, Option<&'static str>) {
        let mut why = None;
        let out = self.offset_inner(ids, distance, value, outward, round, &mut why);
        (out, why)
    }

    fn offset_inner(
        &mut self,
        ids: &[EntityId],
        distance: f64,
        value: &str,
        outward: bool,
        round: bool,
        why: &mut Option<&'static str>,
    ) -> Vec<EntityId> {
        let mut out = vec![];
        let mut parts = vec![];
        for id in ids {
            if let Some(Entity::Circle { center, radius, .. }) = self.entity(*id).cloned() {
                let r = if outward {
                    radius + distance
                } else {
                    radius - distance
                };
                if r > 1e-6 {
                    let new = self.add_circle(center, r);
                    parts.push(OffsetPart::Radius { from: *id, to: new });
                    out.push(new);
                } else {
                    *why = Some(RADIUS_GONE);
                }
            }
            // 楕円・スプライン・円錐曲線は、ずらした点を通るフィット点のスプラインにする
            if self.entity(*id).is_some_and(crate::curve::is_free) {
                match self.offset_free(*id, distance, outward, round, &mut parts) {
                    Ok(made) => out.extend(made),
                    Err(e) => *why = Some(e),
                }
            }
        }
        let (chains, branched) = chains(self, ids);
        if branched && why.is_none() {
            // 作れた時の知らせ。作らなかった理由があれば、そちらを優先する
            *why = Some(OFFSET_BRANCHES);
        }
        for chain in chains {
            match self.offset_chain(&chain, distance, outward, round, &mut parts) {
                Ok(made) => out.extend(made),
                Err(e) => *why = Some(e),
            }
        }
        if parts.is_empty() {
            return out;
        }
        // 代表の寸法(線分があれば線分の間、なければ円周の間)
        let dim = parts
            .iter()
            .find_map(|p| match p {
                OffsetPart::Distance { from, to } => match self.entity(*to) {
                    Some(Entity::Line { a, .. }) => Some(K::PointLineDistance {
                        point: *a,
                        line: *from,
                        value: value.to_string(),
                    }),
                    _ => None,
                },
                _ => None,
            })
            .or_else(|| {
                parts.iter().find_map(|p| match p {
                    OffsetPart::Radius { from, to } => Some(K::CircleDistance {
                        circle: *from,
                        other: *to,
                        far: false,
                        value: value.to_string(),
                    }),
                    _ => None,
                })
            })
            .or_else(|| {
                parts.iter().find_map(|p| match p {
                    OffsetPart::Free { from, to, .. } => Some(K::CurveDistance {
                        curve: *from,
                        other: *to,
                        value: value.to_string(),
                    }),
                    _ => None,
                })
            });
        // 関係の並び: 円弧の半径と接する所を先に、線分の平行と距離を後に(長穴の線のように、接する
        // 円弧で決まる所は後から足した方を外す)
        let rank = |p: &OffsetPart| match p {
            OffsetPart::Radius { .. } | OffsetPart::Corner { .. } => 0,
            OffsetPart::Tangent { .. } => 1,
            OffsetPart::Parallel { .. } => 2,
            OffsetPart::Distance { .. } => 3,
            OffsetPart::Free { .. } => 4,
        };
        parts.sort_by_key(rank);
        let id = self.add_constraint(K::Offset { parts });
        self.drop_redundant_parts(id);
        if let Some(k) = dim {
            let d = self.add_constraint(k);
            if self.redundant_now(distance).contains(&d) {
                self.remove_constraint(d);
            }
        }
        out
    }

    /// 寸法を今の形で測った値(式は評価できないので)。`added` の寸法は `distance`。
    pub(crate) fn measured_values(
        &self,
        distance: f64,
    ) -> std::collections::HashMap<crate::ConstraintId, f64> {
        let sol = crate::Solution {
            status: crate::SolveStatus::WellConstrained,
            dof: 0,
            points: self
                .entities
                .iter()
                .filter_map(|e| match e {
                    Entity::Point { id, x, y } => Some((*id, [*x, *y])),
                    _ => None,
                })
                .collect(),
            radii: self
                .entities
                .iter()
                .filter_map(|e| match e {
                    Entity::Circle { id, radius, .. } => Some((*id, *radius)),
                    _ => None,
                })
                .collect(),
            fixed: Default::default(),
            lone: vec![],
            iterations: 0,
            max_residual: 0.0,
            measured: Default::default(),
            copies: Default::default(),
            offset_fault: None,
            beyond_half: Default::default(),
            angles: Default::default(),
            folded: vec![],
        };
        self.constraints
            .iter()
            .filter(|c| c.kind.value().is_some())
            .map(|c| {
                let v = crate::measure(self, &sol, &c.kind).unwrap_or(distance);
                (c.id, c.read_angle(v))
            })
            .collect()
    }

    /// 今の形で解いた時に、余分になる拘束。
    fn redundant_now(&self, distance: f64) -> Vec<crate::ConstraintId> {
        match crate::solve(self, &self.measured_values(distance)) {
            Ok(crate::Solution {
                status: crate::SolveStatus::OverConstrained { redundant },
                ..
            }) => redundant,
            _ => vec![],
        }
    }

    /// オフセットの拘束 `id` の関係のうち、ほかの関係や拘束で既に決まるもの(余分)を外す。
    pub(crate) fn drop_redundant_parts(&mut self, id: crate::ConstraintId) {
        let values = self.measured_values(0.0);
        let Ok(gone) = crate::solver::redundant_parts(self, &values, id) else {
            return;
        };
        for c in &mut self.constraints {
            if c.id == id
                && let K::Offset { parts } = &mut c.kind
            {
                let mut i = 0;
                parts.retain(|_| {
                    i += 1;
                    !gone.contains(&(i - 1))
                });
            }
        }
    }

    /// 連なり `chain` をずらした写しを作る。[`SHORT_MM`] より短い曲線がずらすと無くなる時は、その
    /// 両端の角を丸めずに作り直し、それでも無くなるなら飛ばして両隣をつなぐ。
    fn offset_chain(
        &mut self,
        chain: &[Step],
        distance: f64,
        outward: bool,
        round: bool,
        parts: &mut Vec<OffsetPart>,
    ) -> Result<Vec<EntityId>, &'static str> {
        let n = chain.len();
        let joints = self.stored_joints();
        let closed = n > 1 && joints.same(chain[0].from, chain[n - 1].to)
            || n == 1 && chain[0].from == chain[0].to;
        // 閉じた輪郭の向き(反時計回りなら正)で、外向きの側を決める。円弧は折れ線にして測る
        let mut ring: Vec<[f64; 2]> = vec![];
        for st in chain {
            ring.extend(self.trace(st));
        }
        let area: f64 = (0..ring.len())
            .map(|i| cross(ring[i], ring[(i + 1) % ring.len()]))
            .sum();
        let left = if closed {
            // 反時計回りの輪郭の外は右側
            (area < 0.0) == outward
        } else {
            outward
        };
        let side = if left { 1.0 } else { -1.0 };
        let whole = (chain[0].from, chain[n - 1].to);
        let mut chain = chain.to_vec();
        let mut sharp = BTreeSet::new();
        loop {
            let made = self.offset_steps(&chain, closed, side, distance, round, &sharp, parts);
            let (why, i) = match made {
                Ok(made) => return Ok(made),
                Err(e) => e,
            };
            let Some(i) = i.filter(|&i| self.is_short(&chain[i])) else {
                return Err(why);
            };
            if round && sharp.insert(chain[i].id) {
                continue;
            }
            chain.remove(i);
            // 続けて飛ばした所も、合わせて短い間だけつなぐ(細かい線で描いた丸みを全部飛ばさない)
            let m = chain.len();
            let far = |p: EntityId, q: EntityId| match (self.pos(p), self.pos(q)) {
                (Some(p), Some(q)) => len(sub(p, q)) >= SHORT_MM,
                _ => true,
            };
            if m < if closed { 2 } else { 1 }
                || (!closed && (far(whole.0, chain[0].from) || far(whole.1, chain[m - 1].to)))
                || (0..m)
                    .any(|k| (closed || k > 0) && far(chain[(k + m - 1) % m].to, chain[k].from))
            {
                return Err(why);
            }
        }
    }

    /// たどる曲線が [`SHORT_MM`] より短いか。
    fn is_short(&self, st: &Step) -> bool {
        let mut line = self.trace(st);
        line.extend(self.pos(st.to));
        line.windows(2).map(|w| len(sub(w[1], w[0]))).sum::<f64>() < SHORT_MM
    }

    /// 連なり `chain`(`closed` なら閉じている)を、たどる向きの左(`side` が 1)か右(-1)へずらす。
    /// `sharp` の曲線の両端は `round` でも丸めない。作れなければ何も足さずに、理由と、ずらすと
    /// 無くなる曲線の番目を返す。
    #[allow(clippy::too_many_arguments)]
    fn offset_steps(
        &mut self,
        chain: &[Step],
        closed: bool,
        side: f64,
        distance: f64,
        round: bool,
        sharp: &BTreeSet<EntityId>,
        parts: &mut Vec<OffsetPart>,
    ) -> Result<Vec<EntityId>, (&'static str, Option<usize>)> {
        let n = chain.len();
        let stored = self.stored_joints();
        // 各曲線をずらした形と、ずらした両端、たどる向きの両端の接線
        let mut shapes: Vec<(Shifted, [f64; 2], [f64; 2])> = vec![];
        let mut tangents: Vec<([f64; 2], [f64; 2])> = vec![];
        for (i, st) in chain.iter().enumerate() {
            let (Some(p), Some(q)) = (self.pos(st.from), self.pos(st.to)) else {
                return Ok(vec![]);
            };
            match self.entity(st.id) {
                Some(Entity::Line { .. }) => {
                    let d = sub(q, p);
                    let nrm = scale([-d[1], d[0]], side * distance / len(d).max(EPS));
                    let (a, b) = (add(p, nrm), add(q, nrm));
                    shapes.push((Shifted::Line(a, b), a, b));
                    tangents.push((d, d));
                }
                Some(Entity::Arc { center, .. }) => {
                    let c = self.pos(*center).unwrap_or([0.0, 0.0]);
                    let r = len(sub(p, c));
                    // 反時計回りにたどると左が中心の側(半径が減る)
                    let k = if st.reversed { 1.0 } else { -1.0 };
                    let r2 = r + k * side * distance;
                    if r2 <= 1e-6 || r < EPS {
                        return Err((RADIUS_GONE, Some(i)));
                    }
                    let at = |x: [f64; 2]| add(c, scale(sub(x, c), r2 / r));
                    shapes.push((
                        Shifted::Arc {
                            center: c,
                            radius: r2,
                        },
                        at(p),
                        at(q),
                    ));
                    // 反時計回りの接線は半径を左へ 90° 回した向き
                    let tan = |x: [f64; 2]| {
                        let v = sub(x, c);
                        let t = [-v[1], v[0]];
                        if st.reversed { scale(t, -1.0) } else { t }
                    };
                    tangents.push((tan(p), tan(q)));
                }
                _ => return Ok(vec![]),
            }
        }
        // 継ぎ目 i(曲線 i - 1 の終わりと曲線 i の始まり)の作り方
        enum Joint {
            /// 1 つの点(なめらかなら真)
            One([f64; 2], bool),
            /// 角を丸める円弧(前の曲線の終わり、次の曲線の始まり)
            Round([f64; 2], [f64; 2]),
        }
        let joint = |i: usize, j: usize| -> Result<Joint, &'static str> {
            let (e, b) = (shapes[i].2, shapes[j].1);
            let crossing = |mid: [f64; 2]| {
                intersect(&shapes[i].0.extended(), &shapes[j].0.extended())
                    .into_iter()
                    .min_by(|x, y| len(sub(*x, mid)).total_cmp(&len(sub(*y, mid))))
            };
            let mid = scale(add(e, b), 0.5);
            // 間の短い曲線を飛ばした所は、両隣が縮んで交わる所でだけつなぐ(交わらないのに中ほどで
            // つなぐと線が傾き、ほぼ平行な 2 本を延ばすと遠くまで伸びる)
            if !stored.same(chain[i].to, chain[j].from) {
                return crossing(mid)
                    .filter(|p| {
                        dot(sub(*p, e), tangents[i].1) <= SHORT_MM * len(tangents[i].1)
                            && dot(sub(b, *p), tangents[j].0) <= SHORT_MM * len(tangents[j].0)
                    })
                    .map(|p| Joint::One(p, false))
                    .ok_or(LINE_FLIPS);
            }
            // 別の点でつながる端は位置がわずかに違うことがあるので、その差を除いて比べる
            let gap = match (self.pos(chain[i].to), self.pos(chain[j].from)) {
                (Some(p), Some(q)) => sub(p, q),
                _ => [0.0, 0.0],
            };
            if len(sub(sub(e, b), gap)) < 1e-7 * (1.0 + distance) {
                return Ok(Joint::One(e, true));
            }
            // ずらすと開く角(外の角)を丸める: 曲がる向きとずらす向きが逆
            let sharp = sharp.contains(&chain[i].id) || sharp.contains(&chain[j].id);
            let (into, out) = (tangents[i].1, tangents[j].0);
            let bend = cross(into, out);
            let straight = dot(into, out) > 0.0 && bend.abs() < STRAIGHT_ON * len(into) * len(out);
            if round && !sharp && !straight && bend * side < 0.0 {
                return Ok(Joint::Round(e, b));
            }
            Ok(Joint::One(crossing(mid).unwrap_or(mid), false))
        };
        // 曲線ごとの始まりと終わりの点、なめらかな継ぎ目、丸めた角(継ぎ目の番号、円弧)
        let mut starts: Vec<Option<EntityId>> = vec![None; n];
        let mut ends: Vec<Option<EntityId>> = vec![None; n];
        let mut smooth: Vec<usize> = vec![];
        let mut rounds: Vec<(usize, [f64; 2], [f64; 2])> = vec![];
        let joints = if closed { n } else { n + 1 };
        let js = (0..joints)
            .map(|k| {
                let (prev, next) = (if k == 0 { n - 1 } else { k - 1 }, k % n);
                if !closed && k == 0 {
                    Ok(Joint::One(shapes[0].1, false))
                } else if !closed && k == n {
                    Ok(Joint::One(shapes[n - 1].2, false))
                } else {
                    joint(prev, next)
                }
            })
            .collect::<Result<Vec<Joint>, _>>()
            .map_err(|why| (why, None))?;
        // 内へずらしすぎて線分・円弧が裏返る(始まりと終わりが入れ替わる)なら作らない
        for (i, st) in chain.iter().enumerate() {
            let start = match js[i] {
                Joint::One(p, _) | Joint::Round(_, p) => p,
            };
            let end = match js[(i + 1) % joints] {
                Joint::One(p, _) | Joint::Round(p, _) => p,
            };
            match self.entity(st.id) {
                Some(Entity::Line { .. }) => {
                    if dot(sub(end, start), tangents[i].0) <= 0.0 {
                        return Err((LINE_FLIPS, Some(i)));
                    }
                }
                Some(Entity::Arc { center, .. }) => {
                    let c = self.pos(*center).unwrap_or([0.0, 0.0]);
                    let sweep = |p: [f64; 2], q: [f64; 2]| {
                        let (a0, a1) = (angle_of(c, p), angle_of(c, q));
                        if st.reversed {
                            -(a0 - a1).rem_euclid(TAU)
                        } else {
                            (a1 - a0).rem_euclid(TAU)
                        }
                    };
                    let (Some(p), Some(q)) = (self.pos(st.from), self.pos(st.to)) else {
                        continue;
                    };
                    // 弧の中ほどが弦の反対側へ移ったら(開きが半周をまたいだら)裏返り
                    let (old, new) = (sweep(p, q).abs(), sweep(start, end).abs());
                    let side = |s: f64| s < PI;
                    if (old - PI).abs() > 1e-3 && (new - PI).abs() > 1e-3 && side(old) != side(new)
                    {
                        return Err((ARC_FLIPS, Some(i)));
                    }
                }
                _ => {}
            }
        }
        for (k, j) in js.into_iter().enumerate() {
            let (prev, next) = (if k == 0 { n - 1 } else { k - 1 }, k % n);
            match j {
                Joint::One(p, s) => {
                    let id = self.add_point(p[0], p[1]);
                    if closed || k > 0 {
                        ends[prev] = Some(id);
                    }
                    if closed || k < n {
                        starts[next] = Some(id);
                    }
                    if s {
                        smooth.push(k);
                    }
                }
                Joint::Round(e, b) => {
                    let (ie, ib) = (self.add_point(e[0], e[1]), self.add_point(b[0], b[1]));
                    ends[prev] = Some(ie);
                    starts[next] = Some(ib);
                    rounds.push((k, e, b));
                }
            }
        }
        let mut made = vec![];
        for (i, st) in chain.iter().enumerate() {
            let (Some(a), Some(b)) = (starts[i], ends[i]) else {
                return Ok(made);
            };
            let new = match self.entity(st.id).cloned() {
                Some(Entity::Line { .. }) => {
                    let l = self.add_line(a, b);
                    parts.push(OffsetPart::Parallel { from: st.id, to: l });
                    parts.push(OffsetPart::Distance { from: st.id, to: l });
                    l
                }
                Some(Entity::Arc { center, .. }) => {
                    let arc = if st.reversed {
                        self.add_arc(center, b, a)
                    } else {
                        self.add_arc(center, a, b)
                    };
                    parts.push(OffsetPart::Radius {
                        from: st.id,
                        to: arc,
                    });
                    arc
                }
                _ => continue,
            };
            made.push(new);
        }
        let tangent = |s: &Sketch, x: EntityId, y: EntityId| -> Option<OffsetPart> {
            let lineish = |id| matches!(s.entity(id), Some(Entity::Line { .. }));
            (!(lineish(x) && lineish(y))).then_some(OffsetPart::Tangent { a: x, b: y })
        };
        // 元で接していた所は写しも接する(角の丸めや長穴の円弧が、隣の線と一緒に動く)
        for k in smooth {
            let (prev, next) = (if k == 0 { n - 1 } else { k - 1 }, k % n);
            if let Some(t) = tangent(self, made[prev], made[next]) {
                parts.push(t);
            }
        }
        // 丸めた角: 元の角の点を中心に、前後の曲線に接する円弧
        for (k, e, b) in rounds {
            let (prev, next) = (if k == 0 { n - 1 } else { k - 1 }, k % n);
            let center = chain[prev].to;
            let Some(v) = self.pos(center) else { continue };
            let (ie, ib) = (ends[prev].expect("作った"), starts[next].expect("作った"));
            let arc = if cross(sub(e, v), sub(b, v)) > 0.0 {
                self.add_arc(center, ie, ib)
            } else {
                self.add_arc(center, ib, ie)
            };
            parts.push(OffsetPart::Corner { arc });
            parts.push(OffsetPart::Tangent {
                a: made[prev],
                b: arc,
            });
            parts.push(OffsetPart::Tangent {
                a: arc,
                b: made[next],
            });
            made.push(arc);
        }
        Ok(made)
    }

    /// 連なりの 1 つを、たどる向きの折れ線にする(始まりを含み、終わりは含まない)。
    fn trace(&self, st: &Step) -> Vec<[f64; 2]> {
        let (Some(p), Some(q)) = (self.pos(st.from), self.pos(st.to)) else {
            return vec![];
        };
        match self.entity(st.id) {
            Some(Entity::Arc { center, .. }) => {
                let c = self.pos(*center).unwrap_or([0.0, 0.0]);
                let r = len(sub(p, c));
                let (a0, a1) = (angle_of(c, p), angle_of(c, q));
                let sweep = if st.reversed {
                    -(a0 - a1).rem_euclid(TAU)
                } else {
                    (a1 - a0).rem_euclid(TAU)
                };
                (0..24)
                    .map(|i| {
                        let a = a0 + sweep * i as f64 / 24.0;
                        [c[0] + r * a.cos(), c[1] + r * a.sin()]
                    })
                    .collect()
            }
            _ => vec![p],
        }
    }
}

impl Step {
    /// 逆向きにたどる同じ曲線。
    fn flipped(self) -> Step {
        Step {
            from: self.to,
            to: self.from,
            reversed: !self.reversed,
            ..self
        }
    }

    /// 向きを含めて同じかを見る鍵。
    fn key(&self) -> (EntityId, EntityId) {
        (self.id, self.from)
    }
}

impl Sketch {
    /// たどる向きに始まりの点から出て行く向き。円弧は接線でなく始まりの近くの点への向きを使い、
    /// 接する線分と円弧も曲がり具合で見分ける。
    fn leave(&self, st: &Step) -> [f64; 2] {
        let ring = self.trace(st);
        match (self.entity(st.id), ring.as_slice()) {
            (Some(Entity::Arc { .. }), [p, q, ..]) => sub(*q, *p),
            _ => match (self.pos(st.from), self.pos(st.to)) {
                (Some(p), Some(q)) => sub(q, p),
                _ => [0.0, 0.0],
            },
        }
    }

    /// たどる向きに終わりの点へ着く時の向き。
    fn arrive(&self, st: &Step) -> [f64; 2] {
        scale(self.leave(&st.flipped()), -1.0)
    }
}

/// 向き `inc` から `out` へ曲がる角(左が正、-π〜π)。
fn turn(inc: [f64; 2], out: [f64; 2]) -> f64 {
    cross(inc, out).atan2(dot(inc, out))
}

/// 選んだ線分と円弧を、つながった端([`Sketch::joints`])で連なりに分けて並べる(向きをそろえる)。3 本以上の線が
/// 1 点で会う(分かれ目がある)なら真も返す。
///
/// 分かれ目のある閉じた形は、外周を 1 つの閉じた輪郭にする([`outer_loops`])。残りの線と
/// 閉じていない形は端から順にたどり、分かれ目では曲がりの最も小さい(真っすぐ続く)線へ進む。
/// 選び残した線は別の連なりになる。
fn chains(s: &Sketch, ids: &[EntityId]) -> (Vec<Vec<Step>>, bool) {
    let mut rest: Vec<Step> = ids
        .iter()
        .filter_map(|id| match s.entity(*id)? {
            Entity::Line { a, b, .. } => Some(Step {
                id: *id,
                from: *a,
                to: *b,
                reversed: false,
            }),
            Entity::Arc { start, end, .. } => Some(Step {
                id: *id,
                from: *start,
                to: *end,
                reversed: false,
            }),
            _ => None,
        })
        .collect();
    let joints = s.stored_joints();
    let meets = |x: &Step, p: EntityId| joints.same(x.from, p) || joints.same(x.to, p);
    let degree = |p: EntityId, r: &[Step]| r.iter().filter(|x| meets(x, p)).count();
    let branched = rest
        .iter()
        .any(|x| degree(x.from, &rest) > 2 || degree(x.to, &rest) > 2);
    let mut out = if branched {
        outer_loops(s, &joints, &rest)
    } else {
        vec![]
    };
    rest.retain(|x| !out.iter().flatten().any(|y| y.id == x.id));
    while !rest.is_empty() {
        // 開いた連なりなら、1 つにしか使われていない端から始める
        let start = rest
            .iter()
            .position(|x| degree(x.from, &rest) == 1 || degree(x.to, &rest) == 1)
            .unwrap_or(0);
        let mut first = rest.remove(start);
        if degree(first.from, &rest) > 0 && degree(first.to, &rest) == 0 {
            first = first.flipped();
        }
        let mut chain = vec![first];
        loop {
            let last = *chain.last().expect("1 つはある");
            if joints.same(last.to, chain[0].from) {
                break;
            }
            let inc = s.arrive(&last);
            let Some((i, next)) = rest
                .iter()
                .enumerate()
                .filter(|(_, x)| meets(x, last.to))
                .map(|(i, x)| {
                    let forward = joints.same(x.from, last.to);
                    (i, if forward { *x } else { x.flipped() })
                })
                .min_by(|(_, x), (_, y)| {
                    let bend = |st: &Step| turn(inc, s.leave(st)).abs();
                    bend(x).total_cmp(&bend(y))
                })
            else {
                break;
            };
            rest.remove(i);
            chain.push(next);
        }
        out.push(chain);
    }
    (out, branched)
}

/// 分かれ目のある閉じた形の外周を、閉じた輪郭に分けて返す。
///
/// つながった線の組ごとに、各点で最も右へ曲がる線へ進んで面の縁を回る。右に面を見て回るので、
/// 囲まれた面は時計回り、外の面(外周)だけが反時計回り(面積が正)になる。外周のうち 2 度通る線
/// (外へ突き出た枝や、2 つの輪郭を結ぶ線)は除き、残りを同じ点へ戻る所で閉じた輪郭に切る。
fn outer_loops(s: &Sketch, joints: &Joints, steps: &[Step]) -> Vec<Vec<Step>> {
    let mut out = vec![];
    let mut left: Vec<Step> = steps.to_vec();
    while let Some(seed) = left.pop() {
        // つながった線の組
        let mut group = vec![seed];
        let ends = |x: &Step| [joints.of(x.from), joints.of(x.to)];
        let mut points = ends(&seed).to_vec();
        while let Some(i) = left
            .iter()
            .position(|x| ends(x).iter().any(|p| points.contains(p)))
        {
            let x = left.remove(i);
            points.extend(ends(&x));
            group.push(x);
        }
        points.sort();
        points.dedup();
        // 輪の無い組(木の形)に外周は無い
        if group.len() < points.len() {
            continue;
        }
        let dirs: Vec<Step> = group.iter().flat_map(|x| [*x, x.flipped()]).collect();
        let mut seen = std::collections::HashSet::new();
        let mut best: Option<(f64, Vec<Step>)> = None;
        for d in &dirs {
            if seen.contains(&d.key()) {
                continue;
            }
            let mut walk = vec![];
            let mut cur = *d;
            loop {
                seen.insert(cur.key());
                walk.push(cur);
                let inc = s.arrive(&cur);
                // 来た線を戻るのは、ほかに行く先が無い時だけ(最も左の曲がりとして扱う)
                let bend = |x: &Step| {
                    if x.id == cur.id {
                        PI
                    } else {
                        turn(inc, s.leave(x))
                    }
                };
                let Some(next) = dirs
                    .iter()
                    .filter(|x| joints.same(x.from, cur.to))
                    .min_by(|x, y| bend(x).total_cmp(&bend(y)))
                else {
                    break;
                };
                if next.key() == d.key() || walk.len() > dirs.len() {
                    break;
                }
                cur = *next;
            }
            let ring: Vec<[f64; 2]> = walk.iter().flat_map(|st| s.trace(st)).collect();
            let area: f64 = (0..ring.len())
                .map(|i| cross(ring[i], ring[(i + 1) % ring.len()]))
                .sum();
            if area > best.as_ref().map_or(0.0, |b| b.0) {
                best = Some((area, walk));
            }
        }
        let Some((_, walk)) = best else { continue };
        // 2 度通る線を除き、同じ点へ戻った所で閉じた輪郭に切る
        // (2 度通る線の直後から始めると、除いた所の前後で輪郭が途切れない)
        let twice = |x: &Step| walk.iter().filter(|y| y.id == x.id).count() > 1;
        let n = walk.len();
        let from = (0..n)
            .find(|i| twice(&walk[*i]) && !twice(&walk[(i + 1) % n]))
            .map_or(0, |i| i + 1);
        let once: Vec<Step> = (0..n)
            .map(|i| walk[(from + i) % n])
            .filter(|x| !twice(x))
            .collect();
        let mut stack: Vec<Step> = vec![];
        for st in once {
            if stack.last().is_some_and(|l| !joints.same(l.to, st.from)) {
                stack.clear();
            }
            stack.push(st);
            if let Some(k) = stack.iter().position(|x| joints.same(x.from, st.to)) {
                out.push(stack.split_off(k));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SolveStatus, dimension_values, solve};

    fn solved(s: &Sketch) -> crate::Solution {
        let v = dimension_values(s, &|_| None).unwrap();
        solve(s, &v).unwrap()
    }

    fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
        len(sub(a, b))
    }

    /// 中心を固定し、半径 5 の長穴(中心の間 20)。
    fn slot() -> (Sketch, [EntityId; 4], EntityId, EntityId) {
        let mut s = Sketch::default();
        let (c1, c2) = (s.add_point(0.0, 0.0), s.add_point(20.0, 0.0));
        s.add_constraint(K::Fix { point: c1 });
        s.add_constraint(K::Fix { point: c2 });
        let parts = s
            .add_slot((Some(c1), [0.0, 0.0]), (Some(c2), [20.0, 0.0]), 5.0)
            .unwrap();
        s.add_constraint(K::Radius {
            circle: parts[2],
            value: "5 mm".into(),
        });
        (s, parts, c1, c2)
    }

    #[test]
    fn a_slot_is_offset_with_its_arcs_and_stays_fully_determined() {
        let (mut s, parts, c1, c2) = slot();
        assert_eq!(solved(&s).status, SolveStatus::WellConstrained);
        let new = s.offset(&parts, 2.0, "2 mm", true);
        assert_eq!(new.len(), 4, "線分 2 本と円弧 2 本");
        let sol = solved(&s);
        assert_eq!(sol.status, SolveStatus::WellConstrained, "{:?}", sol.status);
        for id in &new {
            match s.entity(*id) {
                Some(Entity::Arc {
                    center, start, end, ..
                }) => {
                    assert!(*center == c1 || *center == c2, "元の中心を使う");
                    for p in [start, end] {
                        let r = dist(sol.points[p], sol.points[center]);
                        assert!((r - 7.0).abs() < 1e-6, "外へ 2 mm: {r}");
                    }
                }
                Some(Entity::Line { a, .. }) => {
                    assert!((sol.points[a][1].abs() - 7.0).abs() < 1e-6);
                }
                _ => panic!("曲線だけ"),
            }
        }
        // 内へ
        let (mut s, parts, c1, _) = slot();
        let new = s.offset(&parts, 2.0, "2 mm", false);
        let sol = solved(&s);
        let arc = new
            .iter()
            .find_map(|id| match s.entity(*id) {
                Some(Entity::Arc { center, start, .. }) if *center == c1 => Some(*start),
                _ => None,
            })
            .unwrap();
        assert!((dist(sol.points[&arc], sol.points[&c1]) - 3.0).abs() < 1e-6);
        // 半径より深く内へは作らない
        let (mut s, parts, ..) = slot();
        assert!(s.offset(&parts, 6.0, "6 mm", false).is_empty());
    }

    #[test]
    fn a_rounded_corner_is_offset_and_the_distance_follows_its_value() {
        let mut s = Sketch::default();
        let l = s
            .add_rectangle((None, [0.0, 0.0]), (None, [20.0, 10.0]))
            .unwrap();
        let corner = match s.entity(l[0]) {
            Some(Entity::Line { b, .. }) => *b,
            _ => unreachable!(),
        };
        let arc = s.fillet_corner(corner, 3.0, "3 mm").unwrap();
        let mut ids: Vec<EntityId> = l.to_vec();
        ids.push(arc);
        let new = s.offset(&ids, 1.0, "d", false);
        assert_eq!(new.len(), 5);
        let v = |d: f64| {
            dimension_values(&s, &|n| (n == "d").then_some(kmb_core::Quantity::mm(d))).unwrap()
        };
        for d in [1.0, 2.0] {
            let sol = solve(&s, &v(d)).unwrap();
            let Some(Entity::Arc { center, start, .. }) =
                new.iter().find_map(|id| match s.entity(*id) {
                    e @ Some(Entity::Arc { .. }) => e.cloned(),
                    _ => None,
                })
            else {
                panic!("円弧がある")
            };
            let r = dist(sol.points[&start], sol.points[&center]);
            assert!((r - (3.0 - d)).abs() < 1e-6, "d = {d}: r = {r}");
            assert!(
                !matches!(sol.status, SolveStatus::OverConstrained { .. }),
                "{:?}",
                sol.status
            );
        }
    }

    /// 作った線分の両端の位置(保存されている位置)。
    fn ends_of(s: &Sketch, id: EntityId) -> Option<(EntityId, EntityId, [f64; 2], [f64; 2])> {
        match s.entity(id)? {
            Entity::Line { a, b, .. } => Some((*a, *b, s.pos(*a)?, s.pos(*b)?)),
            _ => None,
        }
    }

    /// 確かめること: 中に仕切りの線がある長方形(3 本の線が会う点が 2 つ)をまとめて外へずらすと、
    /// 外周が 1 つの閉じた輪郭としてずれ、仕切りの線は別にずれ、そのことを知らせる。
    /// 選んだ順(仕切りを外周より先に並べる)によらない。
    #[test]
    fn a_rectangle_with_a_divider_is_offset_along_its_outline_as_one_loop() {
        let mut s = Sketch::default();
        let p = |s: &mut Sketch, x, y| s.add_point(x, y);
        let (a, m1, b) = (
            p(&mut s, 0.0, 0.0),
            p(&mut s, 10.0, 0.0),
            p(&mut s, 20.0, 0.0),
        );
        let (c, m2, d) = (
            p(&mut s, 20.0, 10.0),
            p(&mut s, 10.0, 10.0),
            p(&mut s, 0.0, 10.0),
        );
        let ids = vec![
            s.add_line(a, m1),
            s.add_line(m1, m2),
            s.add_line(m1, b),
            s.add_line(b, c),
            s.add_line(c, m2),
            s.add_line(m2, d),
            s.add_line(d, a),
        ];
        let (made, why) = s.offset_corners_why(&ids, 2.0, "2 mm", true, false);
        assert_eq!(made.len(), 7, "外周の 6 本と仕切りの 1 本");
        // 外へ 2 mm の長方形の上に両端がある線分が 6 本あり、端を 2 本ずつで共有して閉じる
        let on_outline = |q: [f64; 2]| {
            let edge = (q[0] + 2.0).abs() < 1e-6
                || (q[0] - 22.0).abs() < 1e-6
                || (q[1] + 2.0).abs() < 1e-6
                || (q[1] - 12.0).abs() < 1e-6;
            edge && (-2.0 - 1e-6..=22.0 + 1e-6).contains(&q[0])
                && (-2.0 - 1e-6..=12.0 + 1e-6).contains(&q[1])
        };
        let outline: Vec<_> = made
            .iter()
            .filter_map(|id| ends_of(&s, *id))
            .filter(|(_, _, p, q)| on_outline(*p) && on_outline(*q))
            .collect();
        assert_eq!(outline.len(), 6, "外周の線分: {outline:?}");
        let mut uses = std::collections::HashMap::new();
        for (a, b, ..) in &outline {
            *uses.entry(*a).or_insert(0) += 1;
            *uses.entry(*b).or_insert(0) += 1;
        }
        assert!(uses.values().all(|n| *n == 2), "1 つの閉じた輪郭: {uses:?}");
        let corners = [[-2.0, -2.0], [22.0, -2.0], [22.0, 12.0], [-2.0, 12.0]];
        for k in corners {
            assert!(
                outline
                    .iter()
                    .any(|(_, _, p, q)| dist(*p, k) < 1e-6 || dist(*q, k) < 1e-6),
                "角 {k:?} がある"
            );
        }
        // 仕切りの線は元と同じ長さのまま、横へ 2 mm ずれる
        let divider = made
            .iter()
            .filter_map(|id| ends_of(&s, *id))
            .find(|(_, _, p, q)| !(on_outline(*p) && on_outline(*q)))
            .expect("仕切りの写し");
        assert!((dist(divider.2, divider.3) - 10.0).abs() < 1e-6);
        assert!(((divider.2[0] - 10.0).abs() - 2.0).abs() < 1e-6);
        assert_eq!(why, Some(OFFSET_BRANCHES), "分かれ目があることを知らせる");
    }

    /// 確かめること: 角から外へ線が突き出た正方形は、正方形が閉じた輪郭としてずれ、突き出た線は
    /// 別にずれる(突き出た線を外周に含めない)。
    #[test]
    fn a_square_with_a_spur_keeps_its_loop_closed() {
        let mut s = Sketch::default();
        let p = |s: &mut Sketch, x, y| s.add_point(x, y);
        let (a, b, c, d, t) = (
            p(&mut s, 0.0, 0.0),
            p(&mut s, 10.0, 0.0),
            p(&mut s, 10.0, 10.0),
            p(&mut s, 0.0, 10.0),
            p(&mut s, 20.0, 20.0),
        );
        let ids = vec![
            s.add_line(c, t),
            s.add_line(a, b),
            s.add_line(b, c),
            s.add_line(c, d),
            s.add_line(d, a),
        ];
        let (made, why) = s.offset_corners_why(&ids, 1.0, "1 mm", true, false);
        assert_eq!((made.len(), why), (5, Some(OFFSET_BRANCHES)));
        let square: Vec<_> = made
            .iter()
            .filter_map(|id| ends_of(&s, *id))
            .filter(|(_, _, p, q)| {
                [p, q].iter().all(|r| {
                    r.iter()
                        .all(|v| (v + 1.0).abs() < 1e-6 || (v - 11.0).abs() < 1e-6)
                })
            })
            .collect();
        assert_eq!(square.len(), 4, "外へ 1 mm の正方形の角どうしを結ぶ 4 本");
        let mut uses = std::collections::HashMap::new();
        for (a, b, ..) in &square {
            *uses.entry(*a).or_insert(0) += 1;
            *uses.entry(*b).or_insert(0) += 1;
        }
        assert!(uses.values().all(|n| *n == 2), "閉じた輪郭: {uses:?}");
    }

    /// 確かめること: T 字(横棒と縦棒が会う)をまとめてずらすと、分かれ目では真っすぐ続く線へ
    /// つなぎ、横棒が 1 本の連なりとしてずれる(曲がる縦棒へ折れない)。
    #[test]
    fn a_tee_keeps_its_straight_bar_together() {
        let mut s = Sketch::default();
        let p = |s: &mut Sketch, x, y| s.add_point(x, y);
        let (l, o, r, u) = (
            p(&mut s, -10.0, 0.0),
            p(&mut s, 0.0, 0.0),
            p(&mut s, 10.0, 0.0),
            p(&mut s, 0.0, 10.0),
        );
        let ids = vec![s.add_line(l, o), s.add_line(o, u), s.add_line(o, r)];
        let (made, why) = s.offset_corners_why(&ids, 1.0, "1 mm", true, false);
        assert_eq!(made.len(), 3);
        let lines: Vec<_> = made.iter().filter_map(|id| ends_of(&s, *id)).collect();
        // 横棒の写し 2 本は同じ高さ(y = ±1)にあり、端の点を共有する
        let bar: Vec<_> = lines
            .iter()
            .filter(|(_, _, p, q)| (p[1] - q[1]).abs() < 1e-9)
            .collect();
        assert_eq!(bar.len(), 2, "{lines:?}");
        assert!((bar[0].2[1].abs() - 1.0).abs() < 1e-6);
        assert!((bar[0].2[1] - bar[1].2[1]).abs() < 1e-9, "同じ側へずれる");
        let shared = [bar[0].0, bar[0].1]
            .iter()
            .any(|x| *x == bar[1].0 || *x == bar[1].1);
        assert!(shared, "横棒は 1 つの連なり");
        assert_eq!(why, Some(OFFSET_BRANCHES));
    }

    #[test]
    fn an_offset_circle_follows_the_diameter_of_the_original() {
        let mut s = Sketch::default();
        let c = s.add_point(0.0, 0.0);
        s.add_constraint(K::Fix { point: c });
        let circle = s.add_circle(c, 5.0);
        s.add_constraint(K::Diameter {
            circle,
            value: "10 mm".into(),
        });
        let new = s.offset(&[circle], 2.0, "2 mm", true);
        assert_eq!(new.len(), 1);
        let sol = solved(&s);
        assert_eq!(sol.status, SolveStatus::WellConstrained, "{:?}", sol.status);
        assert!((sol.radii[&new[0]] - 7.0).abs() < 1e-6);
    }
}
