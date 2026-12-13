//! 時計塔の機械の見本。歯車の機能を一通り使い、1 つのジョイント(分の軸)を回すと全部が動く。
//!
//! - 輪列: 平歯車 3 段(12→24、12→36、15→30)で、分の軸 1 回りで時の針が 1/12 回り(逆の向き)。
//!   2 段目と 3 段目の歯車は前の段の大きい歯車と同じ軸に重ね、1 つのジョイントで一緒に回す。
//! - 遊星の組: 太陽 12・遊星 12 が 3 つ・外輪 36(内歯車)と腕。外輪は止め、太陽を回すと腕が 1/4 回る。
//! - 直角のかさ歯車の組(20 と 20)。
//! - ウォーム(2 条)とホイール(24 枚)の巻き上げと、ホイールと同じ軸のつめ車とつめ。
//! - がんぎ車とアンカーと振り子。がんぎ車は分の軸の 1 回りで 1 歯ずつ送る(段送り)。
//!
//! 形とジョイントはデータで置き、動きのつなぎは画面と同じ操作(歯車をかみ合わせる・遊星の組を
//! つなぐ・機構の動きを結ぶ・ジョイントの動きを結ぶ・ジョイントの動き)を順に実行して付ける
//! (つなぎのデータを直に書かない)。操作を実行するのでモジュールの一式を受け取る。

use crate::sample::{DocBuilder, SketchBuilder};
use kmb_asm::anim::DRIVE;
use kmb_asm::gear_mesh::GEAR_MESH;
use kmb_asm::joint::JOINT;
use kmb_asm::mech_link::MECH_LINK;
use kmb_asm::motion_link::MOTION_LINK;
use kmb_asm::planetary::PLANETARY_LINK;
use kmb_cad_gear::{GEAR, GEAR_BODY};
use kmb_core::{Context, Document, FeatureId, FeatureStatus, Modules, Outcome, RecomputeReport};
use serde_json::{Value, json};

/// 見本の中の主な機能(試験と画面の台本が使う)。
pub struct ClockTower {
    pub doc: Document,
    /// 分の軸のジョイント(全部の動きの元)
    pub minute: FeatureId,
    /// 時の針と時の車を回すジョイント
    pub hour: FeatureId,
    /// 時の針のボディ
    pub hour_hand: FeatureId,
    /// 遊星の組の腕のジョイント
    pub carrier: FeatureId,
    /// がんぎ車のジョイント
    pub escape: FeatureId,
    /// ホイールとつめ車のジョイント
    pub winding: FeatureId,
}

/// 輪列の歯車のモジュール(mm)と歯の幅。
const MODULE: &str = "1 mm";
const WIDTH: &str = "3 mm";
/// 歯面が重ならないよう歯を少し薄くする転位係数(外歯)。内歯車は逆の符号。
const SHIFT: &str = "-0.05";
/// がんぎ車の歯数・外径(mm)・抱える歯の数(既定 7.5)。アンカーの支点は中心から +Y へ R / cos(θ/2)。
const ESCAPE_TEETH: f64 = 30.0;
const ESCAPE_DIAMETER: f64 = 40.0;
const EMBRACED: f64 = 7.5;
/// アニメーションの段(分の軸を 2 回り)の長さ(秒)。
const DRIVE_SECONDS: f64 = 20.0;
/// がんぎ車の中心。
const ESCAPE_AT: [f64; 2] = [80.0, 100.0];

/// 回転のジョイント(軸 `axis`、`at` を通る)のデータ。`bodies` を一緒に回す。
fn joint(bodies: &[FeatureId], at: [f64; 3], axis: [f64; 3]) -> Value {
    json!({
        "kind": "revolute",
        "moving": {"kind": "body", "root": bodies[0].0},
        "bodies": bodies.iter().map(|b| b.0).collect::<Vec<_>>(),
        "origin": at,
        "axis": axis,
    })
}

const Z: [f64; 3] = [0.0, 0.0, 1.0];

/// 歯車の輪郭と、そのボディ。(輪郭, ボディ)。
fn gear(b: &mut DocBuilder, name: &str, outline: Value, body: Value) -> (FeatureId, FeatureId) {
    let o = b.feature(GEAR, &format!("{name}の輪郭"), outline);
    let mut body = body;
    body["gear"] = json!(o.0);
    (o, b.feature(GEAR_BODY, name, body))
}

/// 輪列の平歯車(XY に平行な平面 `plane` の上、中心 `x`・`y`)。
fn spur(b: &mut DocBuilder, name: &str, teeth: u32, plane: Value, at: [f64; 2]) -> FeatureId {
    gear(
        b,
        name,
        json!({"plane": plane, "module": MODULE, "teeth": teeth.to_string(),
               "profile_shift": SHIFT, "x": mm(at[0]), "y": mm(at[1])}),
        json!({"width": WIDTH}),
    )
    .1
}

fn mm(v: f64) -> String {
    format!("{v} mm")
}

/// XY の上の長方形(左下 `x`・`y`、幅 `w`・高さ `h`)を、Z = `from` から `depth` だけ押し出したボディ。
fn plate(b: &mut DocBuilder, name: &str, rect: [f64; 4], from: f64, depth: &str) -> FeatureId {
    let [x, y, w, h] = rect;
    let mut s = SketchBuilder::xy();
    let o = s.fixed_point(x, y);
    s.rectangle(o, &mm(w), &mm(h), rect);
    extrude(b, name, s, from, depth)
}

fn extrude(b: &mut DocBuilder, name: &str, s: SketchBuilder, from: f64, depth: &str) -> FeatureId {
    let sk = b.sketch(&format!("{name}のスケッチ"), s);
    b.feature(
        kmb_cad_extrude::EXTRUDE,
        name,
        kmb_cad_extrude::Extrude {
            profile: Some(sk),
            distance: depth.into(),
            start: kmb_cad_extrude::Start::Offset,
            start_offset: Some(mm(from)),
            ..Default::default()
        },
    )
}

/// Z = `z` の作業平面(原点の XY 平面からのオフセット)。歯車の輪郭の平面の欄に入れる値を返す。
fn level(b: &mut DocBuilder, z: f64) -> Value {
    let f = b.feature(
        kmb_cad_datum::DATUM_PLANE,
        &format!("Z {z} mm の平面"),
        json!({"method": "offset", "base": {"kind": "xy"}, "distance": mm(z)}),
    );
    json!({"kind": "datum", "feature": f.0})
}

/// アンカーの支点(がんぎ車の中心から +Y)。
pub fn anchor_pivot() -> [f64; 2] {
    let half = EMBRACED * std::f64::consts::PI / ESCAPE_TEETH;
    [
        ESCAPE_AT[0],
        ESCAPE_AT[1] + ESCAPE_DIAMETER / 2.0 / half.cos(),
    ]
}

/// 時計塔の機械の見本。操作が断ったり再計算が誤りになったりしたら、その理由。
pub fn clock_tower(modules: &Modules) -> Result<ClockTower, String> {
    let mut b = DocBuilder::new();
    let xy = json!({"kind": "origin_xy"});
    let l1 = level(&mut b, 4.0);
    let l2 = level(&mut b, 8.0);

    // 輪列: 分の車 → (24 と 12 の重ね車) → (36 と 15 の重ね車) → 時の車と時の針
    let a = spur(&mut b, "分の車", 12, xy.clone(), [0.0, 0.0]);
    let b24 = spur(&mut b, "2 番車", 24, xy.clone(), [18.0, 0.0]);
    let c12 = spur(&mut b, "2 番かな", 12, l1.clone(), [18.0, 0.0]);
    let d36 = spur(&mut b, "3 番車", 36, l1.clone(), [18.0, 24.0]);
    let e15 = spur(&mut b, "3 番かな", 15, l2.clone(), [18.0, 24.0]);
    let f30 = spur(&mut b, "時の車", 30, l2.clone(), [-4.5, 24.0]);
    let hand = plate(&mut b, "時の針", [-6.0, 24.0, 3.0, 25.0], 12.0, "1.5 mm");

    // がんぎ車とアンカーと振り子
    let esc_outline = json!({"kind": "escape_wheel", "teeth": ESCAPE_TEETH.to_string(),
        "escape_diameter": mm(ESCAPE_DIAMETER), "x": mm(ESCAPE_AT[0]), "y": mm(ESCAPE_AT[1])});
    let (esc_o, esc) = gear(&mut b, "がんぎ車", esc_outline, json!({"width": WIDTH}));
    let anchor = b.feature(
        GEAR_BODY,
        "アンカー",
        json!({"gear": esc_o.0, "part": "anchor", "width": WIDTH}),
    );
    let pivot = anchor_pivot();
    let pendulum = plate(
        &mut b,
        "振り子",
        [pivot[0] - 2.0, 40.0, 4.0, pivot[1] - 40.0],
        4.0,
        "3 mm",
    );

    // 遊星の組(中心 (80, 0))。遊星は 0・120・240 deg、腕は下の円板
    let c = [80.0, 0.0];
    let sun = spur(&mut b, "太陽", 12, xy.clone(), c);
    let planets: Vec<(FeatureId, [f64; 2])> = (0..3)
        .map(|i| {
            let t = (120.0 * i as f64).to_radians();
            let at = [c[0] + 12.0 * t.cos(), c[1] + 12.0 * t.sin()];
            let (_, body) = gear(
                &mut b,
                &format!("遊星 {}", i + 1),
                json!({"module": MODULE, "teeth": "12", "profile_shift": SHIFT,
                       "x": mm(at[0]), "y": mm(at[1]), "phase": "15 deg"}),
                json!({"width": WIDTH}),
            );
            (body, at)
        })
        .collect();
    let (_, ring) = gear(
        &mut b,
        "外輪",
        json!({"kind": "internal", "module": MODULE, "teeth": "36", "outer_diameter": "44 mm",
               "profile_shift": "0.05", "x": mm(c[0]), "y": mm(c[1])}),
        json!({"width": WIDTH}),
    );
    let carrier = {
        let mut s = SketchBuilder::xy();
        let o = s.fixed_point(c[0], c[1]);
        s.circle(o, "30 mm", 15.0);
        extrude(&mut b, "腕", s, -4.0, "3 mm")
    };

    // 直角のかさ歯車(1 つ目は XY、2 つ目は YZ。円錐の頂点は 1 つ目の中心から +Z へ 10 mm)
    let bevel = |plane: &str, x: f64, y: f64| {
        json!({"kind": "bevel", "plane": {"kind": plane}, "teeth": "20", "mate_teeth": "20",
               "profile_shift": "-0.1", "x": mm(x), "y": mm(y)})
    };
    let (_, bevel1) = gear(
        &mut b,
        "かさ歯車 1",
        bevel("origin_xy", 10.0, -60.0),
        json!({}),
    );
    let (_, bevel2) = gear(
        &mut b,
        "かさ歯車 2",
        bevel("origin_yz", -60.0, 10.0),
        json!({}),
    );

    // 巻き上げ: ウォーム(X の向きの軸、Y = 130・Z = 4)とホイール、同じ軸のつめ車(Z = 12)とつめ
    let (_, worm) = gear(
        &mut b,
        "ウォーム",
        json!({"kind": "worm", "plane": {"kind": "origin_yz"}, "module": "2 mm", "starts": "2",
               "worm_diameter": "20 mm", "worm_length": "30 mm", "x": "130 mm", "y": "4 mm"}),
        json!({"direction": "symmetric"}),
    );
    let wheel_at = [0.0, 96.0];
    let (_, wheel) = gear(
        &mut b,
        "ホイール",
        json!({"kind": "worm_wheel", "module": "2 mm", "teeth": "24", "starts": "2",
               "worm_diameter": "20 mm", "profile_shift": SHIFT,
               "x": mm(wheel_at[0]), "y": mm(wheel_at[1])}),
        json!({"width": "8 mm"}),
    );
    let l3 = level(&mut b, 12.0);
    let (ratchet_o, ratchet) = gear(
        &mut b,
        "つめ車",
        json!({"kind": "ratchet", "plane": l3, "teeth": "12", "wheel_diameter": "36 mm",
               "x": mm(wheel_at[0]), "y": mm(wheel_at[1])}),
        json!({"width": WIDTH}),
    );
    let pawl = b.feature(
        GEAR_BODY,
        "つめ",
        json!({"gear": ratchet_o.0, "part": "mate", "width": WIDTH}),
    );

    // ジョイント(連動元をタイムラインで前に置く)
    let at3 = |p: [f64; 2], z: f64| [p[0], p[1], z];
    let mut minute_joint = joint(&[a], [0.0; 3], Z);
    minute_joint["angle_min"] = json!("0 deg");
    minute_joint["angle_max"] = json!("720 deg");
    let j_a = b.feature(JOINT, "分の軸", minute_joint);
    b.feature(JOINT, "2 番の軸", joint(&[b24, c12], [18.0, 0.0, 0.0], Z));
    b.feature(JOINT, "3 番の軸", joint(&[d36, e15], [18.0, 24.0, 0.0], Z));
    let j_f = b.feature(JOINT, "時の軸", joint(&[f30, hand], [-4.5, 24.0, 0.0], Z));
    let j_esc = b.feature(JOINT, "がんぎ車の軸", joint(&[esc], at3(ESCAPE_AT, 0.0), Z));
    b.feature(
        JOINT,
        "アンカーの軸",
        joint(&[anchor, pendulum], at3(pivot, 0.0), Z),
    );
    let j_sun = b.feature(JOINT, "太陽の軸", joint(&[sun], at3(c, 0.0), Z));
    let j_ring = b.feature(JOINT, "外輪の軸", joint(&[ring], at3(c, 0.0), Z));
    // 腕のジョイントは腕に乗る遊星も一緒に回し、遊星のジョイントはその上で自転する(土台が腕)
    let riders: Vec<FeatureId> = std::iter::once(carrier)
        .chain(planets.iter().map(|(p, _)| *p))
        .collect();
    let j_carrier = b.feature(JOINT, "腕の軸", joint(&riders, at3(c, 0.0), Z));
    let j_planets: Vec<FeatureId> = planets
        .iter()
        .enumerate()
        .map(|(i, (body, at))| {
            let mut j = joint(&[*body], at3(*at, 0.0), Z);
            j["base"] = json!({"kind": "body", "root": carrier.0});
            j["follows"] = json!([j_carrier.0]);
            b.feature(JOINT, &format!("遊星 {} の軸", i + 1), j)
        })
        .collect();
    let j_b1 = b.feature(
        JOINT,
        "かさ歯車 1 の軸",
        joint(&[bevel1], [10.0, -60.0, 0.0], Z),
    );
    b.feature(
        JOINT,
        "かさ歯車 2 の軸",
        joint(&[bevel2], [0.0, -60.0, 10.0], [1.0, 0.0, 0.0]),
    );
    let j_worm = b.feature(
        JOINT,
        "ウォームの軸",
        joint(&[worm], [0.0, 130.0, 4.0], [1.0, 0.0, 0.0]),
    );
    let j_wheel = b.feature(
        JOINT,
        "巻き上げの軸",
        joint(&[wheel, ratchet], at3(wheel_at, 0.0), Z),
    );

    let mut t = Runner::new(b.finish("時計塔の機械"), modules)?;
    // つめの支点は輪郭が形から決めるので、計算した輪郭の支点の穴の中心にジョイントを置く
    let pawl_at = t.pawl_pivot(ratchet_o)?;
    t.insert(JOINT, "つめの軸", joint(&[pawl], pawl_at, Z))?;
    // 輪列を歯車のかみ合わせでつなぐ(後ろの軸が前の軸に連動し、回す角も合う)
    for (g1, g2) in [(a, b24), (c12, d36), (e15, f30)] {
        t.run(GEAR_MESH, json!({"gear": g1.0, "other": g2.0}))?;
    }
    // がんぎ車は分の軸の 1 回りで 1 歯
    t.run(
        MECH_LINK,
        json!({"mechanism": esc.0, "joint": j_a.0, "other": j_esc.0}),
    )?;
    // 遊星の組: 太陽を分の軸の 1/3 で回し、外輪は止め、腕と遊星を遊星の組の式でつなぐ
    t.run(
        MOTION_LINK,
        json!({"joint": j_a.0, "other": j_sun.0, "lead": "360 deg", "follow": "120 deg"}),
    )?;
    t.run(
        PLANETARY_LINK,
        json!({"sun": j_sun.0, "carrier": j_carrier.0, "ring": j_ring.0, "planet": j_planets[0].0,
               "sun_teeth": 12, "ring_teeth": 36, "planet_teeth": 12}),
    )?;
    for p in &j_planets[1..] {
        t.run(MOTION_LINK, json!({"joint": j_planets[0].0, "other": p.0}))?;
    }
    // かさ歯車は分の軸の 1/3、ウォームは分の軸と同じだけ回す
    t.run(
        MOTION_LINK,
        json!({"joint": j_a.0, "other": j_b1.0, "lead": "360 deg", "follow": "120 deg"}),
    )?;
    t.run(GEAR_MESH, json!({"gear": bevel1.0, "other": bevel2.0}))?;
    t.run(MOTION_LINK, json!({"joint": j_a.0, "other": j_worm.0}))?;
    t.run(GEAR_MESH, json!({"gear": worm.0, "other": wheel.0}))?;
    // アニメーション: 分の軸を 0 から 720 deg(2 回り)へ回す段
    t.run(DRIVE, json!({"joint": j_a.0}))?;
    // 時の針の動きが見えるよう、段の長さを段の帯の「長さ」と同じ変更で 20 秒にする
    t.set_seconds(DRIVE_SECONDS)?;
    let mut doc = t.doc;
    doc.clear_history();
    Ok(ClockTower {
        doc,
        minute: j_a,
        hour: j_f,
        hour_hand: hand,
        carrier: j_carrier,
        escape: j_esc,
        winding: j_wheel,
    })
}

/// 時計塔の機械の見本の文書(利用者の見本の一覧が使う)。
pub fn clock_tower_document(modules: &Modules) -> Document {
    match clock_tower(modules) {
        Ok(c) => c.doc,
        Err(e) => panic!("時計塔の機械の見本を組めません: {e}"),
    }
}

/// 文書を計算し直しながら操作を順に実行する(機構の見本も使う)。
pub(crate) struct Runner<'a> {
    pub(crate) doc: Document,
    pub(crate) modules: &'a Modules,
    pub(crate) report: RecomputeReport,
}

impl<'a> Runner<'a> {
    pub(crate) fn new(doc: Document, modules: &'a Modules) -> Result<Self, String> {
        let mut r = Runner {
            doc,
            modules,
            report: RecomputeReport::default(),
        };
        r.recompute()?;
        Ok(r)
    }

    fn recompute(&mut self) -> Result<(), String> {
        self.report = self
            .doc
            .recompute(&self.modules.registry, self.modules.kernel.as_ref());
        for f in &self.report.features {
            if !matches!(f.status, FeatureStatus::Ok { .. }) {
                let name = self
                    .doc
                    .data()
                    .feature(f.id)
                    .map_or(String::new(), |e| e.name.clone());
                return Err(format!("{name}: {:?}", f.status));
            }
        }
        Ok(())
    }

    /// つめ車の輪郭 `outline` が出すつめの支点の穴の中心(世界座標)。
    fn pawl_pivot(&self, outline: FeatureId) -> Result<[f64; 3], String> {
        let cx = Context::new(
            self.doc.data(),
            &self.report,
            &self.modules.registry,
            &self.modules.kernel,
        );
        let mate = cx
            .output(outline, kmb_cad_gear::MATE_OUTPUT)
            .and_then(<kmb_cad_gear::MateParts as kmb_core::Payload>::from_value)
            .ok_or("つめ車の輪郭がつめを出しません")?;
        let p = &mate.profile;
        p.regions
            .iter()
            .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
            .flat_map(|l| &l.edges)
            .find(|e| e.name == "pawl:pivot")
            .and_then(|e| match e.segment {
                kmb_core::kernel::Segment::Circle { center, .. }
                | kmb_core::kernel::Segment::Arc { center, .. } => Some(center),
                _ => None,
            })
            .map(|c| {
                let pl = &p.plane;
                [0, 1, 2].map(|i| pl.origin[i] + c[0] * pl.x_axis[i] + c[1] * pl.y_axis[i])
            })
            .ok_or_else(|| "つめの支点の穴が見つかりません".into())
    }

    /// 機能 `id` の出力 `key` の諸元。
    pub(crate) fn output<T: kmb_core::Payload>(
        &self,
        id: FeatureId,
        key: &str,
    ) -> Result<T, String> {
        let cx = Context::new(
            self.doc.data(),
            &self.report,
            &self.modules.registry,
            &self.modules.kernel,
        );
        cx.output(id, key)
            .and_then(T::from_value)
            .ok_or_else(|| format!("機能 {} が {key} を出しません", id.0))
    }

    /// ボディ `root` の今の外形の箱(最小, 最大)。
    pub(crate) fn bounds(&self, root: FeatureId) -> Result<([f64; 3], [f64; 3]), String> {
        let data = self.doc.data();
        let reg = &self.modules.registry;
        let shape = kmb_core::visible_bodies(data, reg, &self.report)
            .into_iter()
            .find(|(id, _)| kmb_core::body_root(data, reg, *id) == root)
            .ok_or_else(|| format!("機能 {} のボディが見えません", root.0))?
            .1;
        self.modules.kernel.bounds(shape).map_err(|e| e.to_string())
    }

    /// アニメーションの段の長さを全部 `seconds` 秒にする。
    pub(crate) fn set_seconds(&mut self, seconds: f64) -> Result<(), String> {
        let data = self.doc.data();
        let steps = kmb_interchange::animation::steps(data)
            .into_iter()
            .map(|mut s| {
                s.seconds = seconds;
                s
            })
            .collect();
        let edit = kmb_interchange::animation::set_steps(data, steps)?;
        self.doc
            .apply_edits("段の長さ", vec![edit])
            .map_err(|e| e.to_string())?;
        self.recompute()
    }

    /// 機能を 1 つ足して計算し直す(動きのつなぎを持たない物だけ)。
    pub(crate) fn insert(&mut self, type_id: &str, name: &str, data: Value) -> Result<(), String> {
        self.doc
            .apply_edits(
                name,
                vec![kmb_core::Edit::Insert {
                    type_id: type_id.into(),
                    name: name.into(),
                    data,
                }],
            )
            .map_err(|e| format!("{name}: {e}"))?;
        self.recompute()
    }

    pub(crate) fn run(&mut self, id: &str, args: Value) -> Result<(), String> {
        self.run_on(id, args, None)
    }

    /// 機能 `selected` を選んだ状態で操作を実行する(右クリックの操作)。
    pub(crate) fn run_on(
        &mut self,
        id: &str,
        args: Value,
        selected: Option<FeatureId>,
    ) -> Result<(), String> {
        let cx = Context {
            args: &args,
            selected,
            ..Context::new(
                self.doc.data(),
                &self.report,
                &self.modules.registry,
                &self.modules.kernel,
            )
        };
        match self.modules.extensions.run(id, &cx) {
            Ok(Outcome::Change { label, edits }) => {
                self.doc
                    .apply_edits(&label, edits)
                    .map_err(|e| format!("{id}: {e}"))?;
                self.recompute()
            }
            Ok(_) => Err(format!("{id}: 文書を変えませんでした")),
            Err(e) => Err(format!("{id}: {e}")),
        }
    }
}
