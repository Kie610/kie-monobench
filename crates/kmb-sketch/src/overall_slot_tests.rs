//! 全長で描いた長穴: 幅・全長・端を合わせた相手を後で変えても、全長と両端の先の位置が保たれる。

use super::*;
use crate::ConstraintKind as K;

/// 全長 100・幅 20 の寸法を付けた長穴。`tips` は両端の先に使う点(無ければその位置に作る)。
struct Slot {
    s: Sketch,
    line: EntityId,
    caps: [EntityId; 2],
    width: ConstraintId,
    overall: Option<ConstraintId>,
}

fn slot(mut s: Sketch, tips: [Spot; 2], overall: bool) -> Slot {
    let [_, _, left, right] = s.add_overall_slot(tips[0], tips[1], 10.0).expect("描ける");
    let line = s.entities.last().expect("全長の補助線").id();
    let width = s.add_constraint(K::Diameter {
        circle: left,
        value: "20 mm".into(),
    });
    let overall = overall.then(|| {
        s.add_constraint(K::Length {
            line,
            value: "100 mm".into(),
        })
    });
    Slot {
        s,
        line,
        caps: [left, right],
        width,
        overall,
    }
}

impl Slot {
    /// 寸法 `changes` を置き換えて、描いた形から解く。
    fn solve(&self, changes: &[(ConstraintId, f64)]) -> Solution {
        let mut values = dimension_values(&self.s, &|_| None).expect("寸法が読める");
        let mut drawn = self.s.clone();
        drawn.adopt_solution(&solve(&drawn, &values).expect("解ける"));
        values.extend(changes.iter().copied());
        solve(&drawn, &values).expect("解ける")
    }

    fn ends(&self, sol: &Solution) -> [[f64; 2]; 2] {
        match self.s.entity(self.line) {
            Some(Entity::Line { a, b, .. }) => [sol.points[a], sol.points[b]],
            other => panic!("{other:?}"),
        }
    }

    /// 全長(両端の中心の間 + 両端の半径。先の点とは別に、輪郭から測る)と幅。
    fn measured(&self, sol: &Solution) -> [f64; 2] {
        let round = |id| match self.s.entity(id) {
            Some(Entity::Arc { center, start, .. }) => {
                let (c, p) = (sol.points[center], sol.points[start]);
                (c, (p[0] - c[0]).hypot(p[1] - c[1]))
            }
            other => panic!("{other:?}"),
        };
        let [(c0, r0), (c1, r1)] = self.caps.map(round);
        [(c1[0] - c0[0]).hypot(c1[1] - c0[1]) + r0 + r1, r0 + r1]
    }
}

fn assert_near(a: [f64; 2], b: [f64; 2]) {
    let same = (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
    assert!(same, "{a:?} と {b:?}");
}

const LEFT: Spot = (None, [0.0, 0.0]);
const RIGHT: Spot = (None, [100.0, 0.0]);

#[test]
fn changing_the_width_keeps_the_overall_length() {
    let t = slot(Sketch::default(), [LEFT, RIGHT], true);
    for w in [30.0, 5.0, 80.0] {
        let sol = t.solve(&[(t.width, w)]);
        assert_near(t.measured(&sol), [100.0, w]);
        assert_eq!(sol.status, SolveStatus::UnderConstrained { dof: 3 }, "{w}");
    }
}

#[test]
fn changing_the_overall_length_keeps_the_width() {
    let t = slot(Sketch::default(), [LEFT, RIGHT], true);
    let overall = t.overall.expect("全長の寸法");
    for l in [140.0, 30.0] {
        let sol = t.solve(&[(overall, l)]);
        assert_near(t.measured(&sol), [l, 20.0]);
    }
}

#[test]
fn a_tip_stays_on_the_point_it_was_snapped_to() {
    let mut s = Sketch::default();
    let base = s.add_point(0.0, 0.0);
    s.add_constraint(K::Fix { point: base });
    let corner = s.add_point(100.0, 0.0);
    let edge = s.add_line(base, corner);
    s.add_constraint(K::Horizontal { line: edge });
    let far = s.add_constraint(K::Length {
        line: edge,
        value: "100 mm".into(),
    });
    let t = slot(
        s,
        [(Some(base), [0.0, 0.0]), (Some(corner), [100.0, 0.0])],
        false,
    );
    // 相手の角を動かしても、幅を変えても、先は角に付いたまま
    let sol = t.solve(&[(far, 130.0), (t.width, 30.0)]);
    assert_eq!(sol.status, SolveStatus::WellConstrained);
    let ends = t.ends(&sol);
    assert_near(ends[0], [0.0, 0.0]);
    assert_near(ends[1], [130.0, 0.0]);
    assert_near(t.measured(&sol), [130.0, 30.0]);
}

/// 数を打たずに描いた時の自由度は、位置 2・向き 1・長さ 1・幅 1 の 5 つ。余分な拘束は無い。
#[test]
fn a_new_slot_has_five_freedoms_and_nothing_redundant() {
    let mut s = Sketch::default();
    s.add_overall_slot(LEFT, (None, [60.0, 80.0]), 10.0)
        .expect("描ける");
    let sol = solve(&s, &Default::default()).expect("解ける");
    assert_eq!(sol.status, SolveStatus::UnderConstrained { dof: 5 });
}

/// 全長を幅より短く、幅を全長より大きくする変更は、輪郭が交差するので理由を出して断る。
#[test]
fn an_overall_length_shorter_than_the_width_is_refused() {
    let t = slot(Sketch::default(), [LEFT, RIGHT], true);
    let values = dimension_values(&t.s, &|_| None).expect("寸法が読める");
    let refused = |id: ConstraintId, v: f64| {
        let mut changed = values.clone();
        changed.insert(id, v);
        collapse_after(&t.s, &values, &t.s, &changed).map(|w| w.id)
    };
    let overall = t.overall.expect("全長の寸法");
    let why = Some("feature-sketch-refuse-short-slot".to_string());
    assert_eq!(refused(overall, 15.0), why);
    assert_eq!(refused(t.width, 120.0), why);
    assert_eq!(refused(overall, 25.0), None);
    assert_eq!(refused(t.width, 90.0), None);
}
