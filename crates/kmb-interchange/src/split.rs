//! スケッチの線を破断で分けた片と、分ける前の線の対応と、パターンの写しの線と元の線の対応。スケッチが
//! 出力 [`SPLIT_OUTPUT`] に入れ、押し出しが選んだ領域の名前を見失った時に、分けた片を元の線の続きとして、
//! 増えた写しを同じパターンの線として探すのに使う。

use kmb_core::Payload;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 分けた片の対応を入れる出力の名前。
pub const SPLIT_OUTPUT: &str = "split_curves";

/// 線の名前の対応。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SplitCurves {
    /// 片の線の名前(`e21`)から、分ける前の一番元の線の名前(`e13`)へ。分けていない線は入らない
    pub pieces: BTreeMap<String, String>,
    /// パターンの写しの線の名前から、並べた元の線の名前へ。数を減らして消えた写しも、番号の分かる物は入る
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub copies: BTreeMap<String, String>,
    /// この番号からの線は、数の式の値で足した写し(消えた後は `copies` に入らない)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_from: Option<u32>,
}

impl Payload for SplitCurves {
    const TYPE: &'static str = "sketch.split_curves@1";
}

impl SplitCurves {
    /// 線の名前 `line` の一番元の線の名前(分けた片でなければそのまま)。
    pub fn origin<'a>(&'a self, line: &'a str) -> &'a str {
        self.pieces.get(line).map_or(line, String::as_str)
    }

    /// 写しの線 `line` を並べた元の線(写しの写しなら一番元)。写しでなければ `None`。
    pub fn source(&self, line: &str) -> Option<&str> {
        let mut at = self.copies.get(line)?;
        // 対応が輪になっていても終わるよう、たどる数を限る
        for _ in 0..self.copies.len() {
            match self.copies.get(at) {
                Some(next) => at = next,
                None => break,
            }
        }
        Some(at)
    }

    /// 線 `line` が、数の式の値で足した写しの番号か。
    pub fn is_made(&self, line: &str) -> bool {
        let number = line.strip_prefix('e').and_then(|n| n.parse::<u32>().ok());
        matches!((number, self.made_from), (Some(n), Some(from)) if n >= from)
    }
}
