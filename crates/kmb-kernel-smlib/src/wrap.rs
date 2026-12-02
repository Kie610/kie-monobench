//! 平らな領域を円筒へ巻き付けた立体の面を組む([`Kernel::wrap_solid`] の SMLib の側)。
//!
//! 輪郭の各辺を (s, a) の曲線として点と微分で評価し、円筒へ写した曲線を区分 3 次のエルミート
//! (B スプライン)で近づける。内と外の円筒の上の曲線は同じ節点・同じ区間で作るので、2 本の間の
//! 壁は半径の向きの直線を張った線織面で正確につながる。上下は円筒の面を輪で切り抜く。縫うのは
//! STEP を読む道([`ffi::step_solid`])。
//!
//! [`Kernel::wrap_solid`]: kmb_core::kernel::Kernel::wrap_solid

use crate::ffi;
use kmb_core::kernel::{self as k, CylinderWrap, ProfileEdge, ProfileLoop, Region, Segment};
use std::f64::consts::{PI, TAU};

/// 写した曲線と近づけた曲線の隔たりの上限(mm)。
const TOLERANCE: f64 = 1e-4;
/// 1 本の辺を近づける区間の数の上限。
const MAX_SPANS: usize = 256;
/// 面を切り抜いて縫う時の許容差(mm)。近づけた曲線の隔たりと同じにする。
pub const SEW_TOLERANCE: f64 = TOLERANCE;

/// 縫う前の面と、面の印(`StepFace::tag`)ごとの名前。
pub struct WrapFaces {
    pub faces: Vec<ffi::StepFace>,
    pub names: Vec<String>,
}

/// 媒介変数 t(0〜1)での (s, a) の点と、t での微分。
type Eval = dyn Fn(f64) -> ([f64; 2], [f64; 2]);

/// (s, a) の平らな曲線 1 本。
struct Piece {
    at: Box<Eval>,
}

/// 辺をたどる向きの曲線にする。円は端の無い曲線なので半分ずつに分ける(壁の面が閉じた輪に
/// ならないように)。
fn pieces(e: &ProfileEdge) -> Vec<Piece> {
    let rev = e.reversed;
    let arc = |c: [f64; 2], r: f64, start: f64, sweep: f64| {
        let (s0, sw) = if rev {
            (start + sweep, -sweep)
        } else {
            (start, sweep)
        };
        Piece {
            at: Box::new(move |t| {
                let (sin, cos) = (s0 + sw * t).sin_cos();
                (
                    [c[0] + r * cos, c[1] + r * sin],
                    [-r * sin * sw, r * cos * sw],
                )
            }),
        }
    };
    match e.segment {
        Segment::Line { a, b } => {
            let (p, q) = if rev { (b, a) } else { (a, b) };
            let d = [q[0] - p[0], q[1] - p[1]];
            vec![Piece {
                at: Box::new(move |t| ([p[0] + d[0] * t, p[1] + d[1] * t], d)),
            }]
        }
        Segment::Arc {
            center,
            radius,
            start,
            end,
        } => vec![arc(center, radius, start, k::arc_sweep(start, end))],
        Segment::Circle { center, radius } => {
            let mut v = vec![arc(center, radius, 0.0, PI), arc(center, radius, PI, PI)];
            if rev {
                v.reverse();
            }
            v
        }
    }
}

/// 平らな曲線を軸から `r` の円筒へ写した点と、t での微分。
fn lift(w: &CylinderWrap, p: &Piece, t: f64, r: f64) -> ([f64; 3], [f64; 3]) {
    let (q, d) = (p.at)(t);
    let x = w.point(q[0], q[1], r);
    let (ds, da) = w.derivatives(q[0], r);
    (x, k::add(k::scale(ds, d[0]), k::scale(da, d[1])))
}

/// 曲線を区間 `spans` 個のエルミートにした時の、軸から `r` での最大の隔たり(区間の 1/4・1/2・3/4)。
fn worst_gap(w: &CylinderWrap, p: &Piece, spans: usize, r: f64) -> f64 {
    let h = 1.0 / spans as f64;
    let mut worst = 0.0f64;
    for i in 0..spans {
        let (t0, t1) = (i as f64 * h, (i + 1) as f64 * h);
        let (p0, d0) = lift(w, p, t0, r);
        let (p1, d1) = lift(w, p, t1, r);
        let c1 = k::add(p0, k::scale(d0, h / 3.0));
        let c2 = k::sub(p1, k::scale(d1, h / 3.0));
        for u in [0.25, 0.5, 0.75] {
            let v = 1.0 - u;
            let b = [0, 1, 2].map(|j| {
                v * v * v * p0[j]
                    + 3.0 * v * v * u * c1[j]
                    + 3.0 * v * u * u * c2[j]
                    + u * u * u * p1[j]
            });
            let (m, _) = lift(w, p, t0 + h * u, r);
            let g = k::sub(b, m);
            worst = worst.max(k::dot(g, g).sqrt());
        }
    }
    worst
}

/// 曲線を、軸から `r` の円筒の上で区間 `spans` 個のエルミートにした B スプライン。
fn hermite(w: &CylinderWrap, p: &Piece, spans: usize, r: f64) -> ffi::Curve {
    let h = 1.0 / spans as f64;
    let mut points = Vec::with_capacity(3 * spans + 1);
    for i in 0..spans {
        let (p0, d0) = lift(w, p, i as f64 * h, r);
        let (p1, d1) = lift(w, p, (i + 1) as f64 * h, r);
        if i == 0 {
            points.push(h4(p0));
        }
        points.push(h4(k::add(p0, k::scale(d0, h / 3.0))));
        points.push(h4(k::sub(p1, k::scale(d1, h / 3.0))));
        points.push(h4(p1));
    }
    let mut knots = vec![0.0; 4];
    for i in 1..spans {
        knots.extend([i as f64; 3]);
    }
    knots.extend([spans as f64; 4]);
    ffi::Curve {
        degree: 3,
        knots,
        points,
    }
}

fn h4(p: [f64; 3]) -> [f64; 4] {
    [p[0], p[1], p[2], 1.0]
}

fn reversed(c: &ffi::Curve) -> ffi::Curve {
    let end = *c.knots.last().unwrap_or(&1.0);
    ffi::Curve {
        degree: c.degree,
        knots: c.knots.iter().rev().map(|u| end - u).collect(),
        points: c.points.iter().rev().copied().collect(),
    }
}

fn line(a: [f64; 4], b: [f64; 4]) -> ffi::Curve {
    ffi::Curve {
        degree: 1,
        knots: vec![0.0, 0.0, 1.0, 1.0],
        points: vec![a, b],
    }
}

fn copy(c: &ffi::Curve) -> ffi::Curve {
    ffi::Curve {
        degree: c.degree,
        knots: c.knots.clone(),
        points: c.points.clone(),
    }
}

/// 巻き付けの立体の面を組む。誤りは使う人に見せる文。
pub fn faces(
    regions: &[Region],
    w: &CylinderWrap,
    from: f64,
    to: f64,
    tag: &str,
) -> Result<WrapFaces, String> {
    if let Some(why) = w.problem() {
        return Err(why.into());
    }
    if !(from.is_finite() && to.is_finite() && from > 0.0 && to > from) {
        return Err("巻き付けの厚みは、軸からの距離が 0 < 内 < 外 になるようにしてください".into());
    }
    if regions.is_empty() {
        return Err("閉じた輪郭がありません".into());
    }
    // 角度の範囲。一周を超えると自分と重なる
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for r in regions {
        for l in std::iter::once(&r.outer).chain(&r.holes) {
            for p in l.polyline() {
                lo = lo.min(p[0]);
                hi = hi.max(p[0]);
            }
        }
    }
    if hi - lo >= TAU * w.radius - 1e-6 {
        return Err(format!(
            "輪郭の幅 {:.3} mm が面の一周 {:.3} mm を超えています",
            hi - lo,
            TAU * w.radius
        ));
    }
    // 円筒の面の継ぎ目を輪郭の反対側に置く
    let mid = (lo + hi) / 2.0 / w.radius;
    let x = k::add(k::scale(w.e1, mid.cos()), k::scale(w.e2, mid.sin()));
    let y = k::cross(w.axis, x);
    let mut frame = [0.0; 12];
    for (i, v) in [w.origin, x, y, w.axis].iter().enumerate() {
        frame[i * 3..i * 3 + 3].copy_from_slice(v);
    }
    // 左手の組では (s, a) の反時計回りが外から見て時計回りになるので、輪を反す
    let flip = !w.right_handed();
    let mut out = WrapFaces {
        faces: Vec::new(),
        names: Vec::new(),
    };
    for region in regions {
        let mut top = Vec::new();
        let mut bottom = Vec::new();
        for l in std::iter::once(&region.outer).chain(&region.holes) {
            let mut l: ProfileLoop = l.clone();
            if flip {
                l.reverse();
            }
            let mut his = Vec::new();
            let mut los = Vec::new();
            for e in &l.edges {
                for p in pieces(e) {
                    // 長さの無い線分は壁を作れないので飛ばす(前後の辺の端はつながったまま)
                    let (a, b) = ((p.at)(0.0).0, (p.at)(1.0).0);
                    if matches!(e.segment, Segment::Line { .. })
                        && (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
                    {
                        continue;
                    }
                    let mut spans = 1;
                    while spans < MAX_SPANS && worst_gap(w, &p, spans, to) > TOLERANCE {
                        spans *= 2;
                    }
                    let c_lo = hermite(w, &p, spans, from);
                    let c_hi = hermite(w, &p, spans, to);
                    // 壁: u は曲線に沿い、v は半径の向き(内から外)
                    let mut pts = Vec::with_capacity(c_lo.points.len() * 2);
                    for (a, b) in c_lo.points.iter().zip(&c_hi.points) {
                        pts.push(*a);
                        pts.push(*b);
                    }
                    let first = |c: &ffi::Curve| c.points[0];
                    let last = |c: &ffi::Curve| c.points[c.points.len() - 1];
                    let wall = vec![
                        copy(&c_lo),
                        line(last(&c_lo), last(&c_hi)),
                        reversed(&c_hi),
                        line(first(&c_hi), first(&c_lo)),
                    ];
                    out.faces.push(ffi::StepFace {
                        surface: ffi::StepSurface::BSpline(ffi::Patch {
                            degree_u: 3,
                            degree_v: 1,
                            knots_u: c_lo.knots.clone(),
                            knots_v: vec![0.0, 0.0, 1.0, 1.0],
                            points: pts,
                            tag: 0,
                            caps: 0,
                        }),
                        frame: [0.0; 12],
                        same_sense: true,
                        loops: vec![wall],
                        points: Vec::new(),
                        tag: out.names.len() as i64,
                    });
                    out.names.push(format!("{tag}:side:{}", e.name));
                    his.push(c_hi);
                    los.push(c_lo);
                }
            }
            los.reverse();
            bottom.push(los.iter().map(reversed).collect::<Vec<_>>());
            top.push(his);
        }
        for (loops, r, outward, name) in [(top, to, true, "top"), (bottom, from, false, "bottom")] {
            out.faces.push(ffi::StepFace {
                surface: ffi::StepSurface::Cylinder(r),
                frame,
                same_sense: outward,
                loops,
                points: Vec::new(),
                tag: out.names.len() as i64,
            });
            out.names.push(format!("{tag}:{name}"));
        }
    }
    Ok(out)
}
