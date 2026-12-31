//! 選んだ領域の名前から、スケッチの線を変えた後の同じ領域を選ぶ(押し出し・回転・スイープ・ロフト・
//! 巻き付け・面を張るが使う)。
//!
//! 領域の名前は囲む線の区間の名前を並べた物(`e5+e6.1+e7`)。区間の番号は線の交わりの順で付くので、
//! 選んだ領域を横切る線を足したり、囲む線を破断で分けたりすると、名前がそのままでは見つからなくなる。
//! その時は名前に出てくる線(分けた片は分ける前の線として数える)だけで囲まれた所を探す。足した線で
//! 分かれた領域は、選んだ線以外の線をまたいでつないで 1 つに戻し、その縁の線が元の名前の線とちょうど
//! 同じ組の物を選び直す(分かれた領域を全部選ぶので形は変わらない)。
//!
//! パターンの線に囲まれた領域は、パターンの数を変えても同じ領域と見る(穴を並べた板で穴の数を変えても、
//! 穴の間の板のまま)。元の線と、増えた写し・残った写しが、元の線と同じ側に縁を持つ時だけで、写しだけに
//! 囲まれた領域は、その写しが消えたら誤りにする。
//!
//! 寸法を変えると、番号が入れ替わったり、同じ線の組が反対側を囲んだりして、線の組だけでは隣の領域を指す
//! ことがある。名前に側の印([`kmb_interchange::region_name`])があれば、線のどちらの側かで選ぶ。
//!
//! 見つからない時と、候補が 2 つ以上あって決まらない時は、別の領域に付け替えずに誤りにする。

use kmb_core::{EvalCtx, EvalError, FeatureId, InputRef, Profile, ProfileFace, ProfileFaces};
use kmb_interchange::region_name::{
    Side, Sides, body_of, edge_sides, line_of, mark_of, pieces_of, sides_by, sides_of,
};
use kmb_interchange::split::{SPLIT_OUTPUT, SplitCurves};
use std::collections::{BTreeMap, BTreeSet};

/// 領域を選ぶ機能がスケッチ `sketch` から読む出力(輪郭のほかに読む物)。
pub fn inputs(sketch: FeatureId) -> [InputRef; 2] {
    [
        crate::output(sketch, "faces"),
        crate::output(sketch, SPLIT_OUTPUT),
    ]
}

/// 選んだ領域 `keys` を合わせた輪郭。
pub fn picked(ctx: &EvalCtx<'_>, sketch: FeatureId, keys: &[String]) -> Result<Profile, EvalError> {
    let faces = ProfileFaces::from_value(ctx.output(sketch, "faces")?).ok_or_else(|| {
        EvalError::InvalidData(format!("{sketch} は領域を選べるスケッチではありません"))
    })?;
    let split = ctx
        .output(sketch, SPLIT_OUTPUT)
        .ok()
        .and_then(<SplitCurves as kmb_core::Payload>::from_value)
        .unwrap_or_default();
    profile(&faces, &split, keys).map_err(EvalError::InvalidData)
}

/// 領域 `faces` から、選んだ領域 `keys` を合わせた輪郭を作る。番号の入れ替わった領域は、区間の名前を
/// 選んだ時の番号に戻す(押し出した後の面の名前が変わらず、面や辺を選んだ後の機能も付いて来る)。
pub fn profile(
    faces: &ProfileFaces,
    split: &SplitCurves,
    keys: &[String],
) -> Result<Profile, String> {
    let mut names = Vec::new();
    let mut renames: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for key in keys {
        for name in resolve_one(faces, split, key, keys)? {
            // 印の無い名前は、番号が変わったまま使ってきた文書の物なので、面の名前を変えない
            if mark_of(key).is_some() && !names.contains(&name) {
                let map = renamed_pieces(key, &name);
                if !map.is_empty() {
                    renames.insert(name.clone(), map);
                }
            }
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    if renames.is_empty() || !distinct_after(&names, &renames) {
        return faces.profile(&names);
    }
    let mut faces = faces.clone();
    for f in &mut faces.faces {
        let Some(map) = renames.get(&f.key) else {
            continue;
        };
        for l in std::iter::once(&mut f.region.outer).chain(&mut f.region.holes) {
            for e in &mut l.edges {
                if let Some(old) = map.get(&e.name) {
                    e.name.clone_from(old);
                }
            }
        }
    }
    faces.profile(&names)
}

/// 領域の名前 `keys` を、今の領域 `faces` の名前に直す。
pub fn resolve(
    faces: &ProfileFaces,
    split: &SplitCurves,
    keys: &[String],
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for key in keys {
        for k in resolve_one(faces, split, key, keys)? {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    Ok(out)
}

/// 名前 `key` と本体の同じ領域。
fn same_name<'a>(faces: &'a ProfileFaces, key: &str) -> Option<&'a ProfileFace> {
    faces.faces.iter().find(|f| body_of(&f.key) == body_of(key))
}

fn undecided(key: &str) -> String {
    format!(
        "選んだ領域 {key} を囲んでいた線が囲む所が、線を変えた後は 2 つ以上あって決まりません(選び直してください)"
    )
}

fn resolve_one(
    faces: &ProfileFaces,
    split: &SplitCurves,
    key: &str,
    keys: &[String],
) -> Result<Vec<String>, String> {
    let refind = |sides: Option<&Sides>| {
        refind_in_pattern(faces, split, key, keys, sides)
            .map_or_else(|| refind_one(faces, split, key, sides), Ok)
    };
    let exact = same_name(faces, key);
    let Some((sides, count)) = mark_of(key) else {
        return match exact {
            Some(f) => Ok(vec![f.key.clone()]),
            None => refind(None),
        };
    };
    // 同じ線に同じ側から囲まれた領域
    let alike: Vec<&ProfileFace> = faces
        .faces
        .iter()
        .filter(|f| sides_of(&f.region) == sides)
        .collect();
    match (alike.as_slice(), exact) {
        ([], _) => refind(Some(&sides)),
        ([one], _) if count == 1 => Ok(vec![one.key.clone()]),
        // 同じ側に 2 つ以上ある物は番号で見分ける。数が変わると番号が詰まるので決められない
        (list, Some(f)) if list.len() == count && list.iter().any(|a| a.key == f.key) => {
            Ok(vec![f.key.clone()])
        }
        _ => Err(undecided(key)),
    }
}

/// 番号の入れ替わった領域の、区間の今の名前から選んだ時の名前への対応(同じ線の区間が前も今も
/// 1 つずつの物だけ)。
fn renamed_pieces(old: &str, new: &str) -> BTreeMap<String, String> {
    fn single(name: &str) -> BTreeMap<&str, Option<&str>> {
        let mut out = BTreeMap::new();
        for p in pieces_of(name) {
            out.entry(line_of(p))
                .and_modify(|v| *v = None)
                .or_insert(Some(p));
        }
        out
    }
    let (old, new) = (single(old), single(new));
    if !old.keys().eq(new.keys()) {
        return BTreeMap::new();
    }
    old.into_iter()
        .filter_map(|(line, was)| {
            let (was, now) = (was?, new[line]?);
            (was != now).then(|| (now.to_string(), was.to_string()))
        })
        .collect()
}

/// 名前を戻した後も、選んだ領域 `names` の別々の区間が同じ名前にならないか。
fn distinct_after(names: &[String], renames: &BTreeMap<String, BTreeMap<String, String>>) -> bool {
    let mut now: BTreeMap<&str, &str> = BTreeMap::new();
    names.iter().all(|n| {
        pieces_of(n).all(|p| {
            let to = renames
                .get(n)
                .and_then(|m| m.get(p))
                .map_or(p, String::as_str);
            *now.entry(to).or_insert(p) == p
        })
    })
}

/// 線をまたいでつないだ領域のまとまり: 領域の番号と、まとまりの縁の区間(名前と側)。
type Cluster<'a> = (Vec<usize>, Vec<(&'a str, Side)>);

/// 縁になる線(`bound`)以外の区間をまたいで領域をつないだまとまり。またいだ区間の片側が外(領域が
/// 1 つ)なら、まとまりは外へ開いていて縁になる線だけでは囲まれていないので、含めない。
fn clusters(faces: &ProfileFaces, bound: impl Fn(&str) -> bool) -> Vec<Cluster<'_>> {
    // 領域ごとの縁の区間の名前と側
    let edges: Vec<Vec<_>> = faces
        .faces
        .iter()
        .map(|f| edge_sides(&f.region).collect())
        .collect();
    // 区間ごとに、それを縁に持つ領域
    let mut owners: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, names) in edges.iter().enumerate() {
        for (n, _) in names {
            owners.entry(n).or_default().push(i);
        }
    }
    let n = faces.faces.len();
    let mut group: Vec<usize> = (0..n).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    let mut open = vec![false; n];
    for (name, at) in &owners {
        if bound(name) {
            continue;
        }
        if at.len() < 2 {
            open[at[0]] = true;
        }
        for w in at.windows(2) {
            let (a, b) = (root(&mut group, w[0]), root(&mut group, w[1]));
            group[a] = b;
        }
    }
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let r = root(&mut group, i);
        members.entry(r).or_default().push(i);
    }
    members
        .into_values()
        .filter(|list| !list.iter().any(|&i| open[i]))
        .map(|list| {
            // まとまりの縁: まとまりの中で 1 つの領域だけが持つ区間
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for &i in &list {
                for (name, _) in &edges[i] {
                    *count.entry(name).or_default() += 1;
                }
            }
            let rim = list
                .iter()
                .flat_map(|&i| &edges[i])
                .copied()
                .filter(|(name, _)| count[name] == 1)
                .collect();
            (list, rim)
        })
        .collect()
}

fn keys_of(faces: &ProfileFaces, list: &[usize]) -> Vec<String> {
    list.iter().map(|&i| faces.faces[i].key.clone()).collect()
}

/// パターンの数を変えた後の、並べた元の線を縁に持つ領域。元の名前の線のうち写しでない物は全部同じ側に
/// あり、増えた線は元の線と同じ側に縁を持つ写しだけ、減った線は消えた写しだけの時に、同じ領域と見る。
/// 当てはまる所が 1 つに決まらなければ `None`(線の組で探し直す)。
fn refind_in_pattern(
    faces: &ProfileFaces,
    split: &SplitCurves,
    key: &str,
    keys: &[String],
    sides: Option<&Sides>,
) -> Option<Vec<String>> {
    let origin = |piece: &str| split.origin(line_of(piece)).to_string();
    let wanted: BTreeSet<String> = pieces_of(key).map(origin).collect();
    let sides = sides.map(|s| sides_by(s.iter().map(|(l, s)| (l.as_str(), *s)), origin));
    let side = |line: &str| sides.as_ref().and_then(|s| s.get(line)).copied();
    // 名前に元の線があるパターンだけを見る。写しだけなら、別の写しへ付け替えないと決められない
    let source = |line: &str| split.source(line).filter(|s| wanted.contains(*s));
    let family =
        |line: &str| source(line).is_some() || split.copies.keys().any(|c| source(c) == Some(line));
    let roots: BTreeSet<&str> = split.copies.keys().filter_map(|c| source(c)).collect();
    if roots.is_empty() {
        return None;
    }
    // 穴の中も一緒に選んであれば、増えた写しの中を抜くのか埋めるのか決められない
    let others = keys.iter().filter(|k| *k != key);
    if others
        .flat_map(|k| pieces_of(k))
        .any(|p| family(&origin(p)))
    {
        return None;
    }
    let drawn: BTreeSet<String> = faces
        .faces
        .iter()
        .flat_map(|f| edge_sides(&f.region))
        .map(|(p, _)| origin(p))
        .collect();
    let gone = |line: &str| {
        !drawn.contains(line)
            && match source(line) {
                Some(s) => side(line) == side(s),
                None => split.is_made(line) && roots.iter().any(|r| side(line) == side(r)),
            }
    };
    let mut found = clusters(faces, |p| {
        let line = origin(p);
        wanted.contains(&line) || source(&line).is_some()
    })
    .into_iter()
    .filter(|(_, rim)| {
        let now = sides_by(rim.iter().copied(), origin);
        let fits =
            |line: &str, want: Option<Side>| sides.is_none() || now.get(line).copied() == want;
        wanted.iter().all(|l| match now.contains_key(l) {
            true => fits(l, side(l)),
            false => gone(l),
        }) && now
            .keys()
            .filter(|l| !wanted.contains(*l))
            .all(|l| source(l).is_some_and(|s| fits(l, side(s))))
    });
    let (list, _) = found.next()?;
    found.next().is_none().then(|| keys_of(faces, &list))
}

fn refind_one(
    faces: &ProfileFaces,
    split: &SplitCurves,
    key: &str,
    sides: Option<&Sides>,
) -> Result<Vec<String>, String> {
    let lost =
        || format!("選んだ領域 {key} がスケッチにありません(線を変えた時は選び直してください)");
    let origin = |piece: &str| split.origin(line_of(piece)).to_string();
    let wanted: BTreeSet<String> = pieces_of(key).map(origin).collect();
    let wanted_sides = sides.map(|s| sides_by(s.iter().map(|(l, s)| (l.as_str(), *s)), origin));
    let old: BTreeSet<&str> = pieces_of(key).collect();
    // (元の名前と同じ区間の数, まとまりの領域)
    let mut found: Vec<(usize, Vec<usize>)> = Vec::new();
    for (list, rim) in clusters(faces, |p| wanted.contains(&origin(p))) {
        let now = sides_by(rim.iter().copied(), origin);
        if now.keys().eq(wanted.iter()) && wanted_sides.as_ref().is_none_or(|w| *w == now) {
            let same = rim.iter().filter(|(p, _)| old.contains(p)).count();
            found.push((same, list));
        }
    }
    // 候補が 2 つ以上なら、元の名前と同じ区間を一番多く持つ物が 1 つだけの時に選ぶ
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    match found.as_slice() {
        [] => Err(lost()),
        [(a, _), (b, _), ..] if a == b => Err(undecided(key)),
        [(_, list), ..] => Ok(keys_of(faces, list)),
    }
}
