//! 分かれた面の切れ端の辺を、辺の両端で会う面で見分ける。
//!
//! 切れ端の名前の番号(`f2:side:e1#1`)は位置の順なので、切れ端の数が変わると同じ番号が別の切れ端を
//! 指し、名前の組だけでは別の辺を取ってしまう。辺を選んだ時に両端で会う面(溝の壁など)を行に覚え
//! ([`remember`])、計算の時に覚えた面と合う辺を探す([`find`])。覚えていない辺は名前の組だけで探す。

use kmb_cad::pieces::{self, whole};
use kmb_core::kernel::P3;
use kmb_core::{EdgeInfo, FeatureId, Kernel, Ref, ShapeHandle};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::renamed::meets;
use crate::{EdgeRow, Seen};

/// 選んだ辺 1 本の、両端で会う面。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeEnds {
    /// 選んだ時の両側の面の名前(行の `edges` の辺と同じ組)
    pub faces: [String; 2],
    /// 端ごとの、両側の面のほかにその点に集まる面の、分かれる前の名前(順に意味は無い)
    pub at: [Vec<String>; 2],
}

impl EdgeEnds {
    /// 両側の面が `faces` の辺の物か。
    pub(crate) fn is_of(&self, [a, b]: [&str; 2]) -> bool {
        let [p, q] = &self.faces;
        (p == a && q == b) || (p == b && q == a)
    }
}

/// 行が覚えた端の面の項目名。
const ENDS: &str = "ends";

/// 覚えた端の面で探した結果。
pub(crate) enum Found<'a> {
    /// 両端の面が合う辺が 1 本だけある
    Same(&'a EdgeInfo),
    /// 片方の端の面だけが合う辺が 1 本だけある。もう片方の端は選んだ時から動いた
    OneEnd(&'a EdgeInfo),
    /// 合う辺が 2 本以上あって決まらない
    Many,
    /// 合う辺が無い
    None,
}

/// 名前の組のどちらかが、分かれた面の切れ端か。
pub(crate) fn on_a_piece(names: [&str; 2]) -> bool {
    names.iter().any(|n| whole(n) != *n)
}

/// 分かれる前の両側の面が `names` と同じ辺。
fn between<'a>(all: &'a [EdgeInfo], names: [&str; 2]) -> impl Iterator<Item = &'a EdgeInfo> {
    let [a, b] = names.map(|n| whole(n).to_string());
    all.iter().filter(move |e| {
        let [p, q] = [whole(&e.faces[0]), whole(&e.faces[1])];
        (p == a && q == b) || (p == b && q == a)
    })
}

/// 辺 `e` の端ごとの、両側の面のほかに集まる面の、分かれる前の名前。
fn ends_of(all: &[EdgeInfo], e: &EdgeInfo) -> [Vec<String>; 2] {
    let sides = [whole(&e.faces[0]), whole(&e.faces[1])];
    [e.a, e.b].map(|p: P3| {
        let mut names: Vec<String> = meets(all, p)
            .map(whole)
            .filter(|f| !sides.contains(f))
            .map(String::from)
            .collect();
        names.sort();
        names.dedup();
        names
    })
}

fn share(a: &[String], b: &[String]) -> bool {
    a.iter().any(|x| b.contains(x))
}

/// 両側の面が `names` の辺のうち、端の面が `at` と合う物。`planar` は分かれる前の名前の面が平らか。
///
/// 片方の端だけで決めるのは、両側の面と端の面が 3 つとも平らな時だけ。その時は 2 つの面の交わる線が
/// 端の面と 1 点でしか交わらず、その点で終わる辺は選んだ辺の続きだと言い切れる。曲がった面は線と
/// 2 点で交わるので、選んだ辺の反対側の辺も同じ面で終わりうる。
pub(crate) fn find<'a>(
    all: &'a [EdgeInfo],
    names: [&str; 2],
    at: &[Vec<String>; 2],
    planar: &dyn Fn(&str) -> bool,
) -> Found<'a> {
    let list: Vec<(&EdgeInfo, [Vec<String>; 2])> =
        between(all, names).map(|e| (e, ends_of(all, e))).collect();
    let both = |[a, b]: &[Vec<String>; 2]| {
        (share(a, &at[0]) && share(b, &at[1])) || (share(a, &at[1]) && share(b, &at[0]))
    };
    let mut same = list.iter().filter(|(_, ends)| both(ends));
    if let Some((e, _)) = same.next() {
        return match same.next() {
            None => Found::Same(e),
            Some(_) => Found::Many,
        };
    }
    if !names.iter().all(|n| planar(whole(n))) {
        return Found::None;
    }
    let known = |f: &String| at.iter().any(|a| a.contains(f)) && planar(f);
    let mut one = list
        .iter()
        .filter(|(_, ends)| ends.iter().flatten().any(known));
    match (one.next(), one.next()) {
        (None, _) => Found::None,
        (Some((e, _)), None) => Found::OneEnd(e),
        _ => Found::Many,
    }
}

/// 片方の端が動いた辺に付けた知らせ。
pub(crate) fn note([a, b]: [&str; 2]) -> String {
    format!(
        "面 {a} と {b} の間の辺は、選んだ時から片方の端が動いて長さが変わったので、今の辺の全体に付けています"
    )
}

/// 選んだ辺がどれか言い切れない時の誤りの文。
pub(crate) fn unsure([a, b]: [&str; 2], at: &[Vec<String>; 2]) -> String {
    let ends: Vec<String> = at.iter().map(|f| f.join("・")).collect();
    format!(
        "面 {a} と {b} の間の辺は、面の分かれ方が前の変更で変わり、選んだ時の辺(端の面は {})がどれか決まらないので止めました。別の辺に付けないためです。辺を選び直してください",
        ends.join(" と ")
    )
}

/// 機能のデータの行に、選んだ辺の端の面を書く。覚えるのは切れ端の辺だけで、既に覚えている辺は
/// 書き換えず、行から外した辺の物は消す。今の形で 1 本に決まらない辺は覚えない(名前の組だけで探す)。
/// まわりの辺をまとめて丸める面は、まわりの面を書く([`pieces::remember_in`])。
pub(crate) fn remember<R: EdgeRow + DeserializeOwned>(
    data: &mut serde_json::Value,
    kernel: &dyn Kernel,
    body: Seen<'_>,
) {
    let target = data.get("target").and_then(|v| v.as_u64()).map(FeatureId);
    let Some(rows) = data.get_mut("rows").and_then(|v| v.as_array_mut()) else {
        return;
    };
    let mut all: Option<Vec<EdgeInfo>> = None;
    for v in rows {
        pieces::remember_in(v, "edges", kernel, &|_| target.and_then(body));
        let Ok(row) = serde_json::from_value::<R>(v.clone()) else {
            continue;
        };
        let chosen: Vec<[String; 2]> = row
            .refs()
            .iter()
            .filter_map(|r| match r {
                Ref::Edge { faces, .. } => Some(faces.clone()),
                _ => None,
            })
            .collect();
        let mut ends = row.ends().to_vec();
        ends.retain(|e| chosen.iter().any(|[a, b]| e.is_of([a, b])));
        for [a, b] in &chosen {
            let names = [a.as_str(), b.as_str()];
            if !on_a_piece(names) || ends.iter().any(|e| e.is_of(names)) {
                continue;
            }
            let all = all.get_or_insert_with(|| {
                let shape = target.and_then(body);
                shape.map_or_else(Vec::new, |h| edges_of(kernel, h))
            });
            ends.extend(ends_now(all, names));
        }
        if ends == row.ends() {
            continue;
        }
        let (Some(o), Ok(new)) = (v.as_object_mut(), serde_json::to_value(&ends)) else {
            continue;
        };
        if ends.is_empty() {
            o.remove(ENDS);
        } else {
            o.insert(ENDS.into(), new);
        }
    }
}

/// 今の形で両側の面が `names` の辺の端の面。その端の面で 1 本に決まらなければ `None`。
fn ends_now(all: &[EdgeInfo], names: [&str; 2]) -> Option<EdgeEnds> {
    let faces = names.map(String::from);
    let mut named = all.iter().filter(|e| {
        let [p, q] = &e.faces;
        (*p == faces[0] && *q == faces[1]) || (*p == faces[1] && *q == faces[0])
    });
    let e = named.next()?;
    if named.next().is_some() {
        return None;
    }
    let at = ends_of(all, e);
    let settled = matches!(find(all, names, &at, &|_| false), Found::Same(_));
    settled.then_some(EdgeEnds { faces, at })
}

/// ボディの辺全部(まっすぐ・円・ほかの曲線)。求められない種類は無いものとする。
fn edges_of(kernel: &dyn Kernel, body: ShapeHandle) -> Vec<EdgeInfo> {
    [
        kernel.edges(body),
        kernel.arc_edges(body),
        kernel.curve_edges(body),
    ]
    .into_iter()
    .flat_map(|r| r.unwrap_or_default())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 直線 y = 0・z = 0 の上の、x が `a` から `b` の縁(両側の面は `上` と `壁#k`)と、その両端で会う
    /// 面 `ends` を作る縦の辺。
    fn piece(k: usize, [a, b]: [f64; 2], ends: [&str; 2]) -> Vec<EdgeInfo> {
        let edge = |faces: [&str; 2], a: P3, b: P3| EdgeInfo {
            faces: faces.map(String::from),
            a,
            b,
            convex: true,
            seam: Default::default(),
            arc: None,
            curve: vec![],
        };
        let wall = format!("壁#{k}");
        let mut out = vec![edge(["上", &wall], [a, 0.0, 0.0], [b, 0.0, 0.0])];
        for (x, end) in [(a, ends[0]), (b, ends[1])] {
            out.push(edge([&wall, end], [x, 0.0, 0.0], [x, 0.0, -9.0]));
        }
        out
    }

    fn at(ends: [&str; 2]) -> [Vec<String>; 2] {
        ends.map(|f| vec![f.to_string()])
    }

    /// 見つけた縁の左の端の x と、片方の端だけで決めたか。
    fn left(found: Found<'_>) -> Result<(f64, bool), &'static str> {
        match found {
            Found::Same(e) => Ok((e.a[0], false)),
            Found::OneEnd(e) => Ok((e.a[0], true)),
            Found::Many => Err("決まらない"),
            Found::None => Err("無い"),
        }
    }

    #[test]
    fn a_piece_is_found_by_its_ends_and_not_by_its_number() {
        let all = [
            piece(0, [0.0, 28.0], ["左", "溝2左"]),
            piece(1, [33.0, 40.0], ["溝2右", "右"]),
        ]
        .concat();
        let look = |ends, flat: bool| left(find(&all, ["上", "壁#1"], &at(ends), &|_| flat));
        assert_eq!(look(["溝1右", "溝2左"], true), Ok((0.0, true)));
        assert_eq!(look(["右", "溝2右"], true), Ok((33.0, false)));
        assert_eq!(look(["溝1右", "溝3左"], true), Err("無い"));
        // 選んだ縁がまん中で 2 本に分かれた時
        assert_eq!(look(["左", "右"], true), Err("決まらない"));
        // 曲がった面は線と 2 点で交わるので、片方の端だけでは決めない
        assert_eq!(look(["溝1右", "溝2左"], false), Err("無い"));
        assert_eq!(look(["左", "溝2左"], false), Ok((0.0, false)));
    }

    /// 同じ端の面の辺が 2 本ある形は、選んだ時から見分けられないので覚えない。
    #[test]
    fn ends_shared_by_two_pieces_are_not_remembered() {
        let all = [
            piece(0, [0.0, 10.0], ["穴", "筒"]),
            piece(1, [20.0, 30.0], ["筒", "穴"]),
            piece(2, [40.0, 50.0], ["穴", "右"]),
        ]
        .concat();
        assert_eq!(ends_now(&all, ["上", "壁#0"]), None);
        let right = ends_now(&all, ["壁#2", "上"]).unwrap();
        assert_eq!(right.at, at(["穴", "右"]));
    }
}
