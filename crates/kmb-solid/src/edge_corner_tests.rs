//! 込み入った角のフィレットと面取りが、黙って違う形を返さないこと: 端がつながる内側の辺・凹と凸の辺が
//! 出会う角・球の縁・丸めるとほぼ 0 幅になる面・4 本の辺が集まる角。できた形は、体積の変わる量(寸法から
//! 求めた値)と面の数で確かめ、作れない形は、原因の辺か作れる大きさの分かる理由で止まることを確かめる。

use super::edge_hard_tests::{block, cylinder};
use super::shell_wall_tests::{insert, prism};
use super::tests::{TestKernel, registry};
use super::*;
use kmb_core::kernel::EdgeInfo;
use kmb_core::{Document, FeatureId, FeatureStatus, ShapeHandle, Value};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::f64::consts::PI;

pub(super) type On = Option<(FeatureId, Operation)>;

/// 1 つの立体の、選んだ辺へフィレットと面取りを付ける。
pub(super) struct Part {
    pub(super) k: TestKernel,
    doc: Document,
    pub(super) id: FeatureId,
    pub(super) volume: f64,
    faces: usize,
    /// 最後に作れた形
    last: Option<ShapeHandle>,
    /// 最後に作れた形の注意
    pub(super) notes: Vec<String>,
}

impl Part {
    pub(super) fn new(build: impl Fn(&mut DocBuilder) -> FeatureId) -> Part {
        let k = TestKernel::new();
        let mut b = DocBuilder::new();
        let id = build(&mut b);
        let mut doc = b.finish("込み入った角");
        let h = shape(&mut doc, id, &k).unwrap();
        let (volume, faces) = (k.mass(h).unwrap().volume, k.faces(h).unwrap().len());
        Part {
            k,
            doc,
            id,
            volume,
            faces,
            last: None,
            notes: Vec::new(),
        }
    }

    /// `pick` で選んだ `n` 本の辺を、大きさ `r` で丸める(`round`)か面取りした時の、体積の変わった量と
    /// 増えた面の数(減れば 0)。作れなければ理由。
    pub(super) fn run(
        &mut self,
        round: bool,
        r: f64,
        n: usize,
        pick: impl Fn(&EdgeInfo) -> bool,
    ) -> Result<(f64, usize), String> {
        let (kind, key) = if round {
            (FILLET, "radius")
        } else {
            (CHAMFER, "distance")
        };
        self.run_as(kind, &json!({key: format!("{r} mm")}), json!({}), n, pick)
    }

    /// [`Part::run`] の、機能 `kind` の行の欄 `row` と機能の欄 `data` を決めて付ける形。
    pub(super) fn run_as(
        &mut self,
        kind: &str,
        row: &serde_json::Value,
        mut data: serde_json::Value,
        n: usize,
        pick: impl Fn(&EdgeInfo) -> bool,
    ) -> Result<(f64, usize), String> {
        let edges = self.refs(n, pick);
        let mut row = row.clone();
        row["edges"] = json!(edges);
        data["target"] = json!(self.id.0);
        data["rows"] = json!([row]);
        data["chain"] = json!(false);
        data["method"] = json!("blend");
        let f = insert(&mut self.doc, kind, data);
        let report = self.doc.recompute(&registry(), &*self.k);
        if let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(f) {
            self.notes = kmb_core::warnings_of(outputs).to_vec();
        }
        let made = shape(&mut self.doc, f, &self.k);
        // 次の大きさは、丸める前の立体に付ける
        assert!(self.doc.undo());
        let h = made?;
        self.last = Some(h);
        Ok((
            self.k.mass(h).unwrap().volume - self.volume,
            self.k.faces(h).unwrap().len().saturating_sub(self.faces),
        ))
    }

    /// `pick` で選んだ `n` 本の辺の仕上げを付けたまま残し、次からはその形の辺を選ぶ。
    pub(super) fn keep(
        mut self,
        round: bool,
        r: f64,
        n: usize,
        pick: impl Fn(&EdgeInfo) -> bool,
    ) -> Part {
        let (kind, key) = if round {
            (FILLET, "radius")
        } else {
            (CHAMFER, "distance")
        };
        let edges = self.refs(n, pick);
        self.id = insert(
            &mut self.doc,
            kind,
            json!({
                "target": self.id.0,
                "rows": [{"edges": edges, key: format!("{r} mm")}],
                "chain": false,
                "method": "blend",
            }),
        );
        let h = shape(&mut self.doc, self.id, &self.k).unwrap();
        self.volume = self.k.mass(h).unwrap().volume;
        self.faces = self.k.faces(h).unwrap().len();
        self
    }

    /// `pick` で選んだ `n` 本の辺の参照。
    fn refs(&mut self, n: usize, pick: impl Fn(&EdgeInfo) -> bool) -> Vec<serde_json::Value> {
        let h = shape(&mut self.doc, self.id, &self.k).unwrap();
        let mut all = self.k.edges(h).unwrap();
        all.extend(self.k.arc_edges(h).unwrap());
        all.extend(self.k.curve_edges(h).unwrap());
        let edges: Vec<_> = all
            .iter()
            .filter(|e| pick(e))
            .map(|e| json!({"kind": "edge", "feature": self.id.0, "faces": e.faces}))
            .collect();
        assert_eq!(edges.len(), n, "選んだ辺の数");
        edges
    }

    /// 最後に作れた形の、まっすぐでも円でもない縁の点の並び。
    pub(super) fn curves(&self) -> Vec<Vec<[f64; 3]>> {
        let edges = self.k.curve_edges(self.last.expect("作れた形")).unwrap();
        edges.iter().map(|e| e.polyline(64)).collect()
    }

    /// できた形の体積の変わる量が `want` から `tol` 以内で、面が `more` 枚増えること。
    #[allow(clippy::too_many_arguments)]
    fn good(
        &mut self,
        name: &str,
        round: bool,
        r: f64,
        (n, more): (usize, usize),
        (want, tol): (f64, f64),
        pick: impl Fn(&EdgeInfo) -> bool,
    ) {
        let name = format!("{name} {} {r}", if round { "半径" } else { "距離" });
        let (v, faces) = self
            .run(round, r, n, pick)
            .unwrap_or_else(|m| panic!("{name}: {m}"));
        assert!(
            (v - want).abs() < tol,
            "{name}: 体積の変わり {v} vs {want} ± {tol}"
        );
        assert_eq!(faces, more, "{name}: 増えた面の数");
    }
}

pub(super) fn shape(
    doc: &mut Document,
    id: FeatureId,
    k: &TestKernel,
) -> Result<ShapeHandle, String> {
    match doc.recompute(&registry(), &**k).feature(id).unwrap() {
        FeatureStatus::Ok { outputs, .. } => match outputs["body"] {
            Value::Shape(h) => Ok(h),
            ref v => panic!("{v:?}"),
        },
        FeatureStatus::Error { message } => Err(message.clone()),
        s => panic!("{s:?}"),
    }
}

/// 平面 `plane` の多角形 `points` を、平面の両側へ 15 mm ずつ押し出す。
pub(super) fn slab(
    b: &mut DocBuilder,
    plane: SketchPlane,
    on: On,
    points: &[[f64; 2]],
) -> FeatureId {
    let mut s = SketchBuilder::new(plane);
    let ids: Vec<_> = points.iter().map(|p| s.fixed_point(p[0], p[1])).collect();
    for i in 0..ids.len() {
        s.line(ids[i], ids[(i + 1) % ids.len()]);
    }
    let profile = b.feature(kmb_sketch::SKETCH, "多角形", s.build());
    let (target, operation) = on.map_or((None, Operation::New), |(t, o)| (Some(t), o));
    b.feature(
        EXTRUDE,
        "角柱",
        Extrude {
            profile: Some(profile),
            distance: "30 mm".into(),
            start: Start::Offset,
            start_offset: Some("-15 mm".into()),
            operation,
            target,
            ..Default::default()
        },
    )
}

/// 中心が Z 軸の高さ `z`、半径 `r` の球。
fn sphere(b: &mut DocBuilder, on: On, z: f64, r: f64) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Zx);
    let c = s.fixed_point(z, 0.0);
    let (p, q) = (s.fixed_point(z + r, 0.0), s.fixed_point(z - r, 0.0));
    s.arc(c, p, q);
    s.line(q, p);
    let profile = b.feature(kmb_sketch::SKETCH, "半円", s.build());
    let (target, operation) = on.map_or((None, Operation::New), |(t, o)| (Some(t), o));
    b.feature(
        REVOLVE,
        "球",
        Revolve {
            profile: Some(profile),
            axis: Axis::SketchX,
            angle: "360 deg".into(),
            operation,
            target,
            ..Default::default()
        },
    )
}

/// 辺の両端の座標 `i` がどちらも `v` か。
fn at(e: &EdgeInfo, i: usize, v: f64) -> bool {
    (e.a[i] - v).abs() < 1e-6 && (e.b[i] - v).abs() < 1e-6
}

/// 辺の両端の座標 `i` が `v`、座標 `j` が `w` か。
pub(super) fn both(e: &EdgeInfo, i: usize, v: f64, j: usize, w: f64) -> bool {
    at(e, i, v) && at(e, j, w)
}

/// 辺のどちらかの端が点 `p` か。
pub(super) fn touches(e: &EdgeInfo, p: [f64; 3]) -> bool {
    [e.a, e.b]
        .iter()
        .any(|q| (0..3).all(|i| (q[i] - p[i]).abs() < 1e-6))
}

/// 直角の辺 1 mm あたりに削る(足す)断面積。
pub(super) fn section(round: bool, r: f64) -> f64 {
    if round {
        (1.0 - PI / 4.0) * r * r
    } else {
        r * r / 2.0
    }
}

/// 直角の辺の断面の、片側の面から測った深さ u の、もう片側の面に沿った積分 ∫u² dz。
/// 辺の輪の角で 2 本が重なる(足りない)量に使う。
fn square(round: bool, r: f64) -> f64 {
    let c = if round {
        5.0 / 3.0 - PI / 2.0
    } else {
        1.0 / 3.0
    };
    c * r.powi(3)
}

/// 端がつながる内側の辺。角で 2 本の断面が交わり(ポケット)、出っ張った角のまわりは、フィレットなら
/// 四半円、面取りなら三角でつながる(ボスの根元)。面の角のつなぎの面は 1 % ほどの許容差で作られる。
#[test]
fn inner_edges_joined_at_their_ends_follow_the_corners() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、角の形が違う");
    }
    let r = 2.0;
    let plate = |b: &mut DocBuilder, h| block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, h);
    let mut pocket = Part::new(|b| {
        let p = plate(b, 10.0);
        let on = Some((p, Operation::Cut));
        block(b, on, [10.0, 10.0], [30.0, 20.0], 5.0, 6.0)
    });
    let mut boss = Part::new(|b| {
        let p = plate(b, 5.0);
        let on = Some((p, Operation::Join));
        block(b, on, [10.0, 10.0], [30.0, 20.0], 5.0, 5.0)
    });
    for round in [true, false] {
        let (s, q) = (section(round, r), square(round, r));
        let want = 60.0 * s - 4.0 * q;
        pocket.good("底の 4 本", round, r, (4, 4), (want, 1e-3), |e| {
            at(e, 2, 5.0)
        });
        // 3 本が集まる角 1 つで、断面の残り(球の外・三角の面の外)の量
        let corner = if round { 1.0 - PI / 6.0 } else { 5.0 / 6.0 } * r.powi(3);
        let want = (60.0 - 8.0 * r + 4.0 * (5.0 - r)) * s + 4.0 * corner;
        pocket.good("底と縦の 8 本", round, r, (8, 12), (want, 1e-3), |e| {
            !e.convex
        });
        let around = if round { PI } else { 2.0 };
        let want = 60.0 * s + around * q;
        boss.good("ボスの根元", round, r, (4, 8), (want, 0.07), |e| {
            !e.convex
        });
    }
}

/// 凹と凸の辺が出会う角。段(20×20、低い面 5、高い面 10、壁は x = 10)の根元・低い縁・壁の縦の縁と、
/// L 形の柱の内側の角。3 本とも選ぶと、根元の丸めに沿って出っ張った縁の丸めが続く。
#[test]
fn concave_and_convex_edges_meet_in_one_corner() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、角の形が違う");
    }
    let r = 2.0;
    // 3 本の角で、出っ張った縁が根元の断面に沿って曲がる所で削る量
    let turn = |round: bool| {
        if round {
            // 半径 r の凹の四半円の縁に沿って、断面が外へ回る
            PI / 4.0 * (2.0 * r * section(round, r) + square(round, r))
        } else {
            // 幅 2√2 の斜面の縁から、前の面の幅 4√2 の線へ向かう平らな面
            2.0 / 3.0 * r.powi(3)
        }
    };
    let mut step = Part::new(|b| {
        let p = block(b, None, [0.0, 0.0], [20.0, 20.0], 0.0, 5.0);
        let on = Some((p, Operation::Join));
        block(b, on, [10.0, 0.0], [20.0, 20.0], 5.0, 5.0)
    });
    let foot = |e: &EdgeInfo| !e.convex;
    let low = |e: &EdgeInfo| at(e, 2, 5.0) && at(e, 1, 0.0);
    let wall = |e: &EdgeInfo| at(e, 0, 10.0) && at(e, 1, 0.0);
    let points = [
        [0.0, 0.0],
        [30.0, 0.0],
        [30.0, 10.0],
        [10.0, 10.0],
        [10.0, 30.0],
        [0.0, 30.0],
    ];
    let mut angle = Part::new(|b| prism(b, &points, 10.0));
    let rim = |e: &EdgeInfo| at(e, 2, 10.0) && (at(e, 0, 10.0) || at(e, 1, 10.0));
    for round in [true, false] {
        let (s, q) = (section(round, r), square(round, r));
        // 根元 20、低い縁 10 と壁の縁 5 は角の手前 r で終わる
        let want = (20.0 - 8.0 - 3.0) * s - turn(round);
        step.good("段の 3 本", round, r, (3, 4), (want, 2e-3), |e| {
            foot(e) || low(e) || wall(e)
        });
        // 出っ張った 2 本だけなら、角のまわりを四半円(三角)でつなぐ
        let around = if round { PI / 4.0 } else { 0.5 };
        let want = -15.0 * s - around * q;
        step.good("段の凸の 2 本", round, r, (2, 3), (want, 0.03), |e| {
            low(e) || wall(e)
        });
        // 選んでいない壁の縁へ向かって、低い縁の終わりをすぼめる。その分は断面 1 つ × 0.1 mm より小さい
        step.good(
            "根元と低い縁",
            round,
            r,
            (2, 3),
            (10.0 * s, 0.1 * s),
            |e| foot(e) || low(e),
        );
        let want = (10.0 - 2.0 * (20.0 - r)) * s - turn(round);
        angle.good(
            "L の内側の 3 本",
            round,
            r,
            (3, 4),
            (want, 2e-3),
            |e| !e.convex || rim(e),
        );
        let want = -40.0 * s - around * q;
        angle.good(
            "L の内側の縁 2 本",
            round,
            r,
            (2, 3),
            (want, 0.03),
            |e| rim(e),
        );
    }
    // 根元と壁の縁は、壁の高さ 5 に半径 2 では作れない。作れる大きさを案内し、その大きさで作れる
    let pick = |e: &EdgeInfo| foot(e) || wall(e);
    let m = step.run(true, r, 2, pick).unwrap_err();
    let at = m.split(" mm なら作れます").next().unwrap();
    let at: f64 = at.rsplit(' ').next().unwrap().parse().expect(&m);
    assert!(at > 1.5 && at < r, "{m}");
    let s = section(true, at);
    step.good("根元と壁の縁", true, at, (2, 3), (15.0 * s, 0.1 * s), pick);
}

/// 球(半径 `big`、中心は原点)と、線(`axis` 0 なら半径 `v` の円筒、1 なら高さ `v` の平面)の境目を、
/// 半径 `r` で丸めるか距離 `r` で面取りした時に変わる体積。Z 軸を含む断面で考える。
/// 両側に接する円の中心は、球の中心から `big + sign·ρ`、線から `side·ρ` の所にあり、`z` はその上下。
/// 面取りは、2 つの接する点の間の幅が、角の角度から求めた幅(両側とも距離 `r` の時の幅)になる円を探す。
struct Ball {
    big: f64,
    axis: usize,
    v: f64,
    sign: f64,
    side: f64,
    z: f64,
}

impl Ball {
    /// 半径 ρ の円の中心と、線・球に接する点((半径, 高さ))。
    fn contacts(&self, rho: f64) -> [[f64; 2]; 3] {
        let far = self.big + self.sign * rho;
        let c = self.point(self.v + self.side * rho, far);
        let mut on_line = c;
        on_line[self.axis] = self.v;
        [c, on_line, c.map(|x| x * self.big / far)]
    }

    /// 線の向きの座標が `v`、原点からの距離が `far` の点。
    fn point(&self, v: f64, far: f64) -> [f64; 2] {
        let other = (far * far - v * v).sqrt();
        if self.axis == 0 {
            [v, self.z * other]
        } else {
            [other, v]
        }
    }

    fn change(&self, round: bool, r: f64) -> f64 {
        let gap = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
        let rho = if round {
            r
        } else {
            // 両面の法線は、ごく小さい円の中心から接する点への向き
            let tiny = 1e-6;
            let [c, p, q] = self.contacts(tiny);
            let sum = [0, 1].map(|i| (p[i] + q[i] - 2.0 * c[i]) / tiny);
            let want = r * sum[0].hypot(sum[1]);
            let (mut lo, mut hi) = (0.0, 4.0 * r);
            for _ in 0..60 {
                let mid = (lo + hi) / 2.0;
                let [_, p, q] = self.contacts(mid);
                if gap(p, q) < want { lo = mid } else { hi = mid }
            }
            lo
        };
        let [c, p, q] = self.contacts(rho);
        let corner = self.point(self.v, self.big);
        // 角 → 線の上の点 → (円の弧か直線)→ 球の上の点 → 球の弧 → 角 と一周する
        let arc = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
            let ang = |x: [f64; 2]| (x[1] - o[1]).atan2(x[0] - o[0]);
            let (s, mut d) = (ang(a), ang(b) - ang(a));
            d -= (d / (2.0 * PI)).round() * 2.0 * PI;
            let len = gap(o, a);
            (0..=2000).map(move |i| {
                let t = s + d * f64::from(i) / 2000.0;
                [o[0] + len * t.cos(), o[1] + len * t.sin()]
            })
        };
        let mut path = vec![corner, p];
        if round {
            path.extend(arc(c, p, q));
        }
        path.extend(arc([0.0, 0.0], q, corner));
        let cone = |a: [f64; 2], b: [f64; 2]| {
            PI / 3.0 * (a[0] * a[0] + a[0] * b[0] + b[0] * b[0]) * (b[1] - a[1])
        };
        path.windows(2).map(|w| cone(w[0], w[1])).sum::<f64>().abs()
    }
}

/// 球を平面で切った縁。中心で切った縁は面が直角に、上で切った縁は 127° で出会う。面取りの幅が、
/// 角の角度と面の曲がりによらず、選んだ距離になる。
#[test]
fn a_sphere_cut_by_a_plane_keeps_the_size_on_its_rim() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は球の縁の丸めに対応していない");
    }
    for (z0, h, v, side) in [(-20.0, 20.0, 0.0, 1.0), (6.0, 20.0, 6.0, -1.0)] {
        let mut part = Part::new(|b| {
            let s = sphere(b, None, 0.0, 10.0);
            let on = Some((s, Operation::Cut));
            block(b, on, [-20.0, -20.0], [20.0, 20.0], z0, h)
        });
        let rim = Ball {
            big: 10.0,
            axis: 1,
            v,
            sign: -1.0,
            side,
            z: 1.0,
        };
        for round in [true, false] {
            let want = -rim.change(round, 2.0);
            let name = format!("高さ {v} で切った球");
            part.good(&name, round, 2.0, (1, 1), (want, -1e-3 * want), |e| {
                at(e, 2, v)
            });
        }
    }
}

/// 球に開けた丸い穴の縁(面は 60° で出会う)と、板に載る球の根元(へこんだ縁)。
#[test]
fn a_sphere_with_a_hole_or_on_a_plate_keeps_the_size() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は球の縁の丸めに対応していない");
    }
    let mut bead = Part::new(|b| {
        let s = sphere(b, None, 0.0, 10.0);
        cylinder(b, Some((s, Operation::Cut)), [0.0, 0.0], 5.0, -15.0, 30.0)
    });
    let hole = Ball {
        big: 10.0,
        axis: 0,
        v: 5.0,
        sign: -1.0,
        side: 1.0,
        z: 1.0,
    };
    let mut knob = Part::new(|b| {
        let p = block(b, None, [-20.0, -20.0], [20.0, 20.0], -10.0, 10.0);
        sphere(b, Some((p, Operation::Join)), 4.0, 10.0)
    });
    // 球の中心から見て、板の上の面は 4 下
    let foot = Ball {
        big: 10.0,
        axis: 1,
        v: -4.0,
        sign: 1.0,
        side: 1.0,
        z: 1.0,
    };
    for round in [true, false] {
        let want = -2.0 * hole.change(round, 1.0);
        bead.good("球の穴", round, 1.0, (2, 2), (want, -1e-3 * want), |_| true);
        let want = foot.change(round, 2.0);
        knob.good(
            "球の根元",
            round,
            2.0,
            (1, 1),
            (want, 1e-3 * want),
            |e| at(e, 2, 0.0) && !e.convex,
        );
    }
}

/// 丸めるとほぼ 0 幅になる面: 幅 10 の角棒の両縁(残り 0.02 mm とちょうど 0)、上の面の 4 本、
/// 丸棒の端の縁、三角柱の端の縁。細く残った面も、計算どおりの形でできる。
#[test]
fn a_face_left_almost_without_width_is_still_made() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、体積が理論と少し違う");
    }
    let mut bar = Part::new(|b| block(b, None, [0.0, 0.0], [40.0, 10.0], 0.0, 20.0));
    let mut rod = Part::new(|b| cylinder(b, None, [0.0, 0.0], 5.0, 0.0, 20.0));
    let side = 20.0;
    let height = side * 0.75_f64.sqrt();
    let points = [[0.0, 0.0], [side, 0.0], [side / 2.0, height]];
    let mut wedge = Part::new(|b| prism(b, &points, 10.0));
    let long = |e: &EdgeInfo| at(e, 2, 20.0) && (at(e, 1, 0.0) || at(e, 1, 10.0));
    for round in [true, false] {
        // 上の面が残る 4.99 では 2 枚、消える 5 では 1 枚増える
        for (r, more) in [(4.99, 2), (5.0, 1)] {
            let want = -80.0 * section(round, r);
            bar.good("角棒の両縁", round, r, (2, more), (want, 1e-3), long);
        }
        let r = 4.99;
        let (s, q) = (section(round, r), square(round, r));
        bar.good(
            "角棒の上の 4 本",
            round,
            r,
            (4, 4),
            (-100.0 * s + 4.0 * q, 0.02),
            |e| at(e, 2, 20.0),
        );
        let want = -PI * (10.0 * s - q);
        rod.good("丸棒の縁", round, r, (1, 1), (want, 5e-3), |e| {
            at(e, 2, 20.0)
        });
        // 三角の内接円の半径は 5.77
        let r = 5.7;
        let (s, q) = (section(round, r), square(round, r));
        let want = -3.0 * side * s + 27.0_f64.sqrt() * q;
        wedge.good("三角柱の縁", round, r, (3, 3), (want, 2e-3), |e| {
            at(e, 2, 10.0)
        });
        let m = wedge.run(round, 6.0, 3, |e| at(e, 2, 10.0)).unwrap_err();
        assert!(m.contains("収まる最大は 5.76 mm"), "{m}");
    }
}

/// 4 本の辺が集まる角: 角すい(底 20×20、高さ 10)の先。4 本とも選んでも 1 本だけでも、先へ向かって
/// 狭まる面の細い所で大きさを制限せず、面のいちばん広い所に収まる大きさまで作れる。
#[test]
fn the_edges_of_a_pyramid_are_rounded_up_to_the_apex() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、角の形が違う");
    }
    let mut part = Part::new(|b| {
        let roof = [[-10.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
        let a = slab(b, SketchPlane::Yz, None, &roof);
        // ZX 平面のスケッチの x は世界の Z、y は世界の X
        let on = Some((a, Operation::Intersect));
        slab(b, SketchPlane::Zx, on, &roof.map(|p| [p[1], p[0]]))
    });
    let apex = |e: &EdgeInfo| touches(e, [0.0, 0.0, 10.0]);
    let one = |e: &EdgeInfo| apex(e) && touches(e, [10.0, 10.0, 0.0]);
    let r = 2.0;
    // 面取り: 高さごとの断面(先からの深さ t で半分の幅 t の四角)の角を、辺の長さ c の三角で落とす。
    // 4 本なら、先は三角どうしが出会う深さ c で平らになる
    let c = r * 1.5_f64.sqrt();
    let cut4 = 2.0 * c * c * (10.0 - c) + 4.0 / 3.0 * c.powi(3);
    let cut1 = 5.0 * c * c - c.powi(3) / 8.0;
    part.good("角すいの 4 本", false, r, (4, 5), (-cut4, 2e-3), apex);
    part.good("角すいの 1 本", false, r, (1, 1), (-cut1, 2e-3), one);
    // フィレット: 隣り合う面の法線の間の角は 60°。先で面が狭まる分だけ、断面 × 長さより少し小さい
    let s = ((PI / 6.0).tan() - PI / 6.0) * r * r * 300.0_f64.sqrt();
    part.good(
        "角すいの 4 本",
        true,
        r,
        (4, 5),
        (-3.95 * s, 0.05 * s),
        apex,
    );
    part.good(
        "角すいの 1 本",
        true,
        r,
        (1, 1),
        (-0.975 * s, 0.025 * s),
        one,
    );
}

/// 4 本の辺が集まる角で、凹と凸が 2 本ずつ交互に並ぶ形(下は x > 0、上は y > 0 を切り取り、上の切り口は
/// 14° 下へ傾く)。面取りは作れる。フィレットは形状カーネルが作れないので、どの辺が原因かを示して止まる。
#[test]
fn a_saddle_corner_of_four_edges_is_chamfered_or_names_the_edges() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、角の形が違う");
    }
    let mut part = Part::new(|b| {
        let p = block(b, None, [-10.0, -10.0], [10.0, 10.0], 0.0, 10.0);
        let low = [[-1.0, 0.0], [5.0, 0.0], [5.0, 12.0], [-1.0, 12.0]];
        let p = slab(b, SketchPlane::Zx, Some((p, Operation::Cut)), &low);
        let high = [[0.0, 5.0], [12.0, 2.0], [12.0, 12.0], [0.0, 12.0]];
        slab(b, SketchPlane::Yz, Some((p, Operation::Cut)), &high)
    });
    let corner = |e: &EdgeInfo| touches(e, [0.0, 0.0, 5.0]);
    let r = 1.0;
    // 4 本の断面 × 長さの和。へこんだ 2 本(角 90° と 104°)を足し、出っ張った 2 本を引く
    let tilt = 0.25_f64.atan();
    let want = r * r / 2.0 * (10.0 + 10.0 * tilt.cos() - 10.0 - 10.0 / tilt.cos());
    // 角のつなぎの分は、角の大きさ r³ より十分小さい
    part.good(
        "互い違いの角",
        false,
        r,
        (4, 5),
        (want, 0.3 * r.powi(3)),
        corner,
    );
    let m = part.run(true, r, 4, corner).unwrap_err();
    assert!(
        m.contains("大きさを下げても作れませんでした。原因は面 ") && m.contains(" の間の辺"),
        "{m}"
    );
    // 作れる辺(x = 0 の面の 2 本)は、原因に挙げない
    assert_eq!(m.matches(" の間の辺").count(), 2, "{m}");
}
