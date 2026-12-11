//! 確かめること: リード・進み角・軸の間の値、ウォームの軸を含む断面の高さと長さ、ホイールの歯先の高さ、
//! 誤りにする値。

use super::*;
use crate::kinds::Params;

fn params(starts: u32, diameter: f64, length: f64) -> Params {
    Params {
        module: 2.0,
        teeth: 30,
        worm: Some(Worm {
            starts,
            diameter,
            length,
        }),
        ..Default::default()
    }
}

#[test]
fn lead_lead_angle_and_center_distance() {
    assert!((lead(2.0, 1) - 2.0 * PI).abs() < 1e-12);
    assert!((lead(2.0, 2) - 4.0 * PI).abs() < 1e-12);
    // m 2・z₁ 2・d₁ 20: tan γ = 4 / 20
    assert!((lead_angle(2.0, 2, 20.0) - 0.2f64.atan()).abs() < 1e-12);
    assert!((lead_angle(2.0, 2, 20.0).to_degrees() - 11.309932).abs() < 1e-6);
    // a = (20 + 2 × 30) / 2
    assert!((center_distance(2.0, 20.0, 30) - 40.0).abs() < 1e-12);
    assert!((throat_radius(2.0, 20.0) - 8.0).abs() < 1e-12);
}

#[test]
fn worm_section_spans_the_length_between_root_and_tip() {
    let o = outline(&params(2, 20.0, 30.0)).unwrap();
    assert!(o.axial);
    let pts: Vec<_> = o.edges.iter().map(|e| e.from_point()).collect();
    // 閉じている
    for w in o.edges.windows(2) {
        let (a, b) = (w[0].to_point(), w[1].from_point());
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9);
    }
    let ys: Vec<f64> = pts.iter().map(|p| p[1]).collect();
    assert!(ys.iter().copied().fold(f64::INFINITY, f64::min).abs() < 1e-12);
    assert!((ys.iter().copied().fold(f64::NEG_INFINITY, f64::max) - 30.0).abs() < 1e-12);
    let xs: Vec<f64> = pts.iter().map(|p| p[0]).filter(|x| *x > 0.0).collect();
    let (lo, hi) = (
        xs.iter().copied().fold(f64::INFINITY, f64::min),
        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
    assert!((hi - 12.0).abs() < 1e-9, "歯先 {hi}");
    assert!((lo - 7.5).abs() < 1e-9, "歯底 {lo}");
    // 歯の中心(軸の 0 と円ピッチの倍数)は歯先、歯溝の真ん中は歯底
    assert!((height(2.0, 20f64.to_radians(), 20.0, 2.0 * PI) - 12.0).abs() < 1e-9);
    assert!((height(2.0, 20f64.to_radians(), 20.0, 1.5 * PI * 2.0) - 7.5).abs() < 1e-9);
    // ピッチ線の上の歯の厚さは円ピッチの半分
    let half = PI * 2.0 / 4.0;
    assert!((height(2.0, 20f64.to_radians(), 20.0, half) - 10.0).abs() < 1e-9);
    // 面積: 軸から歯底まで + 歯(ピッチ線から上下の台形の和は、高さ × 円ピッチの半分の平均)
    let area = o.edges.iter().fold(0.0, |s, e| {
        let (a, b) = (e.from_point(), e.to_point());
        s + (a[0] * b[1] - b[0] * a[1]) / 2.0
    });
    assert!(area > 30.0 * 7.5 && area < 30.0 * 12.0, "{area}");
}

#[test]
fn wheel_tips_are_cut_down_to_the_throat_later() {
    let o = wheel_outline(&params(1, 20.0, 0.0)).unwrap();
    let tip = o.reference.iter().find(|(n, _, _)| *n == "tip").unwrap().2;
    assert!((tip - 32.0).abs() < 1e-12, "のどの半径 r + m");
    let far = o
        .edges
        .iter()
        .map(|e| {
            let p = e.from_point();
            p[0].hypot(p[1])
        })
        .fold(0.0, f64::max);
    assert!((far - 33.0).abs() < 1e-6, "歯先は r + 1.5m: {far}");
}

#[test]
fn bad_values_are_errors() {
    assert!(outline(&params(0, 20.0, 30.0)).is_err());
    assert!(outline(&params(11, 20.0, 30.0)).is_err());
    assert!(outline(&params(1, 5.0, 30.0)).is_err(), "細すぎる");
    assert!(outline(&params(1, 20.0, 0.0)).is_err());
    assert!(
        outline(&Params {
            pressure_angle: 30f64.to_radians(),
            ..params(1, 20.0, 30.0)
        })
        .is_err()
    );
    // 値が無ければ欄の空の既定(1 条、径はモジュールの 10 倍)
    assert!(
        outline(&Params {
            worm: None,
            ..params(1, 20.0, 30.0)
        })
        .is_ok()
    );
}
