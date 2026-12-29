//! まとめて回した形のうち、対象に届いていない塊を数える。

use kmb_cad::reach::{lumps_unreached, missed_lumps, point_changes, region_lumps};
use kmb_cad::{Operation, Recipe, apply_recipe, regions, tag};
use kmb_core::kernel::{self as k, P2, P3};
use kmb_core::{EvalCtx, Mesh, ShapeHandle, WarningMessage};

/// 回した形が幾つもの塊に分かれる時、対象 `before` に届いていない塊があれば、その数の注意。塊は輪郭の
/// 領域ごと(平らな面を回した時は面の縁の領域ごと)に数える。`detached` は、結合した後に離れた塊が
/// 残ったか。全部が離れて残った時は、離れた塊の注意だけで足りるので重ねない。塊ごとの形を作れない
/// 時は、確かめられないので注意を出さない(回転は誤りにしない)。
pub(super) fn some_unreached(
    ctx: &EvalCtx<'_>,
    recipe: &Recipe,
    before: ShapeHandle,
    detached: bool,
) -> Option<WarningMessage> {
    let op = recipe.operation();
    let lumps = region_lumps(recipe);
    let tag = tag(ctx);
    let missed = missed_lumps(
        ctx.kernel(),
        op,
        before,
        lumps.len(),
        detached,
        |i, mesh| surely_changes(&lumps[i], op, mesh),
        |i| apply_recipe(ctx, &lumps[i], None, &tag).ok(),
    )?;
    (0 < missed && missed < lumps.len()).then(|| {
        lumps_unreached(
            "feature-revolve-some-unreached-warning",
            "回した",
            lumps.len(),
            missed,
        )
    })
}

/// 切り取り・結合で対象の形が変わると、ブーリアンをせずに言い切れるか。領域の中の点を軸のまわりに
/// 並べて見る([`point_changes`])。
fn surely_changes(lump: &Recipe, op: Operation, target: &Mesh) -> bool {
    let Recipe::Revolve {
        profile,
        origin,
        dir,
        angle,
        ..
    } = lump
    else {
        return false;
    };
    let points = radial_points(profile, *dir);
    const ANGLES: usize = 6;
    (0..ANGLES).any(|i| {
        let turn = k::rotation(*origin, *dir, angle * (i as f64 + 0.5) / ANGLES as f64);
        points
            .iter()
            .any(|p| point_changes(op, target, k::transform_point(&turn, *p)))
    })
}

/// 輪郭の領域の中の点を通り、軸 `dir` に垂直な線の上に並べた、領域の中の点。溝の輪郭は軸の外へ
/// はみ出して描くことが多く、真ん中の 1 点だけでは対象の外になるので、軸に近い側と遠い側も見る。
fn radial_points(profile: &k::Profile, dir: P3) -> Vec<P3> {
    let plane = &profile.plane;
    let Some(region) = profile.regions.first() else {
        return vec![];
    };
    let Some(q) = regions::inner_point(region) else {
        return vec![];
    };
    // 平面の座標で、軸に垂直な向き
    let (dx, dy) = (k::dot(dir, plane.x_axis), k::dot(dir, plane.y_axis));
    let len = dx.hypot(dy);
    if len < 1e-12 {
        return vec![plane.to_world(q)];
    }
    let r = [-dy / len, dx / len];
    // 縁との交点のうち、点 q の両側でいちばん近い物までが領域の中
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for rim in std::iter::once(&region.outer).chain(&region.holes) {
        let rim = rim.polyline();
        for (i, a) in rim.iter().enumerate() {
            if let Some(t) = crossing(q, r, *a, rim[(i + 1) % rim.len()]) {
                if t < 0.0 {
                    lo = lo.max(t);
                } else {
                    hi = hi.min(t);
                }
            }
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return vec![plane.to_world(q)];
    }
    const POINTS: usize = 5;
    (0..POINTS)
        .map(|i| {
            let t = lo + (hi - lo) * (i as f64 + 0.5) / POINTS as f64;
            plane.to_world([q[0] + r[0] * t, q[1] + r[1] * t])
        })
        .collect()
}

/// 点 `q` を通る向き `r`(長さ 1)の線が、線分 `a`〜`b` と交わる所の、`q` からの符号つきの長さ。
fn crossing(q: P2, r: P2, a: P2, b: P2) -> Option<f64> {
    // 線からの離れ(符号つき)と、線に沿った長さ
    let off = |p: P2| r[0] * (p[1] - q[1]) - r[1] * (p[0] - q[0]);
    let along = |p: P2| r[0] * (p[0] - q[0]) + r[1] * (p[1] - q[1]);
    let (oa, ob) = (off(a), off(b));
    if (oa > 0.0) == (ob > 0.0) {
        return None;
    }
    let t = oa / (oa - ob);
    Some(along(a) + (along(b) - along(a)) * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use k::{Plane, Profile, ProfileEdge, ProfileLoop, Region, Segment};

    fn rim(points: &[P2]) -> ProfileLoop {
        ProfileLoop {
            edges: (0..points.len())
                .map(|i| ProfileEdge {
                    curve: None,
                    name: format!("edge{i}"),
                    reversed: false,
                    segment: Segment::Line {
                        a: points[i],
                        b: points[(i + 1) % points.len()],
                    },
                })
                .collect(),
        }
    }

    /// 確かめること: 点は軸に垂直に並び、軸に近い側と遠い側の両方に入り、穴の中には入らない。
    #[test]
    fn points_line_up_across_the_axis_inside_the_region() {
        let square = |a: f64, b: f64| rim(&[[0., a], [10., a], [10., b], [0., b]]);
        let points = |holes: Vec<ProfileLoop>| {
            let profile = Profile {
                plane: Plane::XY,
                regions: vec![Region {
                    outer: square(9.0, 12.0),
                    holes,
                }],
            };
            radial_points(&profile, [2.0, 0.0, 0.0])
        };
        let ys: Vec<f64> = points(vec![]).iter().map(|p| p[1]).collect();
        assert_eq!(ys.len(), 5);
        let (lo, hi) = (
            ys.iter().copied().fold(f64::INFINITY, f64::min),
            ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        );
        assert!(
            (lo - 9.3).abs() < 1e-9 && (hi - 11.7).abs() < 1e-9,
            "{ys:?}"
        );
        let hole = rim(&[[2., 10.], [8., 10.], [8., 11.], [2., 11.]]);
        let ring = points(vec![hole]);
        assert!(!ring.is_empty());
        assert!(ring.iter().all(|p| {
            !(p[0] > 2.0 && p[0] < 8.0 && p[1] > 10.0 && p[1] < 11.0)
                && (9.0..=12.0).contains(&p[1])
        }));
    }
}
