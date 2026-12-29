//! 確かめること: 見えないほど短い線・円弧の混じる輪郭も、外へも内へもオフセットでき、短い曲線が
//! 無い時と同じ形になる。見えている長さの辺や丸みが無くなる時は、黙って消さずに断る。
use crate::*;

type P2 = [f64; 2];

/// 点を順に結んだ閉じた輪郭。`arc` 番目の辺は、次の点への円弧(中心 `at`、反時計回り)にする。
fn ring(pts: &[P2], arc: Option<(usize, P2)>) -> (Sketch, Vec<EntityId>) {
    let mut s = Sketch::default();
    let p: Vec<_> = pts.iter().map(|q| s.add_point(q[0], q[1])).collect();
    let made = (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            match arc {
                Some((k, at)) if k == i => {
                    let c = s.add_point(at[0], at[1]);
                    s.add_arc(c, a, b)
                }
                _ => s.add_line(a, b),
            }
        })
        .collect();
    (s, made)
}

/// 40 × 20 の長方形に、長さが `e` ほどの曲線を混ぜた物。
fn outlines(e: f64) -> Vec<(&'static str, Sketch, Vec<EntityId>)> {
    let corner = |cut: &[P2]| -> Vec<P2> {
        let mut p = vec![[0.0, 0.0], [40.0, 0.0]];
        p.extend(cut);
        p.push([0.0, 20.0]);
        p
    };
    let cut = corner(&[[40.0, 20.0 - e], [40.0 - e, 20.0]]);
    let step = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, e],
        [40.0, e],
        [40.0, 20.0],
        [0.0, 20.0],
    ];
    let split = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0 + e, 0.0],
        [40.0, 0.0],
        [40.0, 20.0],
        [0.0, 20.0],
    ];
    [
        ("短い面取り", ring(&cut, None)),
        ("小さい丸み", ring(&cut, Some((2, [40.0 - e, 20.0 - e])))),
        ("小さい段", ring(&step, None)),
        ("途中の短い線", ring(&split, None)),
    ]
    .into_iter()
    .map(|(name, (s, ids))| (name, s, ids))
    .collect()
}

/// 写しだけを残して測った面積(領域ごと)。解いた形で測り、余分・矛盾の拘束が無いことも見る。
fn copied_areas(s: &Sketch, source: &[EntityId], case: &str) -> Vec<f64> {
    let solved = |s: &Sketch| {
        let sol = solve(s, &dimension_values(s, &|_| None).unwrap()).unwrap();
        assert!(
            matches!(sol.status, SolveStatus::UnderConstrained { .. }),
            "{case}: {:?}",
            sol.status
        );
        sol
    };
    let mut t = s.clone();
    t.adopt_solution(&solved(s));
    t.remove_entities(source);
    let sol = solved(&t);
    let regions = profile_of(&t, &sol, kmb_core::Plane::XY).0.regions;
    regions.iter().map(|r| r.outer.signed_area()).collect()
}

#[test]
fn an_outline_with_a_tiny_curve_offsets_like_the_outline_without_it() {
    for e in [0.03, 0.001, 0.00001] {
        for (name, s, ids) in outlines(e) {
            for (outward, round) in [(true, false), (true, true), (false, false), (false, true)] {
                let case = format!("{name} {e} 外 {outward} 丸め {round}");
                let mut t = s.clone();
                let (made, why) = t.offset_corners_why(&ids, 2.0, "2 mm", outward, round);
                assert!(!made.is_empty() && why.is_none(), "{case}: {why:?}");
                let areas = copied_areas(&t, &ids, &case);
                let quarter = 4.0 - std::f64::consts::PI;
                let expected = match (outward, round) {
                    (true, false) => 44.0 * 24.0,
                    (true, true) => 44.0 * 24.0 - 4.0 * quarter,
                    (false, _) => 36.0 * 16.0,
                };
                // 短い面取り・丸みを外へずらすと、その角だけ先が落ちる(角 1 つ分まで)
                // 角を丸めた写しの面積は、円弧を折れ線で測る誤差がある
                let slack = match (outward, round) {
                    (true, true) => 0.03,
                    (true, false) if name.contains(['面', '丸']) => quarter + 0.01,
                    _ => 0.0,
                };
                assert_eq!(areas.len(), 1, "{case}: {areas:?}");
                assert!(
                    (areas[0] - expected).abs() < slack + 45.0 * e + 1e-5,
                    "{case}: {areas:?} ≠ {expected}"
                );
            }
        }
    }
}

#[test]
fn a_visible_edge_or_round_that_would_vanish_is_still_refused() {
    for (name, s, ids) in outlines(1.0).into_iter().take(2) {
        let mut t = s.clone();
        let (made, why) = t.offset_corners_why(&ids, 2.0, "2 mm", false, false);
        assert!(made.is_empty() && why.is_some(), "{name}");
        assert_eq!(t, s, "{name}: 断った時は何も足さない");
    }
    // 半径 1 の丸みを 0.04 mm より短い線で描いた物も、1 本ずつ飛ばして全部を消さない
    let mut pts: Vec<P2> = vec![[0.0, 0.0], [40.0, 0.0]];
    pts.extend((0..=50).map(|i| {
        let a = f64::from(i) / 50.0 * std::f64::consts::FRAC_PI_2;
        [39.0 + a.cos(), 19.0 + a.sin()]
    }));
    pts.push([0.0, 20.0]);
    let (s, ids) = ring(&pts, None);
    let mut t = s.clone();
    let (made, why) = t.offset_corners_why(&ids, 2.0, "2 mm", false, false);
    assert!(made.is_empty() && why.is_some(), "細かい線の丸み");
    assert_eq!(t, s);
}

#[test]
fn the_ends_of_an_open_line_with_a_tiny_corner_stay_apart_by_the_distance() {
    // 直角に曲がる開いた線の角に短い面取り。どちらの側へもずらせて、寸法を変えると付いて来る
    for outward in [true, false] {
        let mut s = Sketch::default();
        let p = [[0.0, 0.0], [20.0, 0.0], [20.001, 0.001], [20.001, 20.0]]
            .map(|q| s.add_point(q[0], q[1]));
        let ids: Vec<_> = p.windows(2).map(|w| s.add_line(w[0], w[1])).collect();
        for q in p {
            s.add_constraint(ConstraintKind::Fix { point: q });
        }
        let (made, why) = s.offset_corners_why(&ids, 2.0, "2 mm", outward, false);
        assert!(why.is_none(), "{outward}: {why:?}");
        for d in [2.0, 3.0] {
            let v = s
                .constraints
                .iter()
                .filter(|c| c.kind.value().is_some())
                .map(|c| (c.id, d))
                .collect();
            let sol = solve(&s, &v).unwrap();
            let Some(Entity::Line { a, b, .. }) = s.entity(made[0]) else {
                panic!("線分")
            };
            for q in [a, b] {
                let y = sol.points[q][1].abs();
                assert!((y - d).abs() < 1e-6, "{outward} {d}: {y} {:?}", sol.status);
            }
        }
    }
}
