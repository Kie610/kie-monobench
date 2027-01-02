//! 頼んだ形と違う物を、何も言わずに返さないこと。確かめること:
//! - 棚の上のボス: 棚の縁のフィレットと面取り、棚の側面のオフセットと勾配で、ボスが消えない
//! - ポケットの底・ボスの載った面のオフセット: 厚みの残る範囲で作れ、突き抜ける量は止まる
//! - 中空の箱: 外の辺と外の面を壁の厚さを越えて削ると、空所の分まで体積が合うか止まる
//! - 中空の輪郭の閉じたスイープ、箱を何度も通るスイープ、太さの同じ円柱の足し引き、円筒の面の厚み付け
//! - 辺・面・道具を選ぶ順を変えても同じ形になる
//!
//! できた形の体積を寸法から求めた値と比べ、離れた塊の数も数える。止まった時に作れる大きさが案内
//! されれば、その大きさで作り直して体積も見る。

use super::edge_hard_tests::{Plane, block, cylinder, edges_of, extrude, integral};
use super::shell_wall_tests::{insert, plane_face, shell_of};
use super::swept_hard_tests::{circle, lines, rect};
use super::tests::{TestKernel, registry};
use super::*;
use kmb_cad_modify::{DELETE_FACES, DRAFT, OFFSET_FACES};
use kmb_cad_sweep::SWEEP;
use kmb_core::{Document, FeatureId, FeatureStatus, Ref};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

pub(super) const LEFT: Plane = ([-1.0, 0.0, 0.0], [0.0; 3]);
pub(super) const RIGHT: Plane = ([1.0, 0.0, 0.0], [40.0, 0.0, 0.0]);
pub(super) const FRONT: Plane = ([0.0, -1.0, 0.0], [0.0; 3]);
pub(super) const BOTTOM: Plane = ([0.0, 0.0, -1.0], [0.0; 3]);
pub(super) const TOP: Plane = ([0.0, 0.0, 1.0], [0.0, 0.0, 10.0]);
/// 40×30×10 の板([`plate`])の体積
const PLATE: f64 = 12_000.0;

/// できた形。
#[derive(Debug)]
pub(super) struct Made {
    pub(super) volume: f64,
    /// 離れた塊の数(閉じた空洞の殻も 1 つに数える)
    pub(super) lumps: usize,
    pub(super) warned: bool,
}

/// 機能を 1 つずつ足していく文書。`last` は最後の機能。
pub(super) struct Model {
    pub(super) k: TestKernel,
    doc: Document,
    pub(super) last: FeatureId,
}

impl Model {
    pub(super) fn new(build: impl FnOnce(&mut DocBuilder) -> FeatureId) -> Self {
        let mut b = DocBuilder::new();
        let last = build(&mut b);
        Model {
            k: TestKernel::new(),
            doc: b.finish("形"),
            last,
        }
    }

    pub(super) fn outputs(&mut self) -> Result<kmb_core::Outputs, String> {
        let report = self.doc.recompute(&registry(), &*self.k);
        match report.feature(self.last).unwrap() {
            FeatureStatus::Ok { outputs, .. } => Ok(outputs.clone()),
            FeatureStatus::Error { message } => Err(message.clone()),
            s => panic!("{s:?}"),
        }
    }

    pub(super) fn made(&mut self) -> Result<Made, String> {
        let out = self.outputs()?;
        let kmb_core::Value::Shape(h) = out["body"] else {
            panic!("形が無い")
        };
        Ok(Made {
            volume: self.k.mass(h).unwrap().volume,
            lumps: kmb_cad::piece_count(&*self.k, h).unwrap(),
            warned: !kmb_core::warnings_with(&out, |_| None).is_empty(),
        })
    }

    pub(super) fn faces(&mut self) -> Vec<kmb_core::FaceInfo> {
        let kmb_core::Value::Shape(h) = self.outputs().unwrap()["body"] else {
            panic!("形が無い")
        };
        self.k.faces(h).unwrap()
    }

    pub(super) fn face(&mut self, p: Plane) -> Json {
        let face = plane_face(&self.faces(), p.0, p.1);
        json!({"kind": "face", "feature": self.last.0, "face": face})
    }

    pub(super) fn edge(&mut self, a: Plane, b: Plane) -> Vec<Json> {
        edges_of(&self.faces(), self.last, [a, b])
    }

    pub(super) fn add(&mut self, type_id: &str, data: Json) -> &mut Self {
        self.last = insert(&mut self.doc, type_id, data);
        self
    }

    pub(super) fn offset(&mut self, faces: &[Json], d: f64) -> &mut Self {
        self.add(
            OFFSET_FACES,
            json!({"faces": faces, "distance": format!("{d} mm")}),
        )
    }

    pub(super) fn draft(&mut self, faces: &[Json], slope: f64) -> &mut Self {
        let angle = format!("{} deg", slope.atan().to_degrees());
        self.add(DRAFT, json!({"faces": faces, "angle": angle}))
    }

    /// 行ごとの辺と大きさで丸める(面取りする)。
    pub(super) fn finish_edges(&mut self, how: How, rows: &[(Vec<Json>, f64)]) -> &mut Self {
        let size = |r: f64| format!("{r} mm");
        let rows: Vec<Json> = rows
            .iter()
            .map(|(edges, r)| match how {
                How::Round => json!({"edges": edges, "radius": size(*r)}),
                How::Flat => json!({"edges": edges, "distance": size(*r)}),
                How::Uneven(other) => {
                    json!({"edges": edges, "distance": size(*r), "distance2": size(other)})
                }
            })
            .collect();
        let mut data = json!({"target": self.last.0, "rows": rows, "method": "blend"});
        if let How::Uneven(_) = how {
            data["kind"] = json!("two_distances");
        }
        let kind = if how == How::Round { FILLET } else { CHAMFER };
        self.add(kind, data)
    }
}

/// 辺の仕上げ方。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum How {
    Round,
    Flat,
    /// 2 つの距離(距離 1 は上か手前の面、距離 2 はこの値)
    Uneven(f64),
}

impl How {
    /// 大きさ `r` で、距離 1 の面の縁から `u` 入った所の、削る深さ。
    pub(super) fn depth(self, r: f64, u: f64) -> f64 {
        match self {
            _ if u >= r => 0.0,
            How::Round => r - (r * r - (r - u).powi(2)).sqrt(),
            How::Flat => r - u,
            How::Uneven(other) => other * (1.0 - u / r),
        }
    }

    /// 辺 1 mm あたりに削る断面積。
    pub(super) fn section(self, r: f64) -> f64 {
        match self {
            How::Round => (1.0 - PI / 4.0) * r * r,
            How::Flat => r * r / 2.0,
            How::Uneven(other) => r * other / 2.0,
        }
    }
}

/// 体積が合うか。カーネルの体積は環境で相対 2e-7 ほど変わるので、その 5 倍まで許す。
pub(super) fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1e3)
}

/// 止まった時の文が案内する、作れる大きさ。
pub(super) fn hint(message: &str) -> Option<f64> {
    let before = |end: &str| message.split(end).next().filter(|h| *h != message);
    before(" mm なら作れます")
        .and_then(|h| h.rsplit(' ').next())
        .or_else(|| message.split("収まる最大は ").nth(1)?.split(' ').next())
        .and_then(|v| v.parse().ok())
}

/// 大きさ `r` で作る。できれば体積が `want(r)` と合うこと。止まったら `refusable` で、案内された大きさで
/// 作り直した体積が合うこと。どちらも塊は `lumps` 個のまま。
fn check(
    name: &str,
    r: f64,
    refusable: bool,
    lumps: usize,
    make: &dyn Fn(f64) -> Result<Made, String>,
    want: &dyn Fn(f64) -> f64,
) {
    let good = |r: f64, m: Made| {
        let w = want(r);
        assert!(
            near(m.volume, w) && m.lumps == lumps,
            "{name} 大きさ {r}: {m:?} 期待 {w}"
        );
    };
    match make(r) {
        Ok(m) => good(r, m),
        Err(e) => {
            assert!(refusable, "{name} 大きさ {r}: {e}");
            let at = hint(&e).unwrap_or_else(|| panic!("{name}: 作れる大きさが無い: {e}"));
            assert!(at > 0.0 && at < r, "{name}: {e}");
            good(
                at,
                make(at).unwrap_or_else(|e| panic!("{name}: 案内の {at}: {e}")),
            );
        }
    }
}

fn plate(b: &mut DocBuilder) -> FeatureId {
    block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, 10.0)
}

/// 板の上の、x = `from`〜`to`(幅 10、高さ 8)のボス。
fn shelf(from: f64, to: f64) -> Model {
    Model::new(|b| {
        let on = Some((plate(b), Operation::Join));
        block(b, on, [from, 10.0], [to, 20.0], 10.0, 8.0)
    })
}

fn is_truck() -> bool {
    TestKernel::new().is_truck()
}

/// 棚の左の縁を大きさ 3 で仕上げる。ボスが仕上げの幅に丸ごと入る時は止まり、またがる時はボスの足元が
/// 仕上げの面まで延びる。2 つの距離の面取りは、ボスの足元の手前までに収める。
#[test]
fn finishing_the_rim_of_a_shelf_keeps_the_boss_on_it() {
    if is_truck() {
        kmb_contract::skip!("truck は辺の丸めを柱で削る形で作るので、ボスの足元に切れ目が入る");
    }
    for (from, to, inside) in [(0.5, 2.5, true), (1.0, 7.0, false), (3.5, 7.0, false)] {
        for how in [How::Round, How::Flat, How::Uneven(2.0)] {
            let refusable = inside || (matches!(how, How::Uneven(_)) && from < 3.0);
            check(
                &format!("ボス {from}〜{to} {how:?}"),
                3.0,
                refusable,
                1,
                &|r| {
                    let mut m = shelf(from, to);
                    let edges = m.edge(LEFT, TOP);
                    m.finish_edges(how, &[(edges, r)]).made()
                },
                &|r| {
                    let end = to.min(r).max(from);
                    let foot = integral(end - from, |u| how.depth(r, from + u));
                    PLATE + (to - from) * 80.0 - 30.0 * how.section(r) + 10.0 * foot
                },
            );
        }
    }
    let mut m = Model::new(|b| {
        let on = Some((plate(b), Operation::Join));
        cylinder(b, on, [1.5, 15.0], 1.0, 10.0, 8.0)
    });
    let edges = m.edge(LEFT, TOP);
    let e = m.finish_edges(How::Round, &[(edges, 3.0)]).made();
    assert!(e.unwrap_err().contains("消えます"), "丸いボス");
}

/// 棚の左の側面を、ボスの足元より奥まで動かす。ボスは消えず、離れた塊になる時は注意が出る。
#[test]
fn moving_the_side_of_a_shelf_keeps_the_boss_on_it() {
    if is_truck() {
        kmb_contract::skip!("truck は面のオフセットを作れない");
    }
    for (from, to, lumps) in [(0.5, 2.5, 2), (1.0, 7.0, 1), (3.5, 7.0, 1)] {
        let body = PLATE + (to - from) * 80.0;
        for (name, cut) in [("オフセット", 900.0), ("勾配", 450.0)] {
            let mut m = shelf(from, to);
            let side = [m.face(LEFT)];
            let got = if name == "勾配" {
                m.draft(&side, 0.3).made()
            } else {
                m.offset(&side, -3.0).made()
            };
            match got {
                Ok(m) => assert!(
                    near(m.volume, body - cut) && m.lumps == lumps && m.warned == (lumps > 1),
                    "{name} ボス {from}〜{to}: {m:?} 期待 {}",
                    body - cut
                ),
                // 薄い板を作れない形は、面のオフセットだけが止まる
                Err(e) => assert!(name == "オフセット" && from < 3.0, "{name}: {e}"),
            }
        }
    }
}

/// 板の上に、裾へ 45° で広がる高さ 3 のボスを足す。板の上の面での断面は、`x` から 10×10。
fn wide_boss(b: &mut DocBuilder, body: FeatureId, x: f64) -> FeatureId {
    let profile = lines(b, SketchPlane::Xy, 0.0, &rect([x, 10.0], 10.0, 10.0), true);
    b.feature(
        EXTRUDE,
        "ボス",
        Extrude {
            profile: Some(profile),
            distance: "3 mm".into(),
            start: Start::Offset,
            start_offset: Some("10 mm".into()),
            taper: Some("45 deg".into()),
            operation: Operation::Join,
            target: Some(body),
            ..Default::default()
        },
    )
}

/// ポケットの底と、ボスの載った面を下げる。板の厚みが残る間は、ポケットの壁とボスの側面がそのまま
/// 延びた形になり(面積 × 動かした量だけ減る)、裏の面を突き抜ける量では理由を出して止まる。
#[test]
fn lowering_a_pocket_floor_or_the_face_under_a_boss_goes_as_deep_as_the_plate_allows() {
    if is_truck() {
        kmb_contract::skip!("truck は面のオフセットを作れない");
    }
    type Build = fn(&mut DocBuilder) -> FeatureId;
    let floor: Plane = ([0.0, 0.0, 1.0], [0.0, 0.0, 7.0]);
    fn pocket(b: &mut DocBuilder) -> FeatureId {
        let on = Some((plate(b), Operation::Cut));
        block(b, on, [10.0, 10.0], [30.0, 20.0], 7.0, 3.0)
    }
    let round_pocket: Build = |b| {
        let on = Some((plate(b), Operation::Cut));
        cylinder(b, on, [20.0, 15.0], 5.0, 7.0, 3.0)
    };
    // 裏に深さ 3 の段があり、ポケットの底の半分は残りが 4
    let recess: Build = |b| {
        let on = Some((pocket(b), Operation::Cut));
        block(b, on, [20.0, 5.0], [35.0, 25.0], 0.0, 3.0)
    };
    let boss: Build = |b| {
        let on = Some((plate(b), Operation::Join));
        block(b, on, [10.0, 10.0], [18.0, 20.0], 10.0, 8.0)
    };
    // 裾の間は 2 mm。1 mm より深く下げると裾が重なる
    let wide_bosses: Build = |b| {
        let p = plate(b);
        let p = wide_boss(b, p, 5.0);
        wide_boss(b, p, 17.0)
    };
    let round = PI * 25.0;
    // (名前, 形, 下げる面, 元の体積, 下げる面の面積, 作れる量, 止まる量)
    type Case = (
        &'static str,
        Build,
        Plane,
        f64,
        f64,
        &'static [f64],
        &'static [f64],
    );
    let cases: [Case; 4] = [
        (
            "ポケット",
            pocket,
            floor,
            11_400.0,
            200.0,
            &[2.0, 6.0],
            &[9.0],
        ),
        (
            "丸いポケット",
            round_pocket,
            floor,
            PLATE - 3.0 * round,
            round,
            &[5.0],
            &[9.0],
        ),
        (
            "裏に段のあるポケット",
            recess,
            floor,
            10_500.0,
            200.0,
            &[3.0],
            &[5.0],
        ),
        ("ボス", boss, TOP, 12_640.0, 1120.0, &[4.0, 9.0], &[12.0]),
    ];
    for (name, build, at, v, area, fits, past) in cases {
        for (d, fits) in fits
            .iter()
            .map(|d| (*d, true))
            .chain(past.iter().map(|d| (*d, false)))
        {
            let mut m = Model::new(build);
            let face = [m.face(at)];
            match m.offset(&face, -d).made() {
                Ok(m) => assert!(
                    fits && near(m.volume, v - area * d) && m.lumps == 1,
                    "{name} {d}: {m:?} 期待 {}",
                    v - area * d
                ),
                Err(e) => assert!(!fits && e.contains("動かす量"), "{name} {d}: {e}"),
            }
        }
    }
    // 裾が重なる量では、重なりを 2 度数えた形を返さずに止まる
    for (d, fits) in [(0.5, true), (2.0, false)] {
        let mut m = Model::new(wide_bosses);
        let face = [m.face(TOP)];
        // 深さ `t` での断面積を、角錐台の式で足し上げる
        let section = |t: f64| (10.0 + 2.0 * t).powi(2);
        let boss = (3.0 + d) / 6.0 * (section(-3.0) + 4.0 * section((d - 3.0) / 2.0) + section(d));
        let want = PLATE - 1200.0 * d + 2.0 * boss;
        match m.offset(&face, -d).made() {
            Ok(m) => assert!(fits && near(m.volume, want), "裾 {d}: {m:?} 期待 {want}"),
            Err(e) => assert!(!fits && e.contains("動かす量"), "裾 {d}: {e}"),
        }
    }
}

/// 40×30×20 の箱を厚さ 2 のシェルにする。`open` なら上を開け、そうでなければ中を閉じた空洞にする。
/// 体積と、空洞の上の高さも返す。
fn hollow(open: bool) -> (Model, f64, f64) {
    let mut m = Model::new(|b| block(b, None, [0.0, 0.0], [40.0, 30.0], 0.0, 20.0));
    let pick = if open {
        serde_json::from_value(m.face((TOP.0, [0.0, 0.0, 20.0]))).unwrap()
    } else {
        Ref::Body(m.last)
    };
    m.add(SHELL, shell_of(vec![pick], 2.0));
    let top = if open { 20.0 } else { 18.0 };
    (m, 24_000.0 - 36.0 * 26.0 * (top - 2.0), top)
}

/// 中空の箱の外の辺を、壁の厚さより大きく仕上げる。空所に届かない大きさは計算どおり。届く大きさは、
/// 空所の分を削りすぎた形や中の詰まった形を返さずに止まり、作れる大きさを案内する。
#[test]
fn finishing_an_outer_edge_of_a_hollow_box_does_not_break_into_the_cavity() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルを作れない");
    }
    for open in [true, false] {
        let lumps = if open { 1 } else { 2 };
        for (name, pair, length) in [("縦", [LEFT, FRONT], 20.0), ("底", [LEFT, BOTTOM], 30.0)] {
            for (how, r, breaks) in [
                (How::Round, 5.0, false),
                (How::Round, 8.0, true),
                (How::Flat, 3.0, false),
                (How::Flat, 5.0, true),
            ] {
                let volume = hollow(open).1;
                check(
                    &format!("開口 {open} {name} {how:?}"),
                    r,
                    breaks,
                    lumps,
                    &|r| {
                        let mut m = hollow(open).0;
                        let edges = m.edge(pair[0], pair[1]);
                        m.finish_edges(how, &[(edges, r)]).made()
                    },
                    &|r| volume - length * how.section(r),
                );
            }
        }
    }
}

/// 中空の箱の左の壁を傾ける・内へ動かす。壁を越えた分は空所とつながり、体積は空所の分だけ減らない。
#[test]
fn cutting_into_a_hollow_box_counts_the_cavity_once() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルを作れない");
    }
    for open in [true, false] {
        // 傾き 0.2 の勾配は、高さ 10 から上で壁(2)を越える
        let (mut m, volume, top) = hollow(open);
        let side = [m.face(LEFT)];
        let cavity = 26.0 * 0.1 * (top - 10.0) * (top - 10.0);
        let want = volume - 30.0 * 0.1 * 400.0 + cavity;
        let got = m.draft(&side, 0.2).made().unwrap();
        assert!(near(got.volume, want), "開口 {open} 勾配: {got:?} {want}");

        let (mut m, volume, _) = hollow(open);
        let side = [m.face(LEFT)];
        let got = m.offset(&side, -1.0).made().unwrap();
        assert!(near(got.volume, volume - 600.0), "開口 {open}: {got:?}");
    }
}

/// 中空の箱の左の壁(厚さ 2)を、内へ 3 動かす。形ができれば体積が合い、できなければ止まる。計算の途中で
/// 消した線を読むと、何度かに 1 度アプリごと落ちるので、続けて作る。
#[test]
fn moving_a_wall_past_its_cavity_does_not_crash() {
    if is_truck() {
        kmb_contract::skip!("truck はシェルを作れない");
    }
    for i in 0..12 {
        let (mut m, volume, top) = hollow(true);
        let side = [m.face(LEFT)];
        if let Ok(got) = m.offset(&side, -3.0).made() {
            let want = volume - 1800.0 + 26.0 * (top - 2.0);
            assert!(near(got.volume, want), "{i}: {got:?} {want}");
        }
    }
}

/// XY の、原点を中心にした正方形(半分の幅 `half`)。`hole` が正なら、その半分の幅の穴を開ける。
fn square(b: &mut DocBuilder, half: f64, hole: f64) -> FeatureId {
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    for h in [half, hole].into_iter().filter(|h| *h > 0.0) {
        let c = rect([-h, -h], 2.0 * h, 2.0 * h).map(|p| s.fixed_point(p[0], p[1]));
        for i in 0..4 {
            s.line(c[i], c[(i + 1) % 4]);
        }
    }
    b.feature(kmb_sketch::SKETCH, "輪郭", s.build())
}

fn sweep(
    b: &mut DocBuilder,
    profile: FeatureId,
    path: &[[f64; 2]],
    closed: bool,
    on: Option<(FeatureId, Operation)>,
) -> FeatureId {
    let path = lines(b, SketchPlane::Zx, 0.0, path, closed);
    let (target, operation) = on.map_or((None, Operation::New), |(t, o)| (Some(t), o));
    b.feature(
        SWEEP,
        "スイープ",
        json!({"profile": profile, "path": {"sketch": path}, "operation": operation, "target": target}),
    )
}

/// 四角い管のスイープは、角のある線でも閉じた枠でも中が空のまま。箱を出てまた貫く棒は、箱の中を通る
/// 長さの分だけ足す・引く。
#[test]
fn swept_tubes_stay_hollow_and_rods_count_their_length_inside_a_box() {
    if is_truck() {
        kmb_contract::skip!("truck はスイープを作れない");
    }
    let frame = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]];
    for hole in [2.0, 2.9] {
        let area = 4.0 * (9.0 - hole * hole);
        for (path, closed, length) in [(&frame[..3], false, 70.0), (&frame[..], true, 140.0)] {
            let got = Model::new(|b| {
                let profile = square(b, 3.0, hole);
                sweep(b, profile, path, closed, None)
            })
            .made()
            .unwrap();
            assert!(
                near(got.volume, area * length),
                "穴 {hole} 閉じた枠 {closed}: {got:?} 期待 {}",
                area * length
            );
        }
    }
    // 箱の中を 15 mm 進んで出て、戻って 20 mm を貫く棒(全部で 86 mm)
    let path = [[0.0, 0.0], [30.0, 0.0], [30.0, 6.0], [-20.0, 6.0]];
    for (operation, want) in [
        (Operation::Cut, 8000.0 - 16.0 * 35.0),
        (Operation::Join, 8000.0 + 16.0 * 51.0),
    ] {
        let got = Model::new(|b| {
            let on = block(b, None, [-10.0, -10.0], [10.0, 10.0], -5.0, 20.0);
            let profile = square(b, 2.0, 0.0);
            sweep(b, profile, &path, false, Some((on, operation)))
        })
        .made()
        .unwrap();
        assert!(near(got.volume, want), "{operation:?}: {got:?} 期待 {want}");
    }
}

/// 太さの同じ円柱(半径 5、長さ 40)を中心で直角に交わらせる。共通の部分は 16 r³ / 3。
#[test]
fn equal_cylinders_crossing_at_their_centres_share_the_exact_volume() {
    if is_truck() {
        kmb_contract::skip!("truck は太さの同じ円柱の交わりを計算できない");
    }
    let (one, common) = (PI * 1000.0, 16.0 * 125.0 / 3.0);
    for (operation, want) in [
        (Operation::Join, 2.0 * one - common),
        (Operation::Cut, one - common),
        (Operation::Intersect, common),
    ] {
        let got = Model::new(|b| {
            let up = cylinder(b, None, [0.0; 2], 5.0, -20.0, 40.0);
            let across = circle(b, SketchPlane::Yz, 0.0, [0.0; 2], 5.0);
            extrude(b, Some((up, operation)), across, -20.0, 40.0)
        })
        .made()
        .unwrap();
        assert!(near(got.volume, want), "{operation:?}: {got:?} 期待 {want}");
    }
}

/// 四分の一の円筒の面(半径 5、高さ 20)の厚み付け。外へは計算どおり。内へは、厚みが半径に届くと止まる。
#[test]
fn thickening_a_cylinder_face_inward_stops_at_its_axis() {
    if is_truck() {
        kmb_contract::skip!("truck は IGES の面を読めない");
    }
    let w = 0.5f64.sqrt().to_string();
    let mut p: Vec<String> = "128,2,1,2,1,0,0,0,0,0,0,0,0,1,1,1,0,0,1,1"
        .split(',')
        .map(String::from)
        .collect();
    for _ in 0..2 {
        p.extend(["1".to_string(), w.clone(), "1".into()]);
    }
    for z in [0.0, 20.0] {
        for [x, y] in [[5.0, 0.0], [5.0, 5.0], [0.0, 5.0]] {
            p.extend([x, y, z].map(|c: f64| c.to_string()));
        }
    }
    p.extend(["0", "1", "0", "1"].map(String::from));
    let iges = super::iges_tests::iges_surface(&(p.join(",") + ";"));
    for t in [1.0, 4.99, 5.0, 8.0] {
        for side in ["front", "back", "both"] {
            let mut m = Model::new(|b| {
                b.feature(
                    kmb_cad_import_step::IMPORT_IGES,
                    "円筒の面",
                    &kmb_cad_import_step::ImportIges {
                        file: "cylinder.igs".into(),
                        iges: iges.clone(),
                        stand_up: false,
                        upright: false,
                    },
                )
            });
            let data = json!({"body": m.last, "thickness": format!("{t} mm"), "side": side});
            let got = m.add(kmb_cad_surface::THICKEN, data).made();
            // この面の表は外向き
            let (inner, outer): (f64, f64) = match side {
                "front" => (5.0, 5.0 + t),
                "back" => (5.0 - t, 5.0),
                _ => (5.0 - t / 2.0, 5.0 + t / 2.0),
            };
            match got {
                Ok(m) => {
                    let want = PI * 5.0 * (outer * outer - inner * inner);
                    assert!(
                        inner > 0.0 && near(m.volume, want),
                        "{side} {t}: {m:?} 期待 {want}"
                    );
                }
                Err(e) => assert!(inner <= 0.0, "{side} {t}: {e}"),
            }
        }
    }
}

const ORDERS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

/// 板の角に集まる 3 つの辺・3 つの面と、重なり合う 3 つの道具を、6 通りの順で選ぶ。体積はどの順でも同じ。
#[test]
fn the_order_of_picking_does_not_change_the_shape() {
    if is_truck() {
        kmb_contract::skip!("truck は面のオフセットとシェルを作れない");
    }
    let corner = [LEFT, FRONT, TOP];
    let pairs = [(0, 1), (0, 2), (1, 2)];
    let edges = |m: &mut Model| pairs.map(|(a, b)| m.edge(corner[a], corner[b]));
    // 半径 2 の丸めは、3 本の辺の先 2 mm ずつを球の角に置き換える
    let ball = How::Round.section(2.0) * 74.0 + 8.0 * (1.0 - PI / 6.0);
    // 距離 2 の面取りは、3 つの斜めの面の間を三角の面でつなぐ
    let patch = 160.0 - 8.0 + 2.0 + 2.0 / 3.0;
    let mut first: std::collections::HashMap<String, f64> = Default::default();
    for order in ORDERS {
        let mut same = |name: String, want: Option<f64>, m: &mut Model| {
            let v = m.made().unwrap_or_else(|e| panic!("{name} {order:?}: {e}"));
            let want = want.unwrap_or(*first.entry(name.clone()).or_insert(v.volume));
            assert!(
                (v.volume - want).abs() < 0.2,
                "{name} {order:?}: {v:?} 期待 {want}"
            );
        };
        for (how, want) in [
            (How::Round, Some(PLATE - ball)),
            (How::Flat, Some(PLATE - patch)),
            (How::Uneven(1.5), None),
        ] {
            for sizes in [[2.0; 3], [1.0, 2.0, 3.0]] {
                let mut m = Model::new(plate);
                let e = edges(&mut m);
                let rows = order.map(|i| (e[i].clone(), sizes[i]));
                let want = want.filter(|_| sizes == [2.0; 3]);
                m.finish_edges(how, &rows);
                same(format!("{how:?} {sizes:?}"), want, &mut m);
            }
        }
        let picked = |planes: [Plane; 3]| {
            let mut m = Model::new(plate);
            let faces = planes.map(|p| m.face(p));
            (m, order.map(|i| faces[i].clone()))
        };
        for (d, want) in [(-2.0, 38.0 * 28.0 * 8.0), (2.0, 42.0 * 32.0 * 12.0)] {
            let (mut m, faces) = picked(corner);
            m.offset(&faces, d);
            same(format!("オフセット {d}"), Some(want), &mut m);
        }
        let (mut m, faces) = picked(corner);
        let faces = faces.map(|f| serde_json::from_value(f).unwrap());
        m.add(SHELL, shell_of(faces.into(), 2.0));
        same("シェル".into(), Some(PLATE - 38.0 * 28.0 * 8.0), &mut m);
        let (mut m, faces) = picked([LEFT, FRONT, RIGHT]);
        m.draft(&faces, 0.2);
        let want = integral(10.0, |z| (40.0 - 0.4 * z) * (30.0 - 0.2 * z));
        same("勾配".into(), Some(want), &mut m);

        for operation in ["join", "cut"] {
            let mut tools = vec![];
            let mut m = Model::new(|b| {
                let target = plate(b);
                tools.push(block(b, None, [30.0, 5.0], [50.0, 15.0], 0.0, 10.0));
                tools.push(block(b, None, [35.0, 10.0], [55.0, 25.0], 5.0, 10.0));
                tools.push(cylinder(b, None, [40.0, 15.0], 6.0, 0.0, 10.0));
                target
            });
            let tool = order.map(|i| tools[i]);
            let data = json!({"target": m.last, "tool": tool, "operation": operation});
            m.add(BOOLEAN, data);
            same(format!("道具 {operation}"), None, &mut m);
        }

        // 角の面取りの 3 面を、間の三角の面と一緒に消すと、元の角に戻る
        let mut m = Model::new(plate);
        let all = edges(&mut m).concat();
        m.finish_edges(How::Flat, &[(all, 2.0)]);
        let feature = m.last;
        let slanted = |f: &kmb_core::FaceInfo| {
            f.planar
                .is_some_and(|p| p.normal.iter().filter(|n| n.abs() > 0.1).count() > 1)
        };
        let mut faces: Vec<_> = m.faces().into_iter().filter(slanted).collect();
        faces.sort_by(|a, b| a.area.total_cmp(&b.area));
        assert_eq!(faces.len(), 4);
        let pick: Vec<Json> = order
            .iter()
            .map(|i| i + 1)
            .chain([0])
            .map(|i| json!({"kind": "face", "feature": feature, "face": faces[i].name}))
            .collect();
        m.add(DELETE_FACES, json!({"faces": pick}));
        same("面を削除".into(), Some(PLATE), &mut m);
    }
}
