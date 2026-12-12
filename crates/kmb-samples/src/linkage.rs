//! 輪になる機構の見本: 四節リンクとスライダクランク。棒は XY の平らな板で、Z の向きに重ねる
//! (土台が下、クランクと揺れ腕・ピストンがその上、連結棒がいちばん上)。ジョイントは画面の
//! 「位置のままのジョイント」で作った時と同じデータを置き、輪の最後の 1 か所は輪を閉じる
//! ジョイント(`asm.closing_joint@1`)にする。同じデータになることは `linkage_tests` が
//! 操作を流して確かめる。

use crate::sample::{DocBuilder, SketchBuilder};
use kmb_asm::joint::{Frame, new_joint, perpendicular};
use kmb_asm::ring::{CLOSING_JOINT, ClosingJoint, Rider};
use kmb_asm::{JOINT, Joint, JointKind, Origin, Part};
use kmb_cad_extrude::EXTRUDE;
use kmb_core::{Document, FeatureId};
use kmb_sketch::SketchPlane;
use serde_json::json;

/// 棒の幅と板の厚さ(mm)。
const WIDTH: f64 = 8.0;
const THICK: f64 = 3.0;
const Z: [f64; 3] = [0.0, 0.0, 1.0];

/// 四節リンクの寸法(mm): クランク・連結棒・揺れ腕・土台の軸の間。
pub const FOUR_BAR: [f64; 4] = [40.0, 100.0, 70.0, 90.0];
/// スライダクランクの寸法(mm): クランク・連結棒。
pub const SLIDER_CRANK: [f64; 2] = [30.0, 100.0];

/// 中心 `a`・半径 `ra` と中心 `b`・半径 `rb` の円の交わりのうち、a→b の左側の点。
pub fn circles_meet(a: [f64; 2], ra: f64, b: [f64; 2], rb: f64) -> [f64; 2] {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]);
    let t = (ra * ra - rb * rb + l * l) / (2.0 * l);
    let h = (ra * ra - t * t).sqrt();
    let (ux, uy) = (d[0] / l, d[1] / l);
    [a[0] + t * ux - h * uy, a[1] + t * uy + h * ux]
}

/// 四節リンクの、作った時の 4 つの軸の点 [A(地面のクランクの軸), B, C, D(地面の揺れ腕の軸)]。
/// クランクは A から真上を向き、C は A→D の上の側。
pub fn four_bar_points() -> [[f64; 2]; 4] {
    let [crank, coupler, rocker, ground] = FOUR_BAR;
    let (a, b, d) = ([0.0, 0.0], [0.0, crank], [ground, 0.0]);
    // B→D の左側は、A→D から見て上の側
    let c = circles_meet(b, coupler, d, rocker);
    [a, b, c, d]
}

/// スライダクランクの、作った時の 3 つの軸の点 [A(クランクの軸), B, C(ピストンの軸。X 軸の上)]。
pub fn slider_crank_points() -> [[f64; 2]; 3] {
    let [crank, rod] = SLIDER_CRANK;
    [
        [0.0, 0.0],
        [0.0, crank],
        [(rod * rod - crank * crank).sqrt(), 0.0],
    ]
}

/// `p` から `q` へ向かう幅 `w` の棒(両端は軸の点から幅の半分だけ延ばす)の輪郭を、高さ `z0` から
/// 厚さ `THICK` だけ押し出す。押し出しの機能(ボディの最初で最後の機能)を返す。
fn bar(b: &mut DocBuilder, name: &str, p: [f64; 2], q: [f64; 2], w: f64, z0: f64) -> FeatureId {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let l = dx.hypot(dy);
    let (ux, uy) = (dx / l, dy / l);
    let (h, nx, ny) = (w / 2.0, -uy * w / 2.0, ux * w / 2.0);
    let corners = [
        [p[0] - ux * h + nx, p[1] - uy * h + ny],
        [p[0] - ux * h - nx, p[1] - uy * h - ny],
        [q[0] + ux * h - nx, q[1] + uy * h - ny],
        [q[0] + ux * h + nx, q[1] + uy * h + ny],
    ];
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let pts: Vec<_> = corners.iter().map(|c| s.fixed_point(c[0], c[1])).collect();
    for i in 0..4 {
        s.line(pts[i], pts[(i + 1) % 4]);
    }
    let sk = b.sketch(&format!("{name}の輪郭"), s);
    let mut data = json!({"profile": sk.0, "distance": format!("{THICK} mm")});
    if z0 != 0.0 {
        data["start"] = json!("offset");
        data["start_offset"] = json!(format!("{z0} mm"));
    }
    b.feature(EXTRUDE, name, data)
}

fn body(f: FeatureId) -> Part {
    Part::Body { root: f }
}

/// 位置のままの回転のジョイント(軸は `axis`、`at` を通る)。`bodies` は一緒に動かすボディ(動かす
/// 部品と、後からこの部品を土台にしてつないだ部品)。
fn pin(
    moving: FeatureId,
    base: FeatureId,
    at: [f64; 2],
    axis: [f64; 3],
    bodies: &[FeatureId],
) -> Joint {
    new_joint(
        body(moving),
        Some(body(base)),
        bodies.to_vec(),
        &Origin {
            feature: moving,
            point: [at[0], at[1], 0.0],
            axis,
            at: None,
        },
    )
}

/// 輪を閉じるジョイント(回転、Z の軸が `at` を通る)。輪のジョイントは作った位置(値が全部 0)で
/// 閉じているので、つないだ所の原点は B・C どちらの座標でも同じ。
fn close(
    moving: FeatureId,
    base: FeatureId,
    at: [f64; 2],
    side_b: Vec<FeatureId>,
    side_c: Vec<FeatureId>,
    riders: Vec<Rider>,
) -> ClosingJoint {
    let frame = Frame {
        origin: [at[0], at[1], 0.0],
        z: Z,
        x: perpendicular(Z),
    };
    ClosingJoint {
        kind: JointKind::Revolute,
        moving: body(moving),
        base: Some(body(base)),
        frame,
        base_frame: frame,
        follows: Vec::new(),
        drivers: vec![side_b[0]],
        side_b,
        side_c,
        driver: None,
        riders,
    }
}

fn rider(body: FeatureId, with: &[FeatureId]) -> Rider {
    Rider {
        body,
        with: with.to_vec(),
        attached: Vec::new(),
    }
}

/// ジョイントを順に、決めた数まで足す。足さなかったジョイントにも、足した時の番号を返す
/// (後のジョイントのデータを組めるように。番号は足した順に振られる)。
struct Joints<'a> {
    b: &'a mut DocBuilder,
    left: usize,
    next: u64,
}

impl<'a> Joints<'a> {
    /// `last` は直前に足した機能(番号はその次から)。
    fn new(b: &'a mut DocBuilder, last: FeatureId, count: usize) -> Self {
        Joints {
            b,
            left: count,
            next: last.0 + 1,
        }
    }

    fn put(&mut self, type_id: &str, name: &str, data: impl serde::Serialize) -> Option<FeatureId> {
        let want = FeatureId(self.next);
        self.next += 1;
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        let id = self.b.feature(type_id, name, data);
        assert_eq!(id, want, "ジョイントの番号は足した順");
        Some(id)
    }

    fn add(&mut self, name: &str, j: Joint) -> FeatureId {
        let id = FeatureId(self.next);
        self.put(JOINT, name, j);
        id
    }

    fn close(&mut self, name: &str, c: ClosingJoint) -> Option<FeatureId> {
        self.put(CLOSING_JOINT, name, c)
    }
}

/// 見本の文書と、主なジョイントの番号。
pub struct Linkage {
    pub doc: Document,
    /// クランクを回すジョイント(輪を動かす側)
    pub crank: FeatureId,
    /// 輪で値が決まる出力側のジョイント(四節リンクは揺れ腕の軸、スライダクランクはピストンの滑り)
    pub output: FeatureId,
    /// 輪を閉じるジョイント(置かなかった時は `None`)
    pub closing: Option<FeatureId>,
    /// 部品のボディ(押し出しの機能)。四節リンクは [土台, クランク, 連結棒, 揺れ腕]、
    /// スライダクランクは [土台, クランク, 連結棒, ピストン]
    pub bodies: [FeatureId; 4],
}

/// 四節リンク(土台・クランク 40・連結棒 100・揺れ腕 70・土台の軸の間 90 mm)。`joints` は置く
/// ジョイントの数(4 で輪を閉じるまで。少なくすると、その手前まで。試験が操作で続きを作って比べる)。
pub fn four_bar(joints: usize) -> Linkage {
    let [a, pb, pc, d] = four_bar_points();
    let mut b = DocBuilder::new();
    let ground = bar(&mut b, "土台", a, d, WIDTH * 1.5, -THICK);
    let crank = bar(&mut b, "クランク", a, pb, WIDTH, 0.0);
    let coupler = bar(&mut b, "連結棒", pb, pc, WIDTH, THICK);
    let rocker = bar(&mut b, "揺れ腕", d, pc, WIDTH, 0.0);
    let mut j = Joints::new(&mut b, rocker, joints);
    let jc = j.add("クランクの軸", pin(crank, ground, a, Z, &[crank, coupler]));
    let mut p = pin(coupler, crank, pb, Z, &[coupler]);
    p.follows = vec![jc];
    let jb = j.add("連結棒の軸", p);
    let jr = j.add("揺れ腕の軸", pin(rocker, ground, d, Z, &[rocker]));
    let c = close(
        rocker,
        coupler,
        pc,
        vec![jc, jb],
        vec![jr],
        vec![
            rider(crank, &[jc]),
            rider(coupler, &[jc, jb]),
            rider(rocker, &[jr]),
        ],
    );
    let closing = j.close("輪を閉じる軸", c);
    Linkage {
        doc: b.finish("四節リンク"),
        crank: jc,
        output: jr,
        closing,
        bodies: [ground, crank, coupler, rocker],
    }
}

/// スライダクランク(土台・クランク 30・連結棒 100、ピストンは X の向きに滑る)。`joints` は
/// [`four_bar`] と同じ。
pub fn slider_crank(joints: usize) -> Linkage {
    let [a, pb, pc] = slider_crank_points();
    let mut b = DocBuilder::new();
    let ground = bar(
        &mut b,
        "土台",
        [a[0], a[1]],
        [pc[0] + 40.0, 0.0],
        WIDTH * 2.5,
        -THICK,
    );
    let crank = bar(&mut b, "クランク", a, pb, WIDTH, 0.0);
    let rod = bar(&mut b, "連結棒", pb, pc, WIDTH, THICK);
    let piston = bar(
        &mut b,
        "ピストン",
        [pc[0] - 8.0, 0.0],
        [pc[0] + 8.0, 0.0],
        WIDTH * 2.0,
        0.0,
    );
    let mut j = Joints::new(&mut b, piston, joints);
    let jc = j.add("クランクの軸", pin(crank, ground, a, Z, &[crank, rod]));
    let mut p = pin(rod, crank, pb, Z, &[rod]);
    p.follows = vec![jc];
    let jb = j.add("連結棒の軸", p);
    let mut p = pin(piston, ground, pc, [1.0, 0.0, 0.0], &[piston]);
    p.kind = JointKind::Slider;
    let js = j.add("ピストンの滑り", p);
    let c = close(
        piston,
        rod,
        pc,
        vec![jc, jb],
        vec![js],
        vec![
            rider(crank, &[jc]),
            rider(rod, &[jc, jb]),
            rider(piston, &[js]),
        ],
    );
    let closing = j.close("輪を閉じる軸", c);
    Linkage {
        doc: b.finish("スライダクランク"),
        crank: jc,
        output: js,
        closing,
        bodies: [ground, crank, rod, piston],
    }
}

/// 四節リンクの見本の文書。
pub fn four_bar_document() -> Document {
    four_bar(4).doc
}

/// スライダクランクの見本の文書。
pub fn slider_crank_document() -> Document {
    slider_crank(4).doc
}
