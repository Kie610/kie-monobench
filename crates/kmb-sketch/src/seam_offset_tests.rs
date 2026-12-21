//! 確かめること: 始まりと終わりが同じ所にあり、そこで角になる(継ぎ目に角がある)閉じた
//! スプラインを両側にオフセットすると、外側も内側も継ぎ目で崩れずに閉じた 1 つの輪郭になる。
//! 外側は開いた輪郭の角と同じく、延ばして角を作る(丸めると選べば円弧でつなぐ)。内側は
//! 継ぎ目の手前で交わる所まで詰める。どちらも元からちょうど距離だけ離れる。
use crate::curve::Shape;
use crate::*;

/// 継ぎ目 (0, 0) で角になる涙形のスプライン(反時計回り)。`control` なら制御点のスプライン
/// (継ぎ目で約 127° 曲がる鋭い角)、そうでなければフィット点のスプライン(浅い角)。`shared` なら
/// 始まりと終わりが同じ点、そうでなければ同じ位置の別の点。
fn teardrop(control: bool, shared: bool) -> (Sketch, EntityId) {
    let mut s = Sketch::default();
    let p0 = s.add_point(0.0, 0.0);
    let last = if shared { p0 } else { s.add_point(0.0, 0.0) };
    let pts = [
        (Some(p0), [0.0, 0.0]),
        (None, [20.0, -10.0]),
        (None, [30.0, 0.0]),
        (None, [20.0, 10.0]),
        (Some(last), [0.0, 0.0]),
    ];
    let id = s.add_spline(&pts, control, false).unwrap();
    (s, id)
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 作った線の両端(閉じた線は持たない)。
fn ends(s: &Sketch, id: EntityId) -> Vec<[f64; 2]> {
    let shape = s.shape(id).unwrap();
    if shape.closed() {
        return vec![];
    }
    let (lo, hi) = shape.domain();
    vec![shape.at(lo), shape.at(hi)]
}

/// 線を `n` 等分して取った点。
fn samples(shape: &Shape, n: usize) -> Vec<[f64; 2]> {
    let (lo, hi) = shape.domain();
    (0..=n)
        .map(|i| shape.at(lo + (hi - lo) * i as f64 / n as f64))
        .collect()
}

/// 点 `p` から、細かく取った元の点 `on` までの最短。尖った継ぎ目のそばでも確かな値にするため、
/// 折れ線で近似する最寄りの点は使わない(点の間隔は約 0.05 mm で、距離 2 mm での誤差は 1e-3 mm 未満)。
fn gap(on: &[[f64; 2]], p: [f64; 2]) -> f64 {
    on.iter().map(|q| dist(*q, p)).fold(f64::INFINITY, f64::min)
}

#[test]
fn a_closed_spline_with_a_corner_at_its_seam_offsets_to_closed_outlines_on_both_sides() {
    let d = 2.0;
    for (control, shared, round, outward) in
        (0..16).map(|k| (k & 1 > 0, k & 2 > 0, k & 4 > 0, k & 8 > 0))
    {
        let (mut s, id) = teardrop(control, shared);
        let original = samples(&s.shape(id).unwrap(), 2000);
        let (made, why) = s.offset_corners_why(&[id], d, "2 mm", outward, round);
        let case = format!("control {control} shared {shared} round {round} outward {outward}");
        assert!(why.is_none(), "{case}: {why:?}");
        assert!(!made.is_empty(), "{case}");
        // 端はどれも、ほかの線の端か自分のもう一方の端と重なる(閉じた 1 つの輪郭)
        let all: Vec<[f64; 2]> = made.iter().flat_map(|m| ends(&s, *m)).collect();
        for (i, p) in all.iter().enumerate() {
            let meets = all
                .iter()
                .enumerate()
                .filter(|(j, q)| *j != i && dist(*p, **q) < 1e-6)
                .count();
            assert_eq!(meets, 1, "{case}: 端 {p:?} が {meets} 個の端と会う");
        }
        // どこも元から距離より近づかず(内側のはみ出しが無い)、角の外は距離どおり
        for m in &made {
            for p in samples(&s.shape(*m).unwrap(), 200) {
                let gap = gap(&original, p);
                assert!(gap > d - 0.03, "{case}: {p:?} は元から {gap}");
                if p[0] > 6.0 {
                    assert!((gap - d).abs() < 0.03, "{case}: {p:?} は元から {gap}");
                }
            }
        }
        // 外へなら外側、内へなら内側を通る
        let tip = original
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        let probe = [if outward { tip + d } else { tip - d }, 0.0];
        let near = made
            .iter()
            .map(|m| s.shape(*m).unwrap().closest(probe).1)
            .fold(f64::INFINITY, f64::min);
        assert!(near < 0.03, "{case}: {near}");
    }
}
