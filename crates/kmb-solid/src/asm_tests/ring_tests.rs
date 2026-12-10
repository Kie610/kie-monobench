//! 輪になる機構(四節リンク・スライダクランク)を、位置のままのジョイントでつないで動かす。
//! 期待する位置は円の交わりの式で出した値と比べる。試験の組立と道具は親(`asm_tests`)のものを使う。

use super::*;

/// 中心 `a`・半径 `ra` と中心 `b`・半径 `rb` の円の交わり(`up` は a→b の左側)。
fn meet(a: [f64; 2], ra: f64, b: [f64; 2], rb: f64, up: bool) -> [f64; 2] {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let t = (ra * ra - rb * rb + l * l) / (2.0 * l);
    let h = (ra * ra - t * t).sqrt() * if up { 1.0 } else { -1.0 };
    let (ux, uy) = (d[0] / l, d[1] / l);
    [a[0] + t * ux - h * uy, a[1] + t * uy + h * ux]
}

/// 点 `p` を `c` のまわりに `deg` 度回した点。
fn turned(p: [f64; 2], c: [f64; 2], deg: f64) -> [f64; 2] {
    let (s, co) = deg.to_radians().sin_cos();
    let (x, y) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + co * x - s * y, c[1] + s * x + co * y]
}

/// 長方形 `[x, y, w, h]` の 4 つの角を、点 `from` を `to` へ、向きを `deg` 度回して動かした時の
/// XY の外形の箱。
fn moved_box(r: [f64; 4], from: [f64; 2], to: [f64; 2], deg: f64) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in [
        [r[0], r[1]],
        [r[0] + r[2], r[1]],
        [r[0], r[1] + r[3]],
        [r[0] + r[2], r[1] + r[3]],
    ] {
        let q = turned(p, from, deg);
        let q = [q[0] - from[0] + to[0], q[1] - from[1] + to[1]];
        for i in 0..2 {
            lo[i] = lo[i].min(q[i]);
            hi[i] = hi[i].max(q[i]);
        }
    }
    (lo, hi)
}

fn near_xy(t: &Bench, root: FeatureId, want: ([f64; 2], [f64; 2])) -> bool {
    let b = t.bounds(root);
    (0..2).all(|i| (b.0[i] - want.0[i]).abs() < 0.05 && (b.1[i] - want.1[i]).abs() < 0.05)
}

fn angle_deg(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()
}

/// 四節リンク: クランク(O = (0, 0) から (0, 40) の縦の棒)、連結棒((0, 40) から (bx, 40) の横の棒)、
/// 揺れ腕((bx, dy) から (bx, 40) の縦の棒)と、連結棒の上に載せた札。どれも部品に入れないボディ。
struct FourBar {
    t: Bench,
    /// [クランク, 連結棒, 揺れ腕, 札] の最初の機能
    roots: [FeatureId; 4],
    /// [クランク, 連結棒, 揺れ腕, 札] の最後の機能
    last: [FeatureId; 4],
    bx: f64,
    dy: f64,
}

const CRANK: [f64; 4] = [-2.0, 0.0, 4.0, 40.0];
const TAG: [f64; 4] = [48.0, 42.0, 4.0, 4.0];

fn four_bar(bx: f64, dy: f64) -> FourBar {
    let mut b = DocBuilder::new();
    let last = [
        block(&mut b, "クランク", CRANK, 2.0, 0.0),
        block(&mut b, "連結棒", [0.0, 38.0, bx, 4.0], 2.0, 2.0),
        block(&mut b, "揺れ腕", [bx - 2.0, dy, 4.0, 40.0 - dy], 2.0, 4.0),
        block(&mut b, "札", TAG, 2.0, 2.0),
    ];
    let mut t = Bench::new(b.finish("四節リンク"));
    t.recompute();
    let roots = last.map(|f| body_root(t.doc.data(), &t.reg, f));
    FourBar {
        t,
        roots,
        last,
        bx,
        dy,
    }
}

impl FourBar {
    fn pin(&mut self, moving: usize, at: [f64; 2], base: Option<usize>) -> FeatureId {
        let base = base.map(|i| self.last[i]);
        self.t.joint(
            Origin {
                feature: self.last[moving],
                point: [at[0], at[1], 0.0],
                axis: [0.0, 0.0, 1.0],
                at: None,
            },
            base,
        )
    }

    /// 地面–クランク・クランク–連結棒・地面–揺れ腕を回転でつないでから、揺れ腕を連結棒に
    /// つなぐ(輪を閉じる)。ジョイントを順に返す。
    fn joined(&mut self) -> [FeatureId; 4] {
        let (bx, dy) = (self.bx, self.dy);
        let crank = self.pin(0, [0.0, 0.0], None);
        let coupler = self.pin(1, [0.0, 40.0], Some(0));
        let rocker = self.pin(2, [bx, dy], None);
        let close = self.pin(2, [bx, 40.0], Some(1));
        [crank, coupler, rocker, close]
    }

    /// クランクを `deg` 度回した時の、連結棒の両端(開いた形)。
    fn ends(&self, deg: f64) -> ([f64; 2], [f64; 2]) {
        let pa = turned([0.0, 40.0], [0.0, 0.0], deg);
        let p = meet(pa, self.bx, [self.bx, self.dy], 40.0 - self.dy, true);
        (pa, p)
    }
}

/// 確かめること: 四節リンクを位置のままのジョイントでつなぎ、最後に揺れ腕を連結棒へつなぐと、
/// クランクを回した時に揺れ腕も連結棒も円の交わりの位置へ動く(輪が閉じる)。揺れ腕が 2 つの
/// ジョイントの動きを重ねて受けない。
#[test]
fn a_four_bar_joined_as_built_closes_when_the_crank_turns() {
    let mut f = four_bar(100.0, -30.0);
    let [crank, ..] = f.joined();
    f.t.set_joint(crank, |j| j.angle = "30 deg".into());
    let (pa, p) = f.ends(30.0);
    let (d, rocker_len) = ([f.bx, f.dy], 40.0 - f.dy);
    assert!((p[0] - d[0]).hypot(p[1] - d[1]) - rocker_len < 1e-9);
    // 揺れ腕は D のまわりに、D→P の向きまで回る
    let rocker = moved_box(
        [f.bx - 2.0, f.dy, 4.0, rocker_len],
        d,
        d,
        angle_deg(d, p) - 90.0,
    );
    assert!(
        near_xy(&f.t, f.roots[2], rocker),
        "揺れ腕 {:?}、期待 {rocker:?}",
        f.t.bounds(f.roots[2])
    );
    // 連結棒は (0, 40) が PA へ、向きは PA→P
    let coupler = moved_box([0.0, 38.0, f.bx, 4.0], [0.0, 40.0], pa, angle_deg(pa, p));
    assert!(
        near_xy(&f.t, f.roots[1], coupler),
        "連結棒 {:?}、期待 {coupler:?}",
        f.t.bounds(f.roots[1])
    );
}

/// 確かめること: 輪になる所でつないだジョイントは「輪を閉じるジョイント」になり、前のジョイントを
/// 書き換えない。輪で決まるジョイントの今の様子は解いた値になり(連動元にすると後ろのジョイントが
/// その値で動く)、ジョイントの一覧に「輪を閉じる」「輪で決まる」と出る。後から連結棒の上の札を
/// つなぐと札は連結棒と一緒に動き、閉じるジョイントを消すと元の木の動きに戻る。
#[test]
fn the_closing_joint_drives_the_ring_without_rewriting_the_joints() {
    let mut f = four_bar(100.0, -30.0);
    let (bx, dy) = (f.bx, f.dy);
    let crank = f.pin(0, [0.0, 0.0], None);
    let coupler = f.pin(1, [0.0, 40.0], Some(0));
    let rocker = f.pin(2, [bx, dy], None);
    let before: Vec<_> = [crank, coupler, rocker]
        .iter()
        .map(|j| f.t.joint_data(*j))
        .collect();
    let close = f.pin(2, [bx, 40.0], Some(1));
    let data = f.t.doc.data();
    assert_eq!(
        data.feature(close).unwrap().type_id,
        kmb_asm::ring::CLOSING_JOINT
    );
    let after: Vec<_> = [crank, coupler, rocker]
        .iter()
        .map(|j| f.t.joint_data(*j))
        .collect();
    assert_eq!(before, after, "前のジョイントは書き換えない");
    let c: kmb_asm::ring::ClosingJoint =
        serde_json::from_value(data.feature(close).unwrap().data.clone()).unwrap();
    assert_eq!(
        (c.side_b.clone(), c.side_c.clone(), c.drivers.clone()),
        (vec![crank, coupler], vec![rocker], vec![crank])
    );
    // 作った位置では何も動かない
    let rocker0 = f.t.bounds(f.roots[2]);
    f.t.set_joint(crank, |j| j.angle = "30 deg".into());
    let (pa, p) = f.ends(30.0);
    let turn = angle_deg(pa, p);
    let rocker_deg = angle_deg([bx, dy], p) - 90.0;
    let rocker_now = f.t.bounds(f.roots[2]);
    assert!(!near(rocker_now.0, rocker0.0));
    // 輪で決まるジョイントの今の様子は解いた値
    let d = animation::drive_of(&f.t.report, rocker).unwrap();
    assert!((d.value.to_degrees() - rocker_deg).abs() < 1e-6, "{d:?}");
    let d = animation::drive_of(&f.t.report, coupler).unwrap();
    assert!((d.value.to_degrees() - (turn - 30.0)).abs() < 1e-6, "{d:?}");
    // 閉じるジョイントを消すと、揺れ腕は自分のジョイントの値(0)の位置へ戻り、取り消すとまた閉じる
    f.t.doc
        .apply(Transaction::new(
            "消す",
            vec![Op::RemoveFeature { id: close }],
        ))
        .unwrap();
    f.t.recompute();
    assert!(near(f.t.bounds(f.roots[2]).0, rocker0.0));
    assert!(f.t.doc.undo());
    f.t.recompute();
    assert!(near(f.t.bounds(f.roots[2]).0, rocker_now.0));
    // 連結棒の上の札を、閉じるジョイントの後で連結棒につなぐ: 札は連結棒と一緒に動く(値は 0)
    let tag = f.pin(3, [50.0, 44.0], Some(1));
    assert!(
        f.t.joint_data(tag).follows.contains(&close),
        "{:?}",
        f.t.joint_data(tag).follows
    );
    let want = moved_box(TAG, [0.0, 40.0], pa, turn);
    assert!(
        near_xy(&f.t, f.roots[3], want),
        "札 {:?}、期待 {want:?}",
        f.t.bounds(f.roots[3])
    );
    f.t.set_joint(crank, |j| j.angle = "-20 deg".into());
    let (pa, p) = f.ends(-20.0);
    let want = moved_box(TAG, [0.0, 40.0], pa, angle_deg(pa, p));
    assert!(
        near_xy(&f.t, f.roots[3], want),
        "札 {:?}、期待 {want:?}",
        f.t.bounds(f.roots[3])
    );
    // 一覧の表: 種類の列と値の列
    let table = kmb_asm::joint_table(&f.t.cx());
    let row = |id: FeatureId| {
        table
            .rows
            .iter()
            .find(|r| r[0] == id.0.to_string())
            .unwrap()
            .clone()
    };
    assert!(row(close)[2].starts_with("輪を閉じる"), "{:?}", row(close));
    assert!(
        row(rocker)[8].starts_with("輪で決まる"),
        "{:?}",
        row(rocker)
    );
    assert!(!row(crank)[8].contains("輪"), "{:?}", row(crank));
    // 保存して読み直しても同じ位置
    let back = Document::from_json(&f.t.doc.to_json()).unwrap();
    let mut t2 = Bench::new(back);
    t2.recompute();
    for r in f.roots {
        assert!(near(t2.bounds(r).0, f.t.bounds(r).0));
    }
}

/// 確かめること: 輪で決まるジョイントを連動元にした後ろのジョイントは、輪を閉じた値で動く。
#[test]
fn a_joint_linked_to_a_ring_joint_follows_the_closed_value() {
    let mut b = DocBuilder::new();
    let last = [
        block(&mut b, "クランク", CRANK, 2.0, 0.0),
        block(&mut b, "連結棒", [0.0, 38.0, 100.0, 4.0], 2.0, 2.0),
        block(&mut b, "揺れ腕", [98.0, -30.0, 4.0, 70.0], 2.0, 4.0),
        block(&mut b, "車", [150.0, 0.0, 10.0, 10.0], 2.0, 0.0),
    ];
    let mut t = Bench::new(b.finish("四節リンクと車"));
    t.recompute();
    let roots = last.map(|f| body_root(t.doc.data(), &t.reg, f));
    let mut f = FourBar {
        t,
        roots,
        last,
        bx: 100.0,
        dy: -30.0,
    };
    let [crank, _, rocker, _] = f.joined();
    let wheel = f.pin(3, [155.0, 5.0], None);
    f.t.set_joint(wheel, |j| {
        j.drive_by = kmb_asm::joint::DriveBy::Link;
        j.link_joint = Some(rocker);
        j.link_lead = "360 deg".into();
        j.link_follow = "360 deg".into();
    });
    f.t.set_joint(crank, |j| j.angle = "45 deg".into());
    let (_, p) = f.ends(45.0);
    let want = angle_deg([100.0, -30.0], p) - 90.0;
    let d = animation::drive_of(&f.t.report, wheel).unwrap();
    assert!((d.value.to_degrees() - want).abs() < 1e-6, "{d:?} {want}");
}

/// 確かめること: スライダクランク(クランク 30、連結棒 50、ピストンは X の向きのスライダ)で、
/// クランクを回すとピストンが式どおりの位置へ動く。
#[test]
fn a_slider_crank_moves_the_piston_where_the_rod_reaches() {
    let mut b = DocBuilder::new();
    let last = [
        block(&mut b, "クランク", [-2.0, 0.0, 4.0, 30.0], 2.0, 0.0),
        block(&mut b, "連結棒", [0.0, 13.0, 40.0, 4.0], 2.0, 2.0),
        block(&mut b, "ピストン", [35.0, -5.0, 10.0, 10.0], 2.0, 4.0),
    ];
    let mut t = Bench::new(b.finish("スライダクランク"));
    t.recompute();
    let roots = last.map(|f| body_root(t.doc.data(), &t.reg, f));
    let pin = |t: &mut Bench, moving: usize, at: [f64; 3], axis: [f64; 3], base: Option<usize>| {
        t.joint(
            Origin {
                feature: last[moving],
                point: at,
                axis,
                at: None,
            },
            base.map(|i| last[i]),
        )
    };
    let z = [0.0, 0.0, 1.0];
    let crank = pin(&mut t, 0, [0.0; 3], z, None);
    pin(&mut t, 1, [0.0, 30.0, 0.0], z, Some(0));
    let slide = pin(&mut t, 2, [40.0, 0.0, 0.0], [1.0, 0.0, 0.0], None);
    t.set_joint(slide, |j| j.kind = JointKind::Slider);
    let close = pin(&mut t, 2, [40.0, 0.0, 0.0], z, Some(1));
    assert_eq!(
        t.doc.data().feature(close).unwrap().type_id,
        kmb_asm::ring::CLOSING_JOINT
    );
    let piston0 = t.bounds(roots[2]);
    for deg in [40.0, 120.0, -150.0] {
        t.set_joint(crank, |j| j.angle = format!("{deg} deg"));
        let pa = turned([0.0, 30.0], [0.0, 0.0], deg);
        let x = pa[0] + (50.0f64 * 50.0 - pa[1] * pa[1]).sqrt();
        let b = t.bounds(roots[2]);
        assert!(
            (b.0[0] - (piston0.0[0] + x - 40.0)).abs() < 0.01
                && (b.0[1] - piston0.0[1]).abs() < 0.01,
            "{deg} 度: {b:?}、ピストンの点 x = {x}"
        );
        let d = animation::drive_of(&t.report, slide).unwrap();
        assert!((d.value - (x - 40.0)).abs() < 1e-6, "{d:?}");
    }
}

/// 確かめること: 寸法が届かない所までクランクを回すと、閉じるジョイントが誤りになり、離れと
/// どこまで閉じたかを文で出す(黙って近くに置かない)。輪の部品は前のジョイントの位置のまま。
#[test]
fn a_ring_that_cannot_reach_says_how_far_it_is() {
    // 揺れ腕 30 と連結棒 60 では、クランクを 90 度回すと届かない(離れ 100.5 > 90)
    let mut f = four_bar(60.0, 10.0);
    let [crank, _, _, close] = f.joined();
    let mut j = f.t.joint_data(crank);
    j.angle = "90 deg".into();
    f.t.doc
        .apply(Transaction::new(
            "回す",
            vec![Op::SetFeatureData {
                id: crank,
                data: serde_json::to_value(j).unwrap(),
            }],
        ))
        .unwrap();
    f.t.report = f.t.doc.recompute(&f.t.reg, &*f.t.k);
    let message = match f.t.report.features.iter().find(|r| r.id == close) {
        Some(kmb_core::FeatureResult {
            status: kmb_core::FeatureStatus::Error { message },
            ..
        }) => message.clone(),
        r => panic!("{r:?}"),
    };
    assert!(
        message.contains("輪が閉じません") && message.contains("mm") && message.contains("%"),
        "{message}"
    );
}

#[path = "ring_tests/motion.rs"]
mod motion_closed;
