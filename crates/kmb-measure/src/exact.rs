//! 2 つ選んだ物の最短の距離を、形そのもの(カーネルのいちばん近い点の口)で詰める。
//!
//! 表示用の網は曲面・曲線を細かい三角と線分で置き換えるので、網どうしの最短は表示の許容差の分だけ
//! ずれる。網で見つけた近い所から始め、相手の形の上のいちばん近い点を交互に求める(片方の点から
//! 相手のいちばん近い点、そこからこちらのいちばん近い点…)。距離は 1 回ごとに縮むか変わらないので、
//! 網の近い所の谷の底(本当の最短)に寄っていく。曲がり方の近い面どうしは寄り方が遅いので、
//! 同じ向きに進み続ける時は進む先を見越して飛び、距離が縮む時だけ使う。

use super::*;
use kmb_core::{KernelError, ShapePart};

/// 形のままの値を聞く先(カーネルと、表示しているボディの形)。
#[derive(Clone, Copy)]
pub struct Exact<'a> {
    pub kernel: &'a dyn Kernel,
    pub bodies: &'a [(FeatureId, ShapeHandle)],
}

/// 選んだ物の、点を寄せる先。
enum Side {
    /// 頂点・円の中心(動かない)
    Fixed(P),
    Part(ShapeHandle, ShapePart),
}

/// 交互に求める回数の上限(1 回にカーネルへ 2 回聞く)。
const ROUNDS: usize = 200;

impl Exact<'_> {
    fn shape(&self, feature: FeatureId) -> Option<ShapeHandle> {
        self.bodies
            .iter()
            .find(|(f, _)| *f == feature)
            .map(|(_, h)| *h)
    }

    fn side(&self, scene: &(impl Meshes + ?Sized), t: &Target, g: &Geo) -> Option<Side> {
        match t {
            Target::Vertex { at, .. } => Some(Side::Fixed(*at)),
            Target::Center { .. } => match g.kind {
                Kind::Point(p) => Some(Side::Fixed(p)),
                _ => None,
            },
            Target::Edge { feature, edge } => Some(Side::Part(
                self.shape(*feature)?,
                ShapePart::Edge {
                    at: edge_point(scene, *feature, *edge)?,
                },
            )),
            Target::Face(p) => Some(Side::Part(
                self.shape(p.feature)?,
                ShapePart::Face {
                    name: p.face.clone(),
                },
            )),
        }
    }

    fn project(&self, s: &Side, p: P) -> Result<P, KernelError> {
        match s {
            Side::Fixed(q) => Ok(*q),
            Side::Part(h, part) => Ok(self.kernel.closest_point(*h, part, p)?.point),
        }
    }
}

/// 網で求めた最短 `start`(距離・a の点・b の点)を、形そのもので詰めた最短。カーネルが答えない時
/// (対応していない・形が見つからない)と、詰めた値が網の値から表示の許容差より大きく離れる時
/// (辺の指し違いなど)は `None`(呼ぶ側は網の値を使う)。2 つとも動かない点なら詰めない。
/// 求める回ごとに `cancelled` を調べ、やめるなら `None`。
pub fn refine(
    exact: &Exact<'_>,
    scene: &(impl Meshes + ?Sized),
    picks: [&Target; 2],
    geos: [&Geo; 2],
    start: (f64, P, P),
    cancelled: &dyn Fn() -> bool,
) -> Option<(f64, P, P)> {
    let a = exact.side(scene, picks[0], geos[0])?;
    let b = exact.side(scene, picks[1], geos[1])?;
    if matches!((&a, &b), (Side::Fixed(_), Side::Fixed(_))) {
        return None;
    }
    let found = descend(exact, &a, &b, start.1, cancelled).ok()??;
    (found.0 <= start.0 + 2.0 * MESH_TOLERANCE + 1e-6
        && found.0 >= start.0 - 2.0 * MESH_TOLERANCE - 1e-6)
        .then_some(found)
}

/// やめるよう頼まれたら `None`。
fn descend(
    exact: &Exact<'_>,
    a: &Side,
    b: &Side,
    from: P,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(f64, P, P)>, KernelError> {
    // a の上の点 p から b のいちばん近い点 q、q から a のいちばん近い点を 1 回とする
    let round = |p: P| -> Result<(P, P, f64), KernelError> {
        let q = exact.project(b, p)?;
        let p = exact.project(a, q)?;
        Ok((p, q, dist(p, q)))
    };
    let p0 = exact.project(a, from)?;
    let (mut p, mut q, mut d) = round(p0)?;
    let mut last_step: Option<P> = None;
    for i in 0..ROUNDS {
        if cancelled() {
            return Ok(None);
        }
        let (mut p1, mut q1, mut d1) = round(p)?;
        let step = sub(p1, p);
        let moved = len(step);
        // 同じ向きに、決まった割合で縮みながら進んでいれば、行き着く先を見越して飛ぶ
        if let Some(prev) = last_step
            && i % 3 == 2
        {
            let lp = len(prev);
            let r = moved / lp;
            if lp > 0.0 && r > 0.0 && r < 0.995 && dot(step, prev) > 0.9 * moved * lp {
                let guess = add(p1, scale(step, r / (1.0 - r)));
                if let Ok(pg) = exact.project(a, guess)
                    && let Ok((pg, qg, dg)) = round(pg)
                    && dg < d1
                {
                    (p1, q1, d1) = (pg, qg, dg);
                }
            }
        }
        let done = moved <= 1e-10 * (1.0 + len(p)) && d - d1 <= 1e-12 * (1.0 + d);
        last_step = Some(sub(p1, p));
        (p, q, d) = (p1, q1, d1);
        if done {
            break;
        }
    }
    Ok(Some((d, p, q)))
}
