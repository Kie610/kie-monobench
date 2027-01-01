//! 曲がった形・傾いた形の難しい物が、黙って違う形を返さないこと。確かめること:
//! - スイープ: 尖った角・きつい弧・自分と交わる経路と、経路を描いた順と向き・輪郭を置いた所の違い
//! - ロフト: 断面を描いた順と向きの違い・直角に置いた断面・辺で接する断面・交わる断面
//! - 勾配: 曲がった面、丸めの下の面、穴を抜ける面
//! - ほとんど直線の弧を回した面のオフセットと、スイープとロフトのボディのシェル
//!
//! どれも、寸法から手で求めた体積と合うか、理由つきで止まることを見る。

use super::edge_hard_tests::{block, cylinder};
use super::shell_wall_tests::{faces_of, insert, outcome, plane_face, shell_of};
use super::tests::TestKernel;
use super::*;
use kmb_cad_modify::{DRAFT, OFFSET_FACES};
use kmb_cad_sweep::{LOFT, Loft, PathRef, SWEEP, Section, Sweep};
use kmb_core::{FaceInfo, FeatureId, Ref};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;
use std::f64::consts::PI;

const UP: [f64; 3] = [0.0, 0.0, 1.0];
const DOWN: [f64; 3] = [0.0, 0.0, -1.0];

/// 期待する結果: 体積、誤りの文に入る言葉、またはそのどちらか。
#[derive(Clone, Copy, Debug)]
pub(super) enum Want {
    Volume(f64),
    Refused(&'static str),
    /// 体積が合うか、この言葉の入った理由で止まる(カーネルの丸めで、環境によって分かれる形)
    Either(f64, &'static str),
}
use Want::{Either, Refused, Volume};

/// 合わない物を集め、最後にまとめて示す。
#[derive(Default)]
pub(super) struct Table(Vec<String>);

impl Table {
    fn check(&mut self, name: &str, want: Want, got: Result<f64, String>) {
        let ok = match (&want, &got) {
            (Volume(w), Ok(v)) => (v - w).abs() < 1e-4 * w,
            (Refused(word), Err(m)) => m.contains(word),
            (Either(w, _), Ok(v)) => (v - w).abs() < 1e-4 * w,
            (Either(_, word), Err(m)) => m.contains(word),
            _ => false,
        };
        if !ok {
            self.0.push(format!("{name}: 期待 {want:?}、結果 {got:?}"));
        }
    }

    pub(super) fn body(
        &mut self,
        k: &TestKernel,
        name: &str,
        want: Want,
        build: &dyn Fn(&mut DocBuilder) -> FeatureId,
    ) {
        let mut b = DocBuilder::new();
        let id = build(&mut b);
        self.check(name, want, outcome(&mut b.finish("形"), id, k));
    }

    /// 作った形の、法線と通る点で選んだ面を開けて(無ければ閉じたまま)、厚さ 1 のシェルにする。
    fn shell(
        &mut self,
        k: &TestKernel,
        name: &str,
        want: Want,
        open: &[([f64; 3], [f64; 3])],
        build: &dyn Fn(&mut DocBuilder) -> FeatureId,
    ) {
        let mut b = DocBuilder::new();
        let id = build(&mut b);
        let mut doc = b.finish("シェル");
        let faces = faces_of(&mut doc, id, k);
        let pick: Vec<_> = match open {
            [] => vec![Ref::Body(id)],
            _ => open
                .iter()
                .map(|(normal, point)| Ref::Face {
                    feature: id,
                    face: plane_face(&faces, *normal, *point),
                })
                .collect(),
        };
        let shell = insert(&mut doc, SHELL, shell_of(pick, 1.0));
        self.check(name, want, outcome(&mut doc, shell, k));
    }

    pub(super) fn done(self) {
        assert!(self.0.is_empty(), "\n{}", self.0.join("\n"));
    }
}

fn offset_sketch(b: &mut DocBuilder, s: SketchBuilder, offset: f64) -> FeatureId {
    let mut sketch = s.build();
    if offset != 0.0 {
        sketch.offset = Some(format!("{offset} mm"));
    }
    b.feature(kmb_sketch::SKETCH, "スケッチ", sketch)
}

/// 点を順につないだ線。`closed` なら終わりから始まりへも引く。
pub(super) fn lines(
    b: &mut DocBuilder,
    plane: SketchPlane,
    offset: f64,
    points: &[[f64; 2]],
    closed: bool,
) -> FeatureId {
    let mut s = SketchBuilder::new(plane);
    let ids: Vec<_> = points.iter().map(|p| s.fixed_point(p[0], p[1])).collect();
    for w in ids.windows(2) {
        s.line(w[0], w[1]);
    }
    if closed {
        s.line(ids[ids.len() - 1], ids[0]);
    }
    offset_sketch(b, s, offset)
}

pub(super) fn circle(
    b: &mut DocBuilder,
    plane: SketchPlane,
    offset: f64,
    c: [f64; 2],
    r: f64,
) -> FeatureId {
    let mut s = SketchBuilder::new(plane);
    let o = s.fixed_point(c[0], c[1]);
    s.circle(o, &format!("{} mm", 2.0 * r), r);
    offset_sketch(b, s, offset)
}

/// XY の、原点を中心にした円(半径 `r`)か正方形(半分の幅 `r`)。
fn section(b: &mut DocBuilder, round: bool, z: f64, r: f64) -> FeatureId {
    if round {
        circle(b, SketchPlane::Xy, z, [0.0; 2], r)
    } else {
        let p = [[-r, -r], [r, -r], [r, r], [-r, r]];
        lines(b, SketchPlane::Xy, z, &p, true)
    }
}

/// 角 `p` から幅 `w`・高さ `h` の長方形。
pub(super) fn rect(p: [f64; 2], w: f64, h: f64) -> [[f64; 2]; 4] {
    let [x, y] = p;
    [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn sweep(b: &mut DocBuilder, profile: FeatureId, path: FeatureId) -> FeatureId {
    b.feature(
        SWEEP,
        "スイープ",
        Sweep {
            profile,
            regions: vec![],
            path: Some(PathRef {
                sketch: path,
                entity: None,
            }),
            operation: Operation::New,
            target: None,
            twist: None,
            scale: None,
        },
    )
}

fn loft(b: &mut DocBuilder, sections: &[FeatureId]) -> FeatureId {
    let section = |p: &FeatureId| Section {
        profile: Some(*p),
        ..Default::default()
    };
    b.feature(
        LOFT,
        "ロフト",
        Loft {
            sections: sections.iter().map(section).collect(),
            rails: vec![],
            operation: Operation::New,
            target: None,
        },
    )
}

/// 上へ 40 進み、`deg` の角で折り返してもう 40 進む管(`deg` は 2 本の線がはさむ角)。
fn corner(b: &mut DocBuilder, deg: f64, round: bool, r: f64) -> FeatureId {
    let (s, c) = deg.to_radians().sin_cos();
    let profile = section(b, round, 0.0, r);
    let points = [[0.0, 0.0], [40.0, 0.0], [40.0 - 40.0 * c, 40.0 * s]];
    let path = lines(b, SketchPlane::Zx, 0.0, &points, false);
    sweep(b, profile, path)
}

/// 上へ 20 進み、半径 `bend` の弧で 90° 曲がって 20 進む管。
fn bent(b: &mut DocBuilder, bend: f64, round: bool, r: f64) -> FeatureId {
    let profile = section(b, round, 0.0, r);
    let mut s = SketchBuilder::new(SketchPlane::Zx);
    let p = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0 + bend, bend],
        [20.0 + bend, bend + 20.0],
    ]
    .map(|p| s.fixed_point(p[0], p[1]));
    let c = s.fixed_point(20.0, bend);
    s.line(p[0], p[1]);
    s.arc(c, p[1], p[2]);
    s.line(p[2], p[3]);
    let path = b.feature(kmb_sketch::SKETCH, "経路", s.build());
    sweep(b, profile, path)
}

/// 経路の中心の線に輪郭の重心があれば、尖った角があっても体積は 断面 × 線の長さ になる。
/// 角が鋭すぎて継ぎ目が線より長くなる時と、壁が自分と交わる時は止まる。
#[test]
fn sweeps_round_sharp_corners_and_crossing_paths_are_exact_or_refused() {
    let k = &TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はスイープを作れない");
    }
    let mut t = Table::default();
    let area = PI * 4.0;
    for (deg, want) in [
        (90.0, Volume(area * 80.0)),
        (30.0, Volume(area * 80.0)),
        (10.0, Volume(area * 80.0)),
        (5.0, Refused("短く")),
    ] {
        t.body(k, &format!("角 {deg}"), want, &|b| {
            corner(b, deg, true, 2.0)
        });
    }
    t.body(k, "四角の角 15", Volume(16.0 * 80.0), &|b| {
        corner(b, 15.0, false, 2.0)
    });
    // 輪郭より小さい半径の弧は、内側の壁が裏返る
    for (bend, want) in [
        (1.0, Refused("交わ")),
        (2.0, Refused("交わ")),
        (2.01, Volume(area * (40.0 + 2.01 * PI / 2.0))),
    ] {
        t.body(k, &format!("弧 {bend}"), want, &|b| {
            bent(b, bend, true, 2.0)
        });
    }
    let zigzag: &[[f64; 2]] = &[
        [0.0, 0.0],
        [20.0, 0.0],
        [40.0, 10.0],
        [20.0, 20.0],
        [40.0, 30.0],
        [20.0, 40.0],
    ];
    let crossing = |end: f64| {
        [
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 20.0],
            [20.0, 20.0],
            [20.0, end],
        ]
    };
    for (name, points, want) in [
        (
            "ジグザグ",
            zigzag,
            Volume(area * (20.0 + 4.0 * 20f64.hypot(10.0))),
        ),
        ("横切る", &crossing(-20.0), Refused("交わ")),
        ("手前で止まる", &crossing(5.0), Volume(area * 95.0)),
    ] {
        t.body(k, name, want, &|b| {
            let p = section(b, true, 0.0, 2.0);
            let path = lines(b, SketchPlane::Zx, 0.0, points, false);
            sweep(b, p, path)
        });
    }
    // 上へ 40、半径 8 で 270° 回って、来た道を横切る
    t.body(k, "輪で横切る", Refused("交わ"), &|b| {
        let p = section(b, true, 0.0, 2.0);
        let mut s = SketchBuilder::new(SketchPlane::Zx);
        let q = [[0.0, 0.0], [40.0, 0.0], [32.0, 8.0], [32.0, -20.0]]
            .map(|p| s.fixed_point(p[0], p[1]));
        let c = s.fixed_point(40.0, 8.0);
        s.line(q[0], q[1]);
        s.arc(c, q[1], q[2]);
        s.line(q[2], q[3]);
        let path = b.feature(kmb_sketch::SKETCH, "経路", s.build());
        sweep(b, p, path)
    });
    t.done();
}

/// 輪郭が経路のどこにあっても、経路をどの順と向きで描いても、同じ形になる。輪郭が経路から離れて
/// いる時は、いちばん近い所にくっついた物として動く(重心の通る線の長さで体積が決まる)。
#[test]
fn sweeps_start_where_the_profile_is_however_the_path_is_drawn() {
    let k = &TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はスイープを作れない");
    }
    let mut t = Table::default();
    let area = PI * 9.0;
    // 両端が輪郭の平面に乗る U の字
    for x in [0.0, 30.0] {
        t.body(k, &format!("U の字 {x}"), Volume(area * 110.0), &|b| {
            let p = circle(b, SketchPlane::Xy, 0.0, [x, 0.0], 3.0);
            let points = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]];
            let path = lines(b, SketchPlane::Zx, 0.0, &points, false);
            sweep(b, p, path)
        });
    }
    // 閉じた長方形 40 × 30。YZ 平面の座標は (y, z)
    for start in 0..4 {
        for reverse in [false, true] {
            let mut points = rect([0.0; 2], 40.0, 30.0);
            points.rotate_left(start);
            if reverse {
                points.reverse();
            }
            for (name, center, want) in [
                ("角", [0.0, 0.0], Volume(area * 140.0)),
                ("外へ 5 離れる", [-5.0, 8.0], Volume(area * 180.0)),
                ("向こうの角", [30.0, 0.0], Volume(area * 140.0)),
                ("内側へ 15 離れる", [15.0, 0.0], Refused("交わ")),
            ] {
                let name = format!("長方形 {name} 始まり {start} 逆 {reverse}");
                t.body(k, &name, want, &|b| {
                    let p = circle(b, SketchPlane::Yz, 0.0, center, 3.0);
                    let path = lines(b, SketchPlane::Xy, 0.0, &points, true);
                    sweep(b, p, path)
                });
            }
        }
    }
    // 半径 20 の円の経路。輪郭は経路の始まり・反対側・90° の所・始まりから離れた所
    for (plane, center, radius) in [
        (SketchPlane::Zx, [0.0, 20.0], 20.0),
        (SketchPlane::Zx, [0.0, -20.0], 20.0),
        (SketchPlane::Yz, [20.0, 0.0], 20.0),
        (SketchPlane::Zx, [5.0, 25.0], 25.0),
    ] {
        let want = Volume(area * 2.0 * PI * radius);
        t.body(k, &format!("円 {plane:?} {center:?}"), want, &|b| {
            let p = circle(b, plane.clone(), 0.0, center, 3.0);
            let path = circle(b, SketchPlane::Xy, 0.0, [0.0; 2], 20.0);
            sweep(b, p, path)
        });
    }
    // 輪郭の平面が弧の途中を横切る長円(長さ 40 の線と半径 10 の弧)。先の線の向きで、たどる向きが変わる
    for clockwise in [false, true] {
        let want = Volume(area * (80.0 + 20.0 * PI));
        t.body(k, &format!("長円 {clockwise}"), want, &|b| {
            let p = circle(b, SketchPlane::Zx, 0.0, [0.0, -10.0], 3.0);
            let mut s = SketchBuilder::new(SketchPlane::Xy);
            let q = [[0.0, -10.0], [40.0, -10.0], [40.0, 10.0], [0.0, 10.0]]
                .map(|p| s.fixed_point(p[0], p[1]));
            let (left, right) = (s.fixed_point(0.0, 0.0), s.fixed_point(40.0, 0.0));
            if clockwise {
                s.line(q[1], q[0]);
            } else {
                s.line(q[0], q[1]);
            }
            s.arc(right, q[1], q[2]);
            s.line(q[2], q[3]);
            s.arc(left, q[3], q[0]);
            let path = b.feature(kmb_sketch::SKETCH, "経路", s.build());
            sweep(b, p, path)
        });
    }
    // 輪郭の平面が線の途中を横切る閉じた経路
    t.body(k, "辺の途中", Volume(area * 140.0), &|b| {
        let p = circle(b, SketchPlane::Yz, 0.0, [0.0; 2], 3.0);
        let path = lines(
            b,
            SketchPlane::Xy,
            0.0,
            &rect([-10.0, 0.0], 40.0, 30.0),
            true,
        );
        sweep(b, p, path)
    });
    t.done();
}

/// 断面の線を描いた順と向き・スケッチの平面の向きによらず、ねじれずにつながる。続く断面が辺で
/// 接していればくさびになり、交わっていれば止まる。
#[test]
fn lofts_join_sections_however_they_are_drawn_and_placed() {
    let k = &TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はロフトを作れない");
    }
    let mut t = Table::default();
    for start in 0..4 {
        for reverse in [false, true] {
            let mut points = rect([0.0; 2], 20.0, 10.0);
            points.rotate_left(start);
            if reverse {
                points.reverse();
            }
            let name = format!("平行 始まり {start} 逆 {reverse}");
            t.body(k, &name, Volume(6000.0), &|b| {
                let low = rect([0.0; 2], 20.0, 10.0);
                let low = lines(b, SketchPlane::Xy, 0.0, &low, true);
                let high = lines(b, SketchPlane::Xy, 30.0, &points, true);
                loft(b, &[low, high])
            });
        }
    }
    // XY(y が gap から)と ZX(z が gap から)の 20 × 10。側面から見ると、直角二等辺三角形の差
    for (gap, want) in [
        (5.0, Volume(2000.0)),
        (0.0, Volume(1000.0)),
        (-5.0, Refused("交わ")),
    ] {
        for side in [1.0, -1.0] {
            let from = if side > 0.0 { gap } else { -gap - 10.0 };
            t.body(k, &format!("直角 {gap} 側 {side}"), want, &|b| {
                let low = rect([0.0, from], 20.0, 10.0);
                let low = lines(b, SketchPlane::Xy, 0.0, &low, true);
                let high = rect([gap, 0.0], 10.0, 20.0);
                let high = lines(b, SketchPlane::Zx, 0.0, &high, true);
                loft(b, &[low, high])
            });
        }
    }
    // 直角に置いた半径 5 の円: 共通の線から中心まで c なら、断面 25π の高さ c の和
    for c in [5.0, 10.0] {
        t.body(
            k,
            &format!("直角の円 {c}"),
            Volume(25.0 * PI * c),
            &|b| {
                let low = circle(b, SketchPlane::Xy, 0.0, [0.0, c], 5.0);
                let high = circle(b, SketchPlane::Zx, 0.0, [c, 0.0], 5.0);
                loft(b, &[low, high])
            },
        );
    }
    // 3 つの断面で 180° 曲がる
    t.body(k, "半周", Volume(8000.0), &|b| {
        let sections = [
            (SketchPlane::Xy, rect([0.0, 10.0], 20.0, 10.0)),
            (SketchPlane::Zx, rect([10.0, 0.0], 10.0, 20.0)),
            (SketchPlane::Xy, rect([0.0, -20.0], 20.0, 10.0)),
        ]
        .map(|(plane, points)| lines(b, plane, 0.0, &points, true));
        loft(b, &sections)
    });
    t.done();
}

/// 尖った角・弧のある管のシェル。壁の体積は、外と内の断面の差 × 線の長さ + 閉じた端の板。
#[test]
fn shells_of_bent_sweeps_keep_the_wall() {
    let k = &TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はスイープを作れない");
    }
    let mut t = Table::default();
    let wall = |round: bool, length: f64| {
        let shape = if round { PI } else { 4.0 };
        Volume(shape * (25.0 * length - 16.0 * (length - 1.0)))
    };
    for (deg, round) in [(90.0, true), (30.0, true), (20.0, true), (20.0, false)] {
        let name = format!("角 {deg} 円 {round}");
        t.shell(k, &name, wall(round, 80.0), &[(DOWN, [0.0; 3])], &|b| {
            corner(b, deg, round, 5.0)
        });
    }
    let want = wall(true, 40.0 + 6.0 * PI / 2.0);
    t.shell(k, "弧 6", want, &[(DOWN, [0.0; 3])], &|b| {
        bent(b, 6.0, true, 5.0)
    });
    t.done();
}

/// ロフトのボディのシェル。平行な断面の台は、壁の分だけ内へ寄せた台を引いた体積になる。
#[test]
fn shells_of_lofts_keep_the_wall_or_are_refused() {
    let k = &TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はロフトを作れない");
    }
    let mut t = Table::default();
    // 半分の幅が 10 から top になる、高さ 20 の台
    let both = [(DOWN, [0.0; 3]), (UP, [0.0, 0.0, 20.0])];
    for (top, round) in [(1.5, false), (1.5, true), (15.0, false)] {
        let slope: f64 = (10.0 - top) / 20.0;
        let inset = 1f64.hypot(slope);
        let shape = if round { PI } else { 4.0 };
        // 高さ from〜to の、壁を d だけ寄せた台の体積
        let part = |from: f64, to: f64, d: f64| {
            let (p, q) = (10.0 - slope * from - d, 10.0 - slope * to - d);
            shape * (to - from) / 3.0 * (p * p + p * q + q * q)
        };
        for (name, from, to, open) in [
            ("閉じたまま", 1.0, 19.0, &both[..0]),
            ("下を開ける", 0.0, 19.0, &both[..1]),
            ("上下を開ける", 0.0, 20.0, &both[..]),
        ] {
            let want = Volume(part(0.0, 20.0, 0.0) - part(from, to, inset));
            let name = format!("台 {top} 円 {round} {name}");
            t.shell(k, &name, want, open, &|b| {
                let sections = [section(b, round, 0.0, 10.0), section(b, round, 20.0, top)];
                loft(b, &sections)
            });
        }
    }
    // 直角に置いた 2 つの断面が辺で接するくさび。内側は、斜めの面から 1 寄せた直角二等辺三角形
    let leg = 10.0 - 1.0 - 2f64.sqrt();
    let want = Volume(1000.0 - 18.0 * leg * leg / 2.0);
    t.shell(k, "くさび", want, &both[..1], &|b| {
        let low = rect([0.0; 2], 20.0, 10.0);
        let low = lines(b, SketchPlane::Xy, 0.0, &low, true);
        let high = rect([0.0; 2], 10.0, 20.0);
        let high = lines(b, SketchPlane::Zx, 0.0, &high, true);
        loft(b, &[low, high])
    });
    // 四角から円への曲面は、角の線が円の側で消える。厚さ 1 の壁は作れない
    t.shell(k, "四角から円", Refused("シェル"), &both, &|b| {
        let sections = [section(b, false, 0.0, 10.0), section(b, true, 20.0, 5.0)];
        loft(b, &sections)
    });
    t.done();
}

fn face_refs(
    feature: FeatureId,
    faces: &[FaceInfo],
    pick: impl Fn(&FaceInfo) -> bool,
) -> Vec<serde_json::Value> {
    faces
        .iter()
        .filter(|f| pick(f))
        .map(|f| json!({"kind": "face", "feature": feature.0, "face": f.name}))
        .collect()
}

/// 勾配は平らな面だけに付く。円すい・円柱と、上の縁を丸めた円柱の側面・丸めに続く平らな面は理由つきで
/// 止まる。平らな面が穴に食い込む時は、食い込んだ分だけ穴の体積が減る。
#[test]
fn drafts_of_curved_and_filleted_faces_are_exact_or_refused() {
    let k = &TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は勾配を付けられない");
    }
    let mut t = Table::default();
    let curved = |f: &FaceInfo| f.planar.is_none();
    let right = |f: &FaceInfo| f.planar.is_some_and(|p| p.normal[0] > 0.999);
    let draft = |faces: Vec<serde_json::Value>, angle: f64, flip: bool| {
        json!({"faces": faces, "plane_ref": {"kind": "origin_xy"},
            "angle": format!("{angle} deg"), "flip": flip})
    };

    // 円すいの台を縦の穴が抜ける形
    let mut b = DocBuilder::new();
    let sections = [
        section(&mut b, true, 0.0, 10.0),
        section(&mut b, true, 20.0, 5.0),
    ];
    let cone = loft(&mut b, &sections);
    let holed = cylinder(
        &mut b,
        Some((cone, Operation::Cut)),
        [0.0; 2],
        2.0,
        0.0,
        20.0,
    );
    let mut doc = b.finish("円すいと穴");
    let faces = face_refs(holed, &faces_of(&mut doc, holed, k), curved);
    let d = insert(&mut doc, DRAFT, draft(faces, 20.0, false));
    t.check(
        "円すいと穴",
        Refused("平らではありません"),
        outcome(&mut doc, d, k),
    );

    // 30 × 20 × 10 の板の右の面を、中心 x = 25・半径 3 の穴に食い込むまで傾ける
    for (angle, flip) in [(5.0f64, false), (30.0, false), (45.0, false), (30.0, true)] {
        let lean = if flip { -1.0 } else { 1.0 } * angle.to_radians().tan();
        // 高さ z で残る穴の面積(中心から x 方向に c 半径の所で切った円)
        let steps = 20_000;
        let hole: f64 = (0..steps)
            .map(|i| {
                let z = (i as f64 + 0.5) * 10.0 / steps as f64;
                let c = ((5.0 - z * lean) / 3.0).clamp(-1.0, 1.0);
                9.0 * (PI - c.acos() + c * (1.0 - c * c).sqrt())
            })
            .sum::<f64>()
            * 10.0
            / steps as f64;
        let mut b = DocBuilder::new();
        let plate = block(&mut b, None, [0.0; 2], [30.0, 20.0], 0.0, 10.0);
        let cut = Some((plate, Operation::Cut));
        let holed = cylinder(&mut b, cut, [25.0, 10.0], 3.0, 0.0, 10.0);
        let mut doc = b.finish("板と穴");
        let faces = face_refs(holed, &faces_of(&mut doc, holed, k), right);
        let d = insert(&mut doc, DRAFT, draft(faces, angle, flip));
        let want = Volume(6000.0 - 1000.0 * lean - hole);
        t.check(
            &format!("板と穴 {angle} {flip}"),
            want,
            outcome(&mut doc, d, k),
        );
    }

    // 上の縁を半径 2 で丸めた円柱と箱の、丸めの下の側面
    for (name, square, why) in [
        ("丸めた円柱", false, "平らではありません"),
        ("丸めた箱", true, "接しています"),
    ] {
        let mut b = DocBuilder::new();
        let id = if square {
            block(&mut b, None, [0.0; 2], [20.0, 20.0], 0.0, 20.0)
        } else {
            cylinder(&mut b, None, [0.0; 2], 10.0, 0.0, 20.0)
        };
        let mut doc = b.finish(name);
        let faces = faces_of(&mut doc, id, k);
        let top = plane_face(&faces, UP, [0.0, 0.0, 20.0]);
        let side = |f: &&FaceInfo| if square { right(f) } else { curved(f) };
        let side = faces.iter().find(side).unwrap().name.clone();
        let edge = json!({"kind": "edge", "feature": id.0, "faces": [top, side]});
        let rows = json!([{"edges": [edge], "radius": "2 mm"}]);
        let fillet = insert(&mut doc, FILLET, json!({"target": id.0, "rows": rows}));
        let faces = face_refs(fillet, &faces_of(&mut doc, fillet, k), |f| f.name == side);
        let d = insert(&mut doc, DRAFT, draft(faces, 5.0, false));
        t.check(name, Refused(why), outcome(&mut doc, d, k));
    }
    t.done();
}

/// 内側の半径 5・外側の半径 15・長さ 20 の輪の、外の線をほとんど直線の弧にして回す。その面を
/// 外と内へ 1 動かしても、弧の半径が変わった分まで体積が合い、続けて作っても落ちない。
#[test]
fn revolving_and_offsetting_a_nearly_straight_arc_is_exact() {
    let k = &TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck は面のオフセットに対応していない");
    }
    let mut t = Table::default();
    // bulge が 1 なら外へふくらみ、-1 なら内へへこむ
    for (radius, bulge) in [
        (1e3f64, 1.0),
        (1e6, 1.0),
        (1e6, -1.0),
        (1e7, 1.0),
        (1e8, -1.0),
    ] {
        let to_chord = (radius * radius - 100.0).sqrt();
        // 外の面を distance だけ外へ動かした輪の体積(大きな数どうしの引き算を避けた形で積む)
        let volume = |distance: f64| {
            let steps = 2_000;
            let moved = radius + bulge * distance;
            (0..steps)
                .map(|i| {
                    let z = -10.0 + 20.0 * (i as f64 + 0.5) / steps as f64;
                    let square = distance * (moved + radius) * bulge + 100.0 - z * z;
                    let rise = square / ((moved * moved - z * z).sqrt() + to_chord);
                    let x = 15.0 + bulge * rise;
                    PI * (x * x - 25.0)
                })
                .sum::<f64>()
                * 20.0
                / steps as f64
        };
        for distance in [0.0, 1.0, -1.0] {
            let mut b = DocBuilder::new();
            let mut s = SketchBuilder::new(SketchPlane::Zx);
            let p = rect([0.0, 5.0], 20.0, 10.0).map(|p| s.fixed_point(p[0], p[1]));
            let c = s.fixed_point(10.0, 15.0 - bulge * to_chord);
            s.line(p[0], p[1]);
            s.line(p[1], p[2]);
            if bulge > 0.0 {
                s.arc(c, p[2], p[3]);
            } else {
                s.arc(c, p[3], p[2]);
            }
            s.line(p[3], p[0]);
            let sketch = b.feature(kmb_sketch::SKETCH, "輪郭", s.build());
            let ring = Revolve {
                profile: Some(sketch),
                axis: Axis::SketchX,
                ..Default::default()
            };
            let mut id = b.feature(REVOLVE, "回転", ring);
            let mut doc = b.finish("輪");
            if distance != 0.0 {
                let outside = |f: &FaceInfo| f.planar.is_none() && f.area > 1500.0;
                let faces = face_refs(id, &faces_of(&mut doc, id, k), outside);
                assert_eq!(faces.len(), 1);
                let data = json!({"faces": faces, "distance": format!("{distance} mm")});
                id = insert(&mut doc, OFFSET_FACES, data);
            }
            let name = format!("半径 {radius:e} 向き {bulge} 動かす {distance}");
            t.check(&name, Volume(volume(distance)), outcome(&mut doc, id, k));
        }
    }
    t.done();
}
