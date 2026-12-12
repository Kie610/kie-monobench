//! 割り歯車: 軸を通る平面でボディを 2 つに分け、割った縁のリムとボスに耳(長方形の出っ張り)を付け、
//! ボルトの通し穴を割る平面に直角に開ける。工場の大歯車のように半分ずつ作ってボルトで留める形。
//!
//! 耳は割る線をまたぐ 1 つの塊として足し、穴を開けてから割るので、半分ずつに耳の半分が残る。耳はリムの
//! 内側とボスの外側に置き、軸の向きにはリム(ボス)の厚さいっぱいに取る。穴は耳の外の空いた所へ抜ける
//! 高さにだけ開ける: 円板なら腕の厚さの外(リムとボスの間のくぼみ)、腕なら歯の幅の中央。くぼみの無い
//! 円板(腕の厚さ = 歯の幅)では穴が材料の中で止まるので、割れない誤りにする(黙って穴を省かない)。

use crate::tooth::P2;
use kmb_core::kernel::{self as k, P3};
use kmb_core::{
    BooleanOp, EvalError, Kernel, Plane, Profile, ProfileEdge, ProfileLoop, Region, Segment,
    ShapeHandle,
};

/// 割る数(今は 2 だけ)。
pub const PIECES: usize = 2;

/// 割り方を決める値(長さは mm、角度はラジアン)。軸の向きの範囲は輪郭の平面からの距離。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    /// 割る線の向き(輪郭の平面の X から測る角)
    pub angle: f64,
    /// 歯底円の半径
    pub root: f64,
    /// リムの内縁の半径(腕・ボスの領域が無ければ `None`)
    pub rim_inner: Option<f64>,
    /// ボスの外径の半径
    pub boss_outer: Option<f64>,
    /// 軸の穴の半径(穴が無ければ 0)
    pub bore: f64,
    pub rim_span: (f64, f64),
    pub web_span: (f64, f64),
    pub boss_span: (f64, f64),
    /// ウェブが腕(腕の間は軸の向きのどこでも空いている)
    pub spokes: bool,
    /// 耳の幅(半径の向き)
    pub lug_width: f64,
    /// 耳の厚さ(割る面から片側へ)
    pub lug_thickness: f64,
    /// ボルトの通し穴の径
    pub hole: f64,
}

/// 割る線をまたぐ耳の塊。`rect` は輪郭の平面の上の長方形、`span` は軸の向きの範囲。
#[derive(Debug, Clone, PartialEq)]
pub struct Lug {
    pub name: String,
    pub rect: [P2; 4],
    pub span: (f64, f64),
}

/// 通し穴。`center` は割る線の上の点、`height` は軸の向きの位置。穴の軸は割る面に直角。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hole {
    pub center: P2,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub lugs: Vec<Lug>,
    pub holes: Vec<Hole>,
    /// 割る線の向き
    pub along: P2,
    /// 割る面の法線(1 つ目の半分の側)
    pub across: P2,
    /// 耳の厚さ(割る面から片側へ)
    pub lug_thickness: f64,
    /// ボルトの通し穴の径
    pub hole: f64,
    pub warnings: Vec<String>,
}

const NO_ROOM: &str = "割った耳のボルトの穴を抜く隙間がありません。ボスの外径を入れて腕の厚さを歯の幅より薄くするか、ウェブを腕にしてください";

/// 外の範囲から内の範囲を除いた残り(穴の径より高い所だけ)。
fn gaps(outer: (f64, f64), inner: (f64, f64), hole: f64) -> Vec<f64> {
    [
        (outer.0, inner.0.min(outer.1)),
        (inner.1.max(outer.0), outer.1),
    ]
    .into_iter()
    .filter(|(a, b)| b - a > hole + 1e-9)
    .map(|(a, b)| (a + b) / 2.0)
    .collect()
}

/// 耳と穴の並べ方を決める純関数。
pub fn layout(i: &Input) -> Result<Layout, String> {
    for (v, what) in [
        (i.lug_width, "耳の幅"),
        (i.lug_thickness, "耳の厚さ"),
        (i.hole, "ボルトの穴の径"),
    ] {
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("{what}は 0 より大きくしてください"));
        }
    }
    if i.hole >= i.lug_width {
        return Err(format!(
            "ボルトの穴の径 {:.3} mm が耳の幅 {:.3} mm 以上です",
            i.hole, i.lug_width
        ));
    }
    let rim_inner = i.rim_inner.ok_or(NO_ROOM)?;
    let along = [i.angle.cos(), i.angle.sin()];
    let across = [-along[1], along[0]];
    let mid = |s: (f64, f64)| (s.0 + s.1) / 2.0;
    let rim_heights = if i.spokes {
        vec![mid(i.rim_span)]
    } else {
        gaps(i.rim_span, i.web_span, i.hole)
    };
    if rim_heights.is_empty() {
        return Err(NO_ROOM.into());
    }
    let mut warnings = Vec::new();
    let boss = i.boss_outer.and_then(|r| {
        let heights = if i.spokes {
            vec![mid(i.boss_span)]
        } else {
            gaps(i.boss_span, i.web_span, i.hole)
        };
        if heights.is_empty() {
            warnings.push(
                "ボスの長さが腕の厚さと同じで穴を抜けないので、ボスには耳を付けませんでした".into(),
            );
            None
        } else {
            Some((r, heights))
        }
    });
    let w = i.lug_width;
    let t = i.lug_thickness;
    let inside = boss.as_ref().map_or(i.bore, |(r, _)| r + w);
    if rim_inner - w <= inside + 1e-9 {
        return Err(format!(
            "リムの耳(半径 {:.3}〜{:.3} mm)が{}にかかります。耳の幅を小さくしてください",
            rim_inner - w,
            rim_inner,
            if boss.is_some() {
                "ボスの耳"
            } else {
                "軸の穴"
            }
        ));
    }
    let rect = |r0: f64, r1: f64, s: f64| {
        let p = |r: f64, c: f64| {
            [
                s * along[0] * r + across[0] * c,
                s * along[1] * r + across[1] * c,
            ]
        };
        // 反時計回り(s が負なら半径の向きが逆なので、横の順も入れ替える)
        let (a, b) = if s > 0.0 { (-t, t) } else { (t, -t) };
        [p(r0, a), p(r1, a), p(r1, b), p(r0, b)]
    };
    let mut lugs = Vec::new();
    let mut holes = Vec::new();
    for (end, s) in [(0, 1.0), (1, -1.0)] {
        // 耳はリム(ボス)へ帯の半分まで食い込ませ、同じ円筒の面で接する和を作らない
        let into = 0.5 * (i.root - rim_inner);
        lugs.push(Lug {
            name: format!("lug:rim{end}"),
            rect: rect(rim_inner - w, rim_inner + into, s),
            span: i.rim_span,
        });
        let r = rim_inner - w / 2.0;
        holes.extend(rim_heights.iter().map(|&h| Hole {
            center: [s * along[0] * r, s * along[1] * r],
            height: h,
        }));
        if let Some((rb, heights)) = &boss {
            let into = 0.5 * (rb - i.bore);
            lugs.push(Lug {
                name: format!("lug:boss{end}"),
                rect: rect(rb - into, rb + w, s),
                span: i.boss_span,
            });
            let r = rb + w / 2.0;
            holes.extend(heights.iter().map(|&h| Hole {
                center: [s * along[0] * r, s * along[1] * r],
                height: h,
            }));
        }
    }
    Ok(Layout {
        lugs,
        holes,
        along,
        across,
        lug_thickness: t,
        hole: i.hole,
        warnings,
    })
}

fn line(name: &str, a: P2, b: P2) -> ProfileEdge {
    ProfileEdge {
        curve: None,
        name: name.into(),
        segment: Segment::Line { a, b },
        reversed: false,
    }
}

/// 点の並び(反時計回り)を閉じた多角形の輪郭にする。
pub(crate) fn polygon(plane: Plane, name: &str, pts: &[P2]) -> Profile {
    let edges = (0..pts.len())
        .map(|j| line(&format!("{name}:s{j}"), pts[j], pts[(j + 1) % pts.len()]))
        .collect();
    Profile {
        plane,
        regions: vec![Region {
            outer: ProfileLoop { edges },
            holes: Vec::new(),
        }],
    }
}

/// ボディに耳を足して穴を開け、2 つに割る。(1 つ目の半分, 2 つ目の半分) を返す。`extent` は
/// ボディを包む大きさ(箱で割るため)。
pub fn apply(
    kernel: &dyn Kernel,
    body: ShapeHandle,
    plane: Plane,
    layout: &Layout,
    extent: f64,
    tag: &str,
) -> Result<(ShapeHandle, ShapeHandle), EvalError> {
    let err = kmb_cad::kernel_err;
    let (lug_thickness, hole) = (layout.lug_thickness, layout.hole);
    let mut body = body;
    for lug in &layout.lugs {
        let p = polygon(plane, &lug.name, &lug.rect);
        let s = kernel
            .extrude(&p, lug.span.0, lug.span.1, &format!("{tag}:{}", lug.name))
            .map_err(err)?;
        body = kernel.boolean(BooleanOp::Union, body, s).map_err(err)?;
    }
    let n = plane.normal();
    let to_world = |v: P2| k::add(k::scale(plane.x_axis, v[0]), k::scale(plane.y_axis, v[1]));
    let across = to_world(layout.across);
    let margin = 0.5 * lug_thickness;
    for (j, h) in layout.holes.iter().enumerate() {
        let c: P3 = k::add(plane.to_world(h.center), k::scale(n, h.height));
        let start = k::sub(c, k::scale(across, lug_thickness + margin));
        let hp = Plane::from_point_normal(start, across);
        let local = hp.to_local(start);
        let circle = Profile {
            plane: hp,
            regions: vec![Region {
                outer: ProfileLoop {
                    edges: vec![ProfileEdge {
                        curve: None,
                        name: format!("bolt{j}"),
                        segment: Segment::Circle {
                            center: local,
                            radius: hole / 2.0,
                        },
                        reversed: false,
                    }],
                },
                holes: Vec::new(),
            }],
        };
        let length = 2.0 * (lug_thickness + margin);
        let cyl = kernel
            .extrude(&circle, 0.0, length, &format!("{tag}:bolt{j}"))
            .map_err(err)?;
        body = kernel
            .boolean(BooleanOp::Subtract, body, cyl)
            .map_err(err)?;
    }
    let l = extent;
    let u = layout.along;
    let half = |side: f64, name: &str| -> Result<ShapeHandle, EvalError> {
        let v = [layout.across[0] * side, layout.across[1] * side];
        let pts = [
            [-l * u[0], -l * u[1]],
            [l * u[0], l * u[1]],
            [l * (u[0] + v[0]), l * (u[1] + v[1])],
            [l * (v[0] - u[0]), l * (v[1] - u[1])],
        ];
        let pts = if side > 0.0 {
            pts
        } else {
            [pts[1], pts[0], pts[3], pts[2]]
        };
        let b = kernel
            .extrude(&polygon(plane, name, &pts), -l, l, &format!("{tag}:{name}"))
            .map_err(err)?;
        kernel.boolean(BooleanOp::Intersect, body, b).map_err(err)
    };
    Ok((half(1.0, "split:a")?, half(-1.0, "split:b")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> Input {
        Input {
            angle: 0.0,
            root: 41.25,
            rim_inner: Some(38.25),
            boss_outer: Some(15.0),
            bore: 5.0,
            rim_span: (0.0, 14.0),
            web_span: (5.0, 9.0),
            boss_span: (0.0, 14.0),
            spokes: false,
            lug_width: 9.0,
            lug_thickness: 6.0,
            hole: 4.5,
        }
    }

    /// 確かめること: 円板のくぼみは両側に穴を 1 つずつ、腕は中央に 1 つ。耳はリムとボスの両端で 4 つ。
    #[test]
    fn lugs_and_holes_follow_the_free_heights() {
        let l = layout(&input()).unwrap();
        assert_eq!((l.lugs.len(), l.holes.len()), (4, 8));
        assert!(l.holes.iter().all(|h| h.height == 2.5 || h.height == 11.5));
        let l = layout(&Input {
            spokes: true,
            web_span: (0.0, 14.0),
            ..input()
        })
        .unwrap();
        assert_eq!((l.lugs.len(), l.holes.len()), (4, 4));
        assert!(l.holes.iter().all(|h| h.height == 7.0));
    }

    /// 確かめること: 割る角で穴の中心が割る線の上に回る。耳の長方形は反時計回り。
    #[test]
    fn the_split_angle_turns_the_line_and_keeps_the_rectangles_counterclockwise() {
        for deg in [0.0, 30.0, 90.0, 135.0] {
            let a = f64::to_radians(deg);
            let l = layout(&Input {
                angle: a,
                ..input()
            })
            .unwrap();
            for h in &l.holes {
                let cross = h.center[0] * a.sin() - h.center[1] * a.cos();
                assert!(cross.abs() < 1e-9, "{deg}: {h:?}");
            }
            for lug in &l.lugs {
                let r = &lug.rect;
                let area: f64 = (0..4)
                    .map(|j| r[j][0] * r[(j + 1) % 4][1] - r[(j + 1) % 4][0] * r[j][1])
                    .sum();
                assert!(area > 0.0, "{deg}: {}", lug.name);
            }
        }
    }

    /// 確かめること: くぼみの無い円板・腕の無い輪郭は割れず、耳がボスにかかる幅も断る。
    #[test]
    fn no_room_and_overlapping_lugs_are_errors() {
        let flat = Input {
            web_span: (0.0, 14.0),
            ..input()
        };
        assert_eq!(layout(&flat).unwrap_err(), NO_ROOM);
        assert_eq!(
            layout(&Input {
                rim_inner: None,
                ..input()
            })
            .unwrap_err(),
            NO_ROOM
        );
        assert!(
            layout(&Input {
                lug_width: 12.0,
                ..input()
            })
            .unwrap_err()
            .contains("ボスの耳")
        );
        // ボスの長さ = 腕の厚さならボスの耳は省いて注意を出す
        let l = layout(&Input {
            boss_span: (5.0, 9.0),
            ..input()
        })
        .unwrap();
        assert_eq!((l.lugs.len(), l.holes.len(), l.warnings.len()), (2, 4, 1));
    }
}
