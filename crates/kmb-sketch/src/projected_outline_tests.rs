//! 確かめること: 面の縁を写した線が、それに触れて描いた形を領域で割らない(Claude 055)。写した線の端を、
//! 動いた量が線の長さより大きくても入れ替えずに当てる(Codex 279)。

use super::*;
use kmb_core::FeatureId;
use std::collections::HashMap;

const BODY: FeatureId = FeatureId(7);

fn edge(a: &str, b: &str, p: [f64; 2], q: [f64; 2]) -> RefItem {
    RefItem {
        source: ProjectionSource::Edge {
            feature: BODY,
            faces: [a.into(), b.into()],
        },
        shape: RefShape::Line(p, q),
    }
}

/// 30×20 の面(上の面 top、横の面 s0〜s3)の縁を、面のスケッチと同じに補助線にせず写したスケッチ。
fn face_outline() -> Sketch {
    let mut s = Sketch::default();
    for r in [
        edge("top", "s0", [0.0, 0.0], [30.0, 0.0]),
        edge("top", "s1", [30.0, 0.0], [30.0, 20.0]),
        edge("top", "s2", [30.0, 20.0], [0.0, 20.0]),
        edge("top", "s3", [0.0, 20.0], [0.0, 0.0]),
    ] {
        s.add_projection_as(&r, false);
    }
    s
}

fn rect(s: &mut Sketch, [x0, y0, x1, y1]: [f64; 4]) {
    let p = [
        s.add_point(x0, y0),
        s.add_point(x1, y0),
        s.add_point(x1, y1),
        s.add_point(x0, y1),
    ];
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4]);
    }
}

/// 領域の面積(小さい順。穴を引く)。
fn areas(s: &Sketch) -> Vec<f64> {
    let sol = crate::solve(s, &HashMap::new()).unwrap();
    let mut v: Vec<f64> = faces_of(s, &sol, kmb_core::Plane::XY)
        .faces
        .iter()
        .map(|f| {
            f.region.outer.signed_area().abs()
                - f.region
                    .holes
                    .iter()
                    .map(|h| h.signed_area().abs())
                    .sum::<f64>()
        })
        .collect();
    v.sort_by(f64::total_cmp);
    v
}

fn assert_areas(got: Vec<f64>, want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} != {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-6, "{got:?} != {want:?}");
    }
}

/// 縁をまたいで描いた 20×10 の四角は 1 つの領域のまま選べ、面の残り(600 − 100)も選べる。
#[test]
fn a_rectangle_drawn_across_a_projected_face_edge_stays_one_region() {
    let mut s = face_outline();
    rect(&mut s, [20.0, 5.0, 40.0, 15.0]);
    assert_areas(areas(&s), &[200.0, 500.0]);
}

/// 何も描かなければ面の縁が 1 つの領域(押し出せる輪郭として写す決まりのまま)。
#[test]
fn the_projected_face_outline_alone_is_one_region() {
    assert_areas(areas(&face_outline()), &[600.0]);
}

/// 縁から縁へ引いた線は、写した縁と一緒に面を 2 つに分ける(写した線を使う囲みは今まで通り)。
#[test]
fn a_line_from_edge_to_edge_still_splits_the_face() {
    let mut s = face_outline();
    let a = s.add_point(10.0, 0.0);
    let b = s.add_point(10.0, 20.0);
    s.add_line(a, b);
    assert_areas(areas(&s), &[200.0, 400.0]);
}

/// 描いた四角の中にある、四角に触れない写した円(面の穴の縁)は、今まで通り四角を割る。
#[test]
fn a_projected_hole_inside_a_drawn_rectangle_still_splits_it() {
    let mut s = face_outline();
    s.add_projection_as(
        &RefItem {
            source: ProjectionSource::Edge {
                feature: BODY,
                faces: ["top".into(), "hole".into()],
            },
            shape: RefShape::Circle {
                center: [25.0, 10.0],
                radius: 2.0,
                arc: None,
            },
        },
        false,
    );
    rect(&mut s, [20.0, 5.0, 40.0, 15.0]);
    let hole = std::f64::consts::PI * 4.0;
    let got = areas(&s);
    // 円の中・四角から円を除いた所・面の残り
    let want = [hole, 200.0 - hole, 500.0];
    assert_eq!(got.len(), 3, "{got:?}");
    for (g, w) in got.iter().zip(&want) {
        // 円は折れ線で面積を測るので、粗さの分だけ許す
        assert!((g - w).abs() < 0.05, "{got:?} != {want:?}");
    }
}

fn corner(faces: [&str; 3], p: [f64; 2]) -> RefItem {
    RefItem {
        source: ProjectionSource::Vertex {
            feature: BODY,
            faces: faces.iter().map(|f| f.to_string()).collect(),
        },
        shape: RefShape::Point(p),
    }
}

/// 写した線の端は、線の長さより大きく線の向きに動いても入れ替わらない。近さでは決まらない(両方の当て方が
/// 同じ近さ)ので、端で分け合う写した角の面の名前で当てる。入れ替わると、片方の端だけを分け合う角を後で
/// 取り直した時に、線の両端が同じ角に重なってつぶれる。
#[test]
fn projected_line_ends_follow_the_corner_names_after_a_long_move() {
    let mut s = Sketch::default();
    // 腕の先の辺(長さ 2)と、その左の端の角
    let tip = s.add_projection_as(&edge("top", "s1", [0.0, 0.0], [2.0, 0.0]), false);
    let left = s.add_projection(&corner(["s0", "s1", "top"], [0.0, 0.0]));
    let Some(&Entity::Line { a, b, .. }) = s.entity(tip) else {
        panic!()
    };
    assert_eq!(a, left, "角は線の端の点を分け合う");
    // 腕を 20 延ばすと先の辺は x へ 20 動く。カーネルは辺を逆の向きで返すことがある
    let refs = [
        edge("top", "s1", [22.0, 0.0], [20.0, 0.0]),
        corner(["s0", "s1", "top"], [20.0, 0.0]),
        corner(["s1", "s2", "top"], [22.0, 0.0]),
    ];
    let lost = refresh_projections(&mut s, &refs);
    assert!(lost.is_empty(), "{lost:?}");
    let at = |id| match s.entity(id) {
        Some(Entity::Point { x, y, .. }) => [*x, *y],
        _ => panic!(),
    };
    assert_eq!([at(a), at(b)], [[20.0, 0.0], [22.0, 0.0]]);
}
