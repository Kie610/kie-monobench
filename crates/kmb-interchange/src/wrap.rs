//! 円筒への巻き付け(kmb-cad-wrap が出し、回転軸のある加工が読む)。

use kmb_core::Payload;
use kmb_core::kernel::{CylinderWrap, Region};
use serde::{Deserialize, Serialize};

/// 巻き付けの中身を入れる出力の名前。
pub const WRAP_OUTPUT: &str = "wrap";

/// 浮き彫り(面から盛り上げる)か彫り込み(面から掘る)か。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrapKind {
    #[default]
    Emboss,
    Engrave,
}

/// 巻き付けた輪郭。加工は (s, a) の平らな面で経路を作り、`wrap` の同じ式で回転軸へ写す
/// (角度 = s / 面の半径、軸の向きの位置 = a)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WrapSpec {
    pub wrap: CylinderWrap,
    /// (s, a) の平らな座標の領域(外は反時計回り、穴は時計回り)
    pub regions: Vec<Region>,
    pub kind: WrapKind,
    /// 浮き彫りの高さ・彫り込みの深さ(mm、面から測る)
    pub height: f64,
    /// 筒の内側の壁(穴の円筒)に巻いたか
    pub internal: bool,
}

impl Payload for WrapSpec {
    const TYPE: &'static str = "cad.wrap_spec@1";
}
