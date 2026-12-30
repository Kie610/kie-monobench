//! 同じ半径の円が重なり合う時の、合わせた輪郭。
//!
//! 重なった円を別々の領域のまま押し出すと、道具の側面どうしが交わり、形状カーネルの切り取りが
//! 失敗するか、片方の穴が黙って消える。交点で切った円弧をつないで 1 つの領域にし、道具が自分自身と
//! 交わらないようにする。

use kmb_core::kernel::{P2, ProfileEdge, ProfileLoop, Region, Segment};
use std::f64::consts::TAU;

/// 円 1 つ。`name` は、その円から残った円弧の名前(押し出した壁の面の名前になる)。
pub struct Circle {
    pub name: String,
    pub center: P2,
}

/// 重なりとみなす、直径と中心の隔たりの差(mm)。差がこれより小さければ、触れているだけとみなす
const OVERLAP: f64 = 1e-8;
/// 触れているとみなす、中心の隔たりと直径の差(mm)。この範囲の円を 1 つの輪郭の組で押し出すと、形状
/// カーネルの切り取りが失敗するか、片方の穴が消える(離れた差 1e-5 mm では起き、1e-4 mm では起きない)
pub const TOUCH: f64 = 1e-4;
/// 円弧の端が同じ点とみなす隔たり(mm)
const SAME_END: f64 = 1e-6;
/// 残さない円弧の角度(ラジアン)。3 つの円が 1 点で交わる時に、丸めで残る物を除く。
const NO_ARC: f64 = 1e-9;

fn distance(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 半径 `radius` の円を合わせた領域。どの円とも重ならない円は、円のままの領域にする。
/// 輪郭をつなげなければ `None`。
///
/// 返すのは 1 回の切り取りで使う領域の組で、触れている領域は別の組に分ける。組の中の領域は円の並びの
/// 順で、重なる円も触れる円も無ければ、円ごとの領域がそのまま並ぶ 1 組になる。
pub fn joined(circles: &[Circle], radius: f64) -> Option<Vec<Vec<Region>>> {
    let hits = |a: &Circle, b: &Circle| distance(a.center, b.center) < 2.0 * radius - OVERLAP;
    let mut group: Vec<usize> = (0..circles.len()).collect();
    for i in 0..circles.len() {
        for j in 0..i {
            if hits(&circles[i], &circles[j]) && group[i] != group[j] {
                let (keep, gone) = (group[i].min(group[j]), group[i].max(group[j]));
                group
                    .iter_mut()
                    .filter(|g| **g == gone)
                    .for_each(|g| *g = keep);
            }
        }
    }
    // 組ごとの、領域と、そこに入れた円
    let mut out: Vec<(Vec<Region>, Vec<&Circle>)> = Vec::new();
    for g in 0..circles.len() {
        let members: Vec<&Circle> = (0..circles.len())
            .filter(|i| group[*i] == g)
            .map(|i| &circles[i])
            .collect();
        let region = match members.as_slice() {
            [] => continue,
            [c] => Region {
                outer: ProfileLoop {
                    edges: vec![edge(
                        &c.name,
                        Segment::Circle {
                            center: c.center,
                            radius,
                        },
                    )],
                },
                holes: vec![],
            },
            many => outline(many, radius)?,
        };
        let apart = |others: &[&Circle]| {
            others.iter().all(|o| {
                members
                    .iter()
                    .all(|c| distance(c.center, o.center) > 2.0 * radius + TOUCH)
            })
        };
        match out.iter_mut().find(|(_, others)| apart(others)) {
            Some((regions, others)) => {
                regions.push(region);
                others.extend(members);
            }
            None => out.push((vec![region], members)),
        }
    }
    Some(out.into_iter().map(|(regions, _)| regions).collect())
}

fn edge(name: &str, segment: Segment) -> ProfileEdge {
    ProfileEdge {
        curve: None,
        name: name.into(),
        segment,
        reversed: false,
    }
}

/// つながって重なる円の外周と、円に囲まれて残る所の輪郭。
fn outline(circles: &[&Circle], radius: f64) -> Option<Region> {
    let mut arcs: Vec<ProfileEdge> = circles
        .iter()
        .flat_map(|c| {
            free_arcs(c, circles, radius)
                .into_iter()
                .map(|(start, end)| {
                    edge(
                        &c.name,
                        Segment::Arc {
                            center: c.center,
                            radius,
                            start,
                            end,
                        },
                    )
                })
        })
        .collect();
    let mut loops = Vec::new();
    while !arcs.is_empty() {
        let mut edges = vec![arcs.remove(0)];
        loop {
            let (from, at) = (edges[0].from_point(), edges[edges.len() - 1].to_point());
            let near = |p: P2| distance(p, at);
            let next = (0..arcs.len())
                .min_by(|a, b| near(arcs[*a].from_point()).total_cmp(&near(arcs[*b].from_point())));
            match next {
                Some(i) if near(arcs[i].from_point()) < near(from) => edges.push(arcs.remove(i)),
                _ if near(from) < SAME_END => break,
                _ => return None,
            }
        }
        loops.push(ProfileLoop { edges });
    }
    // どの円弧も左回りなので、外周は左回り、円に囲まれて残る所の輪郭は右回りになる
    let (mut outer, holes): (Vec<_>, Vec<_>) =
        loops.into_iter().partition(|l| l.signed_area() > 0.0);
    (outer.len() == 1).then(|| Region {
        outer: outer.remove(0),
        holes,
    })
}

/// 円 `c` の周のうち、ほかの円の中に入らない範囲(始まりと終わりの角度。左回り)。
fn free_arcs(c: &Circle, circles: &[&Circle], radius: f64) -> Vec<(f64, f64)> {
    let mut covered: Vec<(f64, f64)> = circles
        .iter()
        .filter_map(|o| {
            let d = distance(c.center, o.center);
            // 自分自身は隔たりが 0
            (d > 0.0 && d < 2.0 * radius - OVERLAP).then(|| {
                let toward = (o.center[1] - c.center[1]).atan2(o.center[0] - c.center[0]);
                let half = (d / (2.0 * radius)).acos();
                ((toward - half).rem_euclid(TAU), 2.0 * half)
            })
        })
        .collect();
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(first) = covered.first().copied() else {
        return vec![(0.0, TAU)];
    };
    let mut out = Vec::new();
    let mut reach = first.0;
    for (start, sweep) in covered.into_iter().chain([(first.0 + TAU, 0.0)]) {
        if start > reach + NO_ARC {
            out.push((reach, start));
        }
        reach = reach.max(start + sweep);
    }
    // 一周をまたいで始めの角度に戻る範囲が、並びの先の円弧を隠す
    let over = reach - TAU;
    out.into_iter()
        .filter_map(|(a, b)| {
            let a = a.max(over);
            (b > a + NO_ARC).then_some((a, b))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circles(centers: &[P2]) -> Vec<Circle> {
        centers
            .iter()
            .enumerate()
            .map(|(i, c)| Circle {
                name: format!("p{i}"),
                center: *c,
            })
            .collect()
    }

    /// 半径 1 の円を合わせた面積(横の線ごとに、円の中の区間を合わせた長さを足す)。
    fn area(centers: &[P2]) -> f64 {
        const STEP: f64 = 1e-3;
        (-8000..8000)
            .map(|i| {
                let y = (f64::from(i) + 0.5) * STEP;
                let mut spans: Vec<(f64, f64)> = centers
                    .iter()
                    .filter(|c| (y - c[1]).abs() < 1.0)
                    .map(|c| {
                        let half = (1.0 - (y - c[1]).powi(2)).sqrt();
                        (c[0] - half, c[0] + half)
                    })
                    .collect();
                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut reach = f64::MIN;
                spans.into_iter().fold(0.0, |sum, (a, b)| {
                    let new = (b - a.max(reach)).max(0.0);
                    reach = reach.max(b);
                    sum + new
                }) * STEP
            })
            .sum()
    }

    /// 半径 1 の円弧でできた輪郭が囲む、向きの付いた面積(左回りが正)。
    fn enclosed(l: &ProfileLoop) -> f64 {
        l.edges
            .iter()
            .map(|e| {
                let Segment::Arc { start, end, .. } = e.segment else {
                    return TAU / 2.0;
                };
                let (a, b) = (e.from_point(), e.to_point());
                let sweep = end - start;
                (a[0] * b[1] - a[1] * b[0]) / 2.0 + (sweep - sweep.sin()) / 2.0
            })
            .sum()
    }

    fn check(centers: &[P2]) -> Vec<Vec<Region>> {
        let out = joined(&circles(centers), 1.0).unwrap_or_else(|| panic!("{centers:?}"));
        let got: f64 = out
            .iter()
            .flatten()
            .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
            .map(enclosed)
            .sum();
        let want = area(centers);
        assert!((got - want).abs() < 1e-3, "{centers:?}: {got} と {want}");
        out
    }

    #[test]
    fn circles_that_do_not_overlap_stay_as_they_are() {
        let out = check(&[[0.0, 0.0], [3.0, 0.0], [0.0, 2.5]]);
        assert_eq!(out.len(), 1);
        let names: Vec<&str> = out[0]
            .iter()
            .map(|r| r.outer.edges[0].name.as_str())
            .collect();
        assert_eq!(names, ["p0", "p1", "p2"]);
        assert!(
            out[0]
                .iter()
                .all(|r| matches!(r.outer.edges[0].segment, Segment::Circle { .. }))
        );
    }

    #[test]
    fn overlapping_circles_become_one_outline_of_arcs() {
        for d in [1e-3, 0.01, 0.5, 1.0, 1.9999] {
            for turn in [0.0, 0.7, 2.0, 3.0, 4.5] {
                let at = |s: f64| [d * s * f64::cos(turn), d * s * f64::sin(turn)];
                let two = check(&[at(0.0), at(1.0)]);
                assert_eq!((two.len(), two[0].len()), (1, 1));
                assert_eq!(two[0][0].outer.edges.len(), 2);
                let three = check(&[at(0.0), at(1.0), at(2.0)]);
                assert_eq!((three.len(), three[0].len()), (1, 1));
                assert_eq!(three[0][0].outer.edges.len(), 4);
            }
        }
        // 3 つの円が 1 点で交わる並び(間隔が半径と同じ 6 角形と、その中心)
        let mut ring: Vec<P2> = (0..6)
            .map(|i| {
                let a = f64::from(i) * TAU / 6.0;
                [a.cos(), a.sin()]
            })
            .collect();
        check(&ring);
        ring.push([0.0, 0.0]);
        check(&ring);
    }

    #[test]
    fn a_ring_of_circles_keeps_the_part_it_surrounds() {
        let ring: Vec<P2> = (0..8)
            .map(|i| {
                let a = f64::from(i) * TAU / 8.0;
                [2.2 * a.cos(), 2.2 * a.sin()]
            })
            .collect();
        let out = check(&ring);
        assert_eq!((out.len(), out[0].len()), (1, 1));
        assert_eq!(out[0][0].holes.len(), 1);
    }

    #[test]
    fn touching_circles_are_cut_in_separate_passes() {
        for d in [2.0 - 1e-9, 2.0, 2.0 + 1e-5] {
            let out = check(&[[0.0, 0.0], [d, 0.0], [2.0 * d, 0.0], [0.0, 5.0]]);
            let sizes: Vec<usize> = out.iter().map(Vec::len).collect();
            assert_eq!(sizes, [3, 1], "{d}");
        }
    }
}
