//! 確かめること: 円の上へ引く線分の終わりを、接する所に寄せて「接線+円周上」を予告する(Claude 110)。

use super::*;
use crate::view::{Editor, Pick, Tool};

/// 中心 (5, 5)・半径 3 の円と、円の外の始点 (5, 12) から見た右側の接点。
fn circle() -> (Sketch, Solution, EntityId, [f64; 2]) {
    let mut s = Sketch::default();
    let c = s.add_point(5.0, 5.0);
    let circle = s.add_circle(c, 3.0);
    let sol = kmb_sketch::solve(&s, &Default::default()).unwrap();
    let a = std::f64::consts::FRAC_PI_2 - (3.0f64 / 7.0).acos();
    (s, sol, circle, [5.0 + 3.0 * a.cos(), 5.0 + 3.0 * a.sin()])
}

fn drawing_from(start: [f64; 2]) -> Editor {
    Editor {
        tool: Tool::Line,
        pending: Some(Pick {
            point: None,
            pos: start,
        }),
        ..Editor::default()
    }
}

#[test]
fn a_line_onto_a_circle_near_the_tangent_point_snaps_to_it() {
    let (s, sol, circle, t) = circle();
    let mut editor = drawing_from([5.0, 12.0]);
    // 接点から円周に沿って少し離れた所(円周の上)
    let a = (t[1] - 5.0).atan2(t[0] - 5.0) + 0.05;
    let w = [5.0 + 3.02 * a.cos(), 5.0 + 3.02 * a.sin()];
    let (pos, snapped, rel) = steer(&mut editor, &s, &sol, Some(w), 0.5, true);
    let pos = pos.unwrap();
    assert!(
        (pos[0] - t[0]).hypot(pos[1] - t[1]) < 1e-9,
        "接点 {t:?} へ寄せる: {pos:?}"
    );
    let snapped = snapped.unwrap();
    assert_eq!(snapped.on, Some(circle), "円周上も付ける");
    assert_eq!(snapped.label, Some(TANGENT_ON_CURVE));
    assert_eq!(rel, Some(LineRel::Tangent(circle)));
}

#[test]
fn a_line_onto_a_circle_away_from_the_tangent_point_stays_on_the_circle() {
    let (s, sol, circle, _) = circle();
    let mut editor = drawing_from([5.0, 12.0]);
    // 円のてっぺん(始点の真下。接点からは遠い)
    let (pos, snapped, rel) = steer(&mut editor, &s, &sol, Some([5.3, 7.98]), 0.5, true);
    let snapped = snapped.unwrap();
    assert_eq!(snapped.on, Some(circle));
    assert_eq!(snapped.label, Some("円周上"));
    assert_eq!(rel, None, "接点から遠ければ接線にしない");
    let pos = pos.unwrap();
    assert!(((pos[0] - 5.0).hypot(pos[1] - 5.0) - 3.0).abs() < 1e-9);
}

#[test]
fn ctrl_or_no_start_point_gives_no_tangent() {
    let (s, sol, _, t) = circle();
    let mut editor = drawing_from([5.0, 12.0]);
    let (pos, _, rel) = steer(&mut editor, &s, &sol, Some(t), 0.5, false);
    assert_eq!((pos, rel), (Some(t), None), "Ctrl の間は寄せない");
    let mut editor = Editor {
        tool: Tool::Line,
        ..Editor::default()
    };
    let (_, _, rel) = steer(&mut editor, &s, &sol, Some(t), 0.5, true);
    assert_eq!(rel, None, "始点を決める前は接線にしない");
}
