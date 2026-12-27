//! 確かめること: 寸法を変えて線が動いても、押し出しは選んだ領域のまま続くか、理由を出して止まる。
//! 続いた時は体積と重心が寸法から求めた値になり、下流の面取りが別の辺へ移らない。

use crate::tests::{TestKernel, close, registry};
use crate::*;
use kmb_core::{
    Document, FeatureId, FeatureStatus, Op, ProfileFaces, RecomputeReport, ShapeHandle,
    Transaction, Value,
};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use serde_json::json;

/// 面積(mm²)と重心。
type Want = (f64, [f64; 2]);

fn body(report: &RecomputeReport, id: FeatureId) -> Result<ShapeHandle, String> {
    match report.feature(id) {
        Some(FeatureStatus::Ok { outputs, .. }) => match outputs["body"] {
            Value::Shape(h) => Ok(h),
            ref v => panic!("{id}: ボディでない {v:?}"),
        },
        Some(FeatureStatus::Error { message, .. }) => Err(message.clone()),
        other => Err(format!("{other:?}")),
    }
}

fn insert(doc: &mut Document, kind: &str, data: serde_json::Value) -> FeatureId {
    let edit = kmb_core::Edit::Insert {
        type_id: kind.into(),
        name: "試験".into(),
        data,
    };
    doc.apply_edits("機能", vec![edit]).unwrap()[0]
}

/// スケッチを `x = start` で作り、点 `at` の領域を 5 mm 押し出した文書。
struct Picked {
    k: TestKernel,
    doc: Document,
    extrude: FeatureId,
}

impl Picked {
    fn new(make: impl Fn(&mut SketchBuilder), start: f64, at: [f64; 2]) -> Picked {
        let k = TestKernel::new();
        let mut b = DocBuilder::new();
        b.param("x", &format!("{start} mm"));
        let mut s = SketchBuilder::xy();
        make(&mut s);
        let sketch = b.sketch("領域", s);
        let mut doc = b.finish("領域");
        let report = doc.recompute(&registry(), &*k);
        let Some(FeatureStatus::Ok { outputs, .. }) = report.feature(sketch) else {
            panic!("スケッチを解けない: {:?}", report.feature(sketch))
        };
        use kmb_core::kernel::point_in_polygon as inside;
        let faces = ProfileFaces::from_value(&outputs["faces"]).unwrap();
        let mut hit = faces.faces.iter().filter(|f| {
            inside(at, &f.region.outer.polyline())
                && !f.region.holes.iter().any(|h| inside(at, &h.polyline()))
        });
        let key = hit.next().expect("点を含む領域").key.clone();
        assert!(hit.next().is_none());
        let data = Extrude {
            profile: Some(sketch),
            regions: vec![key],
            distance: "5 mm".into(),
            ..Default::default()
        };
        let extrude = insert(&mut doc, EXTRUDE, serde_json::to_value(data).unwrap());
        Picked { k, doc, extrude }
    }

    fn at(&mut self, x: f64) -> RecomputeReport {
        let id = self.doc.data().param_by_name("x").unwrap().id;
        let expr = format!("{x} mm");
        self.doc
            .apply(Transaction::new(
                "寸法",
                vec![Op::SetParamExpr { id, expr }],
            ))
            .unwrap();
        self.doc.recompute(&registry(), &*self.k)
    }

    /// 寸法を `x` にした時の押し出しが、面積 × 5 mm の体積と重心になること。
    fn continues(&mut self, x: f64, (area, at): Want, what: &str) {
        let report = self.at(x);
        let h = body(&report, self.extrude).unwrap_or_else(|e| panic!("{what} x = {x}: {e}"));
        // truck は曲面の体積を細かい三角で近づけて測る
        let rel = if self.k.is_truck() { 1e-2 } else { 1e-4 };
        let volume = self.k.volume(h).unwrap();
        assert!(
            close(volume, area * 5.0, rel),
            "{what} x = {x}: 体積 {volume}。選んだ領域なら {}",
            area * 5.0
        );
        if self.k.is_truck() {
            return;
        }
        let c = self.k.mass(h).unwrap().centroid.expect("重心");
        let off = (c[0] - at[0]).hypot(c[1] - at[1]);
        assert!(off < 1e-2, "{what} x = {x}: 重心 {c:?} ≠ {at:?}");
    }

    /// 寸法を `x` にすると、`reason` を含む理由を出して止まること。
    fn stops(&mut self, x: f64, reason: &str, what: &str) {
        let report = self.at(x);
        match body(&report, self.extrude) {
            Ok(h) => panic!(
                "{what} x = {x}: 止まらず体積 {} の形になった",
                self.k.volume(h).unwrap()
            ),
            Err(e) => assert!(e.contains(reason), "{what} x = {x}: {e}"),
        }
    }
}

const LOST: &str = "選び直してください";

/// 面積と重心の足し引き。
fn sum(parts: &[(f64, Want)]) -> Want {
    let area: f64 = parts.iter().map(|(s, w)| s * w.0).sum();
    let c = [0, 1].map(|i| parts.iter().map(|(s, w)| s * w.0 * w.1[i]).sum::<f64>() / area);
    (area, c)
}

fn block(x0: f64, x1: f64) -> Want {
    ((x1 - x0) * 20.0, [(x0 + x1) / 2.0, 10.0])
}

fn disc(c: [f64; 2], r: f64) -> Want {
    (std::f64::consts::PI * r * r, c)
}

/// 中心 `c`・半径 `r` の円の、中心から右へ `h` の縦線より右の切れ端。
fn right_cap(c: [f64; 2], r: f64, h: f64) -> Want {
    let half = (r * r - h * h).max(0.0).sqrt();
    let area = r * r * (h / r).acos() - h * half;
    (area, [c[0] + 2.0 * half.powi(3) / (3.0 * area), c[1]])
}

/// 40 × 20 の長方形(左下が原点)。
fn plate(s: &mut SketchBuilder) {
    let o = s.fixed_point(0.0, 0.0);
    s.rectangle(o, "40 mm", "20 mm", [0.0, 0.0, 40.0, 20.0]);
}

/// 位置が寸法 `x` の縦線(`x` は `start` から始める)。
fn upright(s: &mut SketchBuilder, start: f64) {
    let low = s.fixed_point(-100.0, -20.0);
    let a = s.point_from(low, "100 mm + x", "0 mm", [start, -20.0]);
    let b = s.point_from(low, "100 mm + x", "60 mm", [start, 40.0]);
    s.line(a, b);
}

/// 直径 8 の円。中心は (x, 10)。
fn moving_circle(s: &mut SketchBuilder, start: f64) {
    let low = s.fixed_point(0.0, -5.0);
    let c = s.point_from(low, "x", "15 mm", [start, 10.0]);
    s.circle(c, "8 mm", 4.0);
}

#[test]
fn a_moving_border_keeps_the_chosen_side_when_the_larger_one_changes() {
    let make = |s: &mut SketchBuilder| {
        plate(s);
        upright(s, 15.0);
    };
    let mut left = Picked::new(make, 15.0, [5.0, 10.0]);
    let mut right = Picked::new(make, 15.0, [35.0, 10.0]);
    for x in [15.0, 28.0, 35.0] {
        left.continues(x, block(0.0, x), "左");
        right.continues(x, block(x, 40.0), "右");
    }
}

#[test]
fn a_border_that_passes_a_circle_or_a_line_keeps_the_chosen_region() {
    // 境の線が、右の領域の中の円(中心 (25, 10)、直径 6)を越える
    let make = |s: &mut SketchBuilder| {
        plate(s);
        upright(s, 15.0);
        let c = s.fixed_point(25.0, 10.0);
        s.circle(c, "6 mm", 3.0);
    };
    let c = [25.0, 10.0];
    let mut left = Picked::new(make, 15.0, [5.0, 10.0]);
    let mut right = Picked::new(make, 15.0, [35.0, 10.0]);
    let mut circle = Picked::new(make, 15.0, c);
    for x in [24.0, 26.0, 33.0] {
        // 左は線の組が変わらないので、円にかかっても左の全部
        left.continues(x, block(0.0, x), "左");
        circle.continues(x, disc(c, 3.0), "円");
    }
    right.continues(
        15.0,
        sum(&[(1.0, block(15.0, 40.0)), (-1.0, disc(c, 3.0))]),
        "右",
    );
    for x in [24.0, 26.0] {
        let cut = right_cap(c, 3.0, x - 25.0);
        right.continues(x, sum(&[(1.0, block(x, 40.0)), (-1.0, cut)]), "右");
    }
    // 円が左へ移ると、円を抜いた右の領域は無くなる
    right.stops(33.0, LOST, "右");

    // 境の線が、x = 25 の縦線を越える
    let make = |s: &mut SketchBuilder| {
        plate(s);
        upright(s, 15.0);
        let (a, b) = (s.fixed_point(25.0, -5.0), s.fixed_point(25.0, 25.0));
        s.line(a, b);
    };
    let mut left = Picked::new(make, 15.0, [5.0, 10.0]);
    let mut right = Picked::new(make, 15.0, [35.0, 10.0]);
    for x in [15.0, 24.0, 26.0, 33.0] {
        left.continues(x, block(0.0, x), "左");
        right.continues(x, block(25.0, 40.0), "右");
    }
}

#[test]
fn the_chosen_end_of_a_circle_stays_when_two_dividing_lines_come_together() {
    // 円を 2 本の横線で切った下の端・上の端。下の線(高さ x)が中心を越えて上の線へ近づく
    let make = |s: &mut SketchBuilder| {
        let o = s.fixed_point(0.0, 0.0);
        s.circle(o, "20 mm", 10.0);
        let low = s.fixed_point(-15.0, -100.0);
        let a = s.point_from(low, "0 mm", "100 mm + x", [-15.0, -4.0]);
        let b = s.point_from(low, "30 mm", "100 mm + x", [15.0, -4.0]);
        s.line(a, b);
        let (a, b) = (s.fixed_point(-15.0, 4.0), s.fixed_point(15.0, 4.0));
        s.line(a, b);
    };
    // 高さ h の横線より上(下)の切れ端
    let above = |h: f64| {
        let (area, c) = right_cap([0.0, 0.0], 10.0, h);
        (area, [0.0, c[0]])
    };
    let below = |h: f64| {
        let (area, c) = above(-h);
        (area, [0.0, -c[1]])
    };
    let mut bottom = Picked::new(make, -4.0, [0.0, -8.0]);
    let mut top = Picked::new(make, -4.0, [0.0, 8.0]);
    for x in [-6.0, -4.0, 2.0, 3.0] {
        bottom.continues(x, below(x), "下の端");
        top.continues(x, above(4.0), "上の端");
    }
    // 2 本の順が入れ替わっても、それぞれの線の同じ側のまま
    bottom.continues(6.0, below(6.0), "下の端");
    top.continues(6.0, above(4.0), "上の端");
}

#[test]
fn a_hole_that_reaches_the_outline_becomes_a_notch() {
    let make = |s: &mut SketchBuilder| {
        plate(s);
        moving_circle(s, 20.0);
    };
    let mut outside = Picked::new(make, 20.0, [2.0, 2.0]);
    let mut hole = Picked::new(make, 20.0, [20.0, 10.0]);
    for x in [20.0, 30.0, 38.0, 40.0, 42.0] {
        let c = [x, 10.0];
        let mut parts = vec![(1.0, block(0.0, 40.0)), (-1.0, disc(c, 4.0))];
        if x > 36.0 {
            // 外形の右へ出た切れ端は抜かない
            parts.push((1.0, right_cap(c, 4.0, 40.0 - x)));
        }
        outside.continues(x, sum(&parts), "穴の外");
        hole.continues(x, disc(c, 4.0), "穴");
    }
    // 縁にちょうど接すると 1 つの立体にならない。外へ出切ると、円は外形を抜かない
    outside.stops(36.0, "点 (40.00, 10.00) で接していて", "穴の外");
    outside.stops(50.0, LOST, "穴の外");
    hole.continues(50.0, disc([50.0, 10.0], 4.0), "穴");
}

#[test]
fn a_hole_that_outgrows_the_outline_does_not_turn_the_region_inside_out() {
    let make = |s: &mut SketchBuilder| {
        plate(s);
        let c = s.fixed_point(20.0, 10.0);
        s.circle(c, "x", 4.0);
    };
    let c = [20.0, 10.0];
    let mut outside = Picked::new(make, 8.0, [2.0, 2.0]);
    let mut hole = Picked::new(make, 8.0, c);
    // 24: 左右に分かれる。42: 四隅だけが残る(円の中の領域も同じ 5 本の線に囲まれる)
    for x in [24.0, 42.0] {
        outside.stops(x, LOST, "穴の外");
        hole.continues(x, disc(c, x / 2.0), "穴");
    }
    outside.continues(
        10.0,
        sum(&[(1.0, block(0.0, 40.0)), (-1.0, disc(c, 5.0))]),
        "穴の外",
    );
}

#[test]
fn a_corner_cut_downstream_does_not_move_when_the_hole_becomes_a_notch() {
    let make = |s: &mut SketchBuilder| {
        plate(s);
        moving_circle(s, 20.0);
    };
    let upright_edges = |k: &TestKernel, h| {
        let mut v = k.edges(h).unwrap();
        v.retain(|e| (e.a[2] - e.b[2]).abs() > 4.9);
        v
    };
    for corner in [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]] {
        let mut p = Picked::new(make, 20.0, [2.0, 2.0]);
        let here = |e: &kmb_core::EdgeInfo| (e.a[0] - corner[0]).hypot(e.a[1] - corner[1]) < 1e-6;
        let report = p.at(20.0);
        let h = body(&report, p.extrude).unwrap();
        let edge = upright_edges(&p.k, h).into_iter().find(here).unwrap();
        let cut = insert(
            &mut p.doc,
            CHAMFER,
            json!({"target": p.extrude.0, "rows": [{"edges": [
                {"kind": "edge", "feature": p.extrude.0, "faces": edge.faces}
            ], "distance": "1 mm"}]}),
        );
        for x in [20.0, 38.0, 42.0, 20.0] {
            let report = p.at(x);
            let before = upright_edges(&p.k, body(&report, p.extrude).unwrap());
            match body(&report, cut) {
                Ok(h) => {
                    let after = upright_edges(&p.k, h);
                    let same = |a: &kmb_core::EdgeInfo, b: &kmb_core::EdgeInfo| {
                        (a.a[0] - b.a[0]).hypot(a.a[1] - b.a[1]) < 1e-6
                    };
                    let gone: Vec<_> = before
                        .iter()
                        .filter(|e| !after.iter().any(|a| same(a, e)))
                        .collect();
                    assert!(
                        gone.len() == 1 && here(gone[0]),
                        "角 {corner:?} x = {x}: 別の辺が落ちた {gone:?}"
                    );
                }
                // 切り欠きで 2 つに分かれた右の面の辺は、決まらなければ止まってよい
                Err(e) => assert!(corner[0] == 40.0 && x != 20.0, "角 {corner:?} x = {x}: {e}"),
            }
        }
    }
}
