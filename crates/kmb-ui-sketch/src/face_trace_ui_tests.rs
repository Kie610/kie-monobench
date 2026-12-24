//! 確かめること: 投影の道具で、3D の視点に見えているボディの側面(スケッチの平面に垂直な面)を押すと、
//! その面が 1 本の線として写る。平らな図でも、ほかに写す物が無ければ跡の近くを押して写せる。

use crate::Tool;
use crate::project_tests::later_sketch;
use crate::space_view_tests::right_drag;
use crate::tests::*;
use crate::view::{Aim, ProjectPick, project_items, without_doubled_traces};
use kmb_sketch::{Entity, ProjectionSource, RefShape};

#[test]
fn pressing_a_side_face_seen_in_the_3d_view_projects_its_trace_once() {
    let mut h = later_sketch(|_, _| {});
    editor(h.state_mut()).set_tool(Tool::Project);
    h.run();
    let c = h.ctx.content_rect().center();
    right_drag(&mut h, c, c + egui::vec2(90.0, -200.0));
    // 板は薄いので、側面が吸い付く距離より大きく見える所まで拡大する
    editor(h.state_mut()).view.space.as_mut().unwrap().zoom *= 1.5;
    h.run();
    let ed = editor(h.state_mut());
    let space = ed.view.last.as_ref().unwrap().space.expect("3D の視点");
    let body = &ed.bodies.as_ref().unwrap().1[0];
    let top = body.mesh.positions.iter().fold(0.0f32, |m, p| m.max(p[2]));
    // 見えている平らな側面の、跡の真ん中の真上。平面の上の縁の辺からは吸い付く距離より離れた所
    let (at, face) = body
        .traces
        .iter()
        .filter_map(|t| match t.item.as_ref().ok()?.shape {
            RefShape::Line(a, b) => Some((t, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])),
            _ => None,
        })
        .flat_map(|(t, mid)| (1..20).map(move |k| (t, mid, top * k as f32 / 20.0)))
        .filter_map(|(t, mid, up)| {
            let w = body.plane.to_world(mid).map(|v| v as f32);
            let px = |up: f32| space.cam.project([w[0], w[1], w[2] + up], space.rect).0;
            let s = space.sight(px(up));
            let (seen, _) = kmb_sketch::face_along(&body.mesh, s.origin, s.dir, s.from)?;
            let clear = space.rect.shrink(40.0).contains(px(up));
            (clear && seen == t.face && px(up).distance(px(0.0)) > 12.0)
                .then(|| (px(up), t.face.clone()))
        })
        .next()
        .expect("見えている側面");
    click_px(&mut h, at);
    h.run();
    let traces = |s: &kmb_sketch::Sketch| -> Vec<(String, bool)> {
        s.projections
            .iter()
            .filter_map(|p| match &p.source {
                ProjectionSource::FaceTrace { face, .. } => Some((
                    face.clone(),
                    matches!(s.entity(p.entity), Some(Entity::Line { .. })),
                )),
                _ => None,
            })
            .collect()
    };
    let s = current_sketch(h.state());
    assert_eq!(traces(&s), [(face, true)], "{:?}", s.projections);
    assert_eq!(count_of(&s, is_line), 1, "面の縁の辺は写さない");
    // 同じ線になる縁の辺を後から写しても、面の跡に重ねない(離れた辺は写す)
    let sol = solved(h.state());
    let line = s.entities.iter().find(|e| is_line(e)).unwrap();
    let Entity::Line { a, b, .. } = line else {
        unreachable!()
    };
    let (a, b) = (sol.points[a], sol.points[b]);
    let edge = |up: f64| kmb_sketch::RefItem {
        source: ProjectionSource::Edge {
            feature: kmb_core::FeatureId(1),
            faces: ["f1:a".into(), "f1:b".into()],
        },
        shape: RefShape::Line([b[0], b[1] + up], [a[0], a[1] + up]),
    };
    assert_eq!(
        without_doubled_traces(&s, &sol, vec![edge(0.0), edge(1.0)]),
        [edge(1.0)]
    );
    // もう一度押しても重ねない
    click_px(&mut h, at);
    h.run();
    assert_eq!(current_sketch(h.state()), s);
    let notice = editor(h.state_mut()).editor.notice.clone();
    assert_eq!(notice.as_deref(), Some("もう写してあります"));
}

#[test]
fn a_trace_near_the_cursor_is_offered_when_nothing_else_is_there() {
    let mut h = later_sketch(|_, _| {});
    editor(h.state_mut()).set_tool(Tool::Project);
    h.run();
    let bodies = &editor(h.state_mut()).bodies.as_ref().unwrap().1;
    let right = bodies[0]
        .mesh
        .positions
        .iter()
        .fold(f64::MIN, |m, p| m.max(f64::from(p[0])));
    let at = |x: f64| {
        let aim = Aim {
            w: [right + x, 1.0],
            tol: 0.5,
            sight: None,
        };
        project_items(ProjectPick::Parts, &[], bodies, false, None, aim).unwrap()
    };
    assert!(matches!(
        at(0.3)[..],
        [kmb_sketch::RefItem {
            source: ProjectionSource::FaceTrace { .. },
            shape: RefShape::Line(..)
        }]
    ));
    assert!(at(0.7).is_empty(), "離れた所では何も写さない");
}
