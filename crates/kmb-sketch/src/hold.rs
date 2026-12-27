//! 寸法の値を変えた時に、先に描いた所を据えて解く。
//!
//! 据え方は 2 通りある。
//! - 角の丸めの半径と 2 本の線の角度だけを変えた時は、隣の線・先に描いた線を動かさずに解く([`keep_lines`])。
//!   丸めの中心と接点は半径を変えると必ず動くので、点を据えるだけでは線の向きが残らない。
//! - それ以外と、上の据え方では寸法を満たせない時は、先に作った方の点を動きにくくして解く
//!   ([`anchor_weights`])。拘束ではないので、動くしかなければ動く。

use crate::model::{ConstraintId, ConstraintKind as K, Entity, EntityId, Sketch};
use kmb_sketch_solver::system::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// 線の端と円弧の端を同じ所と見る距離(mm)。
const SAME_MM: f64 = 1e-6;
/// 2 本の線を平行と見る、向きの外積の大きさ。平行な 2 本をつなぐ円弧(長穴の端)は角の丸めではなく、
/// 半径を変えると線の間隔が変わる。
const PARALLEL: f64 = 1e-6;

/// 保存された位置から、値の変わった寸法に合わせて解く。(解, 反復の回数)を返す。
pub(crate) fn solve_keeping_drawn(sketch: &Sketch, sys: &System) -> (Vec<f64>, usize) {
    let changed = changed_dimensions(sketch, sys);
    if changed.is_empty() {
        return solve_values(sys);
    }
    if let Some(found) = keep_lines(sketch, sys, &changed) {
        return found;
    }
    let Some(weight) = anchor_weights(sketch, sys, &changed) else {
        return solve_values(sys);
    };
    let (mut x, iterations) = solve_values_weighted(sys, &weight);
    // 据えた変数の、重みで測り直した丸めの誤差(1e-30 mm ほど)は保存された値へ戻す。
    // 固定した点が 0 からわずかにずれると、形状カーネルが同じ平面の判定でつまずく
    for (v, w) in weight.iter().enumerate() {
        if *w < 1.0 && (x[v] - sys.x0[v]).abs() <= 1e-12 * sys.x0[v].abs().max(1.0) {
            x[v] = sys.x0[v];
        }
    }
    (x, iterations)
}

/// 保存された位置で残差が 0 でない寸法(値が変わった寸法)。
fn changed_dimensions<'a>(sketch: &'a Sketch, sys: &System) -> BTreeMap<ConstraintId, &'a K> {
    let kinds: HashMap<ConstraintId, &K> = sketch
        .constraints
        .iter()
        .filter(|c| c.kind.value().is_some())
        .map(|c| (c.id, &c.kind))
        .collect();
    let mut memo = Memo::default();
    let mut changed = BTreeMap::new();
    for (tag, r) in &sys.equations {
        if let Some(id) = tag
            && let Some(kind) = kinds.get(id)
            && r.eval_with(&sys.x0, &mut memo).abs() > TOLERANCE
        {
            changed.insert(*id, *kind);
        }
    }
    changed
}

/// 値が変わった寸法ごとに、測る要素のうち先に作った方(番号の小さい方)の点(線分は始点、円・円弧・
/// 楕円は中心。弧長の寸法は中心と始点で、終点が円周に沿って動く)の変数を動きにくくする重み。
/// 据える点が無ければ `None`。
fn anchor_weights(
    sketch: &Sketch,
    sys: &System,
    changed: &BTreeMap<ConstraintId, &K>,
) -> Option<Vec<f64>> {
    let anchor = |id: EntityId| -> Option<EntityId> {
        match sketch.entity(id)? {
            Entity::Point { id, .. } => Some(*id),
            Entity::Line { a, .. } => Some(*a),
            Entity::Circle { center, .. }
            | Entity::Arc { center, .. }
            | Entity::Ellipse { center, .. } => Some(*center),
            Entity::Spline { points, .. } => points.first().copied(),
            Entity::Conic { start, .. } => Some(*start),
        }
    };
    let mut weight = vec![1.0; sys.x0.len()];
    let mut held = false;
    for kind in changed.values() {
        let first = crate::edit::refs(kind)
            .into_iter()
            .filter(|e| sketch.entity(*e).is_some())
            .min();
        let start = match kind {
            K::ArcLength { arc, .. } => sketch.entity(*arc).and_then(Entity::ends),
            _ => None,
        };
        let held_points = first.and_then(anchor).into_iter().chain(start.map(|e| e.0));
        for p in held_points.filter_map(|p| sys.points.get(&p)) {
            weight[p.0] = HELD_WEIGHT;
            weight[p.0 + 1] = HELD_WEIGHT;
            held = true;
        }
    }
    held.then_some(weight)
}

/// 角の丸め: 両端で別々の線分か円弧に接する円弧。2 本の平行な線分をつなぐ物と、中心の同じ 2 つの
/// 円弧をつなぐ物は、半径を変えると隣が必ず動くので数えない。
struct Round {
    arc: EntityId,
    sides: [EntityId; 2],
}

/// スケッチの角の丸めと、丸めにつながる線の端(値は、半径の変わる丸めの端か)。
struct Rounds {
    list: Vec<Round>,
    contacts: BTreeMap<EntityId, bool>,
}

impl Rounds {
    fn find(sketch: &Sketch, sys: &System, resized: &BTreeSet<EntityId>) -> Rounds {
        let x = &sys.x0;
        let at = |p: EntityId| sys.points.get(&p).map(|p| p.get(x));
        // 丸めの多いスケッチで要素を探して回らないよう、番号で引けるようにする
        let by: HashMap<EntityId, &Entity> = sketch.entities.iter().map(|e| (e.id(), e)).collect();
        let arc_ends = |id: EntityId| match by.get(&id) {
            Some(Entity::Arc { start, end, .. }) => Some([*start, *end]),
            _ => None,
        };
        // 円弧ごとの、始点と終点でつながる相手(と相手の端)
        let mut joined: BTreeMap<EntityId, [Option<(EntityId, EntityId)>; 2]> = BTreeMap::new();
        let mut join = |arc: EntityId, other: EntityId| {
            let (Some(ends), Some((a, b))) = (arc_ends(arc), by.get(&other).and_then(|e| e.ends()))
            else {
                return;
            };
            for (i, p) in ends.into_iter().enumerate() {
                let meets = |q: &EntityId| {
                    *q == p || matches!((at(p), at(*q)), (Some(p), Some(q)) if dist(p, q) < SAME_MM)
                };
                if let Some(q) = [a, b].into_iter().find(meets) {
                    joined.entry(arc).or_default()[i] = Some((other, q));
                }
            }
        };
        for c in sketch.constraints.iter().filter(|c| !c.reference) {
            match c.kind {
                K::Tangent { line, circle } => join(circle, line),
                K::TangentCircles { a, b } => {
                    join(a, b);
                    join(b, a);
                }
                _ => {}
            }
        }
        let mut out = Rounds {
            list: vec![],
            contacts: BTreeMap::new(),
        };
        for (arc, sides) in joined {
            let [Some((s, sp)), Some((e, ep))] = sides else {
                continue;
            };
            if s == e || fixed_gap(sys, by[&s], by[&e]) {
                continue;
            }
            let moves = resized.contains(&arc);
            let ends = arc_ends(arc).into_iter().flatten();
            for p in ends.chain([sp, ep]) {
                *out.contacts.entry(p).or_default() |= moves;
            }
            out.list.push(Round { arc, sides: [s, e] });
        }
        out
    }
}

/// 2 つの線の間が、つなぐ円弧の半径で決まるか(平行な線分どうし・中心の同じ円弧どうし)。
fn fixed_gap(sys: &System, a: &Entity, b: &Entity) -> bool {
    let x = &sys.x0;
    match (a, b) {
        (Entity::Line { a, b, .. }, Entity::Line { a: c, b: d, .. }) => {
            let p = [a, b, c, d].map(|p| sys.points[p]);
            let (u, v) = (dir(p[0], p[1], x), dir(p[2], p[3], x));
            (u.0 * v.1 - u.1 * v.0).abs() <= PARALLEL * u.0.hypot(u.1) * v.0.hypot(v.1)
        }
        (Entity::Arc { center: c, .. }, Entity::Arc { center: d, .. }) => {
            dist(sys.points[c].get(x), sys.points[d].get(x)) < SAME_MM
        }
        _ => false,
    }
}

/// `arcs` と、「等しい」・対称で同じ大きさになる円弧。
fn same_size(sketch: &Sketch, mut arcs: BTreeSet<EntityId>) -> BTreeSet<EntityId> {
    let mut by_center: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
    for e in &sketch.entities {
        if let Entity::Arc { id, center, .. } = e {
            by_center.entry(*center).or_default().push(*id);
        }
    }
    let arcs_of = |id: EntityId| match by_center.get(&id) {
        Some(list) => list.clone(),
        None => vec![id],
    };
    let pairs: Vec<[Vec<EntityId>; 2]> = sketch
        .constraints
        .iter()
        .filter(|c| !c.reference)
        .filter_map(|c| match c.kind {
            K::Equal { a, b } | K::Symmetric { a, b, .. } => Some([arcs_of(a), arcs_of(b)]),
            _ => None,
        })
        .collect();
    loop {
        let before = arcs.len();
        for [a, b] in &pairs {
            if a.iter().chain(b).any(|id| arcs.contains(id)) {
                arcs.extend(a.iter().chain(b));
            }
        }
        if arcs.len() == before {
            return arcs;
        }
    }
}

/// 値の変わった寸法が角の丸めの半径と 2 本の線の角度だけの時に、線を据えて解く。
/// - 半径: 丸めの両隣の線は元の線の上に残し、接点だけが線の上を動く。
/// - 角度: 先に描いた線は動かさず、後から描いた線が長さをなるべく保って回る。後の線が回れなければ
///   先の線が回る。
///
/// 据えたままでは寸法を満たせなければ `None`。
fn keep_lines(
    sketch: &Sketch,
    sys: &System,
    changed: &BTreeMap<ConstraintId, &K>,
) -> Option<(Vec<f64>, usize)> {
    let (mut arcs, mut angles) = (BTreeSet::new(), vec![]);
    for kind in changed.values() {
        match kind {
            K::Radius { circle, .. } | K::Diameter { circle, .. } => {
                arcs.insert(*circle);
            }
            K::Angle { a, b, .. } => angles.push((*a.min(b), *a.max(b))),
            _ => return None,
        }
    }
    let resized = same_size(sketch, arcs.clone());
    let rounds = Rounds::find(sketch, sys, &resized);
    if !arcs.iter().all(|a| rounds.list.iter().any(|r| r.arc == *a)) {
        return None;
    }
    let sides: BTreeSet<EntityId> = rounds
        .list
        .iter()
        .filter(|r| resized.contains(&r.arc))
        .flat_map(|r| r.sides)
        .filter(|s| !resized.contains(s))
        .collect();
    let orders: &[bool] = if angles.is_empty() {
        &[false]
    } else {
        &[false, true]
    };
    orders.iter().find_map(|&swap| {
        let (mut kept, mut turning) = (sides.clone(), BTreeSet::new());
        for &(first, later) in &angles {
            let (stay, turn) = if swap { (later, first) } else { (first, later) };
            kept.insert(stay);
            turning.insert(turn);
        }
        let mut hold = Hold::new(sys, &rounds.contacts);
        for id in kept.difference(&turning) {
            hold.keep(sketch, *id);
        }
        for id in &turning {
            hold.keep_length(sketch, *id);
        }
        hold.solve()
    })
}

/// 据える所の式と、変数の重み(0 は動かさない)。
struct Hold<'a> {
    sys: &'a System,
    contacts: &'a BTreeMap<EntityId, bool>,
    extra: Vec<Residual>,
    /// 式だけが使う変数の初めの値(`sys` の変数の後ろに並ぶ)
    aux: Vec<f64>,
    weight: Vec<f64>,
}

impl<'a> Hold<'a> {
    fn new(sys: &'a System, contacts: &'a BTreeMap<EntityId, bool>) -> Hold<'a> {
        Hold {
            sys,
            contacts,
            extra: vec![],
            aux: vec![],
            weight: vec![1.0; sys.x0.len()],
        }
    }

    /// 式だけが使う変数を足す。
    fn var(&mut self, value: f64, weight: f64) -> usize {
        self.aux.push(value);
        self.weight.push(weight);
        self.weight.len() - 1
    }

    fn weigh(&mut self, p: Pt, weight: f64) {
        for v in [p.0, p.0 + 1] {
            self.weight[v] = self.weight[v].min(weight);
        }
    }

    /// 線の端 `id` を据える。丸めの接点は `along`(元の線の上にある式)の上を動ける。半径の変わらない
    /// 丸めの接点は、なるべく動かさない。
    fn keep_end(&mut self, id: EntityId, along: impl FnOnce(Pt) -> Residual) {
        let Some(&p) = self.sys.points.get(&id) else {
            return;
        };
        match self.contacts.get(&id) {
            None => self.weigh(p, 0.0),
            Some(moves) => {
                self.extra.push(along(p));
                if !moves {
                    self.weigh(p, HELD_WEIGHT);
                }
            }
        }
    }

    /// 線分・円弧 `id` を、元の線の上に据える。
    fn keep(&mut self, sketch: &Sketch, id: EntityId) {
        let x = &self.sys.x0;
        match sketch.entity(id) {
            Some(Entity::Line { a, b, .. }) => {
                let [p, q] = [a, b].map(|p| self.sys.points[p].get(x));
                if dist(p, q) < SAME_MM {
                    return;
                }
                let at = [p.0, p.1, q.0, q.1].map(|v| self.var(v, 0.0));
                for end in [a, b] {
                    self.keep_end(*end, |p| Residual::OnLine(p, Pt(at[0]), Pt(at[2])));
                }
            }
            Some(Entity::Arc {
                center, start, end, ..
            }) => {
                let c = self.sys.points[center];
                let r = dist(c.get(x), self.sys.points[start].get(x));
                self.weigh(c, 0.0);
                let r = Radius::Var(self.var(r, 0.0));
                for end in [start, end] {
                    self.keep_end(*end, |p| Residual::OnCircle(p, c, r));
                }
            }
            _ => {}
        }
    }

    /// 回る線分 `id` の長さを、なるべく変えない。
    fn keep_length(&mut self, sketch: &Sketch, id: EntityId) {
        let Some(Entity::Line { a, b, .. }) = sketch.entity(id) else {
            return;
        };
        let [p, q] = [a, b].map(|p| self.sys.points[p]);
        let length = dist(p.get(&self.sys.x0), q.get(&self.sys.x0));
        if length < SAME_MM {
            return;
        }
        let was = Radius::Var(self.var(length, 0.0));
        let slack = self.var(0.0, HELD_WEIGHT);
        self.extra.push(Residual::RadiusGap(
            Radius::Arc(p, q),
            Some(was),
            1.0,
            slack,
        ));
    }

    fn solve(self) -> Option<(Vec<f64>, usize)> {
        solve_values_holding(self.sys, self.extra, &self.aux, &self.weight)
    }
}
