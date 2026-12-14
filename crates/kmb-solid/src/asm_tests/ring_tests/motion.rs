//! 輪になる機構を、速い表示(アニメーション・モーション スタディ・部品を引く操作・接触セット)でも
//! 閉じたまま動かす。期待する位置は円の交わりの式で出した値と比べる。

use super::*;
use kmb_asm::joint::DriveBy;
use kmb_interchange::animation::{Step, StepKind};
use std::collections::BTreeMap;

/// 点 `p`(XY)を行列 `m` で動かした点の XY。
fn moved(m: Option<&kmb_core::kernel::Matrix4>, p: [f64; 2]) -> [f64; 2] {
    let q = m.map_or([p[0], p[1], 0.0], |m| {
        kmb_core::kernel::transform_point(m, [p[0], p[1], 0.0])
    });
    [q[0], q[1]]
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 確かめること: クランクを 1 回転させるアニメーションの各こまで、輪の部品が閉じたまま動く:
/// クランクの先と連結棒の端、連結棒のもう一方の端と揺れ腕の先(閉じる点)が重なり、揺れ腕の先は
/// 開いた形の位置にある(途中で交差した形へ飛ばない)。モーション スタディでも同じ。
#[test]
fn a_four_bar_stays_closed_through_a_whole_turn_of_the_animation() {
    let mut f = four_bar(100.0, -30.0);
    let [crank, ..] = f.joined();
    let (bx, dy) = (f.bx, f.dy);
    let steps = vec![Step::new(
        StepKind::Drive {
            joint: crank,
            from: 0.0,
            to: 360.0,
        },
        1.0,
    )];
    let data = f.t.doc.data();
    let [rc, rb, rr, _] = f.roots;
    let check = |poses: &BTreeMap<FeatureId, kmb_core::kernel::Matrix4>, deg: f64, at: &str| {
        let (pa, p) = f.ends(deg);
        let tip = moved(poses.get(&rc), [0.0, 40.0]);
        let (b0, b1) = (
            moved(poses.get(&rb), [0.0, 40.0]),
            moved(poses.get(&rb), [bx, 40.0]),
        );
        let top = moved(poses.get(&rr), [bx, 40.0]);
        assert!(
            dist(tip, pa) < 1e-6,
            "{at}: クランクの先 {tip:?}、期待 {pa:?}"
        );
        assert!(
            dist(b0, tip) < 1e-6,
            "{at}: 連結棒の端 {b0:?} とクランクの先 {tip:?}"
        );
        assert!(
            dist(b1, top) < 1e-6,
            "{at}: 閉じる点が離れる {b1:?} {top:?}"
        );
        assert!(
            dist(top, p) < 1e-6,
            "{at}: 揺れ腕の先 {top:?}、開いた形 {p:?}"
        );
        assert!(dist(moved(poses.get(&rr), [bx, dy]), [bx, dy]) < 1e-6);
    };
    for n in 0..=24 {
        let t = n as f64 / 24.0;
        let poses = animation::poses(data, &f.t.reg, &f.t.report, &steps, t);
        // 段の値の進み方(始めと終わりをなめらかにする)は poses と同じ値をクランクの角度から読む
        let deg = animation::drive_of(&f.t.report, crank).map_or(0.0, |_| {
            let m = poses
                .get(&rc)
                .copied()
                .unwrap_or(kmb_core::kernel::IDENTITY);
            let tip = moved(Some(&m), [0.0, 40.0]);
            tip[1].atan2(tip[0]).to_degrees() - 90.0
        });
        check(&poses, deg, &format!("アニメーション {t:.3}"));
    }
    // モーション スタディ: キー 0 で 0 度、100 で 360 度
    let study = motion::MotionStudy {
        name: "回す".into(),
        tracks: vec![motion::MotionTrack {
            joint: crank,
            keys: vec![
                motion::MotionKey {
                    step: 0,
                    value: 0.0,
                },
                motion::MotionKey {
                    step: 100,
                    value: 360.0,
                },
            ],
        }],
        seconds: 4.0,
    };
    for s in [10.0, 45.0, 70.0, 95.0] {
        let by_root = animation::joint_poses(data, &f.t.reg, &f.t.report, &study.values_at(s));
        check(&by_root, 3.6 * s, &format!("スタディ {s}"));
        // 表示のボディごとの動き(motion::body_poses)も同じ動き
        let shown = motion::body_poses(data, &f.t.reg, &f.t.report, &study, s);
        assert_eq!(shown.get(&f.last[2]), by_root.get(&rr), "スタディ {s}");
    }
}

/// 確かめること: 寸法が届かない所までクランクを回すアニメーションでは、輪が閉じる所で止まる
/// (閉じる点は離れず、クランクもそこで止まる)。
#[test]
fn an_animation_past_the_reach_stops_where_the_ring_still_closes() {
    // 揺れ腕 30 と連結棒 60 では、クランクを 90 度回すと届かない
    let mut f = four_bar(60.0, 10.0);
    let [crank, ..] = f.joined();
    let data = f.t.doc.data();
    let values = BTreeMap::from([(crank, 90.0)]);
    let poses = animation::joint_poses(data, &f.t.reg, &f.t.report, &values);
    let [rc, rb, rr, _] = f.roots;
    let tip = moved(poses.get(&rc), [0.0, 40.0]);
    let deg = tip[1].atan2(tip[0]).to_degrees() - 90.0;
    assert!(deg > 1.0 && deg < 90.0, "途中で止まる: {deg}");
    let b1 = moved(poses.get(&rb), [60.0, 40.0]);
    let top = moved(poses.get(&rr), [60.0, 40.0]);
    assert!(dist(b1, top) < 1e-6, "閉じる点 {b1:?} {top:?}");
}

/// 確かめること: 輪の動かす側は、閉じるジョイントの欄「動かす側のジョイント」で替えられる(前の
/// ジョイントは書き換えない)。揺れ腕を選ぶと、揺れ腕の値で輪が閉じ、クランクの値は輪で決まる。
/// 欄の要約は、輪で決まるジョイントに今の値と替え方、動かす側に「輪を動かす側」を出す。ジョイントの
/// 値の決め方を「輪で決まる」にすると動かす側から外れ、ほかのいちばん先のジョイントが動かす側になる。
/// 引く操作は、値が輪で決まる部品では始まらず、連結棒を引くと動かす側のクランクが回る。
#[test]
fn the_driving_joint_of_a_ring_can_be_switched_in_its_field() {
    let mut f = four_bar(100.0, -30.0);
    let [crank, coupler, rocker, close] = f.joined();
    let (bx, dy) = (f.bx, f.dy);
    let before: Vec<_> = [crank, coupler, rocker]
        .iter()
        .map(|j| f.t.joint_data(*j))
        .collect();
    let summary = |f: &FourBar, j| kmb_asm::ring::summary(&f.t.cx(), j).unwrap();
    let text = summary(&f, rocker);
    assert!(
        text.starts_with("輪で決まる。今 ") && text.contains("動かす側のジョイント"),
        "{text}"
    );
    assert!(summary(&f, crank).starts_with("輪を動かす側"));
    // 引く: 揺れ腕は引けず、連結棒を引くとクランクが回る
    let pick = |feature: FeatureId| kmb_core::FacePick {
        feature,
        face: "f".into(),
    };
    let (rocker_body, coupler_body) = (f.last[2], f.last[1]);
    assert!(kmb_asm::joint::drag(&f.t.cx(), &pick(rocker_body)).is_none());
    let d = kmb_asm::joint::drag(&f.t.cx(), &pick(coupler_body)).expect("連結棒は引ける");
    assert_eq!(d.feature, crank);
    // 動かす側を揺れ腕にして、揺れ腕を 10 度回す
    f.t.set_joint(rocker, |j| j.angle = "10 deg".into());
    let mut c: kmb_asm::ring::ClosingJoint =
        serde_json::from_value(f.t.doc.data().feature(close).unwrap().data.clone()).unwrap();
    c.driver = Some(rocker);
    f.t.doc
        .apply(Transaction::new(
            "動かす側",
            vec![Op::SetFeatureData {
                id: close,
                data: serde_json::to_value(&c).unwrap(),
            }],
        ))
        .unwrap();
    f.t.recompute();
    let d = animation::drive_of(&f.t.report, rocker).unwrap();
    assert!((d.value.to_degrees() - 10.0).abs() < 1e-9, "{d:?}");
    let top = turned([bx, 40.0], [bx, dy], 10.0);
    let pa = meet([0.0, 0.0], 40.0, top, bx, true);
    let d = animation::drive_of(&f.t.report, crank).unwrap();
    assert!(
        (d.value.to_degrees() - (angle_deg([0.0, 0.0], pa) - 90.0)).abs() < 1e-6,
        "{d:?}、クランクの先 {pa:?}"
    );
    let after: Vec<_> = [crank, coupler, rocker]
        .iter()
        .map(|j| {
            let mut j = f.t.joint_data(*j);
            j.angle = "0 deg".into();
            j
        })
        .collect();
    let mut want = before.clone();
    want.iter_mut().for_each(|j| j.angle = "0 deg".into());
    assert_eq!(
        after, want,
        "前のジョイントは書き換えない(揺れ腕の角度のほか)"
    );
    assert!(summary(&f, crank).starts_with("輪で決まる"));
    // 速い表示も揺れ腕の値で動き、輪で決まるクランクの値は渡しても使わない
    let data = f.t.doc.data();
    let values = BTreeMap::from([(rocker, 20.0), (crank, 70.0)]);
    let poses = animation::joint_poses(data, &f.t.reg, &f.t.report, &values);
    // 動きは今の位置(揺れ腕 10 度で閉じた位置)から。閉じる点は今、揺れ腕の 10 度の先にある
    let top = moved(poses.get(&f.roots[2]), turned([bx, 40.0], [bx, dy], 10.0));
    assert!(
        dist(top, turned([bx, 40.0], [bx, dy], 20.0)) < 1e-6,
        "{top:?}"
    );
    let b1 = moved(poses.get(&f.roots[1]), turned([bx, 40.0], [bx, dy], 10.0));
    assert!(dist(b1, top) < 1e-6, "閉じる点 {b1:?} {top:?}");
    // 引く: 今度はクランクが引けず、揺れ腕が引ける
    assert!(kmb_asm::joint::drag(&f.t.cx(), &pick(f.last[0])).is_none());
    let d = kmb_asm::joint::drag(&f.t.cx(), &pick(rocker_body)).expect("揺れ腕は引ける");
    assert_eq!(d.feature, rocker);
    // 揺れ腕の値の決め方を「輪で決まる」にすると、いちばん先のクランクが動かす側に戻る
    f.t.set_joint(rocker, |j| j.drive_by = DriveBy::Ring);
    assert!(summary(&f, crank).starts_with("輪を動かす側"));
    assert!(summary(&f, rocker).starts_with("輪で決まる"));
}

/// 確かめること: 接触セットの止まる値は、輪の部品全部を閉じた位置で動かして見る(クランクの先に
/// 付いて動く連結棒が、輪で決まる動きで当たる相手の手前で止まる)。
#[test]
fn a_contact_set_stops_the_crank_when_the_closed_ring_touches() {
    let mut b = DocBuilder::new();
    let last = [
        block(&mut b, "クランク", CRANK, 2.0, 0.0),
        block(&mut b, "連結棒", [0.0, 38.0, 100.0, 4.0], 2.0, 2.0),
        block(&mut b, "揺れ腕", [98.0, -30.0, 4.0, 70.0], 2.0, 4.0),
        block(&mut b, "札", TAG, 2.0, 2.0),
        // 揺れ腕の先が右へ振れると当たる壁(連結棒と同じ高さ)
        block(&mut b, "壁", [110.0, 30.0, 4.0, 20.0], 2.0, 4.0),
    ];
    let mut t = Bench::new(b.finish("四節リンクと壁"));
    t.recompute();
    let roots: Vec<FeatureId> = last
        .iter()
        .map(|f| body_root(t.doc.data(), &t.reg, *f))
        .collect();
    let mut f = FourBar {
        t,
        roots: [roots[0], roots[1], roots[2], roots[3]],
        last: [last[0], last[1], last[2], last[3]],
        bx: 100.0,
        dy: -30.0,
    };
    f.joined();
    let mut c = contact::Contacts {
        enabled: true,
        ..Default::default()
    };
    c.sets.push(contact::ContactSet {
        name: "壁".into(),
        bodies: vec![roots[2], roots[4]],
        enabled: true,
    });
    f.t.doc
        .apply(Transaction::new(
            "接触",
            vec![f.t.doc.data().section_op(&c).unwrap()],
        ))
        .unwrap();
    f.t.recompute();
    let drag = kmb_asm::joint::drag(
        &f.t.cx(),
        &kmb_core::FacePick {
            feature: f.last[0],
            face: "f".into(),
        },
    )
    .expect("クランクは引ける");
    // クランクを負の向きへ回すと揺れ腕の先が右へ振れ、壁(x = 110)に当たる
    let stop = kmb_asm::contact::limit(&f.t.cx(), &drag, 0.0, -80.0).expect("壁で止まる");
    let (_, p) = f.ends(stop);
    assert!(stop < 0.0 && stop > -80.0, "{stop}");
    // 揺れ腕の先の右の角(幅 4 の棒)が壁の手前にある
    assert!(
        p[0] < 110.0 && p[0] > 104.0,
        "止まった値 {stop} の揺れ腕の先 {p:?}"
    );
}
