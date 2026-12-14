//! 文書の中で重ならない名前を作る決まり。写し・視点・外観など、名前で並ぶ物がみな同じ付け方にする。

/// 使っていない名前。`name` が空いていればそのまま、使っていれば `名前 (2)`、`名前 (3)` … の
/// 空いている最初。`name` が既に `名前 (n)` の形なら番号を剥がしてから付ける(写しの写しを
/// 「名前 (2) (2)」にしない)。`taken` は名前が使われているか。
pub fn unique_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let base = match name.rsplit_once(" (") {
        Some((b, k))
            if k.strip_suffix(')')
                .is_some_and(|n| n.parse::<u32>().is_ok()) =>
        {
            b
        }
        _ => name,
    };
    (2..)
        .map(|k| format!("{base} ({k})"))
        .find(|n| !taken(n))
        .expect("どこかで空く")
}

/// 機能の名前の付け方。`name` が空いていればそのまま。使っていて、名前が「作業平面2」のように数で
/// 終わるなら、その数を空くまで増やす(消した後に足しても「作業平面2」を 2 つ並べない)。数で終わらな
/// ければ [`unique_name`] と同じく `名前 (2)` … にする。`taken` は名前が使われているか。
pub fn numbered_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (base, n) = name.split_at(name.len() - digits);
    match n.parse::<u64>() {
        Ok(n) if !base.is_empty() => (n + 1..)
            .map(|k| format!("{base}{k}"))
            .find(|c| !taken(c))
            .expect("どこかで空く"),
        _ => unique_name(name, taken),
    }
}

#[cfg(test)]
mod tests {
    use super::{numbered_name, unique_name};

    #[test]
    fn feature_names_bump_the_trailing_number() {
        let taken = ["作業平面1", "作業平面2", "作業平面3", "ボディ"];
        let used = |n: &str| taken.contains(&n);
        assert_eq!(numbered_name("作業平面4", used), "作業平面4");
        assert_eq!(numbered_name("作業平面2", used), "作業平面4");
        assert_eq!(numbered_name("ボディ", used), "ボディ (2)");
        // 数だけの名前は数を名前の一部と見る
        assert_eq!(numbered_name("7", |n| n == "7"), "7 (2)");
    }

    #[test]
    fn numbers_follow_the_base_name() {
        let taken = ["ポケット1", "ポケット1 (2)"];
        let used = |n: &str| taken.contains(&n);
        assert_eq!(unique_name("輪郭1", used), "輪郭1");
        assert_eq!(unique_name("ポケット1", used), "ポケット1 (3)");
        assert_eq!(unique_name("ポケット1 (2)", used), "ポケット1 (3)");
        // 括弧の中が数でなければ名前の一部
        assert_eq!(unique_name("穴 (M3)", |n| n == "穴 (M3)"), "穴 (M3) (2)");
    }
}
