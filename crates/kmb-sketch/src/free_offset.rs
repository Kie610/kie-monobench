//! スプライン・楕円・円錐曲線をずらした線が通る点([`crate::Sketch::offset_corners`] が使う)。折り返す・
//! 自分自身と交差する・フィット点のスプラインで表せない時は、点を返さずに理由を返す。
//!
//! 交差した部分を切って取り除き、残りで形を作ることはしない(docs/避ける形.md「スケッチ」)。

use crate::curve::Shape;
use crate::geom::{cross, dot, len, sub};
use crate::offset::{FREE_CROSSES, FREE_FOLDS, FREE_ROUGH};

type P2 = [f64; 2];

/// 曲がりと交差を調べる時に、曲線を等分する数の下限。
const MIN_STEPS: usize = 256;

/// 通る点の数の上限。スプラインは点の数の連立方程式を解くので、見本を毎コマ作れる大きさに収める。
const MAX_POINTS: usize = 384;

/// 折り返しと見なす、距離と曲がり(曲率)の積の 1 からの余裕。丸めの誤差(1e-16 の桁)より大きく、
/// 尖る直前の形を見逃さない値。
const FOLD_MARGIN: f64 = 1e-9;

/// 交差と見なす許容の、曲線の大きさに対する比。丸めの誤差より大きく、目に見えるすき間より十分小さい値。
const CROSS_TOL: f64 = 1e-9;

/// ずらした線と作るスプラインの離れの許容(mm)。加工の分解能と画面の 1 画素より十分小さい値にし、
/// 大きな曲線では大きさに比例させる。
fn fit_tol(size: f64) -> f64 {
    (1e-5 * size).max(1e-3)
}

/// ずらす曲線の範囲。
pub(crate) struct Span {
    pub lo: f64,
    pub hi: f64,
    /// 閉じた曲線(終わりの点は始まりの点と同じなので、通る点に入れない)
    pub closed: bool,
    /// 両端が同じ所に来る(始まりと終わりの線分は隣どうし)
    pub ring: bool,
}

/// 曲線 `shape` の `t` の点を、たどる向きの左へ `shift`(負なら右へ)ずらした点。
pub(crate) fn shifted(shape: &Shape, shift: f64, t: f64) -> P2 {
    let p = shape.at(t);
    let d = shape.tangent(t);
    [p[0] - d[1] * shift, p[1] + d[0] * shift]
}

/// 曲線 `shape` の `span` の範囲を左へ `shift`(負なら右へ)ずらした線の、通る点。`count` 等分から始め、
/// 点を通るスプラインが許容に収まるまで倍にする。
pub(crate) fn points(
    shape: &Shape,
    shift: f64,
    span: &Span,
    count: usize,
) -> Result<Vec<P2>, &'static str> {
    points_within(shape, shift, span, count, fit_tol(shape.size()))
}

fn points_within(
    shape: &Shape,
    shift: f64,
    span: &Span,
    count: usize,
    tol: f64,
) -> Result<Vec<P2>, &'static str> {
    let steps = MIN_STEPS.max(4 * count);
    let at = |i: usize, n: usize| span.lo + (span.hi - span.lo) * i as f64 / n as f64;
    // 曲がりのきつい所(節点・楕円の軸の端)は等分の点の間に落ちるので、折れ線の区切りでも調べる
    let folds = |t: f64| shift * shape.curvature(t) >= 1.0 - FOLD_MARGIN;
    if (0..=steps).any(|i| folds(at(i, steps)))
        || shape
            .polyline(1e-3 * shape.size().max(1.0))
            .into_iter()
            .any(|(t, _)| t >= span.lo && t <= span.hi && folds(t))
    {
        return Err(FREE_FOLDS);
    }
    let line: Vec<P2> = (0..=steps)
        .map(|i| shifted(shape, shift, at(i, steps)))
        .collect();
    if crosses_itself(&line, span.closed || span.ring, CROSS_TOL * shape.size()) {
        return Err(FREE_CROSSES);
    }
    let mut n = count;
    loop {
        let last = if span.closed { n } else { n + 1 };
        let pts: Vec<P2> = (0..last).map(|i| shifted(shape, shift, at(i, n))).collect();
        if strays(shape, shift, span, &pts, n) <= tol {
            return Ok(pts);
        }
        if n >= MAX_POINTS {
            return Err(FREE_ROUGH);
        }
        n = (2 * n).min(MAX_POINTS);
    }
}

/// 折れ線の、隣り合わない線分どうしが `tol` 以内で交わるか。`ring` なら最後と最初も隣どうし。
fn crosses_itself(line: &[P2], ring: bool, tol: f64) -> bool {
    let n = line.len() - 1;
    let reach = |k: usize| {
        let (a, b) = (line[k], line[k + 1]);
        [0, 1].map(|i| (a[i].min(b[i]) - tol, a[i].max(b[i]) + tol))
    };
    let boxes: Vec<_> = (0..n).map(reach).collect();
    for i in 0..n {
        for j in i + 2..n {
            if ring && i == 0 && j == n - 1 {
                continue;
            }
            if (0..2).any(|k| boxes[i][k].0 > boxes[j][k].1 || boxes[j][k].0 > boxes[i][k].1) {
                continue;
            }
            let (p, r) = (line[i], sub(line[i + 1], line[i]));
            let (q, s) = (line[j], sub(line[j + 1], line[j]));
            let rs = cross(r, s);
            if rs.abs() < 1e-300 {
                continue;
            }
            let u = cross(sub(q, p), s) / rs;
            let v = cross(sub(q, p), r) / rs;
            let (eu, ev) = (tol / len(r).max(1e-300), tol / len(s).max(1e-300));
            if u >= -eu && u <= 1.0 + eu && v >= -ev && v <= 1.0 + ev {
                return true;
            }
        }
    }
    false
}

/// `n` 等分した点 `pts` を通るスプラインと、ずらした線との離れの最大(形にならなければ無限大)。
fn strays(shape: &Shape, shift: f64, span: &Span, pts: &[P2], n: usize) -> f64 {
    let Some(fit) = Shape::spline(pts, false, span.closed, 3, None) else {
        return f64::INFINITY;
    };
    // 通る点のスプラインの上のパラメータ(弦長の割合)
    let mut u = vec![0.0];
    for i in 0..n {
        u.push(u[i] + len(sub(pts[(i + 1) % pts.len()], pts[i])));
    }
    let total = u[n].max(1e-300);
    let sub_steps = MIN_STEPS.div_ceil(n).max(4);
    let mut worst: f64 = 0.0;
    for i in 0..n {
        let (a, b) = (u[i] / total, u[i + 1] / total);
        for j in 1..sub_steps {
            let k = j as f64 / sub_steps as f64;
            let q = shifted(
                shape,
                shift,
                span.lo + (span.hi - span.lo) * (i as f64 + k) / n as f64,
            );
            // 同じ割合の所から、いちばん近い点へ寄せる(寄せ足りなくても離れを大きめに見るだけ)
            let mut t = a + (b - a) * k;
            for _ in 0..4 {
                let [c, d1, d2] = fit.ders(t);
                let off = sub(c, q);
                let df = dot(d1, d1) + dot(off, d2);
                if df.abs() < 1e-300 {
                    break;
                }
                t = (t - dot(off, d1) / df).clamp(a, b);
            }
            worst = worst.max(len(sub(fit.at(t), q)));
        }
    }
    worst
}

#[cfg(test)]
#[path = "free_offset_tests.rs"]
mod tests;
