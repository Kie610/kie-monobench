//! 確かめること: 歯車をかみ合わせる操作で、外歯どうし(20 と 30)・外歯と内歯(12 と 48)・ピニオンと
//! ラックの 2 つ目を直すと、1 つ目を 0・7・13 deg 回した 3 点で干渉が無い(SMLib のボディ)。ジョイントが
//! 無い組は誤りにし、既にリンクがあれば置き換えずに誤りにする。巻き掛けでつなぐと、後ろの車のジョイントが
//! 前の車にピッチ円の径の比で同じ向きに(十字掛けは逆に)連動する。

use super::*;
use crate::gear_mesh::{BELT_LINK, GEAR_MESH};
use crate::joint::{Origin, new_joint};
use kmb_core::{Document, FeatureStatus, Modules, RecomputeReport};

/// 歯車の輪郭とボディの種類(組み立てに並ぶ名前。歯車の crate は使わず、名前で足す)。
const OUTLINE: &str = "cad.gear@1";
const BODY: &str = "cad.gear_body@1";

struct Bench {
    doc: Document,
    modules: Modules,
    report: RecomputeReport,
}

impl Bench {
    fn new() -> Self {
        let modules = Modules::assemble(
            kmb_bundle::all(),
            kmb_bundle::kernel_of(kmb_bundle::KernelKind::Smlib),
        );
        Bench {
            doc: Document::new(),
            modules,
            report: Default::default(),
        }
    }

    fn recompute(&mut self) {
        self.report = self
            .doc
            .recompute(&self.modules.registry, self.modules.kernel.as_ref());
        for f in &self.report.features {
            assert!(
                matches!(f.status, FeatureStatus::Ok { .. }),
                "{:?}",
                f.status
            );
        }
    }

    fn cx(&self) -> Context<'_> {
        Context::new(
            self.doc.data(),
            &self.report,
            &self.modules.registry,
            &self.modules.kernel,
        )
    }

    fn insert(&mut self, type_id: &str, name: &str, data: serde_json::Value) -> FeatureId {
        let ids = self
            .doc
            .apply_edits(
                name,
                vec![Edit::Insert {
                    type_id: type_id.into(),
                    name: name.into(),
                    data,
                }],
            )
            .unwrap();
        self.recompute();
        ids[0]
    }

    /// 輪郭(厚さ 3 mm のボディ付き)。最後の機能(ボディ)と輪郭を返す。
    fn gear(&mut self, name: &str, outline: serde_json::Value) -> (FeatureId, FeatureId) {
        let o = self.insert(OUTLINE, &format!("{name}の輪郭"), outline);
        let b = self.insert(BODY, name, json!({"gear": o.0, "width": "3 mm"}));
        (b, o)
    }

    /// ボディ `body` を動かすジョイント(回転は Z、スライダは X の向き)。
    fn joint(&mut self, body: FeatureId, at: [f64; 3], slide: bool) -> FeatureId {
        let o = Origin {
            feature: body,
            point: at,
            axis: if slide {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 0.0, 1.0]
            },
            at: None,
        };
        let mut j = new_joint(Part::Body { root: body }, None, vec![body], &o);
        if slide {
            j.kind = JointKind::Slider;
        }
        self.insert(JOINT, "ジョイント", serde_json::to_value(j).unwrap())
    }

    fn mesh(&mut self, gear: FeatureId, other: FeatureId) -> Result<String, kmb_core::Problem> {
        let args = json!({"gear": gear.0, "other": other.0});
        let outcome = self.modules.extensions.run(
            GEAR_MESH,
            &Context {
                args: &args,
                ..self.cx()
            },
        )?;
        let Outcome::Change { label, edits } = outcome else {
            panic!("文書を変える操作");
        };
        self.doc.apply_edits(&label, edits).unwrap();
        self.recompute();
        Ok(label)
    }

    fn set_angle(&mut self, joint: FeatureId, deg: f64) {
        let mut j: Joint =
            serde_json::from_value(self.doc.data().feature(joint).unwrap().data.clone()).unwrap();
        j.angle = format!("{deg} deg");
        self.doc
            .apply_edits(
                "回す",
                vec![Edit::SetData {
                    id: joint,
                    data: serde_json::to_value(j).unwrap(),
                }],
            )
            .unwrap();
        self.recompute();
    }

    /// 重なった組の数(調べられなかった組があれば落とす)。
    fn clashes(&self) -> usize {
        let (clash, unchecked) = inspect::interferences(&self.cx());
        assert!(unchecked.is_empty(), "{unchecked:?}");
        clash.len()
    }

    /// 1 つ目のジョイントを 0・7・13 deg 回して、どこでも干渉が無い。
    fn turns_freely(&mut self, lead: FeatureId) {
        for deg in [0.0, 7.0, 13.0] {
            self.set_angle(lead, deg);
            assert_eq!(self.clashes(), 0, "{deg} deg で歯が当たる");
        }
    }

    /// ボディ `id` の歯車の諸元。
    fn cx_spec(&self, id: FeatureId) -> kmb_interchange::GearSpec {
        <kmb_interchange::GearSpec as kmb_core::Payload>::from_value(
            self.cx().output(id, kmb_interchange::GEAR_OUTPUT).unwrap(),
        )
        .unwrap()
    }

    fn data(&self, id: FeatureId) -> serde_json::Value {
        self.doc.data().feature(id).unwrap().data.clone()
    }
}

/// 外歯どうし: 2 つ目を 1 mm 離して置いても理論の軸の間(25 mm)へ寄せ、回転のジョイントの軸も
/// 一緒に動かす。比は 20/30、外歯なので逆の向き。既にリンクがあれば誤り。
#[test]
fn twenty_and_thirty_teeth_mesh_and_turn_without_clashing() {
    let mut t = Bench::new();
    let (g1, _) = t.gear(
        "歯車20",
        json!({"teeth": "20", "profile_shift": "-0.05", "phase": "0 deg"}),
    );
    let (g2, o2) = t.gear(
        "歯車30",
        json!({"teeth": "30", "profile_shift": "-0.05", "x": "26 mm"}),
    );
    let j1 = t.joint(g1, [0.0, 0.0, 0.0], false);
    let j2 = t.joint(g2, [26.0, 0.0, 0.0], false);
    let label = t.mesh(g1, g2).unwrap();
    assert!(label.contains("動かして"), "{label}");
    let o = t.data(o2);
    assert_eq!(o["x"], "25.000000 mm");
    let j: Joint = serde_json::from_value(t.data(j2)).unwrap();
    assert_eq!(j.linked(), Some(j1));
    assert!(j.link_flip, "外歯どうしは逆に回る");
    assert_eq!(j.link_follow, "360 deg * 20 / 30");
    assert!((j.origin[0] - 25.0).abs() < 1e-9, "ジョイントの軸も動く");
    t.turns_freely(j1);
    // もう 1 度は、今のリンクを理由に断る
    let e = t.mesh(g1, g2).unwrap_err();
    assert!(e.message.contains("もう"), "{}", e.message);
}

/// 外歯と内歯(12 と 48): 歯を歯に向けて置くと当たり、かみ合わせるとピニオンが半ピッチ回って当たらない。ジョイントが無い間は誤り。
#[test]
fn a_pinion_inside_a_ring_meshes_after_the_phase_is_fixed() {
    let mut t = Bench::new();
    let (ring, _) = t.gear(
        "内歯車",
        json!({"kind": "internal", "teeth": "48", "outer_diameter": "60 mm", "profile_shift": "0.05"}),
    );
    let (pinion, op) = t.gear(
        "ピニオン",
        json!({"teeth": "12", "profile_shift": "-0.05", "x": "18 mm", "phase": "0 deg"}),
    );
    // 内歯車もピニオンも 0 deg に歯の中心があるので、かみ合う点(0 deg の向き)で歯と歯が向き合い当たる
    assert_eq!(t.clashes(), 1);
    let e = t.mesh(ring, pinion).unwrap_err();
    assert!(
        e.message.contains("回転のジョイントが要ります"),
        "{}",
        e.message
    );
    let jr = t.joint(ring, [0.0, 0.0, 0.0], false);
    let jp = t.joint(pinion, [18.0, 0.0, 0.0], false);
    t.mesh(ring, pinion).unwrap();
    let o = t.data(op);
    assert_eq!(o["x"], "18 mm", "理論の軸の間なので動かさない");
    assert_eq!(
        o["phase"], "15.000000 deg",
        "半ピッチ回して歯を内歯車の歯溝に入れる"
    );
    let j: Joint = serde_json::from_value(t.data(jp)).unwrap();
    assert!(!j.link_flip, "内歯車とは同じ向きに回る");
    assert_eq!(j.link_follow, "360 deg * 48 / 12");
    t.turns_freely(jr);
}

/// ピニオンとラック: ラックのピッチ線をピッチ円に接する所へ寄せ、歯溝を合わせる。ラックは 1 回りで
/// π m z 進む。
#[test]
fn a_rack_slides_under_the_pinion_without_clashing() {
    let mut t = Bench::new();
    let (pinion, _) = t.gear("ピニオン", json!({"teeth": "20", "profile_shift": "-0.05"}));
    let (rack, or) = t.gear(
        "ラック",
        json!({"kind": "rack", "teeth": "12", "x": "-18 mm", "y": "-10.5 mm"}),
    );
    let jp = t.joint(pinion, [0.0, 0.0, 0.0], false);
    t.joint(rack, [0.0, -10.5, 0.0], true);
    t.mesh(pinion, rack).unwrap();
    let o = t.data(or);
    assert_eq!(o["y"], "-10.000000 mm");
    let x: f64 = o["x"]
        .as_str()
        .unwrap()
        .trim_end_matches(" mm")
        .parse()
        .unwrap();
    // ピニオンは 0 deg に歯があり、20 枚なので真下(270 deg)にも歯がある。ラックは歯溝の中心(始点から
    // 円ピッチの倍数)が真下に来る
    let turns = -x / std::f64::consts::PI;
    assert!((turns - turns.round()).abs() < 1e-6, "{x}");
    t.turns_freely(jp);
}

/// ウォーム(2 条、X の向きの軸)とホイール(24 枚、Z の軸)。ホイールを 1 mm 離して置いても理論の軸の間
/// (34 mm)へ寄せ、回す角を合わせる。ホイールは包絡の歯面でなくはすば歯車で近づけた形なので、隙間が
/// 無いと歯面が 0.008 mm³ ほど重なる。転位係数 −0.05 で歯を薄くして逃がす。比はウォーム 1 回りでホイール 2/24 回り。ウォームを 0・40・130 deg
/// 回した 3 点で干渉が無い。
#[test]
fn a_worm_drives_its_wheel_without_clashing() {
    let mut t = Bench::new();
    let worm_outline = t.insert(
        OUTLINE,
        "ウォームの輪郭",
        json!({"kind": "worm", "plane": {"kind": "origin_yz"}, "module": "2 mm", "starts": "2",
               "worm_diameter": "20 mm", "worm_length": "30 mm", "x": "0 mm", "y": "4 mm"}),
    );
    let worm = t.insert(
        BODY,
        "ウォーム",
        json!({"gear": worm_outline.0, "direction": "symmetric"}),
    );
    let wheel_outline = t.insert(
        OUTLINE,
        "ホイールの輪郭",
        json!({"kind": "worm_wheel", "module": "2 mm", "teeth": "24", "starts": "2",
               "worm_diameter": "20 mm", "y": "-35 mm", "profile_shift": "-0.05"}),
    );
    let wheel = t.insert(
        BODY,
        "ホイール",
        json!({"gear": wheel_outline.0, "width": "8 mm"}),
    );
    let jw = t.insert(
        JOINT,
        "ウォームの軸",
        serde_json::to_value({
            let o = Origin {
                feature: worm,
                point: [0.0, 0.0, 4.0],
                axis: [1.0, 0.0, 0.0],
                at: None,
            };
            new_joint(Part::Body { root: worm }, None, vec![worm], &o)
        })
        .unwrap(),
    );
    let jh = t.joint(wheel, [0.0, -35.0, 0.0], false);
    let label = t.mesh(worm, wheel).unwrap();
    assert!(label.contains("動かして"), "{label}");
    assert_eq!(t.data(wheel_outline)["y"], "-34.000000 mm");
    let j: Joint = serde_json::from_value(t.data(jh)).unwrap();
    assert_eq!(j.linked(), Some(jw));
    assert_eq!(j.link_follow, "360 deg * 2 / 24");
    for deg in [0.0, 40.0, 130.0] {
        t.set_angle(jw, deg);
        assert_eq!(t.clashes(), 0, "{deg} deg で歯が当たる");
    }
}

/// 巻き掛けでつなぐ: 径 80 と 50 のベルト車。後ろの車は前の 1 回りで 80/50 回り、開き掛けは同じ向き、
/// 十字掛けは逆の向き。もう連動していれば誤り。
#[test]
fn a_belt_links_the_wheel_joints_by_the_diameter_ratio() {
    for crossed in [false, true] {
        let mut b = Bench::new();
        let pulley = |x: f64, d: f64| json!({"kind": "flat_pulley", "pulley_diameter": format!("{d} mm"), "pulley_width": "10 mm", "x": format!("{x} mm")});
        let (big, _) = b.gear("大", pulley(0.0, 80.0));
        let (small, _) = b.gear("小", pulley(150.0, 50.0));
        let jb = b.joint(big, [0.0, 0.0, 0.0], false);
        let js = b.joint(small, [150.0, 0.0, 0.0], false);
        let belt = b.insert(
            "mech.belt@1",
            "ベルト",
            json!({"wheels": [big.0, small.0], "crossed": crossed}),
        );
        let args = json!({"belt": belt.0});
        let run = |b: &Bench| {
            b.modules.extensions.run(
                BELT_LINK,
                &Context {
                    args: &args,
                    ..b.cx()
                },
            )
        };
        let Outcome::Change { label, edits } = run(&b).unwrap() else {
            panic!("文書を変える操作");
        };
        b.doc.apply_edits(&label, edits).unwrap();
        b.recompute();
        let j: Joint = serde_json::from_value(b.data(js)).unwrap();
        assert_eq!(j.drive_by, crate::joint::DriveBy::Link);
        assert_eq!(j.link_joint, Some(jb));
        assert_eq!(
            (j.link_lead.as_str(), j.link_follow.as_str()),
            ("360 deg", "360 deg * 80 / 50")
        );
        assert_eq!(j.link_flip, crossed, "{label}");
        assert!(run(&b).unwrap_err().message.contains("もう"));
    }
}

/// かさ歯車どうし(20 と 20、軸の交わる角 90 deg): 1 つ目を XY 平面、2 つ目を YZ 平面に置き、2 つ目を
/// 輪郭の平面の中で 1 mm ずらしておく。かみ合わせると 2 つの円錐の頂点が重なる所へ寄り、回す角を直して、
/// 1 つ目を 0・7・13 deg 回しても当たらない。頂点の向きの軸で測ると逆の向きに回る。相手の歯数が合わない
/// 組は誤り。
#[test]
fn two_bevel_gears_at_a_right_angle_mesh_and_turn_without_clashing() {
    let mut t = Bench::new();
    let bevel = |plane: &str, x: &str, y: &str, phase: &str| {
        json!({"kind": "bevel", "plane": {"kind": plane}, "teeth": "20", "mate_teeth": "20",
               "profile_shift": "-0.1", "x": x, "y": y, "phase": phase})
    };
    // 円錐の距離 R = 10√2、頂点は外端の中心から軸の向きへ R cos 45° = 10 mm
    let (g1, _) = t.gear("かさ歯車1", bevel("origin_xy", "10 mm", "0 mm", "0 deg"));
    let (g2, o2) = t.gear("かさ歯車2", bevel("origin_yz", "1 mm", "10 mm", "0 deg"));
    let j1 = t.joint(g1, [10.0, 0.0, 0.0], false);
    let o = Origin {
        feature: g2,
        point: [0.0, 1.0, 10.0],
        axis: [1.0, 0.0, 0.0],
        at: None,
    };
    let j = new_joint(Part::Body { root: g2 }, None, vec![g2], &o);
    let j2 = t.insert(JOINT, "ジョイント", serde_json::to_value(j).unwrap());
    // どちらも 0 deg に歯があり、かみ合う所(1 つ目の -X、2 つ目の -Z の向き)で歯と歯が当たる
    assert_eq!(t.clashes(), 1);
    let label = t.mesh(g1, g2).unwrap();
    assert!(label.contains("動かして"), "{label}");
    assert!(!label.contains("頂点が軸の向き"), "{label}");
    let o = t.data(o2);
    assert_eq!(o["x"], "0.000000 mm");
    assert_eq!(o["y"], "10.000000 mm");
    let j: Joint = serde_json::from_value(t.data(j2)).unwrap();
    assert_eq!(j.linked(), Some(j1));
    assert!(j.link_flip, "頂点へ向く軸のまわりでは逆に回る");
    assert_eq!(j.link_follow, "360 deg * 20 / 20");
    t.turns_freely(j1);
    // 相手の歯数が合わない組は断る
    let (g3, _) = t.gear(
        "かさ歯車3",
        json!({"kind": "bevel", "plane": {"kind": "origin_yz"}, "teeth": "20", "mate_teeth": "30", "x": "40 mm"}),
    );
    let e = crate::gear_mesh::check(&t.cx_spec(g1), &t.cx_spec(g3)).unwrap_err();
    assert!(e.message.contains("相手の歯数"), "{}", e.message);
}
