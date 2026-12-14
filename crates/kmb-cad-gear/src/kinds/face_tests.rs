//! 確かめること: フェース歯車の層(円板と歯)と歯の台形、入力の誤り、軸が直角のピン車と 3 つの角度で
//! 干渉しないこと(歯の内の端・ピッチ円・外の端の 3 つの断面で見る)。

use super::*;
use crate::kinds::lantern::default_pin;

fn params(z: u32) -> Params {
    Params {
        module: 1.0,
        teeth: z,
        ..Params::default()
    }
}

#[test]
fn the_body_is_a_disc_and_trapezoid_teeth_on_its_face() {
    let p = params(30);
    let (_, layers) = stacked(&p).unwrap();
    assert_eq!(layers.len(), 2);
    let f = Face::defaults(1.0, 30);
    assert_eq!((layers[0].from, layers[0].to), (0.0, f.disc_thickness));
    // 歯の下の端は円板の中(同じ平面で接しない)
    assert!(layers[1].from > 0.0 && layers[1].from < f.disc_thickness);
    assert!((layers[1].to - (f.disc_thickness + f.tooth_height)).abs() < 1e-12);
    assert_eq!(layers[1].profile.regions.len(), 30);
    let t = &layers[1].profile.regions[0].outer;
    let names: Vec<_> = t.edges.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["t0:r", "t0:tip", "t0:l", "t0:heel"]);
    // 外の辺は内の辺より長い台形
    let len = |e: &ProfileEdge| {
        let (a, b) = (e.from_point(), e.to_point());
        (a[0] - b[0]).hypot(a[1] - b[1])
    };
    assert!(len(&t.edges[1]) > len(&t.edges[3]));
}

#[test]
fn long_teeth_or_a_small_disc_are_errors() {
    let long = Params {
        face: Some(Face {
            tooth_length: 40.0,
            ..Face::defaults(1.0, 30)
        }),
        ..params(30)
    };
    assert!(outline(&long).is_err());
    let small = Params {
        face: Some(Face {
            disc_diameter: 20.0,
            ..Face::defaults(1.0, 30)
        }),
        ..params(30)
    };
    assert!(outline(&small).is_err());
}

/// 長方形 `[x0, x1] × [y0, y1]` と、中心 `c`・半径 `r` の円が重なる深さ(負なら離れている)。
fn overlap(c: [f64; 2], r: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> f64 {
    let dx = (x0 - c[0]).max(0.0).max(c[0] - x1);
    let dy = (y0 - c[1]).max(0.0).max(c[1] - y1);
    r - dx.hypot(dy)
}

#[test]
fn a_pin_wheel_square_to_the_face_does_not_interfere() {
    let (m, z, zp) = (1.0, 30u32, 8u32);
    let f = Face::defaults(m, z);
    let rp = default_pin(m) / 2.0;
    let r = m * z as f64 / 2.0;
    let big = m * zp as f64 / 2.0;
    // ピン車の軸はフェース歯車の中心を通る半径の線(X 軸)に平行で、ピンの中心が届く面の上に置く
    let axis = f.pitch_height(m) + big;
    let step = 2.0 * PI / z as f64;
    let w = TOOTH_SHARE * step / 2.0;
    let mut worst = f64::NEG_INFINITY;
    for k in [0.0, 0.35, 0.7] {
        // ピン車を a 回すと、フェース歯車はピッチ円の上で同じ道のりだけ回る
        let a0 = k * 2.0 * PI / zp as f64;
        let turn = a0 * big / r;
        for x in [
            r - f.tooth_length / 2.0 + 1e-6,
            r,
            r + f.tooth_length / 2.0 - 1e-6,
        ] {
            for j in -2i32..=2 {
                let a = a0 + 2.0 * PI * j as f64 / zp as f64;
                let c = [big * a.sin(), axis - big * a.cos()];
                // ピンも、既定のピン車の円板も、フェース歯車の円板に当たらない
                assert!(c[1] - rp > f.disc_thickness, "{k} ピン {j} が円板に当たる");
                let disc = crate::kinds::lantern::Lantern::defaults(m, zp).disc_diameter / 2.0;
                assert!(axis - disc > f.disc_thickness, "ピン車の円板が当たる");
                for i in -3i32..=3 {
                    let mid = (i as f64 + 0.5) * step + turn;
                    worst = worst.max(overlap(
                        c,
                        rp,
                        x * (mid - w).tan(),
                        x * (mid + w).tan(),
                        f.disc_thickness / 2.0,
                        f.disc_thickness + f.tooth_height,
                    ));
                }
            }
        }
    }
    assert!(worst < 0.0, "ピンが歯に {worst} 食い込む");
}
