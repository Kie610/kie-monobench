//! ボディを形のまま動かした機能の動き。動かす機能は、元のボディに付いた物(歯車の諸元など)を知らずに
//! 動きだけを出し、付いた物の位置が要る側が、元のボディの値にこの動きを掛けて読む。

use kmb_core::kernel::{self as k, Matrix4, P3};
use kmb_core::{FeatureId, Payload};
use serde::{Deserialize, Serialize};

/// ボディの動きを入れる出力の名前。
pub const BODY_MOVE_OUTPUT: &str = "body_move";

/// ボディ `from` を回して平行に動かした(写した)形が、この機能の `body` であること。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyMove {
    /// 動かした元のボディの機能(機能の欄に入っている番号)
    pub from: FeatureId,
    /// 元のボディの点を動かした先へ移す行列(大きさと向きの手は変えない)
    pub matrix: Matrix4,
}

impl Payload for BodyMove {
    const TYPE: &'static str = "geom.body_move@1";
}

impl BodyMove {
    /// 点を動かした先。
    pub fn point(&self, p: P3) -> P3 {
        k::transform_point(&self.matrix, p)
    }

    /// 向きを動かした先(平行に動かす分は掛けない)。
    pub fn direction(&self, d: P3) -> P3 {
        k::sub(self.point(d), self.point([0.0; 3]))
    }
}
