//! スケッチの線を破断で分けた片と、分ける前の線の対応。スケッチが出力 [`SPLIT_OUTPUT`] に入れ、
//! 押し出しが選んだ領域の名前を見失った時に、分けた片を元の線の続きとして探すのに使う。

use kmb_core::Payload;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 分けた片の対応を入れる出力の名前。
pub const SPLIT_OUTPUT: &str = "split_curves";

/// 片の線の名前(`e21`)から、分ける前の一番元の線の名前(`e13`)への対応。分けていない線は入らない。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SplitCurves(pub BTreeMap<String, String>);

impl Payload for SplitCurves {
    const TYPE: &'static str = "sketch.split_curves@1";
}

impl SplitCurves {
    /// 線の名前 `line` の一番元の線の名前(分けた片でなければそのまま)。
    pub fn origin<'a>(&'a self, line: &'a str) -> &'a str {
        self.0.get(line).map_or(line, String::as_str)
    }
}
