//! 確かめること: 打つ数の読み方、刻みの角(12 時の刻みが 360°)、刻みの数と深さ、閉じた輪、入力の拒否。

use super::*;
use crate::kinds::testkit::{area, closed, points};

fn params(w: CountWheel) -> Params {
    Params {
        count_wheel: Some(w),
        ..Params::default()
    }
}

#[test]
fn counts_are_read_with_commas_and_spaces() {
    assert_eq!(parse_counts("1,2, 3、4").unwrap(), vec![1, 2, 3, 4]);
    assert!(parse_counts("1,0").is_err());
    assert!(parse_counts("1,a").is_err());
    assert!(parse_counts(" ").is_err());
}

#[test]
fn the_twelfth_notch_lands_on_a_full_turn() {
    let w = CountWheel::default();
    let a = notch_angles(&w).unwrap();
    assert_eq!(a.len(), 12);
    // 1 時は 1 打、3 時は 1 + 2 + 3 = 6 打、12 時は 78 打 = 360°(0° と同じ所)
    assert!((a[0] - TAU / 78.0).abs() < 1e-12);
    assert!((a[2] - 6.0 * TAU / 78.0).abs() < 1e-12);
    assert_eq!(a[11], 0.0);
}

#[test]
fn notches_are_cut_to_the_depth_and_the_ring_closes() {
    let w = CountWheel::default();
    let o = outline(&params(w.clone())).unwrap();
    assert_eq!(o.edges.len(), 4 * 12);
    assert!(closed(&o.edges, 1e-8));
    assert!(area(&points(&o.edges, 16)) > 0.0);
    let bottom = o.edges.iter().find(|e| e.name == "n11:bottom").unwrap();
    let mid = {
        let (a, b) = (bottom.from_point(), bottom.to_point());
        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
    };
    assert!((mid[0].hypot(mid[1]) - (50.0 - w.depth)).abs() < 1e-9);
    assert!(mid[1].atan2(mid[0]).abs() < 1e-9);
}

#[test]
fn too_many_strikes_and_overlapping_notches_are_refused() {
    let over = CountWheel {
        counts: (1..=13).collect(),
        ..CountWheel::default()
    };
    assert!(notch_angles(&over).unwrap_err().contains("360"));
    let wide = CountWheel {
        width: 6.0,
        ..CountWheel::default()
    };
    assert!(outline(&params(wide)).unwrap_err().contains("重なり"));
}
