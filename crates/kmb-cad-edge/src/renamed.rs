//! 面の分かれ方が変わって名前の番号が変わった時の、選んだ辺の探し直し。
//!
//! 溝などが面を分けると、切れ端の名前に位置の順の番号が付く(`f3:side:e5#1`)。溝が外れると番号が
//! 消え、また掛かると付く。溝から離れた角の辺は形が変わらなくても名前の組が変わるので、同じ辺だと
//! 言い切れる時だけ見つける。言い切れなければ探さず、参照が切れた誤りにする。

use kmb_core::EdgeInfo;
use kmb_core::kernel::P3;

/// 端が同じ点とみなす距離(mm)。
const SAME_POINT: f64 = 1e-6;

/// 分かれる前の面の名前。切れ端の名前(`元#k`・`元~機能#k`)でなければ、そのまま返す。
pub(crate) fn whole(name: &str) -> &str {
    name.match_indices(['#', kmb_core::SPLIT_BY])
        .map(|(at, _)| &name[..at])
        .find(|head| kmb_core::rejoined_face(name, [*head]).is_some())
        .unwrap_or(name)
}

/// 面を作った機能の印(名前の先頭の `f3`)。
fn maker(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

/// 選んだ面の組 `[a, b]` の辺が無い時に、面の番号だけが変わった同じ辺。次の全部に合う時だけ返す。
///
/// - 組の片方の面は分かれておらず、名前が変わっていない。
/// - もう片方の面(と、その切れ端)との間の辺が 1 本だけある。2 本以上なら、選んだのがどれか分からない。
/// - 辺が途中で切れていない。一周の円か、組の 2 つの面と両端で会う面が全部同じ機能の面。端が後の
///   切り取りの面で終わる辺は、選んだ辺の残りか、選んでいない側の残りかを見分けられない。
pub(crate) fn find<'a>(all: &'a [EdgeInfo], [a, b]: [&str; 2]) -> Option<&'a EdgeInfo> {
    let one = |kept: &str, split: &str| {
        if whole(kept) != kept {
            return None;
        }
        let mut found = all.iter().filter(|e| {
            let [p, q] = &e.faces;
            (p == kept && whole(q) == whole(split)) || (q == kept && whole(p) == whole(split))
        });
        let e = found.next()?;
        (found.next().is_none() && uncut(all, e)).then_some(e)
    };
    one(a, b).or_else(|| one(b, a))
}

fn near(p: P3, q: P3) -> bool {
    (0..3).all(|i| (p[i] - q[i]).abs() < SAME_POINT)
}

/// 点 `p` で終わる辺の両側の面(点に集まる面。同じ名前が何度も出る)。
pub(crate) fn meets(all: &[EdgeInfo], p: P3) -> impl Iterator<Item = &str> {
    all.iter()
        .filter(move |o| near(o.a, p) || near(o.b, p))
        .flat_map(|o| o.faces.iter().map(String::as_str))
}

/// 辺 `e` が、後の機能に切られていないか。
fn uncut(all: &[EdgeInfo], e: &EdgeInfo) -> bool {
    if e.arc.is_some() && near(e.a, e.b) {
        return true;
    }
    let by = maker(&e.faces[0]);
    by == maker(&e.faces[1])
        && [e.a, e.b].iter().all(|p| {
            let mut others = meets(all, *p)
                .filter(|f| !e.faces.iter().any(|s| s == f))
                .peekable();
            others.peek().is_some() && others.all(|f| maker(f) == by)
        })
}

/// 分かれていた面が 1 枚に戻り、選んだ辺を戻った面の辺に付けた知らせ。番号が変わっただけの時は無い。
/// 分かれた面の片側の辺だけを選んでいた時は辺が伸びるので、黙って付けない。
pub(crate) fn note([a, b]: [&str; 2], e: &EdgeInfo) -> Option<String> {
    let rejoined = [a, b]
        .iter()
        .any(|n| whole(n) != *n && e.faces.iter().any(|f| f == whole(n)));
    rejoined.then(|| {
        format!(
            "面 {a} と {b} の間の辺は、分かれていた面が 1 枚に戻ったので、戻った面の辺の全体に付けています"
        )
    })
}
