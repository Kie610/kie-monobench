//! 角の点で線を切り離す([`Sketch::break_corner`])と、角の点を消しても線を残す削除
//! ([`Sketch::delete`])。続けて描いた線は角の点を 1 つ共有するので、その点を分けない限り
//! 2 本の端を別々に動かせない。

use crate::edit::uses;
use crate::model::{ConstraintKind as K, EntityId, Sketch};
use std::collections::BTreeSet;

impl Sketch {
    /// 点 `p` を使う曲線。どれも `p` を端としてだけ使う(中心・制御点・軸の端に使わない)時だけ返す。
    fn end_users(&self, p: EntityId) -> Option<Vec<EntityId>> {
        let mut out = vec![];
        for e in &self.entities {
            if !e.is_curve() || !uses(e).contains(&p) {
                continue;
            }
            let (a, b) = e.ends()?;
            // 端のほかの所にも使っていれば、分けると形が変わる
            let other =
                uses(e).iter().filter(|q| **q == p).count() > (a == p) as usize + (b == p) as usize;
            if other || (a != p && b != p) {
                return None;
            }
            out.push(e.id());
        }
        Some(out)
    }

    /// 曲線 `curve` の端の点 `p` を、同じ位置の新しい点に替える。新しい点を返す。
    fn fresh_end(&mut self, curve: EntityId, p: EntityId) -> Option<EntityId> {
        let at = self.pos(p)?;
        let n = self.add_point(at[0], at[1]);
        for e in &mut self.entities {
            if e.id() == curve {
                *e = e.with_points(curve, &|q| if q == p { n } else { q });
            }
        }
        Some(n)
    }

    /// 角の点 `point` で線を切り離す(破断の道具で角の点を押した時)。`point` を端として共有する
    /// 曲線は、はじめの 1 本だけが `point` を持ち続け、ほかは同じ位置の新しい点を端にする。
    /// 一致の拘束で `point` に重ねた別の曲線の端は、その拘束を外して切り離す。`point` に付いた
    /// 拘束(固定・寸法など)ははじめの 1 本の端に残る。切り離した端の点(新しい点と、一致を外した
    /// 点)を返す。角でない点(端が 1 本だけ、単独の点、中心などに使う点)は何もせず空を返す。
    pub fn break_corner(&mut self, point: EntityId) -> Vec<EntityId> {
        let Some(users) = self.end_users(point) else {
            return vec![];
        };
        let is_end = |s: &Sketch, q: EntityId| {
            s.entities
                .iter()
                .any(|e| e.ends().is_some_and(|(a, b)| a == q || b == q))
        };
        let joints: Vec<(crate::model::ConstraintId, EntityId)> = self
            .constraints
            .iter()
            .filter_map(|c| match c.kind {
                K::Coincident { a, b } if a == point && is_end(self, b) => Some((c.id, b)),
                K::Coincident { a, b } if b == point && is_end(self, a) => Some((c.id, a)),
                _ => None,
            })
            .collect();
        if users.len() + joints.len() < 2 {
            return vec![];
        }
        let mut out: Vec<EntityId> = users[1..]
            .iter()
            .filter_map(|c| self.fresh_end(*c, point))
            .collect();
        let gone: BTreeSet<_> = joints.iter().map(|j| j.0).collect();
        self.constraints.retain(|c| !gone.contains(&c.id));
        out.extend(joints.iter().map(|j| j.1));
        out
    }

    /// 選んだ要素を消す(画面の削除と切り取り)。角の点(2 本以上の曲線が端として共有する点)を
    /// 消す時は、選んでいない曲線を巻き込まず、その端を同じ位置の新しい点にしてから点を消す
    /// (線は残り、端が別々になる。点に付いた拘束は点と一緒に外れる)。端が 1 本だけの点は、
    /// 点を使う曲線ごと消える([`Sketch::remove_entities`])。
    pub fn delete(&mut self, ids: &[EntityId]) {
        let chosen: BTreeSet<EntityId> = ids.iter().copied().collect();
        for &p in ids {
            let Some(users) = self.end_users(p) else {
                continue;
            };
            if users.len() < 2 {
                continue;
            }
            for c in users.into_iter().filter(|c| !chosen.contains(c)) {
                self.fresh_end(c, p);
            }
        }
        self.remove_entities(ids);
    }
}

#[cfg(test)]
#[path = "corner_tests.rs"]
mod tests;
