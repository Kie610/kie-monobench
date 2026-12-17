//! 種類ごとの歯の形。種類の並びはここの 1 か所だけで、種類を足す時は `match` に 1 行と
//! `kinds/` に 1 ファイルを足す。形を作れない種類は「まだ作れない」誤りにする(黙って別の形にしない)。

pub mod bevel;
pub mod count_wheel;
pub mod escapement;
pub mod face;
pub mod geneva;
mod internal;
pub mod lantern;
pub mod pulley;
pub mod rack;
pub mod ratchet;
pub mod sheave;
pub mod sprocket;
mod spur;
#[cfg(test)]
pub(crate) mod testkit;
pub mod worm;

use crate::tooth::P2;
use kmb_core::{ProfileEdge, Region};
use kmb_interchange::GearKind;

/// 歯の形を決める値(長さは mm、角度はラジアン、係数はモジュールに対する割合)。
#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    pub geneva: Option<geneva::Geneva>,
    pub count_wheel: Option<count_wheel::CountWheel>,
    pub ratchet: Option<ratchet::Ratchet>,
    pub pulley: Option<pulley::Pulley>,
    pub sheave: Option<sheave::Sheave>,
    pub module: f64,
    pub teeth: u32,
    pub pressure_angle: f64,
    pub profile_shift: f64,
    /// 遊び(mm)。相手との組の、ピッチ円の上の円周方向の遊びで、この歯車の歯厚は半分だけ減らす。
    pub backlash: f64,
    /// 歯先の丸みの半径の係数
    pub tip_round: f64,
    /// 歯底の丸みの半径の係数
    pub root_round: f64,
    /// ローラーチェーンの寸法。鎖車だけで使う。
    pub chain: Option<sprocket::Chain>,
    /// がんぎ車とアンカーの値。がんぎ車だけで使う。
    pub escapement: Option<escapement::Escapement>,
    /// ラックの全長(空なら歯数 × 円ピッチ)
    pub rack_length: Option<f64>,
    /// ラックの歯底から背までの厚さ(空なら 2 × モジュール)
    pub rack_back: Option<f64>,
    /// ウォームの値(ウォームは自分の、ホイールは相手のウォームの)
    pub worm: Option<worm::Worm>,
    /// 歯末の係数(歯先円の半径 = ピッチ円の半径 + モジュール × (この値 + 転位係数))
    pub addendum: f64,
    /// かさ歯車の相手の歯数と軸の交わる角。かさ歯車だけで使う。
    pub bevel: Option<bevel::Bevel>,
    /// サイクロイドの歯形の相手(空ならインボリュート)。外歯の平歯車だけで使う。
    pub cycloid: Option<crate::tooth::cycloid::Mate>,
    /// ピン車の寸法(空なら既定)
    pub lantern: Option<lantern::Lantern>,
    /// フェース歯車の寸法(空なら既定)
    pub face: Option<face::Face>,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            geneva: None,
            count_wheel: None,
            ratchet: None,
            pulley: None,
            sheave: None,
            module: 1.0,
            teeth: 20,
            pressure_angle: 20f64.to_radians(),
            profile_shift: 0.0,
            backlash: 0.0,
            tip_round: 0.0,
            root_round: ROOT_ROUND,
            chain: None,
            escapement: None,
            rack_length: None,
            rack_back: None,
            worm: None,
            addendum: 1.0,
            bevel: None,
            cycloid: None,
            lantern: None,
            face: None,
        }
    }
}

/// 歯底の丸みの既定の係数(基準ラックの歯底の丸みの半径 0.38 × モジュール)。
pub const ROOT_ROUND: f64 = 0.38;

/// 遊び `j` を確かめる。歯はピッチ円の上で遊びの半分だけ薄くするので、遊びは 0 以上で、
/// 減らす前のピッチ円の上の歯厚 `thickness`(転位なしなら円ピッチの半分)までにする。越えると歯が
/// 元の半分より細くなるので、限度を言って断る(黙って細い歯を作らない)。
pub(crate) fn check_backlash(j: f64, thickness: f64) -> Result<(), String> {
    if !j.is_finite() || j < 0.0 {
        return Err(format!(
            "遊びは 0 mm 以上の有限の長さにしてください(値: {j} mm)"
        ));
    }
    if j > 0.0 && j > thickness {
        return Err(format!(
            "遊び {j:.3} mm は大きすぎます。ピッチ円の上の歯厚 {thickness:.3} mm 以下にしてください(歯を遊びの半分だけ薄くするので、越えると歯が元の半分より細くなります)"
        ));
    }
    Ok(())
}

/// 歯車やラックの外形の輪(反時計回り)、参照の円と線、注意。
/// 歯車は原点を中心に歯を並べ、ラックは原点から X 軸に沿って並べる。
/// 内歯は穴の境界で、機能が外径の円と組み合わせる。
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// 軸を含む断面。ボディは押し出しでなく軸のまわりに回す。
    pub axial: bool,
    pub edges: Vec<ProfileEdge>,
    pub reference: Vec<(&'static str, P2, f64)>,
    pub warnings: Vec<String>,
    /// 円以外の参照の線(ラックのピッチ線など)
    pub reference_lines: Vec<ProfileEdge>,
    /// 相手の部品(ゼネバ車の駆動車・つめ車のつめ)。歯車と同じ座標で置いた位置の形。
    pub mate: Option<Mate>,
}

/// 歯車と組になる部品の形。`regions` は歯車と同じ平面の領域、`base` はその下に 1 段ずらして
/// 重ねる領域(駆動車のピンを支える腕の円板。歯車と同じ平面に置くと相手に当たる)。
#[derive(Debug, Clone, PartialEq)]
pub struct Mate {
    /// 出力の名前(`driver`・`pawl`)
    pub name: &'static str,
    pub regions: Vec<Region>,
    pub base: Option<Region>,
}

/// 種類 `kind` の形。
pub fn outline(kind: GearKind, p: &Params) -> Result<Outline, String> {
    match kind {
        GearKind::External => spur::outline(p),
        GearKind::FlatPulley => pulley::outline(p, false),
        GearKind::VPulley => pulley::outline(p, true),
        GearKind::RopeSheave => sheave::outline(p),
        GearKind::Sprocket => sprocket::outline(p),
        GearKind::Internal => internal::outline(p),
        GearKind::Rack => rack::outline(p),
        GearKind::Worm => worm::outline(p),
        GearKind::WormWheel => worm::wheel_outline(p),
        GearKind::Geneva => geneva::outline(p),
        GearKind::CountWheel => count_wheel::outline(p),
        GearKind::Ratchet => ratchet::outline(p),
        GearKind::Bevel => bevel::outline(p),
        GearKind::EscapeWheel => escapement::outline(p),
        GearKind::PinWheel => lantern::outline(p),
        GearKind::Face => face::outline(p),
    }
}

/// 種類 `kind` の形を作れるか(画面の種類の一覧で、作れない種類を灰色にする)。
pub fn available(kind: GearKind) -> bool {
    matches!(
        kind,
        GearKind::External
            | GearKind::Internal
            | GearKind::Rack
            | GearKind::Bevel
            | GearKind::Sprocket
            | GearKind::FlatPulley
            | GearKind::VPulley
            | GearKind::RopeSheave
            | GearKind::Worm
            | GearKind::WormWheel
            | GearKind::Geneva
            | GearKind::CountWheel
            | GearKind::Ratchet
            | GearKind::EscapeWheel
            | GearKind::PinWheel
            | GearKind::Face
    )
}

/// 層で作る種類(ピン車・フェース歯車)の `profile` の領域とボディの層。ほかの種類は `None`。
pub fn stacked(
    kind: GearKind,
    p: &Params,
) -> Option<Result<(Region, Vec<crate::hub::Layer>), String>> {
    match kind {
        GearKind::PinWheel => Some(lantern::stacked(p)),
        GearKind::Face => Some(face::stacked(p)),
        _ => None,
    }
}
