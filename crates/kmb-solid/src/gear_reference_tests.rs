//! 歯車の面に付けた物が、歯数を変えた後も同じ所に残る試験。確かめること: 歯車の端の面にあけた穴が
//! (面をクリックしてあけた物も、面のスケッチの点にあけた物も)歯数を増やしても減らしても消えず、軸から
//! 同じ所にあること。歯の辺を写したスケッチが、歯数を変えると同じ名前の歯の辺に付いて行き、その歯が
//! 無くなれば別の辺へ移らずに知らせること。「移動/コピー」・パターン・ミラー・部品の位置で動かした・
//! 写した歯車(写しを元と足し合わせた物も)と、「尺度」で大きさを変えた歯車の面でも穴が残り、部品の出現の
//! 面でもスケッチが残ること。

use super::tests::{TestKernel, assert_ok, close, registry};
use crate::*;
use kmb_cad_gear::{GEAR, GEAR_BODY, Gear, GearBody};
use kmb_core::kernel::{self as k, Matrix4};
use kmb_core::{
    Context, Document, Extension, FacePick, FeatureId, FeatureStatus, Kernel, Op, Outcome, Payload,
    Profile, RecomputeReport, ShapeHandle, Transaction, Value,
};
use kmb_samples::sample::DocBuilder;
use kmb_sketch::{ProjectionSource, Sketch};
use serde_json::json;
use std::sync::Arc;

/// モジュール 1.5 mm・軸の穴 6 mm・歯の幅 5 mm の歯車(歯数はパラメータ `z`、最初は 14 枚)。
struct Bench {
    doc: Document,
    reg: kmb_core::Registry,
    k: Arc<dyn Kernel>,
    report: RecomputeReport,
    outline: FeatureId,
    gear: FeatureId,
    /// 面を選ぶボディの機能(歯車のボディか、それを動かした・写した機能)と、歯車から見たその位置
    on: FeatureId,
    pose: Matrix4,
    /// 歯車のボディそのものを部品として動かしたか(位置を再計算のたびに読み直す)
    part: bool,
    /// 写しを元と足し合わせるか([`Bench::copied`])
    join: bool,
    /// 面を選ぶ歯車の面の名前に、足し合わせた写しが足した番号(`@f4.2` など)
    mark: String,
    /// 面を選ぶボディの歯車の数
    gears: f64,
}

const WIDTH: f64 = 5.0;

impl Bench {
    fn new(gear: Gear) -> Self {
        let mut b = DocBuilder::new();
        b.param("z", "14");
        let outline = b.feature(
            GEAR,
            "歯車",
            Gear {
                module: "1.5 mm".into(),
                teeth: "z".into(),
                bore: Some("6 mm".into()),
                ..gear
            },
        );
        let gear = b.feature(
            GEAR_BODY,
            "歯車のボディ",
            GearBody {
                width: format!("{WIDTH} mm"),
                ..GearBody::new(outline)
            },
        );
        let k: Arc<dyn Kernel> = match TestKernel::new() {
            TestKernel::Truck(k) => Arc::new(k),
            TestKernel::Smlib(k) => Arc::new(k),
        };
        let mut t = Bench {
            doc: b.finish("歯車"),
            reg: registry(),
            k,
            report: RecomputeReport::default(),
            outline,
            gear,
            on: gear,
            pose: k::IDENTITY,
            part: false,
            join: false,
            mark: String::new(),
            gears: 1.0,
        };
        t.recompute();
        t
    }

    /// 今のボディを、傾いた軸まわりに回して写し、その写しを平行に動かす。
    fn moved(mut self) -> Self {
        let (at, axis, by) = ([3.0, -2.0, 1.0], [1.0, 2.0, 0.5], [30.0, -12.0, 7.0]);
        let turn = json!({"body": self.on.0, "mode": "rotate", "origin": at, "axis": axis,
            "angle": "35 deg", "copy": true});
        let shift = json!({"body": {"$new": 0}, "x": "30 mm", "y": "-12 mm", "z": "7 mm"});
        let edits = [turn, shift].map(|data| kmb_core::Edit::Insert {
            type_id: kmb_cad_modify::MOVE.into(),
            name: "移動".into(),
            data,
        });
        self.on = self.doc.apply_edits("移動", edits.into()).unwrap()[1];
        self.recompute();
        self.pose = k::mat_mul(
            &k::translation(by),
            &k::rotation(at, axis, 35f64.to_radians()),
        );
        self
    }

    fn insert(&mut self, type_id: &str, data: serde_json::Value) -> FeatureId {
        let edit = kmb_core::Edit::Insert {
            type_id: type_id.into(),
            name: "試験".into(),
            data,
        };
        let id = self.doc.apply_edits("足す", vec![edit]).unwrap()[0];
        self.recompute();
        id
    }

    /// 今のボディを、パターンかミラー `type_id` で別のボディに写し、`at` 番目(1 から)の写しを選ぶ。
    /// `step` は、今のボディから見たその写しの位置。`join` なら、写しを元と足し合わせた 1 つのボディの中の
    /// その写しを選ぶ。
    fn copied(
        mut self,
        type_id: &str,
        mut data: serde_json::Value,
        at: usize,
        step: Matrix4,
    ) -> Self {
        let from = self.on;
        data["kind"] = json!("bodies");
        data["bodies"] = json!([from.0]);
        data["separate"] = json!(!self.join);
        self.on = self.insert(type_id, data);
        if self.join {
            let copies = match self.output(self.on, "copies") {
                Value::Scalar(q) => q.value,
                other => panic!("写しの数がない: {other:?}"),
            };
            self.gears *= copies + 1.0;
            self.mark += &format!("@f{}.{at}", self.on.0);
        } else if at > 1 {
            let copy = json!({"of": self.on.0, "index": at, "source": from.0, "at": at});
            self.on = self.insert(kmb_cad_pattern::PATTERN_COPY, copy);
        }
        self.pose = k::mat_mul(&step, &self.pose);
        self
    }

    /// 今のボディの大きさを、歯車の軸の外の点を中心に `s` 倍に変える。
    fn scaled(mut self, s: f64) -> Self {
        let c = [40.0, 5.0, -3.0];
        let data = json!({"body": self.on.0, "point": c, "factor": s.to_string()});
        self.on = self.insert(kmb_cad_modify::SCALE, data);
        self.pose = k::mat_mul(&kmb_cad_modify::scaling(c, [s; 3]), &self.pose);
        self
    }

    /// ボディ `body` を部品として動かす位置の機能を、欄の値 `by` で足す。
    fn move_part(&mut self, body: FeatureId, by: serde_json::Value) {
        let mut data = json!({"moving": {"kind": "body", "root": body.0}, "bodies": [body.0],
            "center_bodies": [body.0]});
        for (key, v) in by.as_object().unwrap() {
            data[key] = v.clone();
        }
        self.insert(kmb_asm::POSITION, data);
    }

    /// 歯車のボディを、部品の位置の機能で回して平行に動かす(ボディを持つ機能は替わらない)。回転の中心は
    /// ボディの外形の中心なので、歯数で少し変わる。位置は置き直した形の行列から読む。
    fn placed(&mut self) {
        let by =
            json!({"x": "30 mm", "z": "-4 mm", "rx": "25 deg", "ry": "-10 deg", "rz": "40 deg"});
        self.move_part(self.gear, by);
        self.pose_of_part();
        self.part = true;
    }

    fn pose_of_part(&mut self) {
        self.pose = self
            .k
            .instance_of(self.body(self.gear))
            .expect("動かした部品")
            .1;
    }

    /// 歯車の上の端の面の点(歯車の座標)の、動かした後の世界座標。
    fn world(&self, p: [f64; 2]) -> [f64; 3] {
        k::transform_point(&self.pose, [p[0], p[1], WIDTH])
    }

    fn recompute(&mut self) {
        self.report = self.doc.recompute(&self.reg, &*self.k);
        assert_ok(&self.report);
        if self.part {
            self.pose_of_part();
        }
    }

    fn teeth(&mut self, z: u32) {
        self.set_teeth(z);
        self.recompute();
    }

    /// 歯数の式だけを変える(再計算しない)。
    fn set_teeth(&mut self, z: u32) {
        let id = self.doc.data().param_by_name("z").unwrap().id;
        let op = Op::SetParamExpr {
            id,
            expr: z.to_string(),
        };
        self.doc.apply(Transaction::new("歯数", vec![op])).unwrap();
    }

    /// 歯車の上の端の面(動かした・写した歯車なら、そのボディの面)。
    fn top(&self) -> FacePick {
        // 写しの面の名前には、元の名前の後ろに写しの番号が付く
        let end = format!("f{}:end", self.gear.0);
        let names = self.k.face_names(self.body(self.on)).unwrap();
        let face = names.into_iter().find(|n| match self.join {
            true => *n == format!("{end}{}", self.mark),
            false => n.starts_with(&end),
        });
        FacePick {
            feature: self.on,
            face: face.expect("上の端の面"),
        }
    }

    /// 上の端の面と、あれば機能 `selected` を選んで操作を流す。
    fn run(
        &mut self,
        ext: &dyn Extension,
        id: &str,
        args: serde_json::Value,
        selected: Option<FeatureId>,
    ) -> Vec<FeatureId> {
        let pick = self.top();
        let cx = Context {
            args: &args,
            picked: Some(&pick),
            selected,
            ..Context::new(self.doc.data(), &self.report, &self.reg, &self.k)
        };
        let Some(Ok(Outcome::Change { label, edits })) = ext.run(id, &cx) else {
            panic!("{id} を実行できない");
        };
        let added = self.doc.apply_edits(&label, edits).unwrap();
        self.recompute();
        added
    }

    fn output(&self, id: FeatureId, slot: &str) -> &Value {
        match self.report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => &outputs[slot],
            other => panic!("機能 {id}: {other:?}"),
        }
    }

    fn body(&self, id: FeatureId) -> ShapeHandle {
        match self.output(id, "body") {
            Value::Shape(h) => *h,
            other => panic!("ボディがない: {other:?}"),
        }
    }

    fn warnings(&self, id: FeatureId) -> Vec<String> {
        match self.report.feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => kmb_core::warnings_of(outputs),
            other => panic!("機能 {id}: {other:?}"),
        }
    }

    /// 穴の機能 `hole` の半径 1 の貫通穴が `at` の所に全部あり、体積がその数の分だけ減っている。
    fn check_holes(&self, hole: FeatureId, at: &[[f64; 2]], what: &str) {
        let area: f64 = Profile::from_value(self.output(self.outline, "profile"))
            .unwrap()
            .regions
            .iter()
            .map(|r| r.outer.signed_area() + r.holes.iter().map(|h| h.signed_area()).sum::<f64>())
            .sum();
        // 歯車の幅の向きと、歯車 1 つの体積が、動かした後に何倍になったか
        let origin = k::transform_point(&self.pose, [0.0; 3]);
        let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .map(|d| k::sub(k::transform_point(&self.pose, d), origin));
        let depth = WIDTH * k::dot(z, z).sqrt();
        let times = k::dot(k::cross(x, y), z).abs();
        let want =
            area * WIDTH * times * self.gears - std::f64::consts::PI * at.len() as f64 * depth;
        let got = self.k.mass(self.body(hole)).unwrap().volume;
        assert!(close(got, want, 1e-3), "{what}: 体積 {got}(望み {want})");
        // 位置は穴の壁の網の点で見る(truck は円の辺を返さない)
        let mesh = self.k.mesh(self.body(hole), 0.01).unwrap();
        let wall: Vec<[f64; 3]> = mesh
            .triangles
            .iter()
            .zip(&mesh.triangle_faces)
            .filter(|(_, f)| mesh.face_names[**f as usize].starts_with(&format!("f{}:", hole.0)))
            .flat_map(|(t, _)| t.map(|i| mesh.positions[i as usize]))
            .map(|p| p.map(f64::from))
            .collect();
        // 穴の軸(歯車の軸の向き)からの距離が半径 1 か
        let axis = k::normalize(z);
        let on = |p: &[f64; 3], c: &[f64; 2]| {
            let off = k::cross(k::sub(*p, self.world(*c)), axis);
            (k::dot(off, off).sqrt() - 1.0).abs() < 0.02
        };
        for p in &wall {
            assert!(
                at.iter().any(|c| on(p, c)),
                "{what}: 穴の壁の点 {p:?} が {at:?} から半径 1 の所に無い"
            );
        }
        for c in at {
            assert!(wall.iter().any(|p| on(p, c)), "{what}: {c:?} に穴が無い");
        }
    }
}

/// 14 枚から増やす・減らす。
const COUNTS: [u32; 2] = [20, 12];

/// 歯車の端の面をクリックして穴をあけ、同じ穴を足してから、歯数を `counts` に変えて穴の位置を見る。
fn check_clicked_holes(mut t: Bench, counts: &[u32], what: &str) {
    let holes = kmb_cad_hole::HoleCommands;
    let at = [[3.3, 4.4], [-4.4, 3.3]];
    let [first, second] = at.map(|p| json!({"point": t.world(p), "diameter": 2.0}));
    let added = t.run(&holes, kmb_cad_hole::HOLE_ON_FACE, first, None);
    let (sketch, hole) = (added[0], added[1]);
    let point = json!({"point": second["point"]});
    t.run(&holes, kmb_cad_hole::HOLE_ADD, point, Some(hole));
    t.check_holes(hole, &at, &format!("{what} 14 枚"));
    for z in counts {
        t.teeth(*z);
        t.check_holes(hole, &at, &format!("{what} {z} 枚"));
        assert!(t.warnings(sketch).is_empty(), "{:?}", t.warnings(sketch));
    }
}

/// 確かめること: 歯車の端の面をクリックしてあけた穴と、後から足した同じ穴は、歯数を増やしても減らしても
/// クリックした所(軸から 5.5 mm)に残り、穴のスケッチに切れた参照の知らせが出ない。歯の縁が円弧だけでなく
/// まっすぐな線でできたつめ車でも同じ。
#[test]
fn holes_clicked_on_a_gear_stay_after_the_teeth_change() {
    for (gear, counts) in [(Gear::default(), &COUNTS[..1]), (ratchet(), &COUNTS[..])] {
        let what = format!("{:?}", gear.kind);
        check_clicked_holes(Bench::new(gear), counts, &what);
    }
}

/// 歯車の端の面にスケッチを作り(面の縁を写す既定の設定のまま)、点を置いてあけた穴の位置を、歯数を変えて見る。
fn check_sketched_hole(mut t: Bench, what: &str) {
    let at = [3.3, 4.4];
    let id = t.run(
        &kmb_sketch::SketchCommands::default(),
        kmb_sketch::SKETCH_ON_FACE,
        json!({}),
        None,
    )[0];
    let mut s: Sketch =
        serde_json::from_value(t.doc.data().feature(id).unwrap().data.clone()).unwrap();
    let plane = plane_of(&t, &s);
    let local = plane.to_local(t.world(at));
    let p = s.add_point(local[0], local[1]);
    t.doc
        .apply(Transaction::new(
            "点",
            vec![Op::SetFeatureData {
                id,
                data: serde_json::to_value(&s).unwrap(),
            }],
        ))
        .unwrap();
    let hole = t
        .doc
        .apply_edits(
            "穴",
            vec![kmb_core::Edit::Insert {
                type_id: HOLE.into(),
                name: "穴".into(),
                data: serde_json::to_value(Hole {
                    points: vec![kmb_core::PointId(p.0)],
                    diameter: "2 mm".into(),
                    ..Hole::new(t.on, id)
                })
                .unwrap(),
            }],
        )
        .unwrap()[0];
    t.recompute();
    t.check_holes(hole, &[at], &format!("{what} 14 枚"));
    for z in COUNTS {
        t.teeth(z);
        t.check_holes(hole, &[at], &format!("{what} {z} 枚"));
        assert!(t.warnings(id).is_empty(), "{:?}", t.warnings(id));
    }
}

/// 確かめること: 歯車の端の面のスケッチの点にあけた穴も、歯数を変えて同じ所に残る。歯の角を原点にすると
/// 穴は歯と一緒に回って面の外へ出る。
#[test]
fn a_hole_on_a_sketch_on_a_gear_stays_after_the_teeth_change() {
    check_sketched_hole(Bench::new(Gear::default()), "動かさない歯車");
}

/// 縁の辺が少なく、再計算の軽いつめ車。
fn ratchet() -> Gear {
    Gear {
        kind: kmb_interchange::GearKind::Ratchet,
        ..Default::default()
    }
}

/// 確かめること: 「移動/コピー」で傾いた軸まわりに回した写しを、さらに平行に動かした歯車の面でも、
/// スケッチの点にあけた穴が、歯数を変えて歯車から見て同じ所に残る。
#[test]
fn a_hole_on_a_sketch_on_a_moved_gear_stays_after_the_teeth_change() {
    check_sketched_hole(Bench::new(ratchet()).moved(), "動かしたつめ車");
}

/// 確かめること: 動かした歯車の面をクリックしてあけた穴も同じ。
#[test]
fn holes_clicked_on_a_moved_gear_stay_after_the_teeth_change() {
    let t = Bench::new(ratchet()).moved();
    check_clicked_holes(t, &COUNTS[..1], "動かしたつめ車");
}

/// 傾いた軸まわりの円形状パターン(3 個、写しの間は 120°)の 2 つ目の写し。
fn turned_copy(t: Bench) -> Bench {
    let (at, axis) = ([60.0, 5.0, 0.0], [0.3, 0.2, 1.0]);
    let data = json!({"origin": at, "axis": axis, "count": "3"});
    let step = k::rotation(at, axis, 240f64.to_radians());
    t.copied(kmb_cad_pattern::CIRCULAR_PATTERN, data, 2, step)
}

/// 傾いた平面のミラーの写し(歯を増やしても元の歯車に重ならない所に置く)。
fn mirrored_copy(t: Bench) -> Bench {
    let (at, n) = ([60.0, 0.0, 3.0], k::normalize([2.0, 0.5, 1.0]));
    let data = json!({"origin": at, "normal": n});
    // 平面の上の点からの距離の 2 倍だけ、法線と逆へ動かす
    let mut step = k::IDENTITY;
    for (i, row) in step.iter_mut().take(3).enumerate() {
        for j in 0..3 {
            row[j] -= 2.0 * n[i] * n[j];
        }
        row[3] = 2.0 * k::dot(at, n) * n[i];
    }
    t.copied(kmb_cad_pattern::MIRROR, data, 1, step)
}

/// 確かめること: 矩形状パターン・円形状パターン・ミラーで別のボディに写した歯車の面でも、スケッチの点に
/// あけた穴が、歯数を変えて歯車から見て同じ所に残る。写した物をさらに写しても同じ。
#[test]
fn a_hole_on_a_sketch_on_a_copied_gear_stays_after_the_teeth_change() {
    let new = || Bench::new(ratchet());
    let row = json!({"direction": [0.0, 1.0, 0.0], "spacing": "45 mm", "count": "3"});
    let row = new().copied(
        kmb_cad_pattern::LINEAR_PATTERN,
        row,
        2,
        k::translation([0.0, 90.0, 0.0]),
    );
    check_sketched_hole(row, "矩形状パターンの写し");
    check_sketched_hole(turned_copy(new()), "円形状パターンの写し");
    check_sketched_hole(mirrored_copy(new()), "ミラーの写し");
    check_sketched_hole(turned_copy(mirrored_copy(new().moved())), "写しの写し");
}

/// 確かめること: 写した歯車の面をクリックしてあけた穴も同じ。
#[test]
fn holes_clicked_on_a_copied_gear_stay_after_the_teeth_change() {
    let t = turned_copy(mirrored_copy(Bench::new(ratchet())));
    check_clicked_holes(t, &COUNTS[..1], "写したつめ車");
}

/// y の向きに 90 mm おきに並べる矩形状パターン(3 個)の 2 つ目の写し。
fn row_copy(t: Bench) -> Bench {
    let row = json!({"direction": [0.0, 1.0, 0.0], "spacing": "90 mm", "count": "3"});
    let step = k::translation([0.0, 180.0, 0.0]);
    t.copied(kmb_cad_pattern::LINEAR_PATTERN, row, 2, step)
}

/// 写しを元と足し合わせるつめ車。
fn joined() -> Bench {
    Bench {
        join: true,
        ..Bench::new(ratchet())
    }
}

/// 確かめること: パターン・ミラーで写した歯車を元と足し合わせて 1 つのボディにしても、写しの面の
/// スケッチの点にあけた穴が、歯数を変えて選んだ写しから見て同じ所に残る。足し合わせた物をさらに写しても、
/// 動かした歯車を写しても同じ。
#[test]
fn a_hole_on_a_sketch_on_a_joined_copy_of_a_gear_stays_after_the_teeth_change() {
    let row = row_copy(joined().moved());
    check_sketched_hole(row, "動かした後に矩形状パターンで足し合わせた写し");
    check_sketched_hole(turned_copy(joined()), "円形状パターンで足し合わせた写し");
    check_sketched_hole(mirrored_copy(joined()), "ミラーで足し合わせた写し");
    // 足し合わせた 2 つを、間を空けてさらに写す
    let step = k::translation([0.0, 0.0, 200.0]);
    let up = json!({"direction": [0.0, 0.0, 1.0], "spacing": "200 mm", "count": "2"});
    let twice = mirrored_copy(joined()).copied(kmb_cad_pattern::LINEAR_PATTERN, up, 1, step);
    check_sketched_hole(twice, "足し合わせた写しの写し");
}

/// 確かめること: 足し合わせた写しの面をクリックしてあけた穴も同じ。
#[test]
fn holes_clicked_on_a_joined_copy_of_a_gear_stay_after_the_teeth_change() {
    check_clicked_holes(
        mirrored_copy(joined()),
        &COUNTS[..1],
        "足し合わせた写しのつめ車",
    );
}

/// 確かめること: 足し合わせた元の歯車の面では元の軸が原点になる(写しの軸と取り違えない)。
#[test]
fn a_hole_on_a_sketch_on_the_first_gear_of_a_joined_body_stays_after_the_teeth_change() {
    let mut t = row_copy(joined());
    t.mark = String::new();
    t.pose = k::IDENTITY;
    check_sketched_hole(t, "足し合わせた元のつめ車");
}

/// 確かめること: 軸の外の点を中心に大きさを変えた歯車の面でも、スケッチの点にあけた穴が、歯数を変えて
/// 歯車から見て同じ所に残る。大きくしても小さくしても、写した物でも同じ。
#[test]
fn a_hole_on_a_sketch_on_a_scaled_gear_stays_after_the_teeth_change() {
    let scaled = |s| Bench::new(ratchet()).scaled(s);
    check_sketched_hole(scaled(2.0), "2 倍のつめ車");
    check_sketched_hole(turned_copy(scaled(0.75)), "0.75 倍のつめ車の写し");
}

/// 確かめること: 大きさを変えた歯車の面をクリックしてあけた穴も同じ。倍率 1(形を置き直すだけ)でも同じ。
#[test]
fn holes_clicked_on_a_scaled_gear_stay_after_the_teeth_change() {
    for s in [2.0, 1.0] {
        let t = Bench::new(ratchet()).moved().scaled(s);
        check_clicked_holes(t, &COUNTS[..1], &format!("{s} 倍のつめ車"));
    }
}

/// 確かめること: 写しが元に重なって歯の並びが欠けた面では、歯車の軸と決めつけない。
#[test]
fn a_face_of_gears_overlapping_each_other_is_not_taken_as_a_gear() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は同じ平面で重なる歯車のブーリアンに失敗する");
    }
    let mut t = Bench::new(ratchet());
    let on_gear = |t: &Bench| {
        let pick = t.top();
        let cx = Context::new(t.doc.data(), &t.report, &t.reg, &t.k);
        kmb_interchange::gear_face(&cx, pick.feature, &pick.face).is_some()
    };
    assert!(on_gear(&t));
    let row = json!({"kind": "bodies", "bodies": [t.gear.0], "direction": [0.0, 1.0, 0.0],
        "spacing": "45 mm", "count": "2"});
    t.on = t.insert(kmb_cad_pattern::LINEAR_PATTERN, row);
    assert!(!on_gear(&t));
}

/// 確かめること: 部品として回して動かした歯車の面でも、スケッチの点にあけた穴と、面をクリックしてあけた
/// 穴が、歯数を変えて歯車から見て同じ所に残る。
#[test]
fn holes_on_a_gear_moved_as_a_part_stay_after_the_teeth_change() {
    let part = || {
        let mut t = Bench::new(ratchet());
        t.placed();
        t
    };
    check_sketched_hole(part(), "部品のつめ車");
    check_clicked_holes(part(), &COUNTS[..1], "部品のつめ車");
}

/// 確かめること: パターンで写した後に元の歯車を部品として動かしても、写しは動かず、写しの面のスケッチの
/// 点にあけた穴も同じ所に残る。
#[test]
fn a_copy_made_before_its_gear_moves_as_a_part_keeps_its_own_axis() {
    let mut t = turned_copy(Bench::new(ratchet()));
    t.move_part(t.gear, json!({"x": "-70 mm", "rx": "30 deg"}));
    check_sketched_hole(t, "元が後で動いたつめ車の写し");
}

/// 確かめること: 同じ歯車の部品を 2 か所に置いた時、どちらの面のスケッチも、選んだ置き場所の歯車の軸が
/// 原点になり、歯数を変えても動かない。元の部品を動かしても、元に穴を足しても、片方の置き場所を後で
/// 動かしても同じ。出現の形は元の部品で直すので、穴でなくスケッチの原点を見る。
#[test]
fn sketches_on_occurrences_of_a_gear_stay_on_the_axis_of_the_chosen_one() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は穴をあけた形を傾けて置き直す計算が終わらない");
    }
    let mut t = Bench::new(ratchet());
    t.placed();
    let clicked = json!({"point": t.world([3.3, 4.4]), "diameter": 2.0});
    t.run(
        &kmb_cad_hole::HoleCommands,
        kmb_cad_hole::HOLE_ON_FACE,
        clicked,
        None,
    );
    let turn = |by, axis, deg: f64| {
        k::mat_mul(
            &k::translation(by),
            &k::rotation([1.0, 2.0, 3.0], axis, deg.to_radians()),
        )
    };
    let places = [
        turn([80.0, 0.0, 5.0], [1.0, 0.0, 0.5], 50.0),
        turn([0.0, 90.0, -5.0], [0.2, 1.0, 0.0], -70.0),
    ];
    let of = kmb_core::BodyId::new(t.gear);
    let occs = places.map(|m| {
        let o = kmb_asm::Occurrence::new(of, &m);
        t.insert(kmb_asm::OCCURRENCE, serde_json::to_value(o).unwrap())
    });
    t.move_part(occs[1], json!({"x": "11 mm", "y": "-6 mm"}));
    let shift = k::translation([11.0, -6.0, 0.0]);
    let poses = [places[0], k::mat_mul(&shift, &places[1])];
    let sketches = occs.map(|o| {
        t.on = o;
        let on_face = kmb_sketch::SKETCH_ON_FACE;
        t.run(
            &kmb_sketch::SketchCommands::default(),
            on_face,
            json!({}),
            None,
        )[0]
    });
    for z in [14, 20, 12] {
        t.teeth(z);
        for ((occ, id), pose) in occs.iter().zip(sketches).zip(&poses) {
            t.on = *occ;
            let data = t.doc.data().feature(id).unwrap().data.clone();
            let plane = plane_of(&t, &serde_json::from_value(data).unwrap());
            let want = k::transform_point(pose, [0.0, 0.0, WIDTH]);
            let off = k::sub(plane.origin, want);
            assert!(
                k::dot(off, off).sqrt() < 1e-6,
                "{z} 枚の出現 {occ}: 原点 {:?}(望み {want:?})",
                plane.origin
            );
            assert!(t.warnings(id).is_empty(), "{:?}", t.warnings(id));
        }
    }
}

/// 確かめること: 輪郭の欄で中心を世界の原点からずらした歯車の面のスケッチの点にあけた穴も同じ。
#[test]
fn a_hole_on_a_sketch_on_an_off_center_gear_stays_after_the_teeth_change() {
    let mut t = Bench::new(Gear {
        x: "25 mm".into(),
        y: "-10 mm".into(),
        ..ratchet()
    });
    t.pose = k::translation([25.0, -10.0, 0.0]);
    check_sketched_hole(t, "中心をずらしたつめ車");
}

fn plane_of(t: &Bench, s: &Sketch) -> kmb_core::Plane {
    let kmb_sketch::SketchPlane::Face { face, origin, .. } = &s.plane else {
        panic!("面のスケッチでない: {:?}", s.plane);
    };
    kmb_sketch::face_plane(&*t.k, t.body(t.on), face, origin)
        .unwrap()
        .0
}

/// 辺の形(線は両端、円弧は中心と両端)。
type Shape = Vec<[f64; 2]>;

fn same(a: &Shape, b: &Shape) -> bool {
    let near = |p: &[f64; 2], q: &[f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6;
    let all = |b: &mut dyn Iterator<Item = &[f64; 2]>| a.iter().zip(b).all(|(p, q)| near(p, q));
    a.len() == b.len() && (all(&mut b.iter()) || (a.len() == 2 && all(&mut b.iter().rev())))
}

/// 歯の辺を写したスケッチを足し、写した要素の番号と元の辺の区間の名前(`t3:tip` など)を返す。
fn project(t: &mut Bench, parts: &[&str]) -> (FeatureId, Vec<(kmb_sketch::EntityId, String)>) {
    let mut s = Sketch::default();
    let made = parts
        .iter()
        .map(|part| {
            let r = tooth_ref(t, part).unwrap_or_else(|| panic!("{part} の辺が無い"));
            (s.add_projection(&r), (*part).to_string())
        })
        .collect();
    let id = t
        .doc
        .apply_edits(
            "写す",
            vec![kmb_core::Edit::Insert {
                type_id: kmb_sketch::SKETCH.into(),
                name: "写した歯の辺".into(),
                data: serde_json::to_value(&s).unwrap(),
            }],
        )
        .unwrap()[0];
    t.recompute();
    (id, made)
}

/// 今の歯車の上の端の面と、歯の区間 `part` の面の間の辺。
fn tooth_ref(t: &Bench, part: &str) -> Option<kmb_sketch::RefItem> {
    let side = format!("f{}:side:{part}", t.gear.0);
    let top = t.top().face;
    kmb_sketch::body_edge_refs(&*t.k, t.gear, t.body(t.gear), &kmb_core::Plane::XY)
        .into_iter()
        .find(|r| {
            matches!(&r.source, ProjectionSource::Edge { faces, .. }
                if faces.contains(&side) && faces.contains(&top))
        })
}

fn ref_shape(r: &kmb_sketch::RefItem) -> Shape {
    match r.shape {
        kmb_sketch::RefShape::Line(a, b) => vec![a, b],
        kmb_sketch::RefShape::Circle {
            center,
            arc: Some((s, e)),
            ..
        } => vec![center, s, e],
        ref other => panic!("歯の辺でない: {other:?}"),
    }
}

/// 再計算したスケッチの要素 `id` の形。
fn item_shape(t: &Bench, sketch: FeatureId, id: kmb_sketch::EntityId) -> Shape {
    let items = kmb_sketch::SketchItems::from_value(t.output(sketch, "items")).unwrap();
    match items
        .items
        .iter()
        .find(|i| i.entity == id)
        .expect("要素")
        .shape
    {
        kmb_sketch::ItemShape::Line { a, b } => vec![a, b],
        kmb_sketch::ItemShape::Arc { center, start, end } => vec![center, start, end],
        ref other => panic!("歯の辺でない: {other:?}"),
    }
}

/// 確かめること: 歯の辺を写した後で歯数を変えると、写した線は同じ名前の歯の辺にぴったり重なる。元の辺が
/// 無くなった(歯が減った・歯元のまっすぐな線が要らなくなった)線は、別の歯へ移らず写した時の形のまま残り、
/// 切れた参照として知らせる。45 枚では歯が大きく回り、まっすぐな線の向きが 90° より大きく変わる。
#[test]
fn projected_tooth_edges_follow_their_own_tooth_or_report() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない");
    }
    let mut t = Bench::new(Gear::default());
    let (id, made) = project(&mut t, &["t3:tip", "t5:rneck", "t11:l0", "t13:root"]);
    let before: Vec<Shape> = made.iter().map(|(e, _)| item_shape(&t, id, *e)).collect();
    for (z, lost) in [(20, vec![]), (45, vec!["t5:rneck"]), (12, vec!["t13:root"])] {
        t.teeth(z);
        let warnings = t.warnings(id);
        assert_eq!(
            warnings.len(),
            usize::from(!lost.is_empty()),
            "{warnings:?}"
        );
        for ((e, part), was) in made.iter().zip(&before) {
            let now = item_shape(&t, id, *e);
            let edge = tooth_ref(&t, part).map(|r| ref_shape(&r));
            assert_eq!(
                edge.is_none(),
                lost.contains(&part.as_str()),
                "{z} 枚の {part}"
            );
            let want = edge.as_ref().unwrap_or(was);
            assert!(same(&now, want), "{z} 枚の {part}: {now:?}(望み {want:?})");
            if edge.is_none() {
                assert!(
                    warnings[0].contains(&format!("写した要素 {e} の")),
                    "{warnings:?}"
                );
            }
        }
    }
}

/// 確かめること: 端の点を分け合う最後の歯と最初の歯の辺を写した後で歯数を増やすと、2 本はとなり合わなく
/// なる。つながったまま崩れた形や別の辺を出さず、スケッチを誤りにして止める。歯数を戻すと直る。
#[test]
fn projected_neighbours_that_part_stop_the_sketch_instead_of_bending() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない");
    }
    let mut t = Bench::new(Gear::default());
    let (id, made) = project(&mut t, &["t13:root", "t0:rfillet"]);
    let before: Vec<Shape> = made.iter().map(|(e, _)| item_shape(&t, id, *e)).collect();
    t.set_teeth(20);
    t.report = t.doc.recompute(&t.reg, &*t.k);
    assert!(
        matches!(t.report.feature(id), Some(FeatureStatus::Error { .. })),
        "{:?}",
        t.report.feature(id)
    );
    t.teeth(14);
    for ((e, part), was) in made.iter().zip(&before) {
        assert!(same(&item_shape(&t, id, *e), was), "{part} が戻らない");
    }
}

/// 確かめること: 歯 1 枚の縁(歯形の両側・歯先・歯底・隅の丸み)を全部写した後で歯数を変えると、どの線も
/// 同じ名前の辺にぴったり重なる。歯形を作る円弧の本数が減る歯数では、つながった線の一部だけ元の辺が無く
/// なって形を保てないので、その線を言って止める。
#[test]
fn a_whole_projected_tooth_follows_or_names_the_edges_that_cannot() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない");
    }
    let mut t = Bench::new(Gear::default());
    let flank = |side: char| (0..8).map(move |i| format!("t3:{side}{i}"));
    let ends = ["tip", "root", "lfillet", "rfillet", "lneck", "rneck"].map(|p| format!("t3:{p}"));
    let parts: Vec<String> = flank('l').chain(flank('r')).chain(ends).collect();
    let (id, made) = project(
        &mut t,
        &parts.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    t.teeth(20);
    assert!(t.warnings(id).is_empty(), "{:?}", t.warnings(id));
    for (e, part) in &made {
        let want = ref_shape(&tooth_ref(&t, part).unwrap());
        let now = item_shape(&t, id, *e);
        assert!(same(&now, &want), "{part}: {now:?}(望み {want:?})");
    }
    t.set_teeth(45);
    t.report = t.doc.recompute(&t.reg, &*t.k);
    let Some(FeatureStatus::Error { message, .. }) = t.report.feature(id) else {
        panic!("{:?}", t.report.feature(id))
    };
    let (e, _) = made.iter().find(|(_, part)| part == "t3:l7").unwrap();
    assert!(message.contains(&format!("{e}")), "{message}");
}

/// 確かめること: 最後の歯の歯底と最初の歯の隅の丸みは端の点を分け合う。両方を写してから歯数を 1 枚増やすと
/// 間に歯が入り、片方は元の辺に重ならない。どの写した線が元から離れたかを知らせ、スケッチは止めない。
/// 歯数を戻すと知らせは消える。
#[test]
fn a_projected_edge_pulled_off_its_source_is_reported() {
    if TestKernel::new().is_truck() {
        kmb_contract::skip!("truck は円の辺を返さない");
    }
    let mut t = Bench::new(Gear::default());
    let (id, made) = project(&mut t, &["t13:root", "t0:rfillet"]);
    assert!(t.warnings(id).is_empty(), "{:?}", t.warnings(id));
    t.teeth(15);
    let off: Vec<_> = made
        .iter()
        .filter(|(e, part)| {
            let want = ref_shape(&tooth_ref(&t, part).unwrap());
            !same(&item_shape(&t, id, *e), &want)
        })
        .collect();
    let warnings = t.warnings(id);
    let [(e, _)] = off[..] else {
        panic!("離れるのは片方だけ: {off:?} {warnings:?}")
    };
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains(&format!("写した要素 {e} が元の辺から離れています")),
        "{warnings:?}"
    );
    t.teeth(14);
    assert!(t.warnings(id).is_empty(), "{:?}", t.warnings(id));
}
