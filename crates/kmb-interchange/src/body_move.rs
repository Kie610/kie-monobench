//! ボディを別の形として写した機能の動き。写す機能は、元のボディに付いた物(歯車の諸元など)を知らずに
//! 動きだけを出し、付いた物の位置が要る側が、元のボディの値にこの動きを掛けて読む。
//!
//! 面の名前を変えずに置き直しただけの形(ボディの移動・部品の位置・出現)は、置き直した行列をカーネルが
//! 覚えている([`kmb_core::Kernel::instance_of`])ので、この出力は要らない。面の名前を変えた写し
//! (パターン・ミラー)と大きさを変えた形(尺度)は新しい形になり、元との位置の違いが形から分からないので、
//! 機能が出す。

use kmb_core::kernel::{self as k, IDENTITY, Matrix4, P3};
use kmb_core::{FeatureId, Kernel, Payload, ShapeHandle};
use serde::{Deserialize, Serialize};

/// ボディの出力 `slot`(`body` や写しの出力)の動きを入れる出力の名前。
pub fn body_move_slot(slot: &str) -> String {
    format!("body_move:{slot}")
}

/// 形の元と、元からの置き方(置き直した形でなければ自分と単位行列)。
pub(crate) fn base_of(kernel: &dyn Kernel, h: ShapeHandle) -> (ShapeHandle, Matrix4) {
    kernel.instance_of(h).unwrap_or((h, IDENTITY))
}

/// ボディを作った元のボディと、それぞれの動き。写しを元と足し合わせたボディは、元と写しの全部を並べる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyMoves(pub Vec<BodyMove>);

impl Payload for BodyMoves {
    const TYPE: &'static str = "geom.body_moves@1";
}

/// ボディ `from` を動かして写した形であること。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyMove {
    /// 写した元のボディの機能(機能の欄に入っている番号)
    pub from: FeatureId,
    /// 元のボディの形の元(置き直す前の形)の点を、写した先へ移す行列。写した後に元のボディを部品として
    /// 動かしても変わらないように、置き直す前の形から測る。裏返すことも、大きさを変えることもある
    pub matrix: Matrix4,
}

impl BodyMove {
    /// ボディ `from` の今の形 `shape` を `m` で動かして写した時の動き。
    pub fn of_copy(kernel: &dyn Kernel, from: FeatureId, shape: ShapeHandle, m: &Matrix4) -> Self {
        BodyMove {
            from,
            matrix: k::mat_mul(m, &base_of(kernel, shape).1),
        }
    }
}

/// 向き `d` を `m` で動かす(平行に動かす分は掛けない。大きさを変える `m` では長さも変わる)。
pub(crate) fn moved_direction(m: &Matrix4, d: P3) -> P3 {
    k::sub(k::transform_point(m, d), k::transform_point(m, [0.0; 3]))
}
