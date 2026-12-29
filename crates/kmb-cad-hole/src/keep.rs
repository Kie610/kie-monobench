//! 同じ部品を置いた場所の 1 つを元の部品から離す時に、その場所に付けたねじをほかの場所に残す。
//!
//! ねじの見せ方の印は、どの場所に付けても同じ部品の全部の場所に出る([`marks_by_body`])。離した場所の
//! ねじはその場所だけの物になるので、残る場所の 1 つ(元のボディ)に同じねじを付け直し、そこから広げる。

use crate::thread::{THREAD, Thread, mark_of};
use kmb_cad::cylinder::cylinder_of;
use kmb_cad::parse;
use kmb_core::kernel::{self as k};
use kmb_core::{
    BodyId, Context, Edit, FeatureEntry, FeatureId, Kernel, Payload, ShapeHandle, Value, body_root,
};
use kmb_interchange::{ShownBody, THREAD_MARKS_OUTPUT, ThreadMark, ThreadMarks, marks_by_body};

/// ねじの見せ方の印を出した機能 1 つ。
pub struct MadeMarks {
    pub feature: FeatureId,
    /// その機能のボディの最初の機能
    pub root: FeatureId,
    /// その機能が出した形
    pub body: Option<ShapeHandle>,
    pub marks: ThreadMarks,
}

/// 文書の、ねじの見せ方の印を出した機能(タイムラインの順)。
pub fn made_marks(cx: &Context<'_>) -> Vec<MadeMarks> {
    cx.data
        .features
        .iter()
        .filter_map(|f| {
            Some(MadeMarks {
                feature: f.id,
                root: body_root(cx.data, cx.registry, f.id),
                body: match cx.output(f.id, "body") {
                    Some(Value::Shape(h)) => Some(*h),
                    _ => None,
                },
                marks: ThreadMarks::from_value(cx.output(f.id, THREAD_MARKS_OUTPUT)?)?,
            })
        })
        .collect()
}

/// ボディ `leaving`(最初の機能)を同じ部品のほかの場所から離す時に、そこに付けたねじからほかの場所へ
/// 広がっている陰影が消えないよう、残る場所に同じねじを足す変更。元のボディが見えていれば元に、
/// 結合などで見えなくなっていれば残る場所の 1 つに付ける。広がっている所が無ければ何も足さない。
pub fn keep_threads_elsewhere(
    cx: &Context<'_>,
    leaving: &[FeatureId],
) -> Result<Vec<Edit>, String> {
    let made = made_marks(cx);
    let shown: Vec<ShownBody> = cx
        .visible_bodies()
        .into_iter()
        .map(|(last, h)| (last, h, body_root(cx.data, cx.registry, last)))
        .collect();
    let kernel = cx.kernel.as_ref();
    let mut edits = Vec::new();
    for m in made.iter().filter(|m| leaving.contains(&m.root)) {
        let seen = marks_by_body(cx, &shown, &[(m.root, m.body, &m.marks)]);
        let staying = || {
            shown
                .iter()
                .filter(|b| !leaving.contains(&b.2) && seen.contains_key(&b.0))
        };
        let of = cx
            .report
            .bodies
            .line(BodyId::new(m.root))
            .and_then(|l| l.of);
        let Some(&(last, h, _)) = staying()
            .find(|b| of.is_some_and(|of| of.root == b.2))
            .or_else(|| staying().next())
        else {
            continue;
        };
        for mark in &seen[&last] {
            let Some(entry) = thread_of(cx, &made, m, mark) else {
                continue;
            };
            let mut thread: Thread = parse(&entry.data).map_err(|e| e.to_string())?;
            // 印の所に円筒の面が無ければ、陰影は出ていない
            let Some(face) = face_under(kernel, h, &thread.face, mark) else {
                continue;
            };
            (thread.target, thread.face) = (last, face);
            edits.push(Edit::Insert {
                type_id: entry.type_id.clone(),
                name: entry.name.clone(),
                data: serde_json::to_value(thread).map_err(|e| e.to_string())?,
            });
        }
    }
    Ok(edits)
}

/// 機能 `m` の印 `mark` の元になった、ねじの機能。`m` がねじを写した物(パターン・ミラー)なら、同じ
/// 径・ピッチ・長さの印を出したねじ。
fn thread_of<'a>(
    cx: &Context<'a>,
    made: &[MadeMarks],
    m: &MadeMarks,
    mark: &ThreadMark,
) -> Option<&'a FeatureEntry> {
    let thread = |id| cx.data.feature(id).filter(|e| e.type_id == THREAD);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let same = |o: &ThreadMark| {
        o.internal == mark.internal
            && near(o.radius, mark.radius)
            && near(o.pitch, mark.pitch)
            && near(o.length, mark.length)
    };
    // 付けた後に大きさを変えた面には、同じ呼びのねじは付け直せない
    let own = thread(m.feature).filter(|_| m.marks.marks.iter().any(same));
    own.or_else(|| {
        made.iter()
            .filter(|o| o.marks.marks.iter().any(same))
            .find_map(|o| thread(o.feature))
    })
}

/// ボディ `body` の、印 `mark` のある円筒の面の名前。名前 `name` の面がそうなら、それを選ぶ。
fn face_under(
    kernel: &dyn Kernel,
    body: ShapeHandle,
    name: &str,
    mark: &ThreadMark,
) -> Option<String> {
    let middle = k::add(mark.start, k::scale(mark.axis, mark.length / 2.0));
    let fits = |face: &str| {
        let Ok(c) = cylinder_of(kernel, body, face) else {
            return false;
        };
        let Some(full) = mark_of(kernel, body, face, &c, mark.pitch, None) else {
            return false;
        };
        let to = k::sub(middle, full.start);
        let along = k::dot(to, full.axis);
        let off = k::sub(to, k::scale(full.axis, along));
        full.internal == mark.internal
            && (full.radius - mark.radius).abs() < 1e-6
            && k::dot(full.axis, mark.axis).abs() > 1.0 - 1e-9
            && k::dot(off, off).sqrt() < 1e-6
            && (0.0..=full.length).contains(&along)
    };
    if fits(name) {
        return Some(name.to_string());
    }
    let edges = kernel.arc_edges(body).ok()?;
    edges
        .into_iter()
        .filter(|e| e.arc.is_some())
        .map(|e| e.faces[1].clone())
        .find(|f| fits(f))
}
