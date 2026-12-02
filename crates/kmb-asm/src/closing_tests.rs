//! 確かめること: 四節リンク・スライダクランク・五節リンクの輪を、駆動するジョイントを動かした
//! 位置で閉じる。閉じる位置と角度は円の交わりの式で出した値と比べる。閉じない寸法・駆動の重なりは
//! 黙って近くに置かず食い違いを返す。

use super::*;
use kmb_core::kernel::{self as k, P3};

const Z: P3 = [0.0, 0.0, 1.0];

fn frame(p: P3) -> Frame {
    Frame {
        origin: p,
        z: Z,
        x: [1.0, 0.0, 0.0],
    }
}

fn polar(c: P3, r: f64, deg: f64) -> P3 {
    let (s, co) = deg.to_radians().sin_cos();
    [c[0] + r * co, c[1] + r * s, 0.0]
}

/// 中心 `a`・半径 `ra` と中心 `b`・半径 `rb` の円の交わり(`up` は a→b の左側)。
fn meet(a: P3, ra: f64, b: P3, rb: f64, up: bool) -> P3 {
    let d = k::sub(b, a);
    let l = k::dot(d, d).sqrt();
    let t = (ra * ra - rb * rb + l * l) / (2.0 * l);
    let h = (ra * ra - t * t).sqrt() * if up { 1.0 } else { -1.0 };
    let (ux, uy) = (d[0] / l, d[1] / l);
    [a[0] + t * ux - h * uy, a[1] + t * uy + h * ux, 0.0]
}

fn angle_at(c: P3, p: P3) -> f64 {
    (p[1] - c[1]).atan2(p[0] - c[0])
}

fn near(a: P3, b: P3, tol: f64) -> bool {
    let d = k::sub(a, b);
    k::dot(d, d).sqrt() < tol
}

/// 四節リンク: 土台の軸 O・D、クランク `a`、連結棒 `b`、揺れ腕 `c`。クランクの角度 `deg0` で
/// 閉じた形で作り、クランクを `turn` 度回す。動きの番号: 0 クランク(駆動)・1 連結棒・2 揺れ腕。
/// 閉じるのは連結棒と揺れ腕の間の回転。作った時の閉じる点も返す。
fn four_bar([a, b, c, d]: [f64; 4], deg0: f64, turn: f64, up: bool) -> (Ring, P3) {
    let o = [0.0; 3];
    let dd = [d, 0.0, 0.0];
    let pa = polar(o, a, deg0);
    let p = meet(pa, b, dd, c, up);
    let ring = Ring {
        axes: vec![Axis::turn(o, Z), Axis::turn(pa, Z), Axis::turn(dd, Z)],
        drive: vec![Some(turn.to_radians()), None, None],
        start: vec![0.0; 3],
        side_b: vec![0, 1],
        side_c: vec![2],
        frame: frame(p),
        frame_c: frame(p),
        closing: closing_axes(JointKind::Revolute),
        size: d,
    };
    (ring, p)
}

#[test]
fn a_four_bar_closes_where_the_circles_meet_when_the_crank_turns() {
    let dims = [40.0, 100.0, 70.0, 90.0];
    let (ring, p0) = four_bar(dims, 60.0, 30.0, true);
    let closed = close(&ring).expect("閉じる");
    // 閉じた点: クランクの先 (0, 40) から 100、D から 70 の交わり(作った時と同じ上側)
    let pa = polar([0.0; 3], 40.0, 90.0);
    let p1 = meet(pa, 100.0, [90.0, 0.0, 0.0], 70.0, true);
    let rocker = ring.side_motion(&ring.side_c, &closed.values);
    assert!(
        near(k::transform_point(&rocker, p0), p1, 1e-6),
        "{closed:?}"
    );
    let coupler = ring.side_motion(&ring.side_b, &closed.values);
    assert!(
        near(k::transform_point(&coupler, p0), p1, 1e-6),
        "連結棒の先も同じ点へ"
    );
    // 揺れ腕の角度の差は D から見た点の角度の差
    let want = angle_at([90.0, 0.0, 0.0], p1) - angle_at([90.0, 0.0, 0.0], p0);
    assert!((closed.values[2] - want).abs() < 1e-7, "{closed:?} {want}");
    assert_eq!(
        closed.values[0],
        30f64.to_radians(),
        "駆動するクランクは決めた値のまま"
    );
    assert!(closed.undetermined.is_empty(), "{closed:?}");
}

#[test]
fn a_crossed_four_bar_stays_crossed() {
    let dims = [40.0, 100.0, 70.0, 90.0];
    let (ring, p0) = four_bar(dims, 60.0, 20.0, false);
    let closed = close(&ring).expect("閉じる");
    let p1 = meet(
        polar([0.0; 3], 40.0, 80.0),
        100.0,
        [90.0, 0.0, 0.0],
        70.0,
        false,
    );
    let rocker = ring.side_motion(&ring.side_c, &closed.values);
    assert!(near(k::transform_point(&rocker, p0), p1, 1e-6));
}

#[test]
fn a_crank_turned_most_of_a_turn_keeps_the_open_shape() {
    // 300 度回すと、作った位置(60 度)から遠い。少しずつ回すので交差した形へ飛ばない
    let dims = [40.0, 100.0, 70.0, 90.0];
    let (ring, p0) = four_bar(dims, 60.0, 300.0, true);
    let closed = close(&ring).expect("閉じる");
    let p1 = meet(
        polar([0.0; 3], 40.0, 360.0),
        100.0,
        [90.0, 0.0, 0.0],
        70.0,
        true,
    );
    let rocker = ring.side_motion(&ring.side_c, &closed.values);
    assert!(
        near(k::transform_point(&rocker, p0), p1, 1e-6),
        "{closed:?}"
    );
}

#[test]
fn a_slider_crank_moves_the_piston_by_the_crank_formula() {
    // クランク 30、連結棒 100、ピストンは X に沿って動く。作った時のクランクは 30 度
    let (r, l) = (30.0f64, 100.0f64);
    let x_of = |deg: f64| {
        let t = deg.to_radians();
        r * t.cos() + (l * l - (r * t.sin()).powi(2)).sqrt()
    };
    let o = [0.0; 3];
    let pa = polar(o, r, 30.0);
    let w = [x_of(30.0), 0.0, 0.0];
    let ring = Ring {
        axes: vec![
            Axis::turn(o, Z),
            Axis::turn(pa, Z),
            Axis::slide([1.0, 0.0, 0.0]),
        ],
        drive: vec![Some(40f64.to_radians()), None, None],
        start: vec![0.0; 3],
        side_b: vec![0, 1],
        side_c: vec![2],
        frame: frame(w),
        frame_c: frame(w),
        closing: closing_axes(JointKind::Revolute),
        size: l,
    };
    let closed = close(&ring).expect("閉じる");
    let want = x_of(70.0) - x_of(30.0);
    assert!((closed.values[2] - want).abs() < 1e-7, "{closed:?} {want}");
    // 連結棒の向き: クランクの先からピストンへ
    let pin = polar(o, r, 70.0);
    let rod = angle_at(pin, [x_of(70.0), 0.0, 0.0]) - angle_at(pa, w);
    let total = 40f64.to_radians() + closed.values[1];
    assert!((total - rod).abs() < 1e-7, "{closed:?} {rod}");
}

#[test]
fn a_four_bar_that_cannot_reach_returns_the_gap_instead_of_a_nearby_place() {
    // 連結棒 60 + 揺れ腕 50 = 110 より、クランクの先と D の間が遠くなる(180 度で 130)。届くのは
    // cos θ = -1/3 の 109.47 度(作った位置から 49.47 度)まで
    let (ring, _) = four_bar([40.0, 60.0, 50.0, 90.0], 60.0, 120.0, true);
    let gap = close(&ring).expect_err("届かない");
    let turned = gap.reached * 120.0;
    assert!(gap.distance > 1e-3, "{gap:?}");
    assert!(
        (49.47..=59.48).contains(&turned),
        "閉じなくなった所は届く限りの次の 1 歩: {gap:?}"
    );
}

#[test]
fn driving_two_joints_of_a_four_bar_against_each_other_does_not_close() {
    let (mut ring, _) = four_bar([40.0, 100.0, 70.0, 90.0], 60.0, 30.0, true);
    ring.drive[2] = Some(0.0);
    let gap = close(&ring).expect_err("揺れ腕も駆動すると閉じない");
    assert!(gap.distance > 1.0, "{gap:?}");
}

#[test]
fn a_five_bar_with_one_drive_reports_the_joints_it_cannot_decide() {
    // 土台 O・E、腕 40・腕 50(E 側)、連結 60・60。O 側だけを駆動するので 1 つ決まらない
    let (o, e) = ([0.0; 3], [100.0, 0.0, 0.0]);
    let pa = polar(o, 40.0, 70.0);
    let pe = polar(e, 50.0, 110.0);
    let p = meet(pa, 60.0, pe, 60.0, true);
    let ring = Ring {
        axes: vec![
            Axis::turn(o, Z),
            Axis::turn(pa, Z),
            Axis::turn(e, Z),
            Axis::turn(pe, Z),
        ],
        drive: vec![Some(0.0), None, None, None],
        start: vec![0.0; 4],
        side_b: vec![0, 1],
        side_c: vec![2, 3],
        frame: frame(p),
        frame_c: frame(p),
        closing: closing_axes(JointKind::Revolute),
        size: 100.0,
    };
    let closed = close(&ring).expect("今の位置で閉じている");
    assert!(closed.values.iter().all(|d| d.abs() < 1e-9), "{closed:?}");
    assert!(!closed.undetermined.is_empty(), "{closed:?}");
}
