//! スケッチの領域の名前。囲む線の区間の名前を並べた物(`e1.0+e2.1`)で、同じ線が反対側の領域も囲める
//! 時は、線ごとにどちらの側にあるかの印を後ろに付ける(`e1.0+e2.1@lr`)。印を付けるのは、同じ線に
//! 囲まれた領域がほかにもある時と、曲線か穴のある領域。曲線と穴の縁は、寸法を変えると同じ線の組で
//! 反対側を囲むことがある(円の外を選んだ後に円が外形より大きくなると、円の中を囲む)。まっすぐな線だけの
//! 穴の無い領域と、1 本の線で閉じた領域には付けない。
//!
//! 区間の番号は線の交わりの順で付き、円では角度 0 から数える。円を横線で上下に分けて横線を中心の
//! 反対側へ動かすと、番号が上下で入れ替わり、名前だけでは反対側の領域を指す。線の向きから見た側は
//! 寸法を変えても入れ替わらないので、印があれば番号が変わっても同じ領域を選べる。

use kmb_core::{ProfileEdge, Region, Segment};
use std::collections::{BTreeMap, BTreeSet};

/// 名前の本体と、側の印の境。
pub const SIDES: char = '@';

/// 領域が、囲む線のどちらの側にあるか(線の始まりから終わりへ向かって。円は反時計回り)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Left,
    Right,
    /// 同じ線の両側に縁がある
    Both,
}

impl Side {
    fn letter(self) -> char {
        match self {
            Side::Left => 'l',
            Side::Right => 'r',
            Side::Both => 'b',
        }
    }

    /// 同じ線の 2 つの区間の側を合わせる。
    pub fn with(self, other: Side) -> Side {
        if self == other { self } else { Side::Both }
    }
}

/// 線の名前ごとの側。
pub type Sides = BTreeMap<String, Side>;

/// 区間の名前(`e13.0.1`)の線の名前(`e13`)。
pub fn line_of(piece: &str) -> &str {
    piece.split('.').next().unwrap_or(piece)
}

/// 側の印を除いた名前。
pub fn body_of(name: &str) -> &str {
    name.split(SIDES).next().unwrap_or(name)
}

/// 名前に並ぶ区間。
pub fn pieces_of(name: &str) -> impl Iterator<Item = &str> {
    body_of(name).split('+')
}

/// 名前に並ぶ線(重ねずに、並びの順で)。
fn lines_of(name: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for l in pieces_of(name).map(line_of) {
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

/// 領域 `region` の縁の、区間ごとの側(縁は領域を左に見てたどる)。
pub fn edge_sides(region: &Region) -> impl Iterator<Item = (&str, Side)> {
    std::iter::once(&region.outer)
        .chain(&region.holes)
        .flat_map(|l| &l.edges)
        .map(|e| {
            let side = if e.reversed { Side::Right } else { Side::Left };
            (e.name.as_str(), side)
        })
}

/// 区間ごとの側を、`line` で決めた線の名前ごとにまとめる。
pub fn sides_by<'a>(
    edges: impl IntoIterator<Item = (&'a str, Side)>,
    line: impl Fn(&str) -> String,
) -> Sides {
    let mut out = Sides::new();
    for (piece, side) in edges {
        out.entry(line(piece))
            .and_modify(|s| *s = s.with(side))
            .or_insert(side);
    }
    out
}

/// 領域の縁の線ごとの側。
pub fn sides_of(region: &Region) -> Sides {
    sides_by(edge_sides(region), |p| line_of(p).to_string())
}

/// 名前の後ろの印(線ごとの側と、同じ線に同じ側から囲まれた領域の数)。印が無ければ `None`。
pub fn mark_of(name: &str) -> Option<(Sides, usize)> {
    let (_, mark) = name.split_once(SIDES)?;
    let digits = mark
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(mark.len());
    let (letters, count) = mark.split_at(digits);
    let lines = lines_of(name);
    if letters.chars().count() != lines.len() {
        return None;
    }
    let sides = lines
        .into_iter()
        .zip(letters.chars())
        .map(|(line, c)| {
            let side = [Side::Left, Side::Right, Side::Both]
                .into_iter()
                .find(|s| s.letter() == c)?;
            Some((line.to_string(), side))
        })
        .collect::<Option<Sides>>()?;
    let count = if count.is_empty() {
        1
    } else {
        count.parse().ok()?
    };
    Some((sides, count))
}

/// 線の組が同じまま、反対側の領域を囲むことがある形か(曲線か穴があり、2 本以上の線に囲まれる)。
fn may_turn_over(name: &str, region: &Region) -> bool {
    let curved = |e: &ProfileEdge| e.curve.is_some() || !matches!(e.segment, Segment::Line { .. });
    lines_of(name).len() > 1 && (!region.holes.is_empty() || region.outer.edges.iter().any(curved))
}

/// 印の無い名前と領域の並び `faces` の名前。同じ線の組に囲まれた領域が 2 つ以上あるか、同じ線の組で
/// 反対側の領域を囲むことがあれば、印を付ける。
pub fn names_with_sides(faces: &[(&str, &Region)]) -> Vec<String> {
    let lines: Vec<BTreeSet<&str>> = faces
        .iter()
        .map(|(n, _)| lines_of(n).into_iter().collect())
        .collect();
    let mut groups: BTreeMap<&BTreeSet<&str>, Vec<usize>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        groups.entry(l).or_default().push(i);
    }
    let mut out: Vec<String> = faces.iter().map(|(n, _)| n.to_string()).collect();
    let needs = |l: &&Vec<usize>| l.len() > 1 || may_turn_over(faces[l[0]].0, faces[l[0]].1);
    for list in groups.values().filter(needs) {
        let sides: Vec<Sides> = list.iter().map(|&i| sides_of(faces[i].1)).collect();
        for (at, &i) in list.iter().enumerate() {
            let name = faces[i].0;
            let letters: String = lines_of(name)
                .iter()
                .filter_map(|l| sides[at].get(*l))
                .map(|s| s.letter())
                .collect();
            let alike = sides.iter().filter(|s| **s == sides[at]).count();
            let count = if alike > 1 {
                alike.to_string()
            } else {
                String::new()
            };
            out[i] = format!("{name}{SIDES}{letters}{count}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kmb_core::ProfileLoop;

    fn region(edges: &[(&str, bool)]) -> Region {
        let segment = Segment::Line {
            a: [0.0, 0.0],
            b: [1.0, 0.0],
        };
        Region {
            outer: ProfileLoop {
                edges: edges
                    .iter()
                    .map(|(n, back)| ProfileEdge::new(n.to_string(), segment.clone(), *back))
                    .collect(),
            },
            holes: vec![],
        }
    }

    #[test]
    fn only_regions_inside_the_same_lines_get_their_sides_and_the_mark_reads_back() {
        let top = region(&[("e1.0", false), ("e2.1", false)]);
        let bottom = region(&[("e1.1", false), ("e2.1", true)]);
        let other = region(&[("e3", false)]);
        let names =
            names_with_sides(&[("e1.0+e2.1", &top), ("e1.1+e2.1", &bottom), ("e3", &other)]);
        assert_eq!(names, ["e1.0+e2.1@ll", "e1.1+e2.1@lr", "e3"]);
        assert_eq!(mark_of(&names[1]), Some((sides_of(&bottom), 1)));
        assert_eq!((mark_of("e3"), mark_of("e1+e2@l")), (None, None));
        assert_eq!(pieces_of(&names[0]).collect::<Vec<_>>(), ["e1.0", "e2.1"]);
        // 同じ側から同じ線に囲まれた領域は、数を付ける
        let twin = region(&[("e1.2", false), ("e2.3", false)]);
        let names = names_with_sides(&[("e1.0+e2.1", &top), ("e1.2+e2.3", &twin)]);
        assert_eq!(names, ["e1.0+e2.1@ll2", "e1.2+e2.3@ll2"]);
        assert_eq!(mark_of(&names[1]), Some((sides_of(&twin), 2)));
    }
}
