//! 寸法を 0 にして潰れた図形の、潰れる前の向きと側を覚えて、値を戻した時に元の向き・側へ開く。
//!
//! 線の両端や円弧の中心と端が 1 点に集まると、座標からは向きが分からない。点と線の距離が 0 に
//! なると、点が線のどちら側にあったかが分からない。そのまま値を戻すと、向きと側が丸めの誤差で
//! 決まって反対側へ開くか、長さの式の微分が 0 で解けない。解いた位置を保存する時
//! ([`Sketch::adopt_solution`])に、潰れる前の 2 点の差([`ZeroSpan`])と側([`Constraint::side`])を
//! 控え、[`crate::solve`] が開く時に使う。

use crate::model::{Constraint, ConstraintId, ConstraintKind as K, Entity, EntityId, Sketch};
use crate::solver::Solution;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// 両端がこれより近ければ、座標から向きは分からないとみなす距離(mm)。0 の寸法を解いた時に
/// 残る丸め(拘束を満たしたとみなす残差 1e-7 mm まで)より大きく、向きの読める短い線より小さい。
pub(crate) const NO_DIRECTION_MM: f64 = 1e-6;

/// 1 点に集まった 2 点と、集まる前の差(`b` − `a`、mm)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZeroSpan {
    pub a: EntityId,
    pub b: EntityId,
    pub was: [f64; 2],
}

impl ZeroSpan {
    pub(crate) fn joins(&self, a: EntityId, b: EntityId) -> bool {
        (self.a, self.b) == (a, b) || (self.a, self.b) == (b, a)
    }
}

/// 両端の距離(`points` に無ければ `None`)。
pub(crate) fn span(points: &BTreeMap<EntityId, [f64; 2]>, a: EntityId, b: EntityId) -> Option<f64> {
    let (p, q) = (points.get(&a)?, points.get(&b)?);
    Some((q[0] - p[0]).hypot(q[1] - p[1]))
}

/// 2 点の差(`b` − `a`)を `was` の向きのまま決める寸法を当てはめた差。寸法が無ければ `None`。
fn dimensioned(
    sketch: &Sketch,
    values: &HashMap<ConstraintId, f64>,
    z: &ZeroSpan,
) -> Option<[f64; 2]> {
    let mut d = z.was;
    let mut found = false;
    for c in sketch.constraints.iter().filter(|c| !c.reference) {
        let Some(v) = values.get(&c.id) else { continue };
        match c.kind {
            K::HorizontalDistance { a, b, .. } if z.joins(a, b) => {
                d[0] = v.copysign(z.was[0]);
            }
            K::VerticalDistance { a, b, .. } if z.joins(a, b) => {
                d[1] = v.copysign(z.was[1]);
            }
            _ => match length_spans(sketch, c)
                .into_iter()
                .find(|(a, b, _)| z.joins(*a, *b))
            {
                Some((.., k)) => {
                    let l = z.was[0].hypot(z.was[1]);
                    d = [z.was[0] * k * v / l, z.was[1] * k * v / l];
                }
                None => continue,
            },
        }
        found = true;
    }
    found.then_some(d)
}

/// 寸法が長さを決める 2 点の組と、寸法の値に掛けると 2 点の距離になる数(線の長さ・2 点の距離・
/// 円弧の半径と直径)。
pub(crate) fn length_spans(sketch: &Sketch, c: &Constraint) -> Vec<(EntityId, EntityId, f64)> {
    let arc = |id: EntityId, k: f64| match sketch.entity(id) {
        Some(Entity::Arc {
            center, start, end, ..
        }) => vec![(*center, *start, k), (*center, *end, k)],
        _ => vec![],
    };
    match c.kind {
        K::Distance { a, b, .. } => vec![(a, b, 1.0)],
        K::Length { line, .. } => match sketch.entity(line) {
            Some(Entity::Line { a, b, .. }) => vec![(*a, *b, 1.0)],
            _ => vec![],
        },
        K::Radius { circle, .. } => arc(circle, 1.0),
        K::Diameter { circle, .. } => arc(circle, 0.5),
        _ => vec![],
    }
}

/// 点 `p` から直線 a-b への符号つき距離(線の左が正)。線の両端が重なっていれば、側が無いので 0。
fn line_side(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let u = [b[0] - a[0], b[1] - a[1]];
    let l = u[0].hypot(u[1]);
    if l < NO_DIRECTION_MM {
        return 0.0;
    }
    (u[0] * (p[1] - a[1]) - u[1] * (p[0] - a[0])) / l
}

/// 中心の間が `d`、半径が `r1`・`r2` の 2 つの円の、接し方の近さ。外から接する形に近ければ正、
/// 内から接する形に近ければ負(どちらかの半径が 0 なら見分けられず 0)。
pub(crate) fn tangent_side(d: f64, r1: f64, r2: f64) -> f64 {
    (d - (r1 - r2).abs()).abs() - (d - (r1 + r2)).abs()
}

/// 今の位置で測った側 `now` が読めなければ、控えてある側 `kept` を使う。
pub(crate) fn side_or_kept(now: f64, kept: Option<f64>) -> f64 {
    match kept {
        Some(k) if now.abs() < NO_DIRECTION_MM => k,
        _ => now,
    }
}

/// 側を測るための、図形の位置(保存されている位置か、解いた位置)。
struct Placed<'a> {
    entities: &'a HashMap<EntityId, &'a Entity>,
    points: &'a BTreeMap<EntityId, [f64; 2]>,
    /// 解いた円の半径(`None` なら保存されている半径)
    radii: Option<&'a BTreeMap<EntityId, f64>>,
}

impl Placed<'_> {
    fn line(&self, id: EntityId) -> Option<([f64; 2], [f64; 2])> {
        match self.entities.get(&id)? {
            Entity::Line { a, b, .. } => Some((*self.points.get(a)?, *self.points.get(b)?)),
            _ => None,
        }
    }

    fn round(&self, id: EntityId) -> Option<([f64; 2], f64)> {
        match self.entities.get(&id)? {
            Entity::Circle { center, radius, .. } => Some((
                *self.points.get(center)?,
                match self.radii {
                    Some(r) => *r.get(&id)?,
                    None => *radius,
                },
            )),
            Entity::Arc { center, start, .. } => Some((
                *self.points.get(center)?,
                span(self.points, *center, *start)?,
            )),
            _ => None,
        }
    }

    /// 拘束の式が、位置の符号で選ぶ側(ソルバの式の作り方と同じ量)。側を選ばない拘束は `None`。
    fn side(&self, kind: &K) -> Option<f64> {
        let p = |id: &EntityId| self.points.get(id).copied();
        Some(match kind {
            K::PointLineDistance { point, line, .. } | K::LinearDiameter { point, line, .. } => {
                let (a, b) = self.line(*line)?;
                line_side(p(point)?, a, b)
            }
            K::Tangent { line, circle } => {
                let (a, b) = self.line(*line)?;
                line_side(self.round(*circle)?.0, a, b)
            }
            K::HorizontalDistance { a, b, .. } => p(b)?[0] - p(a)?[0],
            K::VerticalDistance { a, b, .. } => p(b)?[1] - p(a)?[1],
            K::TangentCircles { a, b } => {
                let ((c1, r1), (c2, r2)) = (self.round(*a)?, self.round(*b)?);
                tangent_side((c2[0] - c1[0]).hypot(c2[1] - c1[1]), r1, r2)
            }
            _ => return None,
        })
    }
}

/// 図形の形を保つ点の結び付き。円弧と楕円は中心から、ほかは並びの順に隣どうし。
fn links(e: &Entity) -> Vec<(EntityId, EntityId)> {
    let p = e.points();
    match e {
        Entity::Arc { .. } | Entity::Ellipse { .. } => p[1..].iter().map(|q| (p[0], *q)).collect(),
        _ => p.windows(2).map(|w| (w[0], w[1])).collect(),
    }
}

impl Sketch {
    /// 保存されている点の位置。
    pub(crate) fn drawn_points(&self) -> BTreeMap<EntityId, [f64; 2]> {
        self.entities
            .iter()
            .filter_map(|e| match e {
                Entity::Point { id, x, y } => Some((*id, [*x, *y])),
                _ => None,
            })
            .collect()
    }

    /// 解いた位置を保存する前に呼ぶ。`sol` で潰れる図形と寸法について、潰れる前の向きと側を控え、
    /// 開いた物の控えは外す。
    pub(crate) fn remember_zero(&mut self, sol: &Solution) {
        let drawn = self.drawn_points();
        let entities: HashMap<EntityId, &Entity> =
            self.entities.iter().map(|e| (e.id(), e)).collect();
        let before = Placed {
            entities: &entities,
            points: &drawn,
            radii: None,
        };
        let after = Placed {
            entities: &entities,
            points: &sol.points,
            radii: Some(&sol.radii),
        };
        for c in &mut self.constraints {
            let unread = |s: &f64| s.abs() < NO_DIRECTION_MM;
            c.side = match after.side(&c.kind) {
                Some(s) if unread(&s) && !c.reference => {
                    before.side(&c.kind).filter(|s| !unread(s)).or(c.side)
                }
                _ => None,
            };
        }

        let mut ends: Vec<(EntityId, EntityId)> = self
            .entities
            .iter()
            .flat_map(|e| match e {
                Entity::Line { a, b, .. } => vec![(*a, *b)],
                Entity::Arc { .. } | Entity::Ellipse { .. } => links(e),
                _ => vec![],
            })
            .collect();
        let center = |circle: &EntityId| {
            entities
                .get(circle)
                .and_then(|e| e.points().first().copied())
        };
        for c in self.constraints.iter().filter(|c| !c.reference) {
            match &c.kind {
                K::Distance { a, b, .. } => ends.push((*a, *b)),
                K::PointOnCircle { point, circle } => {
                    ends.extend(center(circle).map(|c| (c, *point)));
                }
                K::Polygon { circle, sides } => {
                    let corners = sides.iter().filter_map(|s| entities.get(s));
                    if let Some(c) = center(circle) {
                        ends.extend(corners.flat_map(|e| e.points()).map(|p| (c, p)));
                    }
                }
                _ => {}
            }
        }
        ends.retain(|(a, b)| span(&sol.points, *a, *b).is_some_and(|d| d < NO_DIRECTION_MM));
        if ends.is_empty() {
            self.zero_spans.clear();
            return;
        }
        ends.sort();
        ends.dedup();
        let old = std::mem::take(&mut self.zero_spans);
        self.zero_spans = ends
            .into_iter()
            .filter_map(|(a, b)| {
                if span(&drawn, a, b)? < NO_DIRECTION_MM {
                    return old.iter().find(|z| z.joins(a, b)).copied();
                }
                let (p, q) = (drawn[&a], drawn[&b]);
                Some(ZeroSpan {
                    a,
                    b,
                    was: [q[0] - p[0], q[1] - p[1]],
                })
            })
            .collect();
    }

    /// 点の番号を付け替える(対応に無い番号はそのまま)。
    pub(crate) fn zero_spans_renumber(&mut self, m: &BTreeMap<EntityId, EntityId>) {
        for z in &mut self.zero_spans {
            for p in [&mut z.a, &mut z.b] {
                if let Some(n) = m.get(p) {
                    *p = *n;
                }
            }
        }
    }

    /// 保存されている位置で潰れたままの控え。
    pub(crate) fn closed_spans(&self) -> Vec<ZeroSpan> {
        if self.zero_spans.is_empty() {
            return vec![];
        }
        let drawn = self.drawn_points();
        self.zero_spans
            .iter()
            .filter(|z| span(&drawn, z.a, z.b).is_some_and(|d| d < NO_DIRECTION_MM))
            .filter(|z| z.was.iter().all(|v| v.is_finite()) && z.was != [0.0, 0.0])
            .copied()
            .collect()
    }

    /// 潰れた線 `closed` を、潰れる前の向きに開いた図。寸法の付いた線はその値まで、付いていない線
    /// (長方形の向かいの辺など)は潰れる前の長さまで開く。潰れた線の先につながる図形は、形を
    /// 保ったまま一緒に動かす。固定した点と写した点は動かさない。
    pub(crate) fn reopened(
        &self,
        closed: &[ZeroSpan],
        values: &HashMap<ConstraintId, f64>,
    ) -> Sketch {
        // 潰れた線を除いてつながる点の組(組の番号は代表の点)
        let mut root: BTreeMap<EntityId, EntityId> =
            self.drawn_points().into_keys().map(|p| (p, p)).collect();
        fn find(root: &BTreeMap<EntityId, EntityId>, mut p: EntityId) -> Option<EntityId> {
            while *root.get(&p)? != p {
                p = root[&p];
            }
            Some(p)
        }
        let mut join = |a: EntityId, b: EntityId| {
            if let (Some(a), Some(b)) = (find(&root, a), find(&root, b)) {
                root.insert(a, b);
            }
        };
        // 長さの寸法が今の長さと違う線は、形を保って動かす物に数えない(両端は別々に動く。全長の長穴の
        // 補助線の両端は、それぞれの円弧と一緒に動く)
        let drawn = self.drawn_points();
        let resized: BTreeSet<EntityId> = self
            .constraints
            .iter()
            .filter(|c| !c.reference)
            .filter_map(|c| match c.kind {
                K::Length { line, .. } => {
                    let (a, b) = self.entity(line)?.ends()?;
                    let gap = span(&drawn, a, b)? - values.get(&c.id)?;
                    (gap.abs() > NO_DIRECTION_MM).then_some(line)
                }
                _ => None,
            })
            .collect();
        for e in &self.entities {
            for (a, b) in links(e) {
                if resized.contains(&e.id()) {
                    continue;
                }
                if !closed.iter().any(|z| z.joins(a, b)) {
                    join(a, b);
                }
            }
        }
        for c in &self.constraints {
            if let K::Coincident { a, b } = c.kind
                && !c.reference
            {
                join(a, b);
            }
        }
        // 円弧の上の点(長穴の先など)は円弧と一緒に動かす。置いて行くと、円弧の反対側に付く。
        // 潰れた線の両端をつなぐ組は、その線を開けなくなるので除く
        for c in self.constraints.iter().filter(|c| !c.reference) {
            let K::PointOnCircle { point, circle } = c.kind else {
                continue;
            };
            let Some(Entity::Arc { center, .. }) = self.entity(circle) else {
                continue;
            };
            let (Some(p), Some(q)) = (find(&root, point), find(&root, *center)) else {
                continue;
            };
            let shut = |z: &ZeroSpan| {
                let ends = (find(&root, z.a), find(&root, z.b));
                ends == (Some(p), Some(q)) || ends == (Some(q), Some(p))
            };
            if !closed.iter().any(shut) {
                root.insert(p, q);
            }
        }

        let mut moved: BTreeMap<EntityId, [f64; 2]> = BTreeMap::new();
        let (mut held, _) = self.projected_parts();
        for c in &self.constraints {
            if let K::Fix { point } = c.kind {
                held.insert(point);
                held.extend(self.entity(point).map(Entity::points).unwrap_or_default());
            }
        }
        for p in held {
            if let Some(r) = find(&root, p) {
                moved.insert(r, [0.0, 0.0]);
            }
        }
        // 寸法で差の決まる線を先にたどる(長方形の幅の寸法と、寸法の無い向かいの辺)
        let mut edges: Vec<(bool, EntityId, EntityId, [f64; 2])> = closed
            .iter()
            .filter_map(|z| {
                let d = dimensioned(self, values, z);
                Some((
                    d.is_none(),
                    find(&root, z.a)?,
                    find(&root, z.b)?,
                    d.unwrap_or(z.was),
                ))
            })
            .collect();
        edges.sort_by_key(|e| e.0);
        loop {
            let next = edges
                .iter()
                .find(|(_, a, b, _)| moved.contains_key(a) != moved.contains_key(b))
                .or_else(|| edges.iter().find(|(_, a, _, _)| !moved.contains_key(a)));
            let Some(&(_, a, b, d)) = next else { break };
            match (moved.get(&a).copied(), moved.get(&b).copied()) {
                (Some(m), None) => moved.insert(b, [m[0] + d[0], m[1] + d[1]]),
                (None, Some(m)) => moved.insert(a, [m[0] - d[0], m[1] - d[1]]),
                _ => moved.insert(a, [0.0, 0.0]),
            };
        }

        let mut s = self.clone();
        for e in &mut s.entities {
            if let Entity::Point { id, x, y } = e
                && let Some(m) = find(&root, *id).and_then(|r| moved.get(&r))
            {
                *x += m[0];
                *y += m[1];
            }
        }
        s
    }

    /// 0 より大きい長さの寸法のうち、保存されている位置で測る 2 点が潰れていて、向きの控えも
    /// 無い物。寸法だけでは線をどちらへ開くか分からない。
    pub(crate) fn directionless(&self, values: &HashMap<ConstraintId, f64>) -> Vec<ConstraintId> {
        let mut drawn = None;
        self.constraints
            .iter()
            .filter(|c| !c.reference && values.get(&c.id).is_some_and(|v| *v >= NO_DIRECTION_MM))
            .filter(|c| {
                length_spans(self, c).into_iter().any(|(a, b, _)| {
                    let drawn = drawn.get_or_insert_with(|| self.drawn_points());
                    a != b
                        && span(drawn, a, b).is_some_and(|d| d < NO_DIRECTION_MM)
                        && !self.zero_spans.iter().any(|z| z.joins(a, b))
                })
            })
            .map(|c| c.id)
            .collect()
    }
}
