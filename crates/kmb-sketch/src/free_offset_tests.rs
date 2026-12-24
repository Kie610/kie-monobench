//! 確かめること: スプライン・楕円・円錐曲線のオフセットは、小さな距離では元からちょうど離れた線を
//! 作り、折り返す・自分自身と交差する・滑らかな曲線で表せない距離では、スケッチを変えずに理由を返す。

use super::*;
use crate::{Entity, EntityId, Sketch};

fn spline(points: &[P2], closed: bool) -> (Sketch, EntityId) {
    let mut s = Sketch::default();
    let pts: Vec<_> = points.iter().map(|p| (None, *p)).collect();
    let id = s.add_spline(&pts, false, closed).unwrap();
    (s, id)
}

/// いちばんきつい曲がりの半径が 2 mm の、くねった開いたスプライン。
fn wavy() -> (Sketch, EntityId) {
    let raw: Vec<P2> = (0..13)
        .map(|i| [i as f64 * 2.0, 3.0 * (i as f64 * 0.8).sin()])
        .collect();
    let (s, id) = spline(&raw, false);
    let shape = s.shape(id).unwrap();
    let tightest = (0..=4000)
        .map(|i| shape.curvature(i as f64 / 4000.0).abs())
        .fold(0.0, f64::max);
    let k = 2.0 * tightest;
    let scaled: Vec<P2> = raw.iter().map(|p| [p[0] * k, p[1] * k]).collect();
    spline(&scaled, false)
}

/// 真ん中がくびれた(幅 4 mm)閉じたスプライン。
fn waisted() -> (Sketch, EntityId) {
    let half = [
        [24.0, 0.0],
        [21.0, 6.5],
        [14.0, 8.0],
        [7.0, 4.5],
        [0.0, 2.0],
        [-7.0, 4.5],
        [-14.0, 8.0],
        [-21.0, 6.5],
    ];
    let pts: Vec<P2> = half
        .iter()
        .copied()
        .chain(half.iter().map(|p| [-p[0], -p[1]]))
        .collect();
    spline(&pts, true)
}

fn ellipse() -> (Sketch, EntityId) {
    let mut s = Sketch::default();
    let id = s
        .add_ellipse((None, [0.0, 0.0]), (None, [20.0, 0.0]), [0.0, 5.0])
        .unwrap();
    (s, id)
}

fn conic() -> (Sketch, EntityId) {
    let mut s = Sketch::default();
    let id = s
        .add_conic(
            (None, [0.0, 0.0]),
            (None, [20.0, 0.0]),
            (None, [10.0, 20.0]),
            0.6,
        )
        .unwrap();
    (s, id)
}

fn offset(
    s: &mut Sketch,
    id: EntityId,
    d: f64,
    out: bool,
) -> (Vec<EntityId>, Option<&'static str>) {
    s.offset_corners_why(&[id], d, &format!("{d} mm"), out, false)
}

/// 作った線が 1 本で、どこも元から `d` だけ離れている。
fn exactly_apart(s: &Sketch, id: EntityId, made: &[EntityId], d: f64) {
    assert_eq!(made.len(), 1);
    let (from, to) = (s.shape(id).unwrap(), s.shape(made[0]).unwrap());
    let (lo, hi) = to.domain();
    for i in 0..=100 {
        let off = from.closest(to.at(lo + (hi - lo) * i as f64 / 100.0)).1;
        assert!((off - d).abs() < 2e-3, "{i}: {off}");
    }
}

fn refused(s: &mut Sketch, id: EntityId, d: f64, out: bool, reason: &str) {
    let before = s.clone();
    let (made, why) = offset(s, id, d, out);
    assert_eq!(why, Some(reason), "{d}");
    assert!(made.is_empty());
    assert_eq!(*s, before, "断った時はスケッチを変えない");
}

#[test]
fn a_wavy_spline_offsets_a_little_but_is_refused_where_it_would_fold() {
    let (mut s, id) = wavy();
    for out in [true, false] {
        refused(&mut s.clone(), id, 3.0, out, FREE_FOLDS);
        let mut t = s.clone();
        let (made, why) = offset(&mut t, id, 0.2, out);
        assert_eq!(why, None);
        exactly_apart(&t, id, &made, 0.2);
    }
    let (made, why) = offset(&mut s, id, 1.0, false);
    assert_eq!(why, None);
    exactly_apart(&s, id, &made, 1.0);
}

#[test]
fn a_waisted_outline_is_refused_where_its_two_sides_would_cross() {
    let (mut s, id) = waisted();
    refused(&mut s, id, 2.5, false, FREE_CROSSES);
    for (d, out) in [(1.0, false), (2.5, true)] {
        let mut t = s.clone();
        let (made, why) = offset(&mut t, id, d, out);
        assert_eq!(why, None, "{d} {out}");
        exactly_apart(&t, id, &made, d);
    }
}

#[test]
fn ellipses_and_conics_are_refused_past_their_tightest_radius() {
    // 楕円の長軸の端の曲がりの半径は 5² / 20 = 1.25 mm
    let (mut s, id) = ellipse();
    refused(&mut s, id, 6.0, false, FREE_FOLDS);
    refused(&mut s, id, 1.26, false, FREE_FOLDS);
    for (d, out) in [(1.0, false), (6.0, true)] {
        let mut t = s.clone();
        let (made, why) = offset(&mut t, id, d, out);
        assert_eq!(why, None, "{d}");
        exactly_apart(&t, id, &made, d);
    }
    let (mut s, id) = conic();
    let tight = 1.0 / s.shape(id).unwrap().curvature(0.5).abs();
    // 始点から終点へたどると右へ曲がるので、右が内側
    refused(&mut s, id, tight * 1.01, false, FREE_FOLDS);
    for (d, out) in [(tight * 0.5, false), (tight * 2.0, true)] {
        let mut t = s.clone();
        let (made, why) = offset(&mut t, id, d, out);
        assert_eq!(why, None, "{d}");
        exactly_apart(&t, id, &made, d);
    }
}

#[test]
fn points_double_until_the_curve_fits_and_give_up_at_the_limit() {
    let (s, id) = ellipse();
    let shape = s.shape(id).unwrap();
    let (lo, hi) = shape.domain();
    let span = Span {
        lo,
        hi,
        closed: true,
        ring: false,
    };
    // 楕円は反時計回りなので、左が内側
    let coarse = points_within(&shape, 1.0, &span, 12, 1.0).unwrap();
    assert_eq!(coarse.len(), 12);
    let fine = points_within(&shape, 1.0, &span, 12, 1e-3).unwrap();
    assert!(
        fine.len() > 12 && fine.len() <= MAX_POINTS,
        "{}",
        fine.len()
    );
    assert_eq!(
        points_within(&shape, 1.0, &span, 12, 1e-13),
        Err(FREE_ROUGH)
    );
}

/// ゆるい曲線では、通る点の数は元の曲線の折れ線の区切りの数(12〜48)のまま増やさない。
#[test]
fn a_gentle_curve_keeps_the_first_number_of_points() {
    let (mut s, id) = spline(&[[0.0, 0.0], [15.0, 4.0], [30.0, 0.0], [45.0, 5.0]], false);
    let shape = s.shape(id).unwrap();
    let count = shape.polyline(1e-3 * shape.size()).len().clamp(12, 48);
    for out in [true, false] {
        let (made, why) = offset(&mut s, id, 1.0, out);
        assert_eq!(why, None);
        exactly_apart(&s, id, &made, 1.0);
        let Some(Entity::Spline { points, .. }) = s.entity(made[0]) else {
            panic!()
        };
        assert_eq!(points.len(), count + 1);
    }
}
