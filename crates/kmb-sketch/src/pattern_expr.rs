//! パターンの式。寸法と同じ名前の解決を通り、形は評価した数値から作る。

use crate::names::DimExpr;
use crate::{ConstraintId, EntityId, ID_LIMIT, PatternAxis, PatternDef, PatternId, Sketch};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// 式の値で足した(保存していない)写しの要素の番号の始まり。ここから [`ID_LIMIT`] までは、
/// 写しのパターン・番号・写しの中の並びだけから決める([`copy_id`])。次に配る番号の控えから
/// 数えると、ほかのパターンの数を変えたり線を足したりした時に、同じ番号が別の写しへ移り、
/// 領域を名前で選んだ押し出しが黙って別の円を使っていた。配る番号はこの手前で止まる
/// ([`Sketch::next_entity_id`] はこの範囲を数えない)。
pub const COPY_ID_BASE: u32 = ID_LIMIT / 2 + 1;

/// 写しの要素の番号(パターン `pattern` の写し `index` の `at` 番目の要素)。重なれば次を使う。
fn copy_id(pattern: PatternId, index: [i32; 2], at: usize) -> u32 {
    // splitmix64 で混ぜる(同じ入力なら、どのスケッチでも同じ番号)
    let mut x = (u64::from(pattern.0) << 32)
        ^ (u64::from(index[0] as u32) << 16)
        ^ u64::from(index[1] as u32).rotate_left(40)
        ^ (at as u64).rotate_left(56);
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let span = u64::from(ID_LIMIT - COPY_ID_BASE) + 1;
    COPY_ID_BASE + (x % span) as u32
}

/// 矩形の 1 方向の式。向きが線なら angle は持たない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectionExpressions {
    pub count: String,
    pub distance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<String>,
}

/// 保存する式。数値の定義は最後に編集した時の形として持つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternExpressions {
    Circular {
        count: String,
        angle: String,
    },
    Rectangular {
        directions: [DirectionExpressions; 2],
    },
}

impl PatternExpressions {
    /// 数値の定義を単位つきの式にする。
    pub fn from_def(def: &PatternDef) -> Self {
        match def {
            PatternDef::Circular(c) => Self::Circular {
                count: c.count.to_string(),
                angle: format!("{} deg", c.angle.to_degrees()),
            },
            PatternDef::Rectangular(r) => Self::Rectangular {
                directions: r.directions.map(|d| DirectionExpressions {
                    count: d.count.to_string(),
                    distance: format!("{} mm", d.distance),
                    angle: match d.axis {
                        PatternAxis::Angle(a) => Some(format!("{} deg", a.to_degrees())),
                        PatternAxis::Line(_) => None,
                    },
                }),
            },
        }
    }

    pub(crate) fn strings_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Circular { count, angle } => vec![count, angle],
            Self::Rectangular { directions } => directions
                .iter_mut()
                .flat_map(|d| {
                    let mut v = vec![&mut d.count, &mut d.distance];
                    v.extend(d.angle.as_mut());
                    v
                })
                .collect(),
        }
    }

    pub(crate) fn fields(&self) -> Vec<DimExpr<'_>> {
        let field = |label, expr, angle, count_max, signed| DimExpr {
            id: ConstraintId(0),
            name: None,
            label: Some(label),
            expr,
            angle,
            count_max,
            signed,
            positive: false,
        };
        match self {
            Self::Circular { count, angle } => vec![
                field("パターンの数", count.as_str(), false, Some(360), false),
                field("パターンの角度", angle.as_str(), true, None, true),
            ],
            Self::Rectangular { directions } => directions
                .iter()
                .flat_map(|d| {
                    let mut v = vec![
                        field("パターンの数", d.count.as_str(), false, Some(200), false),
                        field("パターンの距離", d.distance.as_str(), false, None, true),
                    ];
                    if let Some(a) = &d.angle {
                        v.push(field("パターンの向き", a.as_str(), true, None, true));
                    }
                    v
                })
                .collect(),
        }
    }
}

impl Sketch {
    /// 式だけの値には、保存する拘束と重ならない一時的な番号を振る。
    pub(crate) fn pattern_exprs(&self) -> Result<Vec<DimExpr<'_>>, String> {
        let mut next = self.constraints.iter().map(|c| c.id.0).max().unwrap_or(0);
        let mut out = Vec::new();
        for p in &self.patterns {
            if let Some(e) = &p.expressions {
                for mut f in e.fields() {
                    next = next
                        .checked_add(1)
                        .ok_or("パターンの式の番号が上限を超えました")?;
                    f.id = ConstraintId(next);
                    out.push(f);
                }
            }
        }
        Ok(out)
    }

    /// 評価した式で写しの数と配置を決める。残る写しの要素番号は保つ。
    /// 消える写しへの参照があれば、黙って落とさず理由を返す。
    pub fn evaluated_patterns(
        &self,
        values: &HashMap<ConstraintId, f64>,
    ) -> Result<Sketch, String> {
        let fields = self.pattern_exprs()?;
        let mut values = fields.iter().map(|f| {
            values
                .get(&f.id)
                .copied()
                .ok_or_else(|| format!("パターンの式 `{}` の値がありません", f.expr))
        });
        let mut s = self.clone();
        for at in 0..s.patterns.len() {
            let p = &s.patterns[at];
            let Some(exprs) = &p.expressions else {
                continue;
            };
            let mut def = p.def.clone();
            let mut take = || values.next().ok_or("パターンの式が不足しています")?;
            match (exprs, &mut def) {
                (PatternExpressions::Circular { .. }, PatternDef::Circular(c)) => {
                    c.count = take()? as usize;
                    c.angle = take()?;
                }
                (PatternExpressions::Rectangular { directions }, PatternDef::Rectangular(r)) => {
                    for (e, d) in directions.iter().zip(&mut r.directions) {
                        d.count = take()? as usize;
                        d.distance = take()?;
                        match (&e.angle, &mut d.axis) {
                            (Some(_), PatternAxis::Angle(a)) => *a = take()?,
                            (None, PatternAxis::Line(_)) => {}
                            _ => return Err("パターンの向きの式と向きの種類が合いません".into()),
                        }
                    }
                }
                _ => return Err("パターンの式と種類が合いません".into()),
            }
            let layout = s
                .layout(&def)
                .ok_or("この値ではパターンを作れません(角度・距離や参照を確かめてください)")?;
            let live: BTreeSet<_> = layout.iter().map(|(i, _)| *i).collect();
            let gone: BTreeSet<_> = s.patterns[at]
                .copies
                .iter()
                .filter(|c| !live.contains(&c.index))
                .flat_map(|c| c.entities.iter().copied())
                .collect();
            if s.constraints
                .iter()
                .any(|c| crate::edit::refs(&c.kind).iter().any(|e| gone.contains(e)))
                || s.entities.iter().any(|e| {
                    !gone.contains(&e.id()) && e.points().iter().any(|id| gone.contains(id))
                })
                || s.patterns
                    .iter()
                    .enumerate()
                    .any(|(i, p)| i != at && p.def.entities().iter().any(|e| gone.contains(e)))
            {
                return Err("減らす写しに寸法・図形・パターンが付いています。参照を外してから数を減らしてください".into());
            }
            s.entities.retain(|e| !gone.contains(&e.id()));
            s.centerlines.retain(|e| !gone.contains(e));
            let (kept, lost) = std::mem::take(&mut s.patterns[at].copies)
                .into_iter()
                .partition(|c| live.contains(&c.index));
            s.patterns[at].copies = kept;
            s.patterns[at].dropped.extend::<Vec<_>>(lost);
            let existing = s.patterns[at].copies.iter().map(|c| c.index).collect();
            let next = s.next_ids;
            let mut added = s
                .generate_missing(&def, &existing)
                .ok_or("パターンの元の図形が見つかりません")?;
            s.give_copy_ids(at, &mut added);
            s.next_ids = next;
            s.patterns[at].def = def;
            s.patterns[at].copies.extend(added);
            s.patterns[at].copies.sort_by_key(|c| c.index);
        }
        Ok(s)
    }

    /// 式の値で足した `at` 番目のパターンの写し `added` の要素を、消える前の番号か、無ければ [`copy_id`] の
    /// 番号に付け替える。
    fn give_copy_ids(&mut self, at: usize, added: &mut [crate::PatternCopy]) {
        let pattern = self.patterns[at].id;
        let fresh: BTreeSet<EntityId> = added
            .iter()
            .flat_map(|c| c.entities.iter().copied())
            .collect();
        let mut used: BTreeSet<u32> = self
            .entities
            .iter()
            .map(|e| e.id())
            .filter(|id| !fresh.contains(id))
            .map(|id| id.0)
            .collect();
        let mut m: BTreeMap<EntityId, EntityId> = BTreeMap::new();
        for c in added.iter_mut() {
            let dropped = &mut self.patterns[at].dropped;
            let was = dropped
                .iter()
                .position(|d| d.index == c.index)
                .map(|i| dropped.remove(i))
                .filter(|d| d.from == c.from && d.entities.iter().all(|e| !used.contains(&e.0)));
            for (at, e) in c.entities.iter_mut().enumerate() {
                let mut id = match &was {
                    Some(d) => d.entities[at].0,
                    None => copy_id(pattern, c.index, at),
                };
                while !used.insert(id) {
                    id = if id >= ID_LIMIT { COPY_ID_BASE } else { id + 1 };
                }
                m.insert(*e, EntityId(id));
                *e = EntityId(id);
            }
        }
        for e in &mut self.entities {
            if m.contains_key(&e.id()) {
                *e = e.with_points(m[&e.id()], &|p| m.get(&p).copied().unwrap_or(p));
            }
        }
    }
}
