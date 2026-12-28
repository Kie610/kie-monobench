//! 確かめること: 投影した縁が大きく動いても、それに付けた縦線が反対側へ回らない。長さの決まった線は
//! 縁の同じ側に同じ長さで付いて行き、付いて行けない時は裏返さずに理由を出して止まる。

use super::*;
use ConstraintKind as K;
use kmb_core::FeatureId;

/// 縦線と 2 つの端点から作る、長さの決め方(付けないなら `None`)。
type Size = fn(EntityId, EntityId, EntityId) -> Option<K>;

fn edge(p: [f64; 2], q: [f64; 2]) -> RefItem {
    RefItem {
        source: ProjectionSource::Edge {
            feature: FeatureId(7),
            faces: ["top".into(), "s0".into()],
        },
        shape: RefShape::Line(p, q),
    }
}

/// 縦線の足の付け方。
#[derive(Clone, Copy, Debug)]
enum Foot {
    /// 縁の端の点を分け合う
    End,
    /// 縁の途中に乗せる
    OnEdge,
    /// 縁の中点
    Middle,
}

const FEET: [Foot; 3] = [Foot::End, Foot::OnEdge, Foot::Middle];

/// (0, 10)-(30, 10) の縁を写し、縁から `up`(1 か -1)の向きへ 20 mm の縦線を付けたスケッチ。
struct Stem {
    s: Sketch,
    foot: EntityId,
    tip: EntityId,
}

fn stem(at: Foot, up: f64, size: Size) -> Stem {
    let mut s = Sketch::default();
    let base = s.add_projection_as(&edge([0.0, 10.0], [30.0, 10.0]), false);
    let x = match at {
        Foot::End => 0.0,
        Foot::OnEdge => 10.0,
        Foot::Middle => 15.0,
    };
    let foot = match at {
        Foot::End => s.entity(base).unwrap().ends().unwrap().0,
        _ => s.add_point(x, 10.0),
    };
    let tip = s.add_point(x, 10.0 + 20.0 * up);
    let line = s.add_line(foot, tip);
    match at {
        Foot::End => {}
        Foot::OnEdge => {
            s.add_constraint(K::PointOnLine {
                point: foot,
                line: base,
            });
        }
        Foot::Middle => {
            s.add_constraint(K::Midpoint {
                point: foot,
                line: base,
            });
        }
    }
    s.add_constraint(K::Vertical { line });
    if let Some(k) = size(line, foot, tip) {
        s.add_constraint(k);
    }
    Stem { s, foot, tip }
}

impl Stem {
    /// 縁を `p`-`q` へ動かして解き、縦線の足から先への向きを返す。付いて行けなければ理由。
    fn follow(&self, p: [f64; 2], q: [f64; 2]) -> Result<[f64; 2], String> {
        let mut s = self.s.clone();
        let values = dimension_values(&s, &|_| None).unwrap();
        refresh_projections_with_values(&mut s, &[edge(p, q)], &values)?;
        let sol = solve(&s, &values).unwrap();
        assert!(sol.max_residual < 1e-6, "{}", sol.max_residual);
        let (f, t) = (sol.points[&self.foot], sol.points[&self.tip]);
        Ok([t[0] - f[0], t[1] - f[1]])
    }
}

#[test]
fn a_dimensioned_line_stays_on_its_side_of_a_projected_edge_that_moves_far() {
    let sizes: [Size; 3] = [
        |line, _, _| {
            Some(K::Length {
                line,
                value: "20 mm".into(),
            })
        },
        |_, a, b| {
            Some(K::Distance {
                a,
                b,
                value: "20 mm".into(),
            })
        },
        |_, a, b| {
            Some(K::VerticalDistance {
                a,
                b,
                value: "20 mm".into(),
            })
        },
    ];
    // 上へ・縦線の先を越えて・遠くへ・下へ・横へ・斜めへ・回して・短く
    let moves = [
        ([0.0, 20.0], [30.0, 20.0]),
        ([0.0, 50.0], [30.0, 50.0]),
        ([0.0, 1010.0], [30.0, 1010.0]),
        ([0.0, -90.0], [30.0, -90.0]),
        ([200.0, 10.0], [230.0, 10.0]),
        ([-200.0, 110.0], [-170.0, 110.0]),
        ([0.0, 10.0], [15.0, 36.0]),
        ([100.0, 110.0], [74.0, 125.0]),
        ([10.0, 50.0], [12.0, 50.0]),
    ];
    for at in FEET {
        for up in [1.0, -1.0] {
            for (k, size) in sizes.into_iter().enumerate() {
                let stem = stem(at, up, size);
                for (p, q) in moves {
                    let what = format!("{at:?} 向き {up} 寸法 {k} 縁 {p:?}-{q:?}");
                    let d = stem.follow(p, q).unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert!(
                        d[0].abs() < 1e-6 && (d[1] - 20.0 * up).abs() < 1e-6,
                        "{what}: {d:?}"
                    );
                }
            }
        }
    }
}

/// 長さを決めていない線は、縁が線の先を越えなければ縁との間を伸び縮みし、越える時は裏返さずに
/// 止まる。解く途中で線の長さがちょうど 0 になる動き(先までの 2 倍)でも同じ。
#[test]
fn a_line_without_a_length_is_never_turned_over_by_the_projected_edge() {
    let sizes: [Size; 2] = [|_, _, _| None, |_, _, tip| Some(K::Fix { point: tip })];
    for at in FEET {
        for up in [1.0, -1.0] {
            for (k, size) in sizes.into_iter().enumerate() {
                let stem = stem(at, up, size);
                let to = |by: f64| {
                    let y = 10.0 + up * by;
                    stem.follow([0.0, y], [30.0, y])
                };
                let what = |by: f64| format!("{at:?} 向き {up} 先 {k} 動き {by}");
                for by in [-100.0, 5.0, 19.0] {
                    let d = to(by).unwrap_or_else(|e| panic!("{}: {e}", what(by)));
                    assert!(
                        d[0].abs() < 1e-6 && (d[1] - up * (20.0 - by)).abs() < 1e-6,
                        "{}: {d:?}",
                        what(by)
                    );
                }
                for by in [25.0, 30.0, 40.0, 80.0, 1000.0] {
                    match to(by) {
                        Ok(d) => panic!("{}: 裏返った {d:?}", what(by)),
                        Err(e) => assert!(e.contains("付いて行けません"), "{}: {e}", what(by)),
                    }
                }
            }
        }
    }
}
