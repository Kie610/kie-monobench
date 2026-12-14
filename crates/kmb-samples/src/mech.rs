//! 歯車以外の機構の見本。1 つのジョイント(カムの軸)を回すと全部が動く。X の向きに 5 つの組を並べる。
//!
//! - カムで槌を持ち上げる組: カム(ローラーの直動の従節)と、従節の上の槌の頭。従節はカムの線図どおりに
//!   上がり下がりする。
//! - 自在継手で角のついた軸を回す組: 入力のヨーク・十字・出力のヨーク(交わる角 20 deg)。出力の軸は
//!   不等速で回り、十字は入力のピンの軸のまわりに振れる。
//! - かみ合いクラッチで入り切りする組: 上の入力の軸と動く側、下の出力の軸と固定の側。動く側を下へ
//!   入りの量だけ動かすと、出力の軸が入力の軸と一緒に回る。切りでは出力の軸が止まる。
//! - 鎖車 2 つ(12 と 18)に鎖を掛けた組: 鎖の環は環ごとのボディにし、車の回転に合わせて進む。
//! - ベルト車 2 つ(径 60 と 40)に平ベルトを掛けた組: ベルトの外の印が車の回転に合わせて進む。
//!
//! 形とジョイントはデータで置き、動きのつなぎは画面と同じ操作(機構の動きを結ぶ・クラッチで入り切り
//! する・鎖の環を別のボディに分ける・巻き掛けでつなぐ・経路に沿って動かす・ジョイントの動きを結ぶ・
//! ジョイントの動き)を順に実行して付ける(つなぎのデータを直に書かない)。

use crate::clock::Runner;
use crate::sample::{DocBuilder, SketchBuilder};
use kmb_asm::anim::DRIVE;
use kmb_asm::gear_mesh::BELT_LINK as WHEEL_LINK;
use kmb_asm::joint::JOINT;
use kmb_asm::mech_link::MECH_LINK;
use kmb_asm::motion_link::MOTION_LINK;
use kmb_asm::path_joint::{CLUTCH_LINK, PATH_JOINT_ADD};
use kmb_cad_gear::mech::cam::{CAM, FOLLOWER_BODY};
use kmb_cad_gear::mech::clutch::{CLUTCH, CLUTCH_MOVING};
use kmb_cad_gear::mech::universal::{JOINT as UNIVERSAL, JOINT_PART as UNIVERSAL_PART};
use kmb_cad_gear::mech::wrap::{BELT, SPLIT_LINKS};
use kmb_cad_gear::{GEAR, GEAR_BODY};
use kmb_core::{Document, FeatureId, Modules};
use kmb_interchange::gear::{COUPLING_OUTPUT, CouplingSpec};
use serde_json::{Value, json};

/// 見本の中の主な機能(試験と画面の台本が使う)。
pub struct Mechanisms {
    pub doc: Document,
    /// カムの軸(全部の動きの元)
    pub cam_shaft: FeatureId,
    /// カム
    pub cam: FeatureId,
    /// 従節と槌の頭を上下させるスライダ
    pub follower: FeatureId,
    /// 従節のボディ
    pub follower_body: FeatureId,
    /// 自在継手(入力のヨーク)
    pub universal: FeatureId,
    /// 自在継手の入力・十字・出力の軸
    pub universal_in: FeatureId,
    pub universal_cross: FeatureId,
    pub universal_out: FeatureId,
    /// クラッチの入力の軸・シフト・出力の軸
    pub clutch_in: FeatureId,
    pub clutch_shift: FeatureId,
    pub clutch_out: FeatureId,
    /// クラッチの入りの量(mm。シフトを -この値 にすると入る)
    pub clutch_travel: f64,
    /// 鎖(1 つ目の環のボディ。2 つ目からは環のボディの機能)
    pub chain: FeatureId,
    /// 鎖車の 2 つの軸
    pub sprockets: [FeatureId; 2],
    /// ベルト車の 2 つの軸
    pub pulleys: [FeatureId; 2],
}

const Z: [f64; 3] = [0.0, 0.0, 1.0];
/// 組の中心の X(mm)。
const CAM_AT: f64 = 0.0;
const UNIVERSAL_AT: f64 = 150.0;
const CLUTCH_AT: f64 = 300.0;
const CHAIN_AT: [f64; 2] = [450.0, 560.0];
const BELT_AT: [f64; 2] = [720.0, 840.0];
/// 自在継手の交わる角(deg)と、入力の軸の端から十字の中心までの長さ(mm)。
const SHAFT_ANGLE: f64 = 20.0;
const YOKE_LENGTH: f64 = 50.0;
/// カムの変位の線図(12 mm 上げて止め、下げて止める)。
pub const CAM_DIAGRAM: &str =
    "上がり 120 deg 12 mm サイクロイド, 止まり 60 deg, 下がり 120 deg サイクロイド, 止まり 60 deg";
/// クラッチの軸の径と長さ(mm)。円板の穴(径 16)の中に、触れずに入れる。
const CLUTCH_SHAFT: f64 = 12.0;
/// アニメーションの段の長さ(秒)。
const DRIVE_SECONDS: f64 = 10.0;

fn mm(v: f64) -> String {
    format!("{v} mm")
}

/// 回転かスライダのジョイント(軸 `axis`、`at` を通る)のデータ。`bodies` を一緒に動かす。
fn joint(kind: &str, bodies: &[FeatureId], at: [f64; 3], axis: [f64; 3]) -> Value {
    json!({
        "kind": kind,
        "moving": {"kind": "body", "root": bodies[0].0},
        "bodies": bodies.iter().map(|b| b.0).collect::<Vec<_>>(),
        "origin": at,
        "axis": axis,
    })
}

/// 土台 `base` に乗り、ジョイント `follows` と一緒に動くジョイント。
fn riding(mut j: Value, base: FeatureId, follows: FeatureId) -> Value {
    j["base"] = json!({"kind": "body", "root": base.0});
    j["follows"] = json!([follows.0]);
    j
}

/// XY の上の長方形 [x0, y0, x1, y1] を Z = `from` から `depth` だけ押し出したボディ。
fn block(b: &mut DocBuilder, name: &str, r: [f64; 4], from: f64, depth: f64) -> FeatureId {
    let mut s = SketchBuilder::xy();
    let o = s.fixed_point(r[0], r[1]);
    s.rectangle(
        o,
        &mm(r[2] - r[0]),
        &mm(r[3] - r[1]),
        [r[0], r[1], r[2] - r[0], r[3] - r[1]],
    );
    extrude(b, name, s, from, depth)
}

/// XY の上の円(中心 `c`、径 `d`)を Z = `from` から `depth` だけ押し出したボディ。
fn rod(b: &mut DocBuilder, name: &str, c: [f64; 2], d: f64, from: f64, depth: f64) -> FeatureId {
    let mut s = SketchBuilder::xy();
    let p = s.fixed_point(c[0], c[1]);
    s.circle(p, &mm(d), d / 2.0);
    extrude(b, name, s, from, depth)
}

fn extrude(b: &mut DocBuilder, name: &str, s: SketchBuilder, from: f64, depth: f64) -> FeatureId {
    let sk = b.sketch(&format!("{name}のスケッチ"), s);
    b.feature(
        kmb_cad_extrude::EXTRUDE,
        name,
        kmb_cad_extrude::Extrude {
            profile: Some(sk),
            distance: mm(depth),
            start: kmb_cad_extrude::Start::Offset,
            start_offset: Some(mm(from)),
            ..Default::default()
        },
    )
}

/// 歯車の種類の車(輪郭とボディ)。ボディを返す。
fn wheel(b: &mut DocBuilder, name: &str, outline: Value, width: &str) -> FeatureId {
    let o = b.feature(GEAR, &format!("{name}の輪郭"), outline);
    b.feature(GEAR_BODY, name, json!({"gear": o.0, "width": width}))
}

/// カムと従節(従節は +Y へ上下する)。(カム, 従節のボディ)
fn cam_parts(b: &mut DocBuilder) -> (FeatureId, FeatureId) {
    let cam = b.feature(
        CAM,
        "カム",
        json!({"x": mm(CAM_AT), "y": "0 mm", "base_radius": "20 mm", "tip": "roller",
               "roller_radius": "4 mm", "width": "5 mm", "diagram": CAM_DIAGRAM}),
    );
    let follower = b.feature(
        FOLLOWER_BODY,
        "従節",
        json!({"cam": cam.0, "width": "5 mm"}),
    );
    (cam, follower)
}

/// ベルト車 2 つと平ベルト。(ベルト車 60, ベルト車 40, ベルト)
fn belt_parts(b: &mut DocBuilder) -> (FeatureId, FeatureId, FeatureId) {
    let pulley = |b: &mut DocBuilder, name: &str, d: f64, x: f64| {
        wheel(
            b,
            name,
            json!({"kind": "flat_pulley", "pulley_diameter": mm(d), "pulley_width": "10 mm",
                   "x": mm(x)}),
            "10 mm",
        )
    };
    let p1 = pulley(b, "ベルト車 60", 60.0, BELT_AT[0]);
    let p2 = pulley(b, "ベルト車 40", 40.0, BELT_AT[1]);
    let belt = b.feature(BELT, "ベルト", json!({"wheels": [p1.0, p2.0]}));
    (p1, p2, belt)
}

/// 外形の箱(最小, 最大)。
type Bounds = ([f64; 3], [f64; 3]);

/// 形から位置の決まる槌の頭とベルトの印の置き場所。従節とベルトだけの文書を 1 度計算して、従節の
/// 上の端(Y)と、ベルトの外形の箱を測る。
fn measure(modules: &Modules) -> Result<(f64, Bounds), String> {
    let mut b = DocBuilder::new();
    let (_, follower) = cam_parts(&mut b);
    let (_, _, belt) = belt_parts(&mut b);
    let t = Runner::new(b.finish("寸法を測る"), modules)?;
    Ok((t.bounds(follower)?.1[1], t.bounds(belt)?))
}

/// 機構の見本。操作が断ったり再計算が誤りになったりしたら、その理由。
pub fn mechanisms(modules: &Modules) -> Result<Mechanisms, String> {
    let (follower_top, (belt_lo, belt_hi)) = measure(modules)?;
    let mut b = DocBuilder::new();

    // カムと従節と槌の頭(従節の上の端から少し離し、従節と一緒に上下させる)
    let (cam, follower_body) = cam_parts(&mut b);
    let head = block(
        &mut b,
        "槌の頭",
        [
            CAM_AT - 12.0,
            follower_top + 0.5,
            CAM_AT + 12.0,
            follower_top + 14.5,
        ],
        0.0,
        5.0,
    );

    // 自在継手(入力の軸は Z、十字の中心は Z = ヨークの長さ、出力の軸は +X の側へ傾く)
    let uj = b.feature(
        UNIVERSAL,
        "自在継手",
        json!({"x": mm(UNIVERSAL_AT), "y": "0 mm", "yoke_length": mm(YOKE_LENGTH),
               "shaft_angle": format!("{SHAFT_ANGLE} deg")}),
    );
    let cross = b.feature(
        UNIVERSAL_PART,
        "十字",
        json!({"joint": uj.0, "part": "cross"}),
    );
    let out_yoke = b.feature(
        UNIVERSAL_PART,
        "出力のヨーク",
        json!({"joint": uj.0, "part": "output_yoke"}),
    );

    // クラッチ(固定の側は Z 0〜8、動く側は 9〜17。どちらも穴の径 16)。軸は穴の中に触れずに入れ、
    // 入れた時(動く側が 4 mm 下がる)にも入力の軸の下の端が出力の軸に届かない長さにする
    let clutch = b.feature(CLUTCH, "クラッチ", json!({"x": mm(CLUTCH_AT), "y": "0 mm"}));
    let moving = b.feature(
        CLUTCH_MOVING,
        "クラッチの動く側",
        json!({"clutch": clutch.0}),
    );
    let at = [CLUTCH_AT, 0.0];
    let in_shaft = rod(&mut b, "クラッチの入力の軸", at, CLUTCH_SHAFT, 10.0, 50.0);
    let out_shaft = rod(&mut b, "クラッチの出力の軸", at, CLUTCH_SHAFT, -40.0, 44.0);

    // 鎖車と鎖(環ごとのボディ)
    let sprocket = |b: &mut DocBuilder, name: &str, teeth: u32, x: f64| {
        wheel(
            b,
            name,
            json!({"kind": "sprocket", "teeth": teeth.to_string(), "x": mm(x)}),
            "6 mm",
        )
    };
    let s1 = sprocket(&mut b, "鎖車 12", 12, CHAIN_AT[0]);
    let s2 = sprocket(&mut b, "鎖車 18", 18, CHAIN_AT[1]);
    let chain = b.feature(
        BELT,
        "鎖",
        json!({"wheels": [s1.0, s2.0], "separate": true}),
    );

    // ベルト車と平ベルトと、ベルト車 60 に巻き付いた所(ベルトの左の端)の外に置く印
    let (p1, p2, belt) = belt_parts(&mut b);
    let mark = block(
        &mut b,
        "ベルトの印",
        [belt_lo[0] - 2.0, -2.0, belt_lo[0] - 0.4, 2.0],
        belt_lo[2] + 1.0,
        belt_hi[2] - belt_lo[2] - 2.0,
    );

    // ジョイント(連動元をタイムラインで前に置く)
    let at3 = |x: f64, z: f64| [x, 0.0, z];
    let mut cam_joint = joint("revolute", &[cam], at3(CAM_AT, 0.0), Z);
    cam_joint["angle_min"] = json!("0 deg");
    cam_joint["angle_max"] = json!("720 deg");
    let j_cam = b.feature(JOINT, "カムの軸", cam_joint);
    let j_follow = b.feature(
        JOINT,
        "従節の滑り",
        joint(
            "slider",
            &[follower_body, head],
            at3(CAM_AT, 0.0),
            [0.0, 1.0, 0.0],
        ),
    );
    let center = at3(UNIVERSAL_AT, YOKE_LENGTH);
    let j_uin = b.feature(
        JOINT,
        "自在継手の入力の軸",
        joint("revolute", &[uj, cross], at3(UNIVERSAL_AT, 0.0), Z),
    );
    // 十字は入力のヨークに乗り、入力のピンの軸(+X)のまわりに振れる
    let j_cross = b.feature(
        JOINT,
        "十字の振れ",
        riding(
            joint("revolute", &[cross], center, [1.0, 0.0, 0.0]),
            uj,
            j_uin,
        ),
    );
    let beta = SHAFT_ANGLE.to_radians();
    let j_uout = b.feature(
        JOINT,
        "自在継手の出力の軸",
        joint(
            "revolute",
            &[out_yoke],
            center,
            [beta.sin(), 0.0, beta.cos()],
        ),
    );
    let j_cin = b.feature(
        JOINT,
        "クラッチの入力の軸",
        joint("revolute", &[in_shaft, moving], at3(CLUTCH_AT, 0.0), Z),
    );
    // 動く側は入力の軸に乗って回り、軸の向きに滑る(値 0 が切り、下へ入りの量で入り)
    let j_shift = b.feature(
        JOINT,
        "クラッチのシフト",
        riding(
            joint("slider", &[moving], at3(CLUTCH_AT, 0.0), Z),
            in_shaft,
            j_cin,
        ),
    );
    let j_cout = b.feature(
        JOINT,
        "クラッチの出力の軸",
        joint("revolute", &[clutch, out_shaft], at3(CLUTCH_AT, 0.0), Z),
    );
    let j_s1 = b.feature(
        JOINT,
        "鎖車 12 の軸",
        joint("revolute", &[s1], at3(CHAIN_AT[0], 0.0), Z),
    );
    let j_s2 = b.feature(
        JOINT,
        "鎖車 18 の軸",
        joint("revolute", &[s2], at3(CHAIN_AT[1], 0.0), Z),
    );
    let j_p1 = b.feature(
        JOINT,
        "ベルト車 60 の軸",
        joint("revolute", &[p1], at3(BELT_AT[0], 0.0), Z),
    );
    let j_p2 = b.feature(
        JOINT,
        "ベルト車 40 の軸",
        joint("revolute", &[p2], at3(BELT_AT[1], 0.0), Z),
    );

    let mut t = Runner::new(b.finish("機構の見本"), modules)?;
    // カムの軸から、従節と、ほかの組の入力の軸を回す
    t.run(
        MECH_LINK,
        json!({"mechanism": cam.0, "joint": j_cam.0, "other": j_follow.0}),
    )?;
    for other in [j_uin, j_cin, j_s1, j_p1] {
        t.run(MOTION_LINK, json!({"joint": j_cam.0, "other": other.0}))?;
    }
    // 自在継手の出力の軸と十字
    t.run(
        MECH_LINK,
        json!({"mechanism": uj.0, "joint": j_uin.0, "other": j_uout.0}),
    )?;
    t.run(
        MECH_LINK,
        json!({"mechanism": uj.0, "joint": j_uin.0, "other": j_cross.0, "cross": true}),
    )?;
    // クラッチの入り切り
    t.run(
        CLUTCH_LINK,
        json!({"clutch": clutch.0, "shift": j_shift.0, "joint": j_cin.0, "other": j_cout.0}),
    )?;
    // 鎖の環を別のボディに分け、2 つ目の車を 1 つ目に連動させ、環とベルトの印を経路に沿って進める
    t.run_on(SPLIT_LINKS, json!({}), Some(chain))?;
    t.run(WHEEL_LINK, json!({"belt": chain.0}))?;
    t.run(WHEEL_LINK, json!({"belt": belt.0}))?;
    t.run(PATH_JOINT_ADD, json!({"belt": chain.0}))?;
    t.run(PATH_JOINT_ADD, json!({"belt": belt.0, "bodies": [mark.0]}))?;
    // アニメーション: カムの軸を 1 回り(クラッチは切り)→ クラッチを入れる → もう 1 回り
    let travel = t
        .output::<CouplingSpec>(clutch, COUPLING_OUTPUT)?
        .engage_travel;
    t.run(DRIVE, json!({"joint": j_cam.0, "from": 0.0, "to": 360.0}))?;
    t.run(
        DRIVE,
        json!({"joint": j_shift.0, "from": 0.0, "to": -travel}),
    )?;
    t.run(DRIVE, json!({"joint": j_cam.0, "from": 360.0, "to": 720.0}))?;
    t.set_seconds(DRIVE_SECONDS)?;
    let mut doc = t.doc;
    doc.clear_history();
    Ok(Mechanisms {
        doc,
        cam_shaft: j_cam,
        cam,
        follower: j_follow,
        follower_body,
        universal: uj,
        universal_in: j_uin,
        universal_cross: j_cross,
        universal_out: j_uout,
        clutch_in: j_cin,
        clutch_shift: j_shift,
        clutch_out: j_cout,
        clutch_travel: travel,
        chain,
        sprockets: [j_s1, j_s2],
        pulleys: [j_p1, j_p2],
    })
}

/// 機構の見本の文書(利用者の見本の一覧が使う)。
pub fn mechanisms_document(modules: &Modules) -> Document {
    match mechanisms(modules) {
        Ok(m) => m.doc,
        Err(e) => panic!("機構の見本を組めません: {e}"),
    }
}
