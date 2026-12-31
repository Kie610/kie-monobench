//! 閉じた線の薄い押し出しにテーパーを付けても、壁の厚さが上でも下でも同じかを確かめる。

use super::*;
use crate::tests::{TestKernel, assert_ok, close, final_mass, registry};
use kmb_core::{Document, FeatureId};
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;

/// 原点を中心にした輪郭(1 辺 20 mm の正方形か、半径 10 mm の円)。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Square,
    Circle,
}

impl Shape {
    fn sketch(self, b: &mut DocBuilder) -> FeatureId {
        let mut s = SketchBuilder::new(SketchPlane::Xy);
        match self {
            Shape::Square => {
                let o = s.fixed_point(-10.0, -10.0);
                s.rectangle(o, "20 mm", "20 mm", [-10.0, -10.0, 20.0, 20.0]);
            }
            Shape::Circle => {
                let o = s.fixed_point(0.0, 0.0);
                s.circle(o, "20 mm", 10.0);
            }
        }
        b.feature(kmb_sketch::SKETCH, "輪郭", s.build())
    }

    /// 中心から壁までの距離(正方形は辺まで、円は半径)。
    fn reach(self, p: [f32; 3]) -> f64 {
        let (x, y) = (f64::from(p[0]).abs(), f64::from(p[1]).abs());
        match self {
            Shape::Square => x.max(y),
            Shape::Circle => x.hypot(y),
        }
    }

    /// 中心から `r` までの面積。
    fn area(self, r: f64) -> f64 {
        match self {
            Shape::Square => 4.0 * r * r,
            Shape::Circle => std::f64::consts::PI * r * r,
        }
    }
}

/// 高さ `z` の、壁の内側と外側の中心からの距離。
fn wall_at(doc: &mut Document, k: &TestKernel, shape: Shape, z: f64) -> [f64; 2] {
    let reg = registry();
    let report = doc.recompute(&reg, &**k);
    assert_ok(&report);
    let bodies = visible_bodies(doc.data(), &reg, &report);
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    let mesh = k.mesh(bodies[0].1, 0.05).unwrap();
    let r = mesh
        .positions
        .iter()
        .filter(|p| (f64::from(p[2]) - z).abs() < 1e-4)
        .map(|p| shape.reach(*p));
    r.fold([f64::MAX, f64::MIN], |[a, b], r| [a.min(r), b.max(r)])
}

const TAPER: f64 = 5.0;

fn wall(profile: FeatureId) -> Extrude {
    Extrude {
        profile: Some(profile),
        distance: "10 mm".into(),
        thin: Thin::Inside,
        thickness: Some("2 mm".into()),
        taper: Some(format!("{TAPER} deg")),
        ..Default::default()
    }
}

/// 円と正方形の壁: 外側と内側が同じだけ内へ寄り、上でも下でも厚さ 2 mm。
#[test]
fn a_tapered_thin_wall_is_as_thick_at_the_top_as_at_the_bottom() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はテーパーの押し出しを作れない");
    }
    let s = 10.0 * TAPER.to_radians().tan();
    for shape in [Shape::Square, Shape::Circle] {
        let mut b = DocBuilder::new();
        let sk = shape.sketch(&mut b);
        b.feature(EXTRUDE, "壁", wall(sk));
        let mut doc = b.finish("傾いた壁");
        for (z, want) in [(0.0, [8.0, 10.0]), (10.0, [8.0 - s, 10.0 - s])] {
            let got = wall_at(&mut doc, &k, shape, z);
            assert!(
                close(got[0], want[0], 1e-4) && close(got[1], want[1], 1e-4),
                "{shape:?} 高さ {z}: 内と外 {got:?}、期待 {want:?}"
            );
        }
        // 断面積は高さの 1 次式なので、体積は真ん中の断面積 × 高さ
        let want = 10.0 * (shape.area(10.0 - s / 2.0) - shape.area(8.0 - s / 2.0));
        let v = final_mass(&mut doc, &k).volume;
        assert!(close(v, want, 1e-3), "{shape:?} {v} vs {want}");
    }
}

/// 傾けた壁の付け方・向き・負の角度・対象のある演算を変えても、どの高さでも厚さ 2 mm。
#[test]
fn every_way_of_making_a_tapered_wall_keeps_the_thickness() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はテーパーの押し出しを作れない");
    }
    let shape = Shape::Square;
    // 高さ 0 の [内, 外]
    let ways = [
        (Thin::Center, Direction::Normal, 5.0, [9.0, 11.0]),
        (Thin::Outside, Direction::Reverse, 5.0, [10.0, 12.0]),
        (Thin::Inside, Direction::Symmetric, 5.0, [8.0, 10.0]),
        (Thin::Inside, Direction::Normal, -5.0, [8.0, 10.0]),
    ];
    for (thin, direction, deg, [inner, outer]) in ways {
        let mut b = DocBuilder::new();
        let sk = shape.sketch(&mut b);
        b.feature(
            EXTRUDE,
            "壁",
            Extrude {
                thin,
                direction,
                taper: Some(format!("{deg} deg")),
                ..wall(sk)
            },
        );
        let mut doc = b.finish("傾いた壁");
        let ends = match direction {
            Direction::Reverse => [-10.0, 0.0],
            Direction::Symmetric => [-5.0, 5.0],
            _ => [0.0, 10.0],
        };
        for z in ends {
            let s = f64::abs(z) * f64::to_radians(deg).tan();
            let got = wall_at(&mut doc, &k, shape, z);
            assert!(
                close(got[0], inner - s, 1e-4) && close(got[1], outer - s, 1e-4),
                "{thin:?} {direction:?} {deg} 度 高さ {z}: 内と外 {got:?}"
            );
        }
    }
}

/// 穴のある平らな面の縁を壁にする時、穴の縁の壁は穴と同じ向き(先へ行くほど外へ)に、厚さを保って傾く。
/// 外の壁と穴の壁の間のすき間は、上へ行くほど狭まる。
#[test]
fn the_wall_around_a_hole_leans_with_the_hole() {
    let k = TestKernel::new();
    if k.is_truck() {
        kmb_contract::skip!("truck はテーパーの押し出しを作れない");
    }
    let mut b = DocBuilder::new();
    let mut s = SketchBuilder::new(SketchPlane::Xy);
    let o = s.fixed_point(0.0, 0.0);
    s.circle(o, "40 mm", 20.0);
    s.circle(o, "10 mm", 5.0);
    let sk = b.feature(kmb_sketch::SKETCH, "輪", s.build());
    let plate = b.feature(
        EXTRUDE,
        "輪の板",
        Extrude {
            profile: Some(sk),
            distance: "1 mm".into(),
            ..Default::default()
        },
    );
    b.feature(
        EXTRUDE,
        "壁",
        Extrude {
            source: Source::Faces,
            faces: vec![kmb_core::Ref::Face {
                feature: plate,
                face: format!("f{}:end", plate.0),
            }],
            operation: Operation::Join,
            target: Some(plate),
            ..Extrude {
                profile: None,
                ..wall(sk)
            }
        },
    );
    let v = final_mass(&mut b.finish("二重の壁"), &k).volume;
    let s = 10.0 * TAPER.to_radians().tan() / 2.0;
    let a = |r: f64| Shape::Circle.area(r);
    let walls = 10.0 * (a(20.0 - s) - a(18.0 - s) + a(7.0 + s) - a(5.0 + s));
    let want = a(20.0) - a(5.0) + walls;
    assert!(close(v, want, 1e-3), "{v} vs {want}");
}

/// 前の版で保存した文書(厚さを保つ印の無い、傾いた壁)は、前と同じ体積のまま開く。欄に出す時も
/// 印を足さない。壁かテーパーの片方だけの前の文書は、もう片方を付けると厚さを保つ。
#[test]
fn a_wall_saved_by_an_earlier_version_keeps_its_shape() {
    let k = TestKernel::new();
    let old = serde_json::json!({
        "profile": 1, "distance": "10 mm", "thin": "inside", "thickness": "2 mm", "taper": "5 deg"
    });
    let d = registry().descriptor(EXTRUDE).unwrap();
    assert_eq!(d.upgraded(&old), old);
    let mut half = old.clone();
    half.as_object_mut().unwrap().remove("taper");
    assert_eq!(d.upgraded(&half)["even_wall"], true);
    let mut new = old.clone();
    d.fill_create_defaults(&mut new);
    assert_eq!(new["even_wall"], true);
    if k.is_truck() {
        kmb_contract::skip!("truck はテーパーの押し出しを作れない");
    }
    let shape = Shape::Square;
    let mut b = DocBuilder::new();
    let sk = shape.sketch(&mut b);
    let mut data = old;
    data["profile"] = sk.0.into();
    b.feature(EXTRUDE, "壁", data);
    let json = b.finish("前の文書").to_json();
    assert!(!json.contains("even_wall"));
    let mut doc = Document::from_json(&json).unwrap();
    // 外はすい台、穴は逆すい台
    let s = 10.0 * TAPER.to_radians().tan();
    let frustum = |a: f64, b: f64| 10.0 / 3.0 * 4.0 * (a * a + b * b + a * b);
    let want = frustum(10.0, 10.0 - s) - frustum(8.0, 8.0 + s);
    let v = final_mass(&mut doc, &k).volume;
    assert!(close(v, want, 1e-3), "{v} vs {want}");
}
