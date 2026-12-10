//! 選んだ領域の名前を、スケッチの線を変えた後の領域で探し直す。
//!
//! 領域の名前は囲む線の区間の名前を並べた物(`e5+e6.1+e7`)。区間の番号は線の交わりの順で付くので、
//! 選んだ領域を横切る線を足したり、囲む線を破断で分けたりすると、名前がそのままでは見つからなくなる。
//! その時は名前に出てくる線(分けた片は分ける前の線として数える)だけで囲まれた所を探す。足した線で
//! 分かれた領域は、選んだ線以外の線をまたいでつないで 1 つに戻し、その縁の線が元の名前の線とちょうど
//! 同じ組の物を選び直す(分かれた領域を全部選ぶので形は変わらない)。見つからない時と、候補が 2 つ
//! 以上あって決まらない時は、別の領域に付け替えずに誤りにする。

use kmb_core::ProfileFaces;
use kmb_interchange::split::SplitCurves;
use std::collections::{BTreeMap, BTreeSet};

/// 区間の名前(`e13.0.1`)の線の名前(`e13`)。
fn line_of(piece: &str) -> &str {
    piece.split('.').next().unwrap_or(piece)
}

/// 領域の名前 `keys` を、今の領域 `faces` の名前に直す。名前がそのままある物はそのまま使う。
pub fn refind(
    faces: &ProfileFaces,
    split: &SplitCurves,
    keys: &[String],
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for key in keys {
        if faces.faces.iter().any(|f| f.key == *key) {
            out.push(key.clone());
            continue;
        }
        for k in refind_one(faces, split, key)? {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    Ok(out)
}

fn refind_one(faces: &ProfileFaces, split: &SplitCurves, key: &str) -> Result<Vec<String>, String> {
    let lost =
        || format!("選んだ領域 {key} がスケッチにありません(線を変えた時は選び直してください)");
    let origin = |piece: &str| split.origin(line_of(piece)).to_string();
    let wanted: BTreeSet<String> = key.split('+').map(origin).collect();
    // 領域ごとの縁の区間の名前
    let edges: Vec<Vec<&str>> = faces
        .faces
        .iter()
        .map(|f| {
            std::iter::once(&f.region.outer)
                .chain(&f.region.holes)
                .flat_map(|l| &l.edges)
                .map(|e| e.name.as_str())
                .collect()
        })
        .collect();
    // 区間ごとに、それを縁に持つ領域
    let mut owners: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, names) in edges.iter().enumerate() {
        for n in names {
            owners.entry(n).or_default().push(i);
        }
    }
    // 選んだ線以外の区間をまたいで領域をつなぐ。その区間の片側が外(領域が 1 つ)なら、つないだ
    // まとまりは外へ開いていて、選んだ線だけでは囲まれていない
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
        if wanted.contains(&origin(name)) {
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
    let old: BTreeSet<&str> = key.split('+').collect();
    // (元の名前と同じ区間の数, まとまりの領域)
    let mut found: Vec<(usize, Vec<usize>)> = Vec::new();
    for list in members.values() {
        if list.iter().any(|&i| open[i]) {
            continue;
        }
        // まとまりの縁: まとまりの中で 1 つの領域だけが持つ区間
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        for &i in list {
            for name in &edges[i] {
                *count.entry(name).or_default() += 1;
            }
        }
        let rim: Vec<&str> = count
            .iter()
            .filter(|(_, c)| **c == 1)
            .map(|(name, _)| *name)
            .collect();
        let lines: BTreeSet<String> = rim.iter().map(|p| origin(p)).collect();
        if lines == wanted {
            let same = rim.iter().filter(|p| old.contains(**p)).count();
            found.push((same, list.clone()));
        }
    }
    // 候補が 2 つ以上なら、元の名前と同じ区間を一番多く持つ物が 1 つだけの時に選ぶ
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    match found.as_slice() {
        [] => Err(lost()),
        [(a, _), (b, _), ..] if a == b => Err(format!(
            "選んだ領域 {key} を囲んでいた線が囲む所が、線を変えた後は 2 つ以上あって決まりません(選び直してください)"
        )),
        [(_, list), ..] => Ok(list.iter().map(|&i| faces.faces[i].key.clone()).collect()),
    }
}
