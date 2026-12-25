//! オフセットの道具(O): 線を 1 本クリックすると端でつながった
//! 全体を選び(「チェーン選択」を外すとその 1 本だけ)、カーソルの側へずらした見本と距離の欄を出す。値を打って Enter か、クリックで作る。
//! 片側・両側・対称と、角の作り方(辺を延ばす・角を丸める)は右クリックかパネルで切り替える。
//! 作った後は選ぶ道具へ戻る(選びが新しい線になる)。

use crate::infer::shape;
use crate::view::{Editor, Pick, Transform};
use egui::{Pos2, Stroke};
use kmb_sketch::{Entity, EntityId, Sketch, Solution};

/// ずらす向き。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Mode {
    /// カーソルの側へ
    #[default]
    One,
    /// 両側へ同じ距離
    Both,
    /// 両側へ距離の半分ずつ
    Symmetric,
}

impl Mode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Mode::One => "片側",
            Mode::Both => "両側",
            Mode::Symmetric => "対称",
        }
    }
}

/// 角の作り方(角を丸めるか)と名前。
pub(crate) const CORNERS: [(bool, &str); 2] = [
    (false, "角: 辺を延ばす"),
    (true, "角: 丸める(角の点から等距離)"),
];

/// 道具の状態。
#[derive(Clone, Default)]
pub(crate) struct State {
    /// ずらす連なり(選んだ線と、端でつながった線の全部)
    pub chain: Vec<EntityId>,
    pub mode: Mode,
    /// ずらすと開く角を、元の角の点を中心にした円弧で丸める(偽なら辺を延ばして角を作る)
    pub round: bool,
    /// 押した線だけをずらす(偽なら端でつながった全体)
    pub single: bool,
    /// 押した線(か、道具を始めた時に選んでいた線)。「チェーン選択」を切り替えたら、ここから選び直す
    picked: Vec<EntityId>,
    /// 「チェーン選択」を切り替えたので、押した線から連なりを選び直す
    pub rechain: bool,
    /// 見本の作り置き(連なり、距離、外か、丸めるか)→ 足した線の形
    cache: Option<Cache>,
}

/// 見本の作り置き(連なり、距離を 1e-4 mm 単位にした数、外か、丸めるか、足した線の形)。
type Cache = (Vec<EntityId>, u64, bool, bool, Vec<Seg>);

impl State {
    /// ずらす連なりを捨てる(向きの選びは残す)。
    pub(crate) fn clear(&mut self) {
        self.chain.clear();
        self.picked.clear();
        self.cache = None;
    }
}

/// 見本に描く形。
#[derive(Clone, Debug)]
enum Seg {
    Line([f64; 2], [f64; 2]),
    Arc([f64; 2], [f64; 2], [f64; 2]),
    Circle([f64; 2], f64),
    /// 楕円・スプライン・円錐曲線の写し(折れ線)
    Poly(Vec<[f64; 2]>),
}

/// 側を決めるために作ってみる写しの、いちばん小さい距離(mm)。
const MIN_PROBE: f64 = 1e-3;

/// 曲線の見本の折れ線と曲線の隔たり(mm)。画面に描く曲線と同じ細かさ。
const CURVE_TOL: f64 = kmb_sketch::ARC_TOLERANCE * 10.0;

/// 理由の決まっていない、作れない時の文。
const NO_SHAPE: &str = "作れる形になりません";

/// 選んだ線から、ずらす連なり(端でつながった線分・円弧の全体と、円)。`single` なら選んだ線だけ。
pub(crate) fn chain_of(
    sketch: &Sketch,
    sol: &Solution,
    ids: &[EntityId],
    single: bool,
) -> Vec<EntityId> {
    let mut whole: Vec<EntityId> = Vec::new();
    for id in ids {
        if matches!(sketch.entity(*id), Some(Entity::Point { .. }) | None) {
            continue;
        }
        let mut c = if single {
            Vec::new()
        } else {
            sketch.chain_of(sol, *id)
        };
        if c.is_empty() {
            c.push(*id);
        }
        for e in c {
            if !whole.contains(&e) {
                whole.push(e);
            }
        }
    }
    whole
}

/// カーソルから連なりまでの最も近い距離と、その点。
pub(crate) fn nearest(
    sketch: &Sketch,
    sol: &Solution,
    chain: &[EntityId],
    w: [f64; 2],
) -> Option<(f64, [f64; 2])> {
    chain
        .iter()
        .filter_map(|id| match shape(sketch, sol, *id) {
            Some(s) => {
                let p = s.nearest(w);
                Some(((p[0] - w[0]).hypot(p[1] - w[1]), p))
            }
            None => {
                let (p, _, d) = sketch.curve_closest(sol, *id, w)?;
                Some((d, p))
            }
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// 距離の式(数なら mm を付ける)と、形を作る距離(mm)。
fn distance(editor: &Editor, live: f64) -> (String, f64) {
    match editor.hud.dim("距離") {
        Some(v) => {
            let d = crate::view::typed_length(&v).unwrap_or(live);
            (v, d)
        }
        None => {
            let d = (live * 100.0).round() / 100.0;
            (format!("{d} mm"), d)
        }
    }
}

/// 半分の式(対称の時)。
fn half(value: &str) -> String {
    match crate::view::typed_length(value) {
        Some(v) => format!("{} mm", v / 2.0),
        None => format!("({value}) / 2"),
    }
}

/// 何も作れなかった時の知らせ。
fn refused(because: &str) -> String {
    format!("オフセットできませんでした({because})")
}

/// 線 `ids` を、`sides`(外へずらすか)の側ごとに距離だけずらした写しを足す。足した線と、画面に出す
/// 知らせ(作れなかった理由・一部だけ作れたこと・元に付いて来ない線ができたこと)を返す。
pub(crate) fn offset_sides(
    s: &mut Sketch,
    ids: &[EntityId],
    d: f64,
    value: &str,
    sides: &[bool],
    round: bool,
) -> (Vec<EntityId>, Option<String>) {
    let mut new = Vec::new();
    let mut reason = None;
    let mut branched = false;
    // 何も作れなかった側
    let mut missing = Vec::new();
    for &outward in sides {
        let (made, why) = s.offset_corners_why(ids, d, value, outward, round);
        if why == Some(kmb_sketch::OFFSET_BRANCHES) {
            branched = true;
        } else {
            reason = reason.or(why);
        }
        if made.is_empty() {
            missing.push(outward);
        }
        new.extend(made);
    }
    let because = reason.unwrap_or(NO_SHAPE);
    if new.is_empty() {
        return (new, Some(refused(because)));
    }
    let mut notices = Vec::new();
    match missing[..] {
        [outward] => {
            let (gone, left) = if outward {
                ("外側", "内側")
            } else {
                ("内側", "外側")
            };
            notices.push(format!(
                "{gone}は作れませんでした({because})。{left}だけ作りました"
            ));
        }
        _ if reason.is_some() => notices.push(format!("一部を作れませんでした({because})")),
        _ => {}
    }
    // 分かれ目があって全部を 1 つの連なりにできなかったことも、黙らずに知らせる
    if branched {
        notices.push(kmb_sketch::OFFSET_BRANCHES.into());
    }
    let notice = (!notices.is_empty()).then(|| notices.join("。"));
    (new, notice)
}

/// ずらした写しを足したスケッチと、足した線(作れなければ空)と、作れなかった理由。
fn made(
    sketch: &Sketch,
    sol: &Solution,
    chain: &[EntityId],
    d: f64,
    value: &str,
    outward: bool,
    round: bool,
) -> (Sketch, Vec<EntityId>, Option<&'static str>) {
    let mut s = sketch.clone();
    s.adopt_solution(sol);
    let (new, why) = s.offset_corners_why(chain, d, value, outward, round);
    (s, new, why)
}

/// 足した線の形(保存されている位置。見本に描く)。曲線は隔たり `tol` 以下の折れ線にする。
fn segs(s: &Sketch, new: &[EntityId], tol: f64) -> Vec<Seg> {
    let pos = |id: &EntityId| match s.entity(*id) {
        Some(Entity::Point { x, y, .. }) => Some([*x, *y]),
        _ => None,
    };
    new.iter()
        .filter_map(|id| match s.entity(*id)? {
            Entity::Line { a, b, .. } => Some(Seg::Line(pos(a)?, pos(b)?)),
            Entity::Arc {
                center, start, end, ..
            } => Some(Seg::Arc(pos(center)?, pos(start)?, pos(end)?)),
            Entity::Circle { center, radius, .. } => Some(Seg::Circle(pos(center)?, *radius)),
            Entity::Ellipse { .. } | Entity::Spline { .. } | Entity::Conic { .. } => {
                s.stored_polyline(*id, tol).map(Seg::Poly)
            }
            Entity::Point { .. } => None,
        })
        .collect()
}

fn seg_distance(s: &Seg, w: [f64; 2]) -> f64 {
    let gap = |p: [f64; 2]| (p[0] - w[0]).hypot(p[1] - w[1]);
    match *s {
        Seg::Line(a, b) => gap(crate::infer::Shape::Seg(a, b).nearest(w)),
        Seg::Arc(c, st, e) => {
            let a0 = (st[1] - c[1])
                .atan2(st[0] - c[0])
                .rem_euclid(std::f64::consts::TAU);
            let a1 = (e[1] - c[1])
                .atan2(e[0] - c[0])
                .rem_euclid(std::f64::consts::TAU);
            let span = (a1 - a0).rem_euclid(std::f64::consts::TAU);
            let r = (st[0] - c[0]).hypot(st[1] - c[1]);
            gap(crate::infer::Shape::Arc(c, r, a0, span).nearest(w))
        }
        Seg::Circle(c, r) => {
            gap(crate::infer::Shape::Arc(c, r, 0.0, std::f64::consts::TAU).nearest(w))
        }
        Seg::Poly(ref pts) => pts
            .windows(2)
            .map(|p| gap(crate::infer::Shape::Seg(p[0], p[1]).nearest(w)))
            .fold(f64::INFINITY, f64::min),
    }
}

/// カーソルの側(外へずらした方が近ければ真)と、その側へ距離 `d` ずらした形。どちらの側にも
/// 作れず、側を決められなければ、作れない理由。
///
/// 側はカーソルまでの距離 `live` でずらした両方の写しを比べて決める(カーソルの側の写しは
/// カーソルを通る)。打った距離で比べると、内へずらしすぎて裏返った写しが近く見えることがある。
/// 片側しか作れなければ、その写しが元よりカーソルに近いかで決める(作れた側をカーソルの側と
/// 見なさない)。どちらも作れなければ、距離を縮めて比べ直す。
fn outward_near(
    st: &mut State,
    sketch: &Sketch,
    sol: &Solution,
    d: f64,
    live: f64,
    w: [f64; 2],
) -> Result<(bool, Vec<Seg>), &'static str> {
    let round = st.round;
    let copy = |out: bool, at: f64, tol: f64| -> Result<Vec<Seg>, &'static str> {
        let value = format!("{at} mm");
        let (s, new, why) = made(sketch, sol, &st.chain, at, &value, out, round);
        let shapes = segs(&s, &new, tol);
        if shapes.is_empty() {
            return Err(why.unwrap_or(NO_SHAPE));
        }
        Ok(shapes)
    };
    let mut probe = live.max(MIN_PROBE);
    let out = loop {
        // カーソルが元の線の上なら、どちらの側も同じ近さになる。折れ線の粗さで側が振れないよう、
        // この差までは外側とする
        let tie = probe / 10.0;
        let near = |out: bool| -> Result<f64, &'static str> {
            Ok(copy(out, probe, CURVE_TOL.min(tie / 4.0))?
                .iter()
                .map(|s| seg_distance(s, w))
                .fold(f64::INFINITY, f64::min))
        };
        match (near(true), near(false)) {
            (Ok(o), Ok(i)) => break o <= i + tie,
            (Ok(o), Err(_)) => break o <= live.max(probe) + tie,
            (Err(_), Ok(i)) => break i > live.max(probe) + tie,
            (Err(why), Err(_)) if probe <= MIN_PROBE => return Err(why),
            (Err(_), Err(_)) => probe = (probe / 2.0).max(MIN_PROBE),
        }
    };
    let key = (d * 1e4).round() as u64;
    let shapes = match &st.cache {
        Some((c, k, o, r, sh)) if *c == st.chain && *k == key && *o == out && *r == round => {
            sh.clone()
        }
        _ => copy(out, d, CURVE_TOL).unwrap_or_default(),
    };
    st.cache = Some((st.chain.clone(), key, out, round, shapes.clone()));
    Ok((out, shapes))
}

/// 道具の操作。作ったスケッチを返す(作った後は道具を終え、選びを新しい線にする)。
pub(crate) fn interact(
    editor: &mut Editor,
    sketch: &Sketch,
    sol: &Solution,
    cursor: Option<[f64; 2]>,
    clicked: bool,
    enter: bool,
    tol: f64,
) -> Option<Sketch> {
    // 「チェーン選択」を切り替えたら、押した線から選び直す
    if std::mem::take(&mut editor.offset.rechain) && !editor.offset.picked.is_empty() {
        let picked = editor.offset.picked.clone();
        editor.offset.chain = chain_of(sketch, sol, &picked, editor.offset.single);
        editor.offset.cache = None;
        editor.selection = editor.offset.chain.iter().copied().collect();
    }
    // 道具を始めた時に選んでいた線があれば、それをずらす
    if editor.offset.chain.is_empty() && !editor.selection.is_empty() {
        let sel: Vec<EntityId> = editor.selection.iter().copied().collect();
        editor.offset.picked = sel.clone();
        editor.offset.chain = chain_of(sketch, sol, &sel, editor.offset.single);
        if let (false, Some(w)) = (editor.offset.chain.is_empty(), cursor) {
            editor.pending = Some(Pick {
                point: None,
                pos: w,
            });
        }
    }
    if editor.offset.chain.is_empty() {
        let w = cursor.filter(|_| clicked)?;
        let h = sketch
            .hits(sol, w[0], w[1], tol)
            .into_iter()
            .find(|h| !matches!(sketch.entity(h.entity), Some(Entity::Point { .. }) | None))?;
        editor.offset.picked = vec![h.entity];
        editor.offset.chain = chain_of(sketch, sol, &[h.entity], editor.offset.single);
        editor.selection = editor.offset.chain.iter().copied().collect();
        editor.pending = Some(Pick {
            point: None,
            pos: w,
        });
        return None;
    }
    if editor.pending.is_none()
        && let Some(w) = cursor
    {
        editor.pending = Some(Pick {
            point: None,
            pos: w,
        });
    }
    if !(clicked || enter) {
        return None;
    }
    let w = cursor.or(editor.pending.map(|p| p.pos))?;
    let live = nearest(sketch, sol, &editor.offset.chain, w).map_or(2.0, |(d, _)| d);
    let (value, d) = distance(editor, live);
    if d <= 1e-6 {
        editor.notice = Some("距離が 0 なのでオフセットできません".into());
        return None;
    }
    let chain = editor.offset.chain.clone();
    let (mode, round) = (editor.offset.mode, editor.offset.round);
    let mut s = sketch.clone();
    s.adopt_solution(sol);
    let (new, notice) = match mode {
        Mode::One => {
            let mut st = editor.offset.clone();
            match outward_near(&mut st, sketch, sol, d, live, w) {
                Ok((out, _)) => offset_sides(&mut s, &chain, d, &value, &[out], round),
                Err(why) => (vec![], Some(refused(why))),
            }
        }
        Mode::Both => offset_sides(&mut s, &chain, d, &value, &[true, false], round),
        Mode::Symmetric => {
            let sides = &[true, false];
            offset_sides(&mut s, &chain, d / 2.0, &half(&value), sides, round)
        }
    };
    if notice.is_some() {
        editor.notice = notice;
    }
    if new.is_empty() {
        return None;
    }
    editor.selection = new.into_iter().collect();
    editor.offset = State {
        mode,
        round,
        ..State::default()
    };
    Some(s)
}

/// 見本(ずらした形)と、案内に使う距離の札の位置。
pub(crate) fn preview(
    painter: &egui::Painter,
    t: &Transform,
    editor: &mut Editor,
    sketch: &Sketch,
    sol: &Solution,
    w: [f64; 2],
    stroke: Stroke,
) -> Option<(Pos2, f64)> {
    if editor.offset.chain.is_empty() {
        return None;
    }
    let (live, at) = nearest(sketch, sol, &editor.offset.chain, w)?;
    let (_, d) = distance(editor, live);
    if d <= 1e-6 {
        return Some((t.to_screen(w), live));
    }
    let mode = editor.offset.mode;
    let draw = |shapes: &[Seg]| {
        for s in shapes {
            match *s {
                Seg::Poly(ref pts) => {
                    let pts = pts.iter().map(|p| t.to_screen(*p)).collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
                Seg::Line(a, b) => {
                    painter.line_segment([t.to_screen(a), t.to_screen(b)], stroke);
                }
                Seg::Arc(c, st, e) => {
                    let pts: Vec<Pos2> = crate::view::arc_points(c, st, e)
                        .into_iter()
                        .map(|p| t.to_screen(p))
                        .collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
                Seg::Circle(c, r) => {
                    t.circle(painter, c, r, stroke);
                }
            }
        }
    };
    match mode {
        Mode::One => {
            let mut st = editor.offset.clone();
            if let Ok((_, shapes)) = outward_near(&mut st, sketch, sol, d, live, w) {
                draw(&shapes);
            }
            editor.offset.cache = st.cache;
        }
        Mode::Both | Mode::Symmetric => {
            let dd = if mode == Mode::Both { d } else { d / 2.0 };
            for out in [true, false] {
                let (s, new, _) = made(
                    sketch,
                    sol,
                    &editor.offset.chain,
                    dd,
                    "1 mm",
                    out,
                    editor.offset.round,
                );
                draw(&segs(&s, &new, CURVE_TOL));
            }
        }
    }
    // 矢印: 連なりの近い点からカーソルの向きへ
    let (a, b) = (t.to_screen(at), t.to_screen(w));
    painter.arrow(a, b - a, Stroke::new(1.2, stroke.color));
    Some((Pos2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), live))
}

#[cfg(test)]
#[path = "offset_side_tests.rs"]
mod side_tests;
