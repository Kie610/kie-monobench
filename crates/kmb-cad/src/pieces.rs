//! 分かれた面の切れ端を、まわりの面で見分ける。
//!
//! 溝などが面を分けると、切れ端の名前に位置の順の番号が付く(`f2:end#1`)。切れ端の数が変わると同じ
//! 番号が別の切れ端を指すので、名前だけで探すと、選んだ面とは別の面を取ってしまう。面を選んだ時に
//! まわりの面の名前を参照と一緒に覚え([`remember`])、計算の時に合う切れ端を探す([`faces_now`])。
//! 覚えていない面は名前だけで探す(前の版の文書は、開いただけでは変わらない)。

use kmb_core::{EdgeInfo, EvalError, FeatureId, Kernel, Ref, Seen, ShapeHandle};
use serde::{Deserialize, Serialize};

/// 機能のデータで、選んだ面 `faces` のまわりの面([`FaceAround`])を覚える項目名。
const AROUND: &str = "around";

/// 分かれる前の面の名前。切れ端の名前(`元#k`・`元~機能#k`)でなければ、そのまま返す。
pub fn whole(name: &str) -> &str {
    name.match_indices(['#', kmb_core::SPLIT_BY])
        .map(|(at, _)| &name[..at])
        .find(|head| kmb_core::rejoined_face(name, [*head]).is_some())
        .unwrap_or(name)
}

/// 面を作った機能の印(名前の先頭の `f3`)。
fn maker(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

/// 選んだ切れ端 1 枚の、選んだ時のまわりの面(どれも分かれる前の名前)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceAround {
    /// 選んだ時の名前
    pub face: String,
    /// 辺を挟んで隣り合う面
    pub near: Vec<String>,
    /// `near` のうち、同じ面の別の切れ端も隣り合う物の組。この中の面だけが残っても、選んだ切れ端
    /// だとは言い切れない
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<Vec<String>>,
}

impl FaceAround {
    /// 切れ端のまわりの面 `near` のうち覚えた物が、選んだ切れ端だけに当てはまるか。全部そろうなら
    /// `Some(true)`、一部だけなら `Some(false)`、ほかの切れ端にも当てはまるなら `None`。
    fn fits(&self, near: &[String]) -> Option<bool> {
        let kept = common(&self.near, near);
        let only_here = !self.shared.iter().any(|s| within(&kept, s));
        only_here.then_some(kept.len() == self.near.len())
    }
}

fn common(a: &[String], b: &[String]) -> Vec<String> {
    a.iter().filter(|x| b.contains(x)).cloned().collect()
}

fn within(a: &[String], b: &[String]) -> bool {
    a.iter().all(|x| b.contains(x))
}

/// 面 `name` と、分かれる前が同じ面の全部(自分も)と、それぞれのまわりの面。
fn pieces<'a>(all: &'a [EdgeInfo], name: &str) -> Vec<(&'a str, Vec<String>)> {
    let base = whole(name);
    let mut out: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        Default::default();
    for e in all {
        let [a, b] = &e.faces;
        for (me, other) in [(a, b), (b, a)] {
            if whole(me) == base {
                out.entry(me).or_default().insert(whole(other));
            }
        }
    }
    out.into_iter()
        .map(|(n, near)| (n, near.into_iter().map(String::from).collect()))
        .collect()
}

/// 今の形で切れ端 `face` を覚える物。切れ端でない面・無い面と、まわりの面がどれも別の切れ端にも
/// 隣り合っていて見分けられない切れ端は `None`(名前だけで探す)。
fn around(all: &[EdgeInfo], face: &str) -> Option<FaceAround> {
    if whole(face) == face {
        return None;
    }
    let mut list = pieces(all, face);
    let (_, near) = list.remove(list.iter().position(|(n, _)| *n == face)?);
    let mut shared: Vec<Vec<String>> = list.iter().map(|(_, other)| common(&near, other)).collect();
    // ほかの組に含まれる組は、無くても答えが変わらない
    shared.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut wide: Vec<Vec<String>> = Vec::new();
    for s in shared {
        if !wide.iter().any(|w| within(&s, w)) {
            wide.push(s);
        }
    }
    let out = FaceAround {
        face: face.into(),
        near,
        shared: wide,
    };
    (out.fits(&out.near) == Some(true)).then_some(out)
}

/// 覚えたまわりの面で探した切れ端。
#[derive(Debug, PartialEq)]
enum Found<'a> {
    /// まわりの面が全部残っている
    Same(&'a str),
    /// まわりの面の一部が替わった(隣の切れ端とつながって広がった・途中で切られた)
    Changed(&'a str),
    /// どれか決まらない・無い
    Unsure,
}

fn find<'a>(all: &'a [EdgeInfo], chosen: &FaceAround) -> Found<'a> {
    let list = pieces(all, &chosen.face);
    let fits = |want: bool| {
        let mut hit = list
            .iter()
            .filter(move |(_, near)| chosen.fits(near) == Some(want))
            .map(|(n, _)| *n);
        (hit.next(), hit.next())
    };
    match fits(true) {
        (Some(one), None) => return Found::Same(one),
        (Some(_), Some(_)) => return Found::Unsure,
        (None, _) => {}
    }
    match fits(false) {
        (Some(one), None) => return Found::Changed(one),
        (Some(_), Some(_)) => return Found::Unsure,
        (None, _) => {}
    }
    // 1 枚に戻った面は、どの切れ端の続きでもある。分けた機能の面がまだ接していれば、選んだ切れ端の
    // 側が削り取られて別の切れ端だけが残ったのかもしれないので、戻ったとは言い切れない
    let base = whole(&chosen.face);
    let cut_by = |f: &String| maker(f) != maker(base);
    match &list[..] {
        [(name, near)] if *name == base => {
            let cutters: Vec<&str> = chosen
                .near
                .iter()
                .filter(|f| cut_by(f))
                .map(|f| maker(f))
                .collect();
            if near.iter().any(|f| cutters.contains(&maker(f))) {
                Found::Unsure
            } else {
                Found::Changed(name)
            }
        }
        _ => Found::Unsure,
    }
}

/// ボディの辺全部(まっすぐ・円・ほかの曲線)。求められない種類は無いものとする。
pub fn edges_of(kernel: &dyn Kernel, body: ShapeHandle) -> Vec<EdgeInfo> {
    [
        kernel.edges(body),
        kernel.arc_edges(body),
        kernel.curve_edges(body),
    ]
    .into_iter()
    .flat_map(|r| r.unwrap_or_default())
    .collect()
}

/// 選んだ面 `names` の、ボディ `body` での今の名前(同じ面になった物は 1 つにまとめる)。`marks` に
/// 覚えた切れ端はまわりの面で探し、どれか決まらなければ理由を返す。まわりの面が替わった面に付けた時は
/// 知らせを `notes` に足す。覚えていない面はそのまま返す。
pub fn faces_now(
    kernel: &dyn Kernel,
    body: ShapeHandle,
    names: &[String],
    marks: &[FaceAround],
    notes: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    if !names.iter().any(|n| marks.iter().any(|m| m.face == *n)) {
        return Ok(names.to_vec());
    }
    let all = edges_of(kernel, body);
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let now = match marks.iter().find(|m| m.face == *name) {
            None => name.as_str(),
            Some(m) => match find(&all, m) {
                Found::Same(n) => n,
                Found::Changed(n) => {
                    notes.push(format!(
                        "面 {name} は、選んだ時からまわりの面が替わって広さが変わったので、今の面の全体に付けています"
                    ));
                    n
                }
                Found::Unsure => {
                    return Err(format!(
                        "面 {name} は、面の分かれ方が前の変更で変わり、選んだ時の面(まわりの面は {})がどれか決まらないので止めました。別の面に付けないためです。面を選び直してください",
                        m.near.join("・")
                    ));
                }
            },
        };
        if !out.iter().any(|n| n == now) {
            out.push(now.into());
        }
    }
    Ok(out)
}

/// [`faces_now`] を、1 つのボディの面の参照の並びに。面でない参照や別のボディの面が混ざる並びは、
/// 選び方の誤りを機能が確かめるので、そのまま返す。`body` は機能のボディの形。
pub fn refs_now(
    kernel: &dyn Kernel,
    body: &dyn Fn(FeatureId) -> Result<ShapeHandle, EvalError>,
    refs: &[Ref],
    marks: &[FaceAround],
    notes: &mut Vec<String>,
) -> Result<Vec<Ref>, EvalError> {
    let chosen = chosen_faces(refs);
    let feature = match chosen.first() {
        Some((f, _)) if !marks.is_empty() => *f,
        _ => return Ok(refs.to_vec()),
    };
    if chosen.len() != refs.len() || chosen.iter().any(|(f, _)| *f != feature) {
        return Ok(refs.to_vec());
    }
    let names: Vec<String> = chosen.into_iter().map(|(_, n)| n).collect();
    let now =
        faces_now(kernel, body(feature)?, &names, marks, notes).map_err(EvalError::InvalidData)?;
    Ok(now
        .into_iter()
        .map(|face| Ref::Face { feature, face })
        .collect())
}

/// 参照の並びの面(機能と名前)。
fn chosen_faces(refs: &[Ref]) -> Vec<(FeatureId, String)> {
    refs.iter()
        .filter_map(|r| match r {
            Ref::Face { feature, face } => Some((*feature, face.clone())),
            _ => None,
        })
        .collect()
}

/// 機能のデータ(か行)の `key` に並ぶ面のまわりの面を、項目 `around` に書く。既に覚えている面は
/// 書き換えず、外した面の物は消す(空なら項目ごと消す)。
pub fn remember_in(data: &mut serde_json::Value, key: &str, kernel: &dyn Kernel, body: Seen<'_>) {
    let chosen = chosen_faces(&kmb_core::Field::info(key, "").refs(data));
    let was: Vec<FaceAround> = data
        .get(AROUND)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let mut now = was.clone();
    now.retain(|m| chosen.iter().any(|(_, n)| *n == m.face));
    for (feature, name) in &chosen {
        if whole(name) == name || now.iter().any(|m| m.face == *name) {
            continue;
        }
        if let Some(h) = body(*feature) {
            now.extend(around(&edges_of(kernel, h), name));
        }
    }
    if now == was {
        return;
    }
    let (Some(o), Ok(new)) = (data.as_object_mut(), serde_json::to_value(&now)) else {
        return;
    };
    if now.is_empty() {
        o.remove(AROUND);
    } else {
        o.insert(AROUND.into(), new);
    }
}

/// 項目 `faces` に面を並べる機能の [`kmb_core::Descriptor::remember`]。
pub fn remember(data: &mut serde_json::Value, kernel: &dyn Kernel, body: Seen<'_>) {
    remember_in(data, "faces", kernel, body);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 面の組 `pairs` の間に辺がある形。
    fn shape(pairs: &[(&str, &[&str])]) -> Vec<EdgeInfo> {
        pairs
            .iter()
            .flat_map(|(face, near)| near.iter().map(move |n| [face.to_string(), n.to_string()]))
            .map(|faces| EdgeInfo {
                faces,
                a: [0.0; 3],
                b: [1.0, 0.0, 0.0],
                convex: true,
                seam: Default::default(),
                arc: None,
                curve: vec![],
            })
            .collect()
    }

    /// 前後に長い板の上面を、溝 1(左の壁 `f4:a`・右の壁 `f4:b`)と溝 2(`f4:c`・`f4:d`)が分ける形。
    fn slots() -> Vec<EdgeInfo> {
        shape(&[
            ("f2:end#0", &["f2:left", "f2:front", "f2:back", "f4:a"]),
            ("f2:end#1", &["f4:b", "f2:front", "f2:back", "f4:c"]),
            ("f2:end#2", &["f4:d", "f2:front", "f2:back", "f2:right"]),
        ])
    }

    #[test]
    fn a_piece_is_found_by_its_neighbours_and_not_by_its_number() {
        let middle = around(&slots(), "f2:end#1").unwrap();
        assert_eq!(middle.shared, [["f2:back", "f2:front"]]);
        assert_eq!(find(&slots(), &middle), Found::Same("f2:end#1"));
        let no_first = shape(&[
            ("f2:end#0", &["f2:left", "f2:front", "f2:back", "f4:c"]),
            ("f2:end#1", &["f4:d", "f2:front", "f2:back", "f2:right"]),
        ]);
        assert_eq!(find(&no_first, &middle), Found::Changed("f2:end#0"));
        let right = around(&slots(), "f2:end#2").unwrap();
        assert_eq!(find(&no_first, &right), Found::Same("f2:end#1"));
        // 1 枚に戻った面
        let one = shape(&[("f2:end", &["f2:left", "f2:front", "f2:back", "f2:right"])]);
        assert_eq!(find(&one, &middle), Found::Changed("f2:end"));
        // まん中と右が削り取られ、左の切れ端だけが残った
        let left = shape(&[("f2:end", &["f2:left", "f2:front", "f2:back", "f4:a"])]);
        assert_eq!(find(&left, &middle), Found::Unsure);
    }

    /// 選んだ面が 2 枚に分かれた時と、選んだ面だけが無くなった時は、どれとも決めない。
    #[test]
    fn a_divided_or_removed_piece_is_not_replaced_by_another() {
        let merged = shape(&[
            ("f2:end#0", &["f2:left", "f2:front", "f2:back", "f4:c"]),
            ("f2:end#1", &["f4:d", "f2:front", "f2:back", "f2:right"]),
        ]);
        let wide = around(&merged, "f2:end#0").unwrap();
        assert_eq!(find(&slots(), &wide), Found::Unsure);
        let middle = around(&slots(), "f2:end#1").unwrap();
        let gone = shape(&[
            ("f2:end#0", &["f2:left", "f2:front", "f2:back", "f4:a"]),
            ("f2:end#1", &["f4:d", "f2:front", "f2:back", "f2:right"]),
        ]);
        assert_eq!(find(&gone, &middle), Found::Unsure);
    }

    /// 十字の溝の切れ端は、どの隣の面も別の切れ端と共有する。組で見分け、溝が 1 本になったら止める。
    #[test]
    fn pieces_of_a_cross_are_told_apart_by_the_set_of_neighbours() {
        let cross = shape(&[
            ("f2:side#0", &["f2:end", "f4:x0", "f4:y0"]),
            ("f2:side#1", &["f2:end", "f4:x0", "f4:y1"]),
            ("f2:side#2", &["f2:end", "f4:x1", "f4:y0"]),
            ("f2:side#3", &["f2:end", "f4:x1", "f4:y1"]),
        ]);
        let corner = around(&cross, "f2:side#1").unwrap();
        assert_eq!(find(&cross, &corner), Found::Same("f2:side#1"));
        let half = shape(&[
            ("f2:side#0", &["f2:end", "f4:x0"]),
            ("f2:side#1", &["f2:end", "f4:x1"]),
        ]);
        assert_eq!(find(&half, &corner), Found::Unsure);
    }

    /// まわりの面が別の切れ端と同じで見分けられない切れ端と、分かれていない面は覚えない。
    #[test]
    fn a_piece_with_a_twin_is_not_remembered() {
        let twins = shape(&[
            ("f2:end#0", &["f2:rim", "f4:w"]),
            ("f2:end#1", &["f2:rim", "f4:w"]),
        ]);
        assert_eq!(around(&twins, "f2:end#0"), None);
        assert_eq!(around(&slots(), "f2:left"), None);
    }
}
