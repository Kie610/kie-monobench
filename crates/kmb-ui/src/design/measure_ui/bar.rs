//! 下の帯の「最小距離」: 3D のビューで 2 つ選んだ物の最短を、計測の窓と同じ道([`super::job`])で詰める。
//! 選んだ時に網で 1 度だけ測ってすぐ出し、裏で詰めた値を受け取ったら差し替える。

use super::job::Reading;
use super::*;
use crate::measure::Geo;
use kmb_core::{FeatureId, Ref};

/// 選んでいる 2 つと、その最短。
pub(crate) struct PickedPair {
    refs: [Ref; 2],
    generation: u64,
    /// 表示用の網で測った最短(mm)
    mesh: f64,
    /// 網の値が、詰めるまで網の精度に留まるか(曲面・曲線)
    rough: bool,
    reading: Reading,
}

impl PickedPair {
    pub(super) fn reading(&self) -> &Reading {
        &self.reading
    }

    pub(super) fn reading_mut(&mut self) -> &mut Reading {
        &mut self.reading
    }

    /// 帯に出す距離(mm)と、およその値か(詰める途中か、詰められない)。
    fn distance(&self) -> (f64, bool) {
        match self.reading.facts {
            Some(measure::Facts::Shortest(d, ..)) => (d, false),
            _ => (self.mesh, self.rough),
        }
    }
}

impl Workspace {
    /// 選んでいる 2 つの最短(mm)と、およその値か。測れなければ `None`。
    pub(crate) fn picked_distance(&mut self, a: &Ref, b: &Ref) -> Option<(f64, bool)> {
        let generation = self.cur.scene.generation();
        let same = |p: &PickedPair| p.generation == generation && [a, b] == p.refs.each_ref();
        if !self.cur.picked_pair.as_ref().is_some_and(same) {
            self.cur.picked_pair = self.measure_picked_pair(a, b);
            self.drop_unwanted_read();
        }
        self.cur.picked_pair.as_ref().map(PickedPair::distance)
    }

    /// 帯の最小距離を、裏で詰める途中か。
    pub(crate) fn picked_distance_is_waiting(&self) -> bool {
        self.win.background
            && self
                .cur
                .picked_pair
                .as_ref()
                .is_some_and(|p| p.reading.waiting())
    }

    /// 2 つを選んでいない: 帯のための読み取りをやめる。
    pub(crate) fn clear_picked_pair(&mut self) {
        if self.cur.picked_pair.take().is_some() {
            self.drop_unwanted_read();
        }
    }

    fn measure_picked_pair(&mut self, a: &Ref, b: &Ref) -> Option<PickedPair> {
        let (ga, gb) = (self.geo_of(a)?, self.geo_of(b)?);
        // ほかの文書の計算がカーネルを使っていて前の形の辺しか無い間は測らず、次の描画で測り直す
        if self.cur.edge_cache.0 != self.cur.scene.key()
            && [a, b].iter().any(|r| !matches!(r, Ref::Face { .. }))
        {
            return None;
        }
        let (mesh, ..) = measure::closest(&ga, &gb)?;
        let key = self
            .picked_target(a, &gb)
            .zip(self.picked_target(b, &ga))
            .and_then(|(a, b)| self.pair_key([a, b]));
        let mut reading = Reading {
            key,
            ..Default::default()
        };
        // 画面を出さない時は裏の計算を使わず、その場で聞く
        if !self.win.background
            && let Some(key) = &reading.key
        {
            reading.facts = key.read_now(self.cur.work.kernel().as_ref(), &self.cur.scene);
            reading.done = true;
        }
        Some(PickedPair {
            refs: [a.clone(), b.clone()],
            generation: self.cur.scene.generation(),
            mesh,
            rough: measure::by_mesh(&ga, &gb),
            reading,
        })
    }

    /// 選んだ物を、計測の窓と同じ指し方にする。同じ 2 つの面の境目に辺が幾つもあれば、相手 `other` に
    /// いちばん近い辺を指す。
    fn picked_target(&mut self, r: &Ref, other: &Geo) -> Option<Target> {
        match r {
            Ref::Vertex { feature, .. } => match self.geo_of(r)?.kind {
                measure::Kind::Point(at) => Some(Target::Vertex {
                    feature: *feature,
                    at,
                }),
                _ => None,
            },
            Ref::Face { feature, face } => Some(Target::Face(Pick {
                feature: *feature,
                face: face.clone(),
            })),
            Ref::Edge { feature, faces } => {
                let line = self
                    .edge_lines(*feature, faces)
                    .into_iter()
                    .filter_map(|l| {
                        let d = measure::closest(&line_geo(&l), other)?.0;
                        Some((d, l))
                    })
                    .min_by(|x, y| x.0.total_cmp(&y.0))?
                    .1;
                Some(Target::Edge {
                    feature: *feature,
                    edge: self.mesh_edge_near(*feature, &line)?,
                })
            }
            Ref::Body(_) => None,
        }
    }

    /// 辺 `line`(折れ線)の真ん中を通る、網の稜線の番号。網の許容差より離れた稜線は指さない。
    fn mesh_edge_near(&self, feature: FeatureId, line: &[[f64; 3]]) -> Option<usize> {
        let last = line.len().checked_sub(1)?;
        let mid = if last > 1 {
            line[line.len() / 2]
        } else {
            std::array::from_fn(|i| (line[0][i] + line[last][i]) / 2.0)
        };
        let near = |geo: &Geo| {
            let point = Geo {
                kind: measure::Kind::Point(mid),
                points: vec![mid],
                segs: vec![],
                tris: vec![],
            };
            Some(measure::closest(&point, geo)?.0)
        };
        let body = self
            .cur
            .scene
            .bodies
            .iter()
            .find(|b| b.feature == feature)?;
        body.mesh
            .edges
            .iter()
            .enumerate()
            .filter_map(|(edge, l)| {
                let line: Vec<_> = l.iter().map(|p| p.map(f64::from)).collect();
                Some((near(&line_geo(&line))?, edge))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .filter(|(d, _)| *d <= 2.0 * measure::MESH_TOLERANCE)
            .map(|(_, edge)| edge)
    }
}

/// 折れ線を、近い所を探すための形にする。
fn line_geo(line: &[[f64; 3]]) -> Geo {
    Geo {
        kind: measure::Kind::Curve { length: 0.0 },
        points: vec![],
        segs: line.windows(2).map(|w| [w[0], w[1]]).collect(),
        tris: vec![],
    }
}
