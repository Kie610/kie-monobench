//! 歯車の輪郭(`cad.gear@1`)。平面の上に歯車の閉じた輪郭(`profile`)と線(`curves`)、参照の円
//! (`reference`。ピッチ円・基礎円・歯先円・歯底円、ラックはピッチ線。加工はなぞらない)、諸元(`gear`、
//! [`kmb_interchange::GearSpec`])を出す。輪郭はそのまま押し出し・2D 輪郭の加工・ポケット・レーザーに
//! 使える。ベルト車とロープ車の `profile` は加工用でなく軸断面で、ボディは軸のまわりに回して作る。
//! 厚さを付けた立体は歯車のボディ(`cad.gear_body@1`、[`body`])が輪郭を読んで作る。
//!
//! 置き方は文字と同じ: 平面(原点の平面・作業平面・平らな面)の座標 `x`・`y` か、スケッチの点
//! `anchor` からのずれに中心を置き、`phase` で 1 枚目の歯の向きを回す。
//!
//! 区間の名前(押し出した面の名前の元): `t<i>:r<k>`・`t<i>:l<k>`(i 枚目の歯の右・左の歯面の k 番目の
//! 円弧。歯を外へ向けて見た右と左)、`t<i>:rfillet`・`t<i>:rneck`・`t<i>:rround`(歯底の丸み・基礎円
//! より内の線・歯先の丸み)、`t<i>:tip`(歯先)、`t<i>:root`(i 枚目と次の歯の間の歯底)、`bore`(軸の
//! 穴)。歯数を減らして消えた歯の面を指していた後ろの機能は、参照切れで止まる(別の歯へ付け替えない)。
//! 内歯車は外径の円(`rim`)と、歯の輪郭の穴で作る。内向きの歯の先が `tip`、大径の歯底が `root`。
//! サイクロイドの歯形では `t<i>:rneck` が歯元の半径の線、相手がピン車なら `t<i>:rfillet` が歯溝の底の
//! ピンの半円。ピン車は円板 `disc` とピンの穴 `pin<i>`、フェース歯車は円板 `disc` で、ボディは層
//! ([`hub::Layer`])で作る(ピン車の 2 枚の円板は `disc_a`・`disc_b`、フェース歯車の歯は `t<i>:r`・`t<i>:l`・
//! `t<i>:tip`・`t<i>:heel`)。

pub mod body;
pub mod commands;
pub mod helical;
pub mod hub;
pub mod kinds;
pub mod mech;
pub mod mortise;
pub mod piece;
pub mod split;
pub mod tooth;

pub use body::{GEAR_BODY, GearBody, Part, SpokeSection};
pub use commands::{GEAR_ADD, GEAR_OUTLINE_ADD, GearCommands};
pub use kinds::pulley::VSection;
pub use kinds::sprocket::ChainSize;

use kmb_cad::plane::PlaneRef;
use kmb_cad::{Exprs, angle, count, expr_refs, length, output, rename};
use kmb_core::{
    Curves, Dim, EvalCtx, EvalError, Feature, FeatureId, InputRef, Outputs, Payload, Plane,
    PointId, Points, Profile, ProfileEdge, ProfileLoop, Region, Registry, Segment,
};
use kmb_interchange::gear::ToothForm;
use kmb_interchange::{GEAR_OUTPUT, GearAxis, GearKind, GearSpec, Mechanism, Turn};
use serde::{Deserialize, Serialize};

pub const GEAR: &str = "cad.gear@1";

/// 参照の円や線を入れる出力の名前。
pub const REFERENCE_OUTPUT: &str = "reference";
/// 相手の部品(駆動車・つめ)をボディへ渡す出力の名前([`MateParts`])。
pub const MATE_OUTPUT: &str = "mate";

/// 相手の部品の置いた形。`base` は `profile` の下に 1 段ずらして重ねる領域(駆動車の腕の円板)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MateParts {
    pub profile: Profile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Profile>,
}

impl Payload for MateParts {
    const TYPE: &'static str = "gear.mate@1";
}

/// がんぎ車と組むアンカーの輪郭(`Profile`)の出力。がんぎ車の時だけ出す。
pub const ANCHOR_OUTPUT: &str = "anchor";
/// 歯車のボディが空欄の歯幅を解決する長さの出力。
pub const DEFAULT_WIDTH_OUTPUT: &str = "default_width";

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// ラックの長さの決め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RackSize {
    /// 歯数 × 円ピッチ
    #[default]
    Teeth,
    /// 指定した全長に入るだけの歯
    Length,
}

/// ウェブの形。円板は軽くする穴、腕はリムとボスをつなぐ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebForm {
    #[default]
    Disk,
    Spokes,
}

/// 腕の中心線。曲がりは一つの円弧で指定する。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpokeCurve {
    #[default]
    Straight,
    Curved,
}

/// 歯車の輪郭の機能のデータ。例: `{"plane": {"kind": "xy"}, "module": "2 mm", "teeth": "20"}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gear {
    #[serde(default, skip_serializing_if = "is_default")]
    pub kind: GearKind,
    /// 置く平面(原点の平面・平らな面・作業平面。`anchor` があれば、そのスケッチの平面を使う)
    #[serde(default = "plane_default")]
    pub plane: PlaneRef,
    #[serde(default = "module_default")]
    pub module: String,
    #[serde(default = "teeth_default")]
    pub teeth: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub rack_size: RackSize,
    /// ラックの全長(長さで指定する時に必須)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rack_length: Option<String>,
    /// ラックの歯底から背までの厚さ(空なら 2 × モジュール)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rack_back: Option<String>,
    #[serde(default = "pressure_default")]
    pub pressure_angle: String,
    /// 歯すじのねじれ角(空なら 0 = 平歯車)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helix_angle: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub hand: kmb_interchange::gear::Hand,
    /// 転位係数(空なら 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_shift: Option<String>,
    /// 遊び(相手との組の、ピッチ円の上の円周方向の遊び。この歯車の歯厚は半分だけ減らす。空なら 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backlash: Option<String>,
    /// 歯先の丸みの半径の係数(モジュールに対する割合。空なら 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_round: Option<String>,
    /// 歯底の丸みの半径の係数(空なら基準ラックの 0.38)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_round: Option<String>,
    /// 軸の穴の径(空か 0 なら穴なし)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bore: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulley_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulley_width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crown_height: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove_count: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove_angle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove_top_width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove_depth: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rope_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flange_height: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub v_section: VSection,

    /// 歯形の曲線(外歯の平歯車だけ。サイクロイドは相手の歯数で歯末を決める)
    #[serde(default, skip_serializing_if = "is_default")]
    pub tooth_form: ToothForm,
    /// サイクロイドの歯形で、相手がピン車(歯面をピンの中心の線からピンの半径だけずらす)
    #[serde(default, skip_serializing_if = "is_default")]
    pub mate_pin: bool,
    /// かさ歯車とサイクロイドの歯形の相手の歯数(相手がピン車ならピンの数)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate_teeth: Option<String>,
    /// ピン車とフェース歯車の円板の径・厚さ(空なら種類ごとの既定)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_thickness: Option<String>,
    /// ピン車の円板の間のピンの長さ(空なら 12 mm)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_length: Option<String>,
    /// フェース歯車の歯の半径の向きの長さ(空なら 2 × モジュール)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooth_length: Option<String>,
    /// かさ歯車の軸の交わる角(空なら 90 deg)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft_angle: Option<String>,

    /// 鎖の呼び。鎖車の時だけ使う。
    #[serde(default, skip_serializing_if = "is_default")]
    pub chain: ChainSize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_pitch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roller_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_inner_width: Option<String>,
    /// がんぎ車の外径(空なら 60 mm)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escape_diameter: Option<String>,
    /// がんぎ車の歯の前の面の傾き(空なら 15 deg)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escape_rake: Option<String>,
    /// がんぎ車の歯先の衝撃面の長さ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escape_impulse: Option<String>,
    /// がんぎ車の歯の根の幅
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escape_root_width: Option<String>,
    /// アンカーが抱える歯の数(空なら 7.5)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embraced: Option<String>,
    /// アンカーの爪の幅
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pallet_width: Option<String>,
    /// アンカーの持ち上げの角(空なら 2 deg)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift: Option<String>,
    /// アンカーの支点の穴の径
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot_hole: Option<String>,
    /// アンカーの振り竿の穴の径
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crutch_hole: Option<String>,
    /// 軽くする穴の数(空か 0 なら穴なし)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightening_count: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightening_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightening_circle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub keyway: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_depth: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub web_form: WebForm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoke_count: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoke_root_width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoke_tip_width: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub spoke_curve: SpokeCurve,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoke_curve_angle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoke_root_round: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rim_width: Option<String>,
    /// ゼネバ車・カウントホイール・つめ車の欄(空なら種類ごとの既定)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_count: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive_radius: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_radius: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike_angle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel_diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notch_depth: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notch_width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooth_height: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_angle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pawl_length: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pawl_width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pawl_hole: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot_angle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot_distance: Option<String>,
    /// カウントホイールの打つ数の並び(「1,2,3」。空なら 1 から 12)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<String>,
    /// つめ車が止める向き
    #[serde(default, skip_serializing_if = "is_default")]
    pub locks: Turn,
    /// 内歯車の輪の外径(内歯車では必須)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_diameter: Option<String>,
    /// ウォームの条数(ホイールは相手のウォームの。空なら 1)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts: Option<String>,
    /// ウォームのピッチ円の径(ホイールは相手のウォームの。空ならモジュールの 10 倍)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worm_diameter: Option<String>,
    /// ウォームの長さ(空なら円ピッチの 6 倍)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worm_length: Option<String>,
    /// 中心。平面の座標(`anchor` があれば、その点からのずれ)
    #[serde(default = "zero")]
    pub x: String,
    #[serde(default = "zero")]
    pub y: String,
    /// 1 枚目の歯の向き(平面の X から反時計回り。空なら 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// 中心の点のあるスケッチ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<FeatureId>,
    /// 中心の点(省くと、そのスケッチの単独の点のうち最初のもの)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_point: Option<PointId>,
}

fn module_default() -> String {
    "1 mm".into()
}

fn teeth_default() -> String {
    "20".into()
}

fn pressure_default() -> String {
    "20 deg".into()
}

fn plane_default() -> PlaneRef {
    PlaneRef::OriginXy
}

fn zero() -> String {
    "0 mm".into()
}

impl Default for Gear {
    fn default() -> Self {
        Gear {
            kind: GearKind::default(),
            plane: plane_default(),
            module: module_default(),
            teeth: teeth_default(),
            rack_size: RackSize::default(),
            rack_length: None,
            rack_back: None,
            pressure_angle: pressure_default(),
            helix_angle: None,
            hand: Default::default(),
            profile_shift: None,
            backlash: None,
            tip_round: None,
            root_round: None,
            bore: None,
            pulley_diameter: None,
            pulley_width: None,
            crown_height: None,
            groove_count: None,
            groove_angle: None,
            groove_top_width: None,
            groove_depth: None,
            rope_diameter: None,
            flange_height: None,
            v_section: VSection::default(),
            tooth_form: ToothForm::default(),
            mate_pin: false,
            mate_teeth: None,
            disc_diameter: None,
            disc_thickness: None,
            pin_length: None,
            tooth_length: None,
            shaft_angle: None,
            chain: ChainSize::default(),
            chain_pitch: None,
            roller_diameter: None,
            chain_inner_width: None,
            escape_diameter: None,
            escape_rake: None,
            escape_impulse: None,
            escape_root_width: None,
            embraced: None,
            pallet_width: None,
            lift: None,
            pivot_hole: None,
            crutch_hole: None,
            lightening_count: None,
            lightening_diameter: None,
            lightening_circle: None,
            boss_diameter: None,
            keyway: false,
            key_width: None,
            key_depth: None,
            web_form: WebForm::Disk,
            spoke_count: None,
            spoke_root_width: None,
            spoke_tip_width: None,
            spoke_curve: SpokeCurve::Straight,
            spoke_curve_angle: None,
            spoke_root_round: None,
            rim_width: None,
            slot_count: None,
            drive_radius: None,
            pin_diameter: None,
            clearance: None,
            lock_radius: None,
            strike_angle: None,
            wheel_diameter: None,
            notch_depth: None,
            notch_width: None,
            tooth_height: None,
            face_angle: None,
            pawl_length: None,
            pawl_width: None,
            pawl_hole: None,
            pivot_angle: None,
            pivot_distance: None,
            counts: None,
            locks: Turn::default(),
            outer_diameter: None,
            starts: None,
            worm_diameter: None,
            worm_length: None,
            x: zero(),
            y: zero(),
            phase: None,
            anchor: None,
            anchor_point: None,
        }
    }
}

impl Exprs for Gear {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        let mut v = vec![
            &mut self.module,
            &mut self.teeth,
            &mut self.pressure_angle,
            &mut self.x,
            &mut self.y,
        ];
        v.extend(
            [
                &mut self.rack_length,
                &mut self.rack_back,
                &mut self.helix_angle,
                &mut self.profile_shift,
                &mut self.backlash,
                &mut self.tip_round,
                &mut self.root_round,
                &mut self.bore,
                &mut self.lightening_count,
                &mut self.lightening_diameter,
                &mut self.lightening_circle,
                &mut self.boss_diameter,
                &mut self.key_width,
                &mut self.key_depth,
                &mut self.spoke_count,
                &mut self.spoke_root_width,
                &mut self.spoke_tip_width,
                &mut self.spoke_curve_angle,
                &mut self.spoke_root_round,
                &mut self.rim_width,
                &mut self.outer_diameter,
                &mut self.starts,
                &mut self.worm_diameter,
                &mut self.worm_length,
                &mut self.phase,
                &mut self.pulley_diameter,
                &mut self.pulley_width,
                &mut self.crown_height,
                &mut self.groove_count,
                &mut self.groove_angle,
                &mut self.groove_top_width,
                &mut self.groove_depth,
                &mut self.rope_diameter,
                &mut self.flange_height,
                &mut self.chain_pitch,
                &mut self.roller_diameter,
                &mut self.chain_inner_width,
                &mut self.slot_count,
                &mut self.drive_radius,
                &mut self.pin_diameter,
                &mut self.clearance,
                &mut self.lock_radius,
                &mut self.strike_angle,
                &mut self.wheel_diameter,
                &mut self.notch_depth,
                &mut self.notch_width,
                &mut self.tooth_height,
                &mut self.face_angle,
                &mut self.pawl_length,
                &mut self.pawl_width,
                &mut self.pawl_hole,
                &mut self.pivot_angle,
                &mut self.pivot_distance,
                &mut self.mate_teeth,
                &mut self.disc_diameter,
                &mut self.disc_thickness,
                &mut self.pin_length,
                &mut self.tooth_length,
                &mut self.shaft_angle,
                &mut self.escape_diameter,
                &mut self.escape_rake,
                &mut self.escape_impulse,
                &mut self.escape_root_width,
                &mut self.embraced,
                &mut self.pallet_width,
                &mut self.lift,
                &mut self.pivot_hole,
                &mut self.crutch_hole,
            ]
            .into_iter()
            .flatten(),
        );
        v
    }
}

/// 空でない式の欄の中身。
fn given(src: &Option<String>) -> Option<&str> {
    src.as_deref().filter(|s| !s.trim().is_empty())
}

/// 単位の無い数の欄(係数)。空なら `default`。
fn ratio(
    ctx: &EvalCtx<'_>,
    src: &Option<String>,
    what: &str,
    default: f64,
) -> Result<f64, EvalError> {
    let Some(src) = given(src) else {
        return Ok(default);
    };
    let q = ctx.expr(src)?;
    if q.dim != Dim::NONE {
        return Err(EvalError::InvalidData(format!(
            "{what} `{src}` は単位の無い数にしてください(値: {q})"
        )));
    }
    Ok(q.value)
}

impl Gear {
    fn chain_dimensions(
        &self,
        ctx: &EvalCtx<'_>,
    ) -> Result<Option<kinds::sprocket::Chain>, EvalError> {
        if self.kind != GearKind::Sprocket {
            return Ok(None);
        }
        if let Some(chain) = self.chain.dimensions() {
            return Ok(Some(chain));
        }
        let read = |src: &Option<String>, what: &str| {
            let src = given(src)
                .ok_or_else(|| EvalError::InvalidData(format!("{what}を入力してください")))?;
            length(ctx, src, what)
        };
        let chain = kinds::sprocket::Chain {
            pitch: read(&self.chain_pitch, "鎖のピッチ")?,
            roller: read(&self.roller_diameter, "ローラーの径")?,
            inner_width: read(&self.chain_inner_width, "鎖の内幅")?,
        }
        .validate()
        .map_err(EvalError::InvalidData)?;
        Ok(Some(chain))
    }

    fn normal_params(&self, ctx: &EvalCtx<'_>) -> Result<kinds::Params, EvalError> {
        let len = |src: &Option<String>, what: &str, default: f64| {
            given(src).map_or(Ok(default), |s| length(ctx, s, what))
        };
        let optional_len =
            |src: &Option<String>, what: &str| given(src).map(|s| length(ctx, s, what)).transpose();
        let diameter = if self.kind.is_pulley() {
            len(&self.pulley_diameter, "ピッチ円の径", 100.0)?
        } else {
            100.0
        };
        let width = if self.kind.is_pulley() {
            len(&self.pulley_width, "幅", 30.0)?
        } else {
            30.0
        };
        let bore = if self.kind.is_pulley() {
            len(&self.bore, "軸の穴の径", 0.0)?
        } else {
            0.0
        };
        let pulley = if matches!(self.kind, GearKind::FlatPulley | GearKind::VPulley) {
            Some(kinds::pulley::Pulley {
                diameter,
                width,
                bore,
                crown: len(&self.crown_height, "中高の高さ", 0.0)?,
                grooves: given(&self.groove_count)
                    .map_or(Ok(1), |s| count(ctx, s))
                    .and_then(|n| {
                        u32::try_from(n)
                            .map_err(|_| EvalError::InvalidData("溝の数が大きすぎます".into()))
                    })?,
                section: self.v_section,
                angle: given(&self.groove_angle)
                    .map(|s| angle(ctx, s, "溝の角"))
                    .transpose()?,
                top_width: optional_len(&self.groove_top_width, "溝の上の幅")?,
                depth: optional_len(&self.groove_depth, "溝の深さ")?,
            })
        } else {
            None
        };
        let sheave = if self.kind == GearKind::RopeSheave {
            Some(kinds::sheave::Sheave {
                diameter,
                width,
                bore,
                rope: len(&self.rope_diameter, "ロープの径", 10.0)?,
                flange: len(&self.flange_height, "縁の高さ", 3.0)?,
            })
        } else {
            None
        };

        let module = length(ctx, &self.module, "モジュール")?;
        let rack_length = if self.kind == GearKind::Rack && self.rack_size == RackSize::Length {
            let source = given(&self.rack_length)
                .ok_or_else(|| EvalError::InvalidData("ラックの長さを入力してください".into()))?;
            Some(length(ctx, source, "ラックの長さ")?)
        } else {
            None
        };
        let teeth = match rack_length {
            Some(value) => {
                kinds::rack::teeth_for_length(module, value).map_err(EvalError::InvalidData)?
            }
            None => u32::try_from(count(ctx, &self.teeth)?)
                .map_err(|_| EvalError::InvalidData("歯数が大きすぎます".into()))?,
        };
        let worm = if matches!(self.kind, GearKind::Worm | GearKind::WormWheel) {
            let starts = given(&self.starts).map_or(Ok(1), |s| count(ctx, s))?;
            let starts = u32::try_from(starts)
                .ok()
                .filter(|n| (1..=10).contains(n))
                .ok_or_else(|| {
                    EvalError::InvalidData("条数は 1 から 10 までの整数にしてください".into())
                })?;
            let empty = kinds::worm::Worm::default_for(module);
            Some(kinds::worm::Worm {
                starts,
                diameter: len(
                    &self.worm_diameter,
                    "ウォームのピッチ円の径",
                    empty.diameter,
                )?,
                length: len(&self.worm_length, "ウォームの長さ", empty.length)?,
            })
        } else {
            None
        };
        let geneva = if self.kind == GearKind::Geneva {
            let slots = ratio(ctx, &self.slot_count, "溝の数", 4.0)?;
            if !slots.is_finite()
                || (slots - slots.round()).abs() > 1e-9
                || !(3.0..=12.0).contains(&slots)
            {
                return Err(EvalError::InvalidData(
                    "溝の数は 3 から 12 までの整数にしてください".into(),
                ));
            }
            Some(kinds::geneva::Geneva {
                slots: slots.round() as u32,
                drive_radius: len(&self.drive_radius, "駆動ピンの半径", 20.0)?,
                pin_diameter: len(&self.pin_diameter, "ピンの径", 5.0)?,
                clearance: len(&self.clearance, "すき間", 0.2)?,
                lock_radius: optional_len(&self.lock_radius, "止める円板の半径")?,
            })
        } else {
            None
        };
        let count_wheel = if self.kind == GearKind::CountWheel {
            let defaults = kinds::count_wheel::CountWheel::default();
            Some(kinds::count_wheel::CountWheel {
                counts: match given(&self.counts) {
                    Some(src) => {
                        kinds::count_wheel::parse_counts(src).map_err(EvalError::InvalidData)?
                    }
                    None => defaults.counts,
                },
                strike_angle: given(&self.strike_angle)
                    .map_or(Ok(defaults.strike_angle), |s| angle(ctx, s, "1 打の角"))?,
                diameter: len(&self.wheel_diameter, "外径", defaults.diameter)?,
                depth: len(&self.notch_depth, "刻みの深さ", defaults.depth)?,
                width: len(&self.notch_width, "刻みの幅", defaults.width)?,
            })
        } else {
            None
        };
        let ratchet = if self.kind == GearKind::Ratchet {
            let defaults = kinds::ratchet::Ratchet::default();
            Some(kinds::ratchet::Ratchet {
                teeth: defaults.teeth,
                diameter: len(&self.wheel_diameter, "外径", defaults.diameter)?,
                height: len(&self.tooth_height, "歯の高さ", defaults.height)?,
                face_angle: given(&self.face_angle)
                    .map_or(Ok(defaults.face_angle), |s| angle(ctx, s, "押す面の傾き"))?,
                locks: self.locks,
                pawl: kinds::ratchet::Pawl {
                    length: optional_len(&self.pawl_length, "つめの長さ")?,
                    width: optional_len(&self.pawl_width, "つめの幅")?,
                    hole: optional_len(&self.pawl_hole, "支点の穴の径")?,
                    pivot_angle: given(&self.pivot_angle)
                        .map(|s| angle(ctx, s, "支点の向き"))
                        .transpose()?,
                    pivot_distance: optional_len(&self.pivot_distance, "支点の距離")?,
                },
            })
        } else {
            None
        };
        let bevel = if self.kind == GearKind::Bevel {
            Some(kinds::bevel::Bevel {
                mate_teeth: given(&self.mate_teeth)
                    .map_or(Ok(20), |s| count(ctx, s))
                    .and_then(|n| {
                        u32::try_from(n)
                            .map_err(|_| EvalError::InvalidData("相手の歯数が大きすぎます".into()))
                    })?,
                shaft_angle: given(&self.shaft_angle)
                    .map_or(Ok(std::f64::consts::FRAC_PI_2), |s| {
                        angle(ctx, s, "軸の交わる角")
                    })?,
            })
        } else {
            None
        };
        if self.tooth_form == ToothForm::Cycloid && self.kind != GearKind::External {
            return Err(EvalError::InvalidData(
                "サイクロイドの歯形は平歯車で指定してください".into(),
            ));
        }
        let cycloid = if self.kind == GearKind::External && self.tooth_form == ToothForm::Cycloid {
            let mate_teeth = given(&self.mate_teeth)
                .map_or(Ok(20), |s| count(ctx, s))
                .and_then(|n| {
                    u32::try_from(n)
                        .map_err(|_| EvalError::InvalidData("相手の歯数が大きすぎます".into()))
                })?;
            let pin_diameter = if self.mate_pin {
                Some(len(
                    &self.pin_diameter,
                    "ピンの径",
                    kinds::lantern::default_pin(module),
                )?)
            } else {
                None
            };
            Some(tooth::cycloid::Mate {
                mate_teeth,
                pin_diameter,
            })
        } else {
            None
        };
        let lantern = if self.kind == GearKind::PinWheel {
            let d = kinds::lantern::Lantern::defaults(module, teeth);
            let pin_diameter = len(&self.pin_diameter, "ピンの径", d.pin_diameter)?;
            Some(kinds::lantern::Lantern {
                pin_diameter,
                disc_diameter: optional_len(&self.disc_diameter, "円板の径")?
                    .unwrap_or(module * teeth as f64 + pin_diameter + 2.0 * module),
                disc_thickness: len(&self.disc_thickness, "円板の厚さ", d.disc_thickness)?,
                pin_length: len(&self.pin_length, "ピンの長さ", d.pin_length)?,
            })
        } else {
            None
        };
        let face = if self.kind == GearKind::Face {
            let d = kinds::face::Face::defaults(module, teeth);
            let tooth_length = len(&self.tooth_length, "歯の長さ", d.tooth_length)?;
            Some(kinds::face::Face {
                tooth_length,
                tooth_height: len(&self.tooth_height, "歯の高さ", d.tooth_height)?,
                disc_diameter: optional_len(&self.disc_diameter, "円板の径")?
                    .unwrap_or(module * teeth as f64 + tooth_length + 2.0 * module),
                disc_thickness: len(&self.disc_thickness, "円板の厚さ", d.disc_thickness)?,
            })
        } else {
            None
        };
        Ok(kinds::Params {
            cycloid,
            lantern,
            face,
            worm,
            addendum: 1.0,
            geneva,
            count_wheel,
            ratchet,
            bevel,
            module,
            teeth,
            pressure_angle: angle(ctx, &self.pressure_angle, "圧力角")?,
            profile_shift: ratio(ctx, &self.profile_shift, "転位係数", 0.0)?,
            backlash: given(&self.backlash).map_or(Ok(0.0), |s| length(ctx, s, "遊び"))?,
            tip_round: ratio(ctx, &self.tip_round, "歯先の丸み", 0.0)?,
            root_round: ratio(ctx, &self.root_round, "歯底の丸み", kinds::ROOT_ROUND)?,
            pulley,
            sheave,
            chain: self.chain_dimensions(ctx)?,
            escapement: self.escapement(ctx)?,
            rack_length,
            rack_back: if self.kind == GearKind::Rack {
                given(&self.rack_back)
                    .map(|s| length(ctx, s, "背の厚さ"))
                    .transpose()?
            } else {
                None
            },
        })
    }

    fn escapement(
        &self,
        ctx: &EvalCtx<'_>,
    ) -> Result<Option<kinds::escapement::Escapement>, EvalError> {
        if self.kind != GearKind::EscapeWheel {
            return Ok(None);
        }
        let d = kinds::escapement::Escapement::default();
        let len =
            |src: &Option<String>, what: &str| given(src).map(|s| length(ctx, s, what)).transpose();
        let deg = |src: &Option<String>, what: &str, default: f64| {
            given(src).map_or(Ok(default), |s| angle(ctx, s, what))
        };
        Ok(Some(kinds::escapement::Escapement {
            diameter: len(&self.escape_diameter, "外径")?.unwrap_or(d.diameter),
            rake: deg(&self.escape_rake, "歯の前の面の傾き", d.rake)?,
            impulse: len(&self.escape_impulse, "衝撃面の長さ")?,
            root_width: len(&self.escape_root_width, "歯の根の幅")?,
            embraced: ratio(ctx, &self.embraced, "抱える歯の数", d.embraced)?,
            pallet_width: len(&self.pallet_width, "爪の幅")?,
            lift: deg(&self.lift, "持ち上げの角", d.lift)?,
            pivot_hole: len(&self.pivot_hole, "支点の穴の径")?,
            crutch_hole: len(&self.crutch_hole, "振り竿の穴の径")?,
        }))
    }

    /// ねじれ角。ウォームとホイールは欄を使わず、ウォームの進み角。
    fn helix_angle(&self, ctx: &EvalCtx<'_>) -> Result<f64, EvalError> {
        if self.is_worm() {
            let p = self.normal_params(ctx)?;
            let w = p.worm.expect("ウォームの種類は値を持つ");
            return Ok(kinds::worm::lead_angle(p.module, w.starts, w.diameter));
        }
        given(&self.helix_angle).map_or(Ok(0.0), |s| angle(ctx, s, "ねじれ角"))
    }

    fn is_worm(&self) -> bool {
        matches!(self.kind, GearKind::Worm | GearKind::WormWheel)
    }

    fn params(&self, ctx: &EvalCtx<'_>) -> Result<kinds::Params, EvalError> {
        let normal = self.normal_params(ctx)?;
        if normal.backlash != 0.0
            && !matches!(
                self.kind,
                GearKind::External | GearKind::Internal | GearKind::Rack | GearKind::Bevel
            )
        {
            return Err(EvalError::InvalidData(
                "遊びはインボリュートの外歯・内歯・ラック・かさ歯車に指定してください".into(),
            ));
        }
        let beta = self.helix_angle(ctx)?;
        if self.is_worm() {
            return Ok(normal);
        }
        if !matches!(self.kind, GearKind::External | GearKind::Internal) {
            if beta != 0.0 || self.hand != kmb_interchange::gear::Hand::Right {
                return Err(EvalError::InvalidData(
                    "ねじれ角と向きは外歯か内歯の歯車に指定してください".into(),
                ));
            }
            return Ok(normal);
        }
        helical::transverse(&normal, beta).map_err(EvalError::InvalidData)
    }

    /// 置く平面と中心(平面の座標)。
    fn origin(&self, ctx: &EvalCtx<'_>) -> Result<(Plane, [f64; 2]), EvalError> {
        let offset = [
            length(ctx, &self.x, "中心 x")?,
            length(ctx, &self.y, "中心 y")?,
        ];
        let Some(sketch) = self.anchor else {
            return Ok((self.plane(ctx)?, offset));
        };
        let sol = Points::from_value(ctx.output(sketch, "points")?)
            .ok_or_else(|| EvalError::InvalidData(format!("{sketch} はスケッチではありません")))?;
        let plane = sol.plane;
        let point = match self.anchor_point {
            Some(p) => p,
            None => *sol.lone.first().ok_or_else(|| {
                EvalError::InvalidData(
                    "中心の点がありません(スケッチに、線や円に使っていない点を描いてください)"
                        .into(),
                )
            })?,
        };
        let p = sol.points.get(&point).ok_or_else(|| {
            EvalError::InvalidData(format!("中心の点 {point} がスケッチにありません"))
        })?;
        Ok((plane, [p[0] + offset[0], p[1] + offset[1]]))
    }

    /// 置く平面。原点の平面と作業平面は X・Y の向きもそのまま使い、平らな面は面の点と法線から
    /// 決める(X の向きは法線から決まる向き。寸法を変えて面が動いても座標が面の形に引きずられない)。
    fn plane(&self, ctx: &EvalCtx<'_>) -> Result<Plane, EvalError> {
        Ok(match &self.plane {
            PlaneRef::OriginXy => Plane::XY,
            PlaneRef::OriginYz => Plane::YZ,
            PlaneRef::OriginZx => Plane::ZX,
            PlaneRef::Datum { feature } => kmb_interchange::datum_plane(ctx, *feature)?,
            PlaneRef::Vector => {
                return Err(EvalError::InvalidData(
                    "置く平面を選んでください(原点の平面・平らな面・作業平面)".into(),
                ));
            }
            face => {
                let (point, normal) = face
                    .resolve(ctx, "置く平面")?
                    .expect("平らな面は点と法線になる");
                Plane::from_point_normal(point, normal)
            }
        })
    }
}

impl Feature for Gear {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut out = match self.anchor {
            Some(s) => vec![output(s, "points")],
            None => self.plane.inputs(),
        };
        let mut active = self.clone();
        if self.kind != GearKind::External {
            active.rim_width = None;
        }
        if self.kind != GearKind::External || self.web_form != WebForm::Spokes {
            active.spoke_count = None;
            active.spoke_root_width = None;
            active.spoke_tip_width = None;
            active.spoke_curve_angle = None;
            active.spoke_root_round = None;
        } else if self.spoke_curve == SpokeCurve::Straight {
            active.spoke_curve_angle = None;
        }
        for i in expr_refs(&active)? {
            if !out.contains(&i) {
                out.push(i);
            }
        }
        Ok(out)
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let params = self.params(ctx)?;
        let normal = self.normal_params(ctx)?;
        let beta = self.helix_angle(ctx)?;
        if self.hand == kmb_interchange::gear::Hand::Both {
            return Err(EvalError::InvalidData(
                "ねじれの向きは右か左を選んでください。やまばはボディの欄で選びます".into(),
            ));
        }
        if beta != 0.0 && params.cycloid.is_some() {
            return Err(EvalError::InvalidData(
                "ねじれ角はインボリュートの歯形で指定してください".into(),
            ));
        }
        if beta != 0.0
            && !self.is_worm()
            && !matches!(self.kind, GearKind::External | GearKind::Internal)
        {
            return Err(EvalError::InvalidData(
                "ねじれ角は外歯か内歯の歯車に指定してください".into(),
            ));
        }
        let phase = given(&self.phase).map_or(Ok(0.0), |s| angle(ctx, s, "回す角"))?;
        let bore = given(&self.bore).map_or(Ok(0.0), |s| length(ctx, s, "軸の穴の径"))?;
        if self.kind == GearKind::Worm && bore != 0.0 {
            return Err(EvalError::InvalidData(
                "ウォームに軸の穴は付けられません".into(),
            ));
        }
        if self.kind == GearKind::Rack && bore != 0.0 {
            return Err(EvalError::InvalidData(
                "ラックに軸の穴は付けられません".into(),
            ));
        }
        let (plane, center) = self.origin(ctx)?;
        let bevel_cone = if self.kind == GearKind::Bevel {
            Some(kinds::bevel::cone(&params).map_err(EvalError::InvalidData)?)
        } else {
            None
        };
        let shape = kinds::outline(self.kind, &params).map_err(EvalError::InvalidData)?;
        let root = shape
            .reference
            .iter()
            .find(|(n, _, _)| *n == "root")
            .map_or(f64::INFINITY, |(_, _, r)| *r);
        if bore < 0.0 {
            return Err(EvalError::InvalidData(
                "軸の穴の径は 0 以上にしてください".into(),
            ));
        }
        let internal = self.kind == GearKind::Internal;
        if internal && bore > 0.0 {
            return Err(EvalError::InvalidData(
                "内歯車には軸の穴の径を指定できません。輪の外径を指定してください".into(),
            ));
        }
        let bore_limit = if let Some(chain) = params.chain {
            let d =
                kinds::sprocket::dimensions(chain, params.teeth).map_err(EvalError::InvalidData)?;
            d.pitch_radius - d.seat_radius
        } else {
            root
        };
        if !internal && bore / 2.0 >= bore_limit {
            return Err(EvalError::InvalidData(format!(
                "軸の穴の径 {bore:.3} mm が歯底円の径 {:.3} mm 以上です",
                2.0 * bore_limit
            )));
        }
        let place = |e: &ProfileEdge| tooth::translate(&tooth::rotate(e, phase), center);
        let hole_count = ratio(ctx, &self.lightening_count, "軽くする穴の数", 0.0)?;
        if !hole_count.is_finite()
            || !(0.0..=1000.0).contains(&hole_count)
            || (hole_count - hole_count.round()).abs() > 1e-9
        {
            return Err(EvalError::InvalidData(
                "軽くする穴の数は 0 から 1000 までの整数にしてください".into(),
            ));
        }
        let optional_length =
            |src: &Option<String>, what| given(src).map(|s| length(ctx, s, what)).transpose();
        let spokes = if self.kind == GearKind::External && self.web_form == WebForm::Spokes {
            let count = ratio(ctx, &self.spoke_count, "腕の数", 5.0)?;
            if !count.is_finite()
                || !(3.0..=12.0).contains(&count)
                || (count - count.round()).abs() > 1e-9
            {
                return Err(EvalError::InvalidData(
                    "腕の数は 3 から 12 までの整数にしてください".into(),
                ));
            }
            let boss_radius =
                optional_length(&self.boss_diameter, "ボスの外径")?.unwrap_or(0.0) / 2.0;
            let root_width = optional_length(&self.spoke_root_width, "付け根の幅")?
                .unwrap_or(0.9 * boss_radius * (std::f64::consts::PI / count).sin());
            Some(hub::spokes::Params {
                count: count.round() as u32,
                root_width,
                tip_width: optional_length(&self.spoke_tip_width, "先の幅")?
                    .unwrap_or(0.75 * root_width),
                angle: if self.spoke_curve == SpokeCurve::Curved {
                    given(&self.spoke_curve_angle)
                        .map_or(Ok(30f64.to_radians()), |s| angle(ctx, s, "曲がりの角"))?
                } else {
                    0.0
                },
                round: optional_length(&self.spoke_root_round, "付け根の丸み")?.unwrap_or(0.0),
            })
        } else {
            None
        };
        let hub_params = hub::Params {
            count: hole_count.round() as u32,
            hole_diameter: optional_length(&self.lightening_diameter, "軽くする穴の径")?
                .unwrap_or(0.0),
            circle_diameter: optional_length(&self.lightening_circle, "穴を並べる円の径")?
                .unwrap_or(0.0),
            boss_diameter: optional_length(&self.boss_diameter, "ボスの外径")?.unwrap_or(0.0),
            keyway: self.keyway,
            key_width: optional_length(&self.key_width, "キー溝の幅")?,
            key_depth: optional_length(&self.key_depth, "キー溝の深さ")?,
            rim_width: if self.kind == GearKind::External {
                optional_length(&self.rim_width, "リムの縁の幅")?.unwrap_or(0.0)
            } else {
                0.0
            },
            spokes,
        };
        let stacked = kinds::stacked(self.kind, &params)
            .transpose()
            .map_err(EvalError::InvalidData)?;
        let layer_top = stacked
            .as_ref()
            .map(|(_, layers)| layers.iter().map(|l| l.to).fold(0.0, f64::max));
        let layout = if let Some((region, layers)) = stacked {
            if hub_params != hub::Params::default() {
                return Err(EvalError::InvalidData(
                    "軽くする穴・ボス・キー溝は平歯車で指定してください".into(),
                ));
            }
            stacked_layout(region, layers, bore).placed(plane, phase, center)
        } else if shape.axial {
            if hub_params != hub::Params::default() {
                return Err(EvalError::InvalidData(
                    "軽くする穴・ボス・キー溝は平歯車で指定してください".into(),
                ));
            }
            let (sin, cos) = phase.sin_cos();
            let profile = Profile {
                plane: Plane {
                    origin: plane.to_world(center),
                    x_axis: [0, 1, 2].map(|i| plane.x_axis[i] * cos + plane.y_axis[i] * sin),
                    y_axis: plane.normal(),
                },
                regions: vec![Region {
                    outer: ProfileLoop { edges: shape.edges },
                    holes: Vec::new(),
                }],
            };
            hub::Layout {
                parts: hub::Parts {
                    rim: profile.clone(),
                    web: None,
                    boss: None,
                    spokes: None,
                    layers: Vec::new(),
                },
                profile,
            }
        } else {
            if self.kind == GearKind::Bevel {
            bevel_layout(ProfileLoop { edges: shape.edges }, root, bore, &hub_params)?
        } else if self.kind == GearKind::External {
            hub::layout(ProfileLoop { edges: shape.edges }, root, params.module, bore / 2.0, &hub_params)
                .map_err(EvalError::InvalidData)?
        } else {
            if hub_params != hub::Params::default() {
                return Err(EvalError::InvalidData("軽くする穴・ボス・キー溝は平歯車で指定してください".into()));
            }
            let outline = ProfileLoop { edges: shape.edges };
            let (outer, mut holes) = if internal {
                let src = given(&self.outer_diameter).ok_or_else(|| EvalError::InvalidData("内歯車では輪の外径を指定してください".into()))?;
                let diameter = length(ctx, src, "輪の外径")?;
                let minimum = 2.0 * root + 2.0 * params.module;
                if !diameter.is_finite() || diameter < minimum {
                    return Err(EvalError::InvalidData(format!("輪の外径は歯底円の径 + モジュールの 2 倍以上にしてください(最小の外径 {minimum:.3} mm)")));
                }
                let hole = ProfileLoop { edges: outline.edges.into_iter().rev().map(|mut e| { e.reversed = !e.reversed; e }).collect() };
                (ProfileLoop { edges: vec![ProfileEdge { curve: None, name: "rim".into(), segment: Segment::Circle { center: [0.0; 2], radius: diameter / 2.0 }, reversed: false }] }, vec![hole])
            } else { (outline, Vec::new()) };
            if !internal && bore > 0.0 {
                holes.push(ProfileLoop {
                    edges: vec![ProfileEdge { curve: None,
                        name: "bore".into(),
                        segment: Segment::Circle { center: [0.0; 2], radius: bore / 2.0 },
                        reversed: true,
                    }],
                });
            }
            // 内歯の穴とラック・鎖車の有限な輪郭を、分割せずボディへ渡す。
            let profile = Profile { plane: Plane::XY, regions: vec![Region { outer, holes }] };
            hub::Layout { parts: hub::Parts { rim: profile.clone(), web: None, boss: None, spokes: None, layers: Vec::new() }, profile }
        }.placed(plane, phase, center)
        };
        // がんぎ車のアンカーは回す角で回さず、支点を車の中心から平面の +Y に置く(回す角 0 で
        // 1 枚目の歯が入りの爪に止まった形)。
        let escape = if self.kind == GearKind::EscapeWheel {
            let values = params.escapement.unwrap_or_default();
            let d = kinds::escapement::dimensions(&values, params.teeth)
                .map_err(EvalError::InvalidData)?;
            let mut region = kinds::escapement::anchor(&params).map_err(EvalError::InvalidData)?;
            for ring in std::iter::once(&mut region.outer).chain(&mut region.holes) {
                for edge in &mut ring.edges {
                    *edge = tooth::translate(edge, center);
                }
            }
            Some((
                d,
                Profile {
                    plane,
                    regions: vec![region],
                },
            ))
        } else {
            None
        };
        let mut segments: Vec<Segment> = if shape.axial {
            let radius = shape
                .reference
                .iter()
                .find(|(name, _, _)| *name == "tip")
                .map_or(0.0, |(_, _, r)| *r);
            vec![Segment::Circle { center, radius }]
        } else {
            layout
                .profile
                .regions
                .iter()
                .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
                .flat_map(|ring| &ring.edges)
                .map(|e| e.segment.clone())
                .collect()
        };
        if let Some((_, anchor)) = &escape {
            segments.extend(
                anchor
                    .regions
                    .iter()
                    .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
                    .flat_map(|ring| &ring.edges)
                    .map(|e| e.segment.clone()),
            );
        }
        let mut reference: Vec<Segment> = shape
            .reference
            .iter()
            .map(|(_, c, r)| Segment::Circle {
                center: [c[0] + center[0], c[1] + center[1]],
                radius: *r,
            })
            .collect();
        reference.extend(shape.reference_lines.iter().map(|e| place(e).segment));
        let pitch_radius = shape
            .reference
            .iter()
            .find(|(n, _, _)| *n == "pitch")
            .map_or(0.0, |(_, _, r)| *r);
        let mechanism = match self.kind {
            GearKind::Geneva => params
                .geneva
                .map(|g| -> Result<Mechanism, EvalError> {
                    let d = g.dimensions().map_err(EvalError::InvalidData)?;
                    Ok(Mechanism::Geneva {
                        slots: g.slots,
                        drive_radius: g.drive_radius,
                        center_distance: d.center_distance,
                    })
                })
                .transpose()?,
            GearKind::CountWheel => params.count_wheel.as_ref().map(|w| Mechanism::CountWheel {
                counts: w.counts.clone(),
                strike_angle: w.strike_angle,
            }),
            GearKind::Ratchet => Some(Mechanism::Ratchet {
                teeth: params.teeth,
                locks: self.locks,
            }),
            _ => None,
        };
        let teeth = match &mechanism {
            Some(Mechanism::Geneva { slots, .. }) => *slots,
            Some(Mechanism::CountWheel { counts, .. }) => counts.len() as u32,
            Some(Mechanism::Ratchet { teeth, .. }) => *teeth,
            None if self.kind == GearKind::Worm => params.worm.map_or(1, |w| w.starts),
            None if shape.axial => 0,
            None => params.teeth,
        };
        let no_module = params.chain.is_some()
            || (shape.axial && !self.is_worm())
            || mechanism.is_some()
            || escape.is_some();
        // サイクロイド・ピン車・フェース歯車は圧力角を持たない(諸元は 0)
        let no_pressure =
            params.cycloid.is_some() || matches!(self.kind, GearKind::PinWheel | GearKind::Face);
        let spec = GearSpec {
            kind: self.kind,
            form: if params.cycloid.is_some() {
                ToothForm::Cycloid
            } else {
                ToothForm::Involute
            },
            module: if no_module { 0.0 } else { normal.module },
            // ウォームは軸方向、ホイールは軸に直角な断面のモジュール
            normal_module: beta != 0.0 && !self.is_worm(),
            pressure_angle: if no_module || no_pressure {
                0.0
            } else {
                normal.pressure_angle
            },
            teeth,
            profile_shift: if no_module { 0.0 } else { params.profile_shift },
            pitch_radius,
            axis: GearAxis {
                origin: plane.to_world(center),
                direction: plane.normal(),
                reference: plane.x_axis,
            },
            phase: phase + escape.as_ref().map_or(0.0, |(d, _)| d.first_tip),
            face_width: None,
            helix_angle: beta,
            hand: self.hand,
            cone_angle: bevel_cone.map_or(0.0, |(d, _)| d),
            mate_teeth: params
                .bevel
                .map(|b| b.mate_teeth)
                .or(params.cycloid.map(|c| c.mate_teeth))
                .unwrap_or(0),
            shaft_angle: params.bevel.map_or(0.0, |b| b.shaft_angle),
            chain_pitch: params.chain.map(|c| c.pitch),
            starts: params.worm.map_or(1, |w| w.starts),
            mechanism,
            escapement: escape
                .as_ref()
                .map(|(d, _)| kmb_interchange::gear::Escapement {
                    embraced: d.embrace * d.teeth as f64 / std::f64::consts::TAU,
                    pivot: plane.to_world([center[0], center[1] + d.pivot_distance]),
                }),
            pin_diameter: params
                .lantern
                .map(|l| l.pin_diameter)
                .or(params.cycloid.and_then(|c| c.pin_diameter)),
        };
        let default_width = match bevel_cone {
            // 層で作る種類は層の高さ(ボディは歯の幅の欄を使わない)
            _ if layer_top.is_some() => layer_top.unwrap_or_default(),
            // 円錐の距離の 1/3(これを超えると注意)
            Some((_, distance)) => distance / 3.0,
            None => match (params.chain, params.worm) {
                (Some(c), _) => c.default_width(),
                (None, Some(w)) if self.kind == GearKind::Worm => w.length,
                _ => 10.0,
            },
        };
        let mut out: Outputs = [
            (
                DEFAULT_WIDTH_OUTPUT.to_string(),
                kmb_core::Value::Scalar(kmb_core::Quantity::mm(default_width)),
            ),
            ("curves".to_string(), Curves { plane, segments }.to_value()),
            (
                REFERENCE_OUTPUT.to_string(),
                Curves {
                    plane,
                    segments: reference,
                }
                .to_value(),
            ),
            ("profile".to_string(), layout.profile.to_value()),
            (hub::PARTS_OUTPUT.to_string(), layout.parts.to_value()),
            (GEAR_OUTPUT.to_string(), spec.to_value()),
        ]
        .into();
        if let Some(mate) = &shape.mate {
            let place = |region: &Region| {
                let ring = |l: &ProfileLoop| ProfileLoop {
                    edges: l.edges.iter().map(place).collect(),
                };
                Profile {
                    plane,
                    regions: vec![Region {
                        outer: ring(&region.outer),
                        holes: region.holes.iter().map(ring).collect(),
                    }],
                }
            };
            let regions: Vec<Region> = mate.regions.iter().flat_map(|r| place(r).regions).collect();
            let profile = Profile { plane, regions };
            let parts = MateParts {
                profile: profile.clone(),
                base: mate.base.as_ref().map(place),
            };
            out.insert(mate.name.to_string(), profile.to_value());
            out.insert(MATE_OUTPUT.to_string(), parts.to_value());
        }
        let mut warnings = shape.warnings;
        if bevel_cone.is_some() {
            warnings.push(
                "かさ歯車の profile は外端の断面です。加工の 2D 輪郭には使わないでください".into(),
            );
        }
        if self.kind == GearKind::Worm {
            warnings.push(
                "ウォームの profile は軸を含む断面の参照です。押し出しや加工の 2D 輪郭には使わないでください"
                    .into(),
            );
        } else if shape.axial {
            warnings.push(
                "ベルト車とロープ車の profile は軸断面です。加工の 2D 輪郭には使わないでください"
                    .into(),
            );
        }
        if let Some((_, anchor)) = escape {
            out.insert(ANCHOR_OUTPUT.to_string(), anchor.to_value());
        }
        kmb_core::add_warnings(&mut out, warnings);
        Ok(out)
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        rename(self, old, new)
    }
}

/// 層で作る種類(ピン車・フェース歯車)の輪郭とボディの層。軸の穴は `profile` と円板の層(外の輪の
/// 名前が `disc` で始まる層)に開け、層ごとに名前の後ろをそろえる(`disc_a` の層は `bore_a`)。
fn stacked_layout(mut region: Region, mut layers: Vec<hub::Layer>, bore: f64) -> hub::Layout {
    let hole = |name: String| ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name,
            segment: Segment::Circle {
                center: [0.0; 2],
                radius: bore / 2.0,
            },
            reversed: true,
        }],
    };
    if bore > 0.0 {
        region.holes.push(hole("bore".into()));
        for layer in &mut layers {
            for r in &mut layer.profile.regions {
                let suffix = r
                    .outer
                    .edges
                    .first()
                    .and_then(|e| e.name.strip_prefix("disc"))
                    .map(str::to_string);
                if let Some(suffix) = suffix {
                    r.holes.push(hole(format!("bore{suffix}")));
                }
            }
        }
    }
    let profile = Profile {
        plane: Plane::XY,
        regions: vec![region],
    };
    hub::Layout {
        parts: hub::Parts {
            rim: profile.clone(),
            web: None,
            boss: None,
            spokes: None,
            layers,
        },
        profile,
    }
}

/// かさ歯車の外端の断面と、ボディの外端の面に付けるボス。軸の穴・軽くする穴・キー溝・腕は付けない
/// (ロフトの断面に穴を持てないため。軸の穴はボディの後に穴の機能で開ける)。
fn bevel_layout(
    outline: ProfileLoop,
    root: f64,
    bore: f64,
    hub: &hub::Params,
) -> Result<hub::Layout, EvalError> {
    if bore > 0.0 {
        return Err(EvalError::InvalidData(
            "かさ歯車には軸の穴の径を指定できません。ボディを作った後に穴の機能で開けてください"
                .into(),
        ));
    }
    let boss = hub.boss_diameter;
    if *hub
        != (hub::Params {
            boss_diameter: boss,
            ..hub::Params::default()
        })
    {
        return Err(EvalError::InvalidData(
            "かさ歯車に付けられるのはボスだけです(軽くする穴・キー溝・腕は平歯車で指定してください)"
                .into(),
        ));
    }
    if boss < 0.0 || boss / 2.0 >= root {
        return Err(EvalError::InvalidData(format!(
            "ボスの外径は 0 以上、外端の歯底円の径 {:.3} mm より小さくしてください",
            2.0 * root
        )));
    }
    let region = |outer: ProfileLoop| Profile {
        plane: Plane::XY,
        regions: vec![Region {
            outer,
            holes: Vec::new(),
        }],
    };
    let profile = region(outline);
    let boss = (boss > 0.0).then(|| {
        region(ProfileLoop {
            edges: vec![ProfileEdge {
                curve: None,
                name: "boss".into(),
                segment: Segment::Circle {
                    center: [0.0; 2],
                    radius: boss / 2.0,
                },
                reversed: false,
            }],
        })
    });
    Ok(hub::Layout {
        parts: hub::Parts {
            rim: profile.clone(),
            web: None,
            boss,
            spokes: None,
            layers: Vec::new(),
        },
        profile,
    })
}

/// 種類の一覧で名前の前に出す絵の名前(絵そのものは画面の絵の表が持つ)。種類を足す時は、ここに
/// 1 行と画面の絵の表に 1 つ足すと一覧に絵が出る。
pub fn kind_icon(kind: GearKind) -> &'static str {
    match kind {
        GearKind::External => "gearSpur",
        GearKind::Internal => "gearInternal",
        GearKind::Rack => "gearRack",
        GearKind::Bevel => "gearBevel",
        GearKind::Worm => "gearWorm",
        GearKind::WormWheel => "gearWormWheel",
        GearKind::Ratchet => "gearRatchet",
        GearKind::EscapeWheel => "gearEscape",
        GearKind::Sprocket => "gearSprocket",
        GearKind::Geneva => "gearGeneva",
        GearKind::CountWheel => "gearCount",
        GearKind::PinWheel => "gearLantern",
        GearKind::Face => "gearFace",
        GearKind::FlatPulley => "mechFlatPulley",
        GearKind::VPulley => "mechPulley",
        GearKind::RopeSheave => "mechSheave",
    }
}

pub fn register(reg: &mut Registry) {
    use kmb_core::Field;
    let kinds: Vec<(&str, &str)> = GearKind::ALL.iter().map(|k| (k.key(), k.label())).collect();
    let icons: Vec<(&str, &str)> = GearKind::ALL
        .iter()
        .map(|k| (k.key(), kind_icon(*k)))
        .collect();
    reg.register_described(
        kmb_core::Descriptor::new(GEAR, kmb_core::category::SKETCH, "歯車の輪郭")
            .role(kmb_interchange::role::kind::GEAR_OUTLINE)
            .icon("gears")
            .hint("平面の上に歯車の輪郭を置く。モジュールと歯数から歯の形を作り、押し出し・2D 輪郭の加工・レーザーにそのまま使える")
            .aliases("はぐるま gear ぎあ へいはぐるま spur いんぼりゅーと involute")
            .field(
                GearKind::ALL
                    .iter()
                    .filter(|k| !kinds::available(**k))
                    .fold(Field::choice("kind", "種類", &kinds).choice_icons(&icons), |f, k| {
                        f.hide_choice(k.key())
                    }),
            )
            .field(Field::expr("module", "モジュール").length().help("歯の大きさ。ねじれ角があれば歯直角のモジュール。ピッチ円の径 = モジュール × 歯数 / cos(ねじれ角)。ウォームは軸方向、ウォームホイールは軸に直角な断面のモジュール").only("kind", "external|internal|rack|bevel|worm|worm_wheel|pin_wheel|face", "external"))
            .field(Field::choice("rack_size", "ラックの長さの指定", &[("teeth", "歯数"), ("length", "長さ")]).only("kind", "rack", "external"))
            .field(Field::expr("teeth", "歯数").unitless().step(1.0, 1.0).help("ラックでは長さの指定が「歯数」の時だけ使う。ピン車はピンの数").only("kind", "external|internal|rack|bevel|sprocket|ratchet|escape_wheel|worm_wheel|pin_wheel|face", "external").and_only("rack_size", "teeth", "teeth"))
            .field(Field::opt_expr("rack_length", "ラックの長さ").length().help("歯を含む全長。円ピッチごとに入るだけの歯を並べる").only("kind", "rack", "external").and_only("rack_size", "length", "teeth"))
            .field(Field::opt_expr("rack_back", "背の厚さ").length().help("歯底から背の面まで。空ならモジュールの 2 倍").only("kind", "rack", "external"))
            .field(Field::choice("tooth_form", "歯形", &[("involute", "インボリュート"), ("cycloid", "サイクロイド")]).help("サイクロイドは古い時計の歯形。歯末を相手の歯数で決める").only("kind", "external", "external"))
            .field(Field::bool("mate_pin", "相手がピン車").help("歯面をピンの中心の線からピンの半径だけずらし、歯溝の底をピンの半円にする").only("kind", "external", "external").and_only("tooth_form", "cycloid", "involute"))
            .field(Field::expr("pressure_angle", "圧力角").angle().help("ふつうは 20 deg。ねじれ角を指定する時は歯直角の圧力角").only("kind", "external|internal|rack|bevel|worm|worm_wheel", "external").and_only("tooth_form", "involute", "involute"))
            .field(Field::opt_expr("profile_shift", "転位係数").unitless().help("空なら 0。正で外歯は厚く、内歯は薄くなり、歯先円と歯底円が外へ広がる。ウォームホイールは負にしてウォームとの隙間を作る").only("kind", "external|internal|bevel|worm_wheel", "external").and_only("tooth_form", "involute", "involute"))
            .field(Field::opt_expr("backlash", "遊び").length().help("相手と組んだ時の、ピッチ円の上の円周方向の遊び。空なら 0。この歯車の歯をピッチ円の上で遊びの半分だけ薄くするので、かみ合う 2 枚に同じ値を入れると組の遊びがこの値になる。ピッチ円の上の歯厚(転位なしなら円ピッチの半分)まで").only("kind", "external|internal|rack|bevel", "external").and_only("tooth_form", "involute", "involute"))
            .field(Field::opt_expr("mate_teeth", "相手の歯数").unitless().step(1.0, 3.0).help("かさ歯車とサイクロイドの歯形で使う(インボリュートの平歯車では使わない)。空なら 20。かさ歯車はピッチ円錐の角を、サイクロイドは歯末を転がる円(相手のピッチ円の半径の半分)を決める。相手がピン車ならピンの数").only("kind", "bevel|external", "external"))
            .field(Field::opt_expr("shaft_angle", "軸の交わる角").angle().help("2 つのかさ歯車の軸の間の角。空なら 90 deg").only("kind", "bevel", "external"))
            .field(Field::opt_expr("tip_round", "歯先の丸み").unitless().help("丸みの半径をモジュールに対する割合で。空なら 0").only("kind", "external|internal|rack|bevel", "external").and_only("tooth_form", "involute", "involute"))
            .field(Field::opt_expr("root_round", "歯底の丸み").unitless().help("丸みの半径をモジュールに対する割合で。空なら 0.38。相手がピン車の歯溝の底はピンの半円").only("kind", "external|internal|rack|bevel", "external"))
            .field(Field::opt_expr("bore", "軸の穴の径").length().only("kind", "external|sprocket|flat_pulley|v_pulley|rope_sheave|geneva|count_wheel|ratchet|escape_wheel|worm_wheel|pin_wheel|face", "external").help("空か 0 なら穴なし"))
            .field(Field::opt_expr("helix_angle", "ねじれ角").angle().help("空か 0 deg なら平歯車。0 deg 以上、90 deg 未満").only("kind", "external|internal", "external").and_only("tooth_form", "involute", "involute"))
            .field(Field::choice("hand", "ねじれの向き", &[("right", "右"), ("left", "左")]).only("kind", "external|internal|worm|worm_wheel", "external"))
            .field(Field::opt_expr("starts", "条数").unitless().step(1.0, 1.0).help("ウォームの歯すじの数。空なら 1。ウォームホイールは相手のウォームの条数").only("kind", "worm|worm_wheel", "external"))
            .field(Field::opt_expr("worm_diameter", "ウォームのピッチ円の径").length().help("空ならモジュールの 10 倍。進み角 = atan(モジュール × 条数 / この径)。ウォームホイールは相手のウォームの径").only("kind", "worm|worm_wheel", "external"))
            .field(Field::opt_expr("worm_length", "ウォームの長さ").length().help("空なら円ピッチの 6 倍").only("kind", "worm", "external"))
            .field(Field::expr("outer_diameter", "輪の外径").length().only("kind", "internal", "external").help("内歯車で必須。歯底円の径 + モジュールの 2 倍以上"))
            .field(Field::choice("web_form", "ウェブの形", &[("disk", "円板"), ("spokes", "腕")]).only("kind", "external", "external").help("腕は正のボスの外径が必要。軽くする穴とは同時に使わない"))
            .field(Field::opt_expr("spoke_count", "腕の数").unitless().step(1.0,3.0).only("kind","external","external").and_only("web_form","spokes","disk").help("空なら 5。3〜12 の整数"))
            .field(Field::opt_expr("spoke_root_width", "付け根の幅").length().only("kind","external","external").and_only("web_form","spokes","disk").help("空ならボスの外径と腕の数から決める。腕の中心線の始点で測る"))
            .field(Field::opt_expr("spoke_tip_width", "先の幅").length().only("kind","external","external").and_only("web_form","spokes","disk").help("空なら付け根の幅の 0.75 倍。中心線の終点で測る"))
            .field(Field::choice("spoke_curve", "腕の曲がり", &[("straight","まっすぐ"),("curved","曲がり")]).only("kind","external","external").and_only("web_form","spokes","disk"))
            .field(Field::opt_expr("spoke_curve_angle", "曲がりの角").angle().only("kind","external","external").and_only("web_form","spokes","disk").and_only("spoke_curve","curved","straight").help("中心線の円弧の角。空なら 30 deg、0 ならまっすぐ。符号で曲がる側を選ぶ"))
            .field(Field::opt_expr("spoke_root_round", "付け根の丸み").length().only("kind","external","external").and_only("web_form","spokes","disk").help("空か 0 なら無し。平面の輪郭で付け根をふくらませる半径"))
            .field(Field::opt_expr("rim_width", "リムの縁の幅").length().only("kind","external","external").help("空か 0 は追加補強無しで既存のモジュール 1 個分の帯を残す。正の値は歯底円から測る全帯幅で、そのまま使う"))
            .field(Field::opt_expr("lightening_count", "軽くする穴の数").unitless().step(1.0, 0.0).help("空か 0 なら穴なし").only("kind", "external", "external").and_only("web_form", "disk", "disk"))
            .field(Field::opt_expr("lightening_diameter", "軽くする穴の径").length().only("kind", "external", "external").and_only("web_form", "disk", "disk"))
            .field(Field::opt_expr("lightening_circle", "穴を並べる円の径").length().only("kind", "external", "external").and_only("web_form", "disk", "disk"))
            .field(Field::opt_expr("boss_diameter", "ボスの外径").length().help("空か 0 ならボスなし。かさ歯車は外端の面から頂点と逆の向きに付け、長さはボディの欄で決める").only("kind", "external|bevel", "external"))
            .field(Field::bool("keyway", "キー溝").only("kind", "external", "external"))
            .field(Field::opt_expr("key_width", "キー溝の幅").length().help("空なら軸の穴の径で表から選ぶ").only("kind", "external", "external"))
            .field(Field::opt_expr("key_depth", "キー溝の深さ").length().help("空なら軸の穴の径で表から選ぶ").only("kind", "external", "external"))
            .field(Field::opt_expr("pulley_diameter","ピッチ円の径").length().help("空なら 100 mm").only("kind","flat_pulley|v_pulley|rope_sheave","external"))
            .field(Field::opt_expr("pulley_width","幅").length().help("空なら 30 mm。ベルト車とロープ車の軸方向の幅").only("kind","flat_pulley|v_pulley|rope_sheave","external"))
            .field(Field::opt_expr("crown_height","中高の高さ").length().help("空なら 0 mm").only("kind","flat_pulley","external"))
            .field(Field::opt_expr("groove_count","溝の数").unitless().step(1.0,1.0).help("空なら 1").only("kind","v_pulley","external"))
            .field(Field::choice("v_section","溝の型",&[("A","A"),("B","B")]).only("kind","v_pulley","external"))
            .field(Field::opt_expr("groove_angle","溝の角").angle().help("空なら型とピッチ円の径から選ぶ").only("kind","v_pulley","external"))
            .field(Field::opt_expr("groove_top_width","溝の上の幅").length().help("空なら型のピッチの位置の幅から求める").only("kind","v_pulley","external"))
            .field(Field::opt_expr("groove_depth","溝の深さ").length().help("溝の上端から底まで。空なら型の寸法から求める").only("kind","v_pulley","external"))
            .field(Field::opt_expr("rope_diameter","ロープの径").length().help("空なら 10 mm").only("kind","rope_sheave","external"))
            .field(Field::opt_expr("flange_height","縁の高さ").length().help("空なら 3 mm。ロープの中心からの高さ").only("kind","rope_sheave","external"))
            .field(Field::opt_expr("slot_count", "溝の数").unitless().step(1.0, 3.0).help("空なら 4。3〜12 の整数。駆動車が 1 回りする間に 1 / 溝の数 回り送る").only("kind", "geneva", "external"))
            .field(Field::opt_expr("drive_radius", "駆動ピンの半径").length().help("空なら 20 mm。駆動車の軸からピンの中心まで。軸の間 = 駆動ピンの半径 / sin(180° / 溝の数)").only("kind", "geneva", "external"))
            .field(Field::opt_expr("pin_diameter", "ピンの径").length().help("ゼネバ車は空なら 5 mm で、溝の幅 = ピンの径 + すき間。ピン車と、相手がピン車のサイクロイドの歯車は空なら 0.45 × π × モジュール").only("kind", "geneva|pin_wheel|external", "external"))
            .field(Field::opt_expr("disc_diameter", "円板の径").length().help("空ならピン車はピッチ円の径 + ピンの径 + 2 × モジュール、フェース歯車は歯の外の端の径 + 2 × モジュール").only("kind", "pin_wheel|face", "external"))
            .field(Field::opt_expr("disc_thickness", "円板の厚さ").length().help("空なら 2 × モジュール").only("kind", "pin_wheel|face", "external"))
            .field(Field::opt_expr("pin_length", "ピンの長さ").length().help("2 枚の円板の間のピンの長さ。空なら 12 mm").only("kind", "pin_wheel", "external"))
            .field(Field::opt_expr("tooth_length", "歯の長さ").length().help("フェース歯車の歯の半径の向きの長さ。ピッチ円をはさんで並べる。空なら 2 × モジュール").only("kind", "face", "external"))
            .field(Field::opt_expr("clearance", "すき間").length().help("空なら 0.2 mm。溝の幅と、止める円板と凹みの間に足す").only("kind", "geneva", "external"))
            .field(Field::opt_expr("lock_radius", "止める円板の半径").length().help("空なら駆動ピンの半径 − ピンの径").only("kind", "geneva", "external"))
            .field(Field::text("counts", "打つ数の並び").help("空なら 1,2,3,…,12。i 番目の刻みは 1 打の角 × (1 から i までの打つ数の和) の所").only("kind", "count_wheel", "external"))
            .field(Field::opt_expr("strike_angle", "1 打の角").angle().help("空なら 360 deg / 78。打つ数の和 × 1 打の角は 360 deg 以下").only("kind", "count_wheel", "external"))
            .field(Field::opt_expr("wheel_diameter", "外径").length().help("空ならカウントホイールは 100 mm、つめ車は 50 mm").only("kind", "count_wheel|ratchet", "external"))
            .field(Field::opt_expr("notch_depth", "刻みの深さ").length().help("空なら 3 mm").only("kind", "count_wheel", "external"))
            .field(Field::opt_expr("notch_width", "刻みの幅").length().help("空なら 3 mm").only("kind", "count_wheel", "external"))
            .field(Field::opt_expr("tooth_height", "歯の高さ").length().help("つめ車は空なら 3 mm で、歯先円から歯底円まで。フェース歯車は空なら 2.5 × モジュールで、円板の上面から").only("kind", "ratchet|face", "external"))
            .field(Field::opt_expr("face_angle", "押す面の傾き").angle().help("空なら 10 deg。0 deg で半径の向き。正なら歯先が歯溝へ張り出し、つめが歯に食い込む").only("kind", "ratchet", "external"))
            .field(Field::choice("locks", "止める向き", &[("clockwise", "時計回りを止める"), ("counter_clockwise", "反時計回りを止める")]).only("kind", "ratchet", "external"))
            .field(Field::opt_expr("pawl_length", "つめの長さ").length().help("空なら外径の 0.3 倍。支点の中心からつめの先まで").only("kind", "ratchet", "external"))
            .field(Field::opt_expr("pawl_width", "つめの幅").length().help("空なら歯の高さ").only("kind", "ratchet", "external"))
            .field(Field::opt_expr("pawl_hole", "支点の穴の径").length().help("空ならつめの幅の半分").only("kind", "ratchet", "external"))
            .field(Field::opt_expr("pivot_angle", "支点の向き").angle().help("空なら、つめが押す面にほぼ直角で歯に当たらない所。車の中心から測る").only("kind", "ratchet", "external"))
            .field(Field::opt_expr("pivot_distance", "支点の距離").length().help("車の中心から支点まで。支点を上書きすると、つめの長さは支点から当たる点までになる").only("kind", "ratchet", "external"))
            .field(Field::opt_expr("escape_diameter", "外径").length().help("歯先の円の径。空なら 60 mm").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("escape_rake", "歯の前の面の傾き").angle().help("歯先での半径の線から歯の後ろへ倒す角。空なら 15 deg。0 deg 以上、45 deg 未満").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("escape_impulse", "衝撃面の長さ").length().help("歯先の斜めの面の長さ。空ならピッチの 0.25 倍").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("escape_root_width", "歯の根の幅").length().help("歯底の円の上で測る。空なら歯底の円の上のピッチの 0.3 倍").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("embraced", "抱える歯の数").unitless().step(0.5, 1.0).help("アンカーが抱える歯の数。空なら 7.5。支点は車の中心から 外径/2 ÷ cos(抱える角/2) の所").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("pallet_width", "爪の幅").length().help("空ならピッチの半分から逃げ(ピッチの 0.06 倍)を引いた値。ピッチの半分より小さくする").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("lift", "持ち上げの角").angle().help("爪の衝撃面がアンカーを回す角。空なら 2 deg").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("pivot_hole", "支点の穴の径").length().help("空なら外径の 0.05 倍、0 なら穴なし").only("kind", "escape_wheel", "external"))
            .field(Field::opt_expr("crutch_hole", "振り竿の穴の径").length().help("支点の上の柄の穴。空なら外径の 0.04 倍、0 なら穴なし").only("kind", "escape_wheel", "external"))
            .field(Field::choice("chain", "鎖の呼び", &ChainSize::CHOICES).only("kind", "sprocket", "external"))
            .field(Field::opt_expr("chain_pitch", "鎖のピッチ").length().only("kind", "sprocket", "external").and_only("chain", "manual", "40"))
            .field(Field::opt_expr("roller_diameter", "ローラーの径").length().only("kind", "sprocket", "external").and_only("chain", "manual", "40"))
            .field(Field::opt_expr("chain_inner_width", "鎖の内幅").length().only("kind", "sprocket", "external").and_only("chain", "manual", "40"))
            .field(
                Field::opt_output("anchor", "中心の点のスケッチ", "points")
                    .help("スケッチの単独の点に中心を合わせる。点は拘束で動かせる"),
            )
            .field(Field::expr("x", "中心 x").length().help("中心の点があれば、そこからのずれ。ラックはピッチ線の始点"))
            .field(Field::expr("y", "中心 y").length().help("ラックはピッチ線の始点"))
            .field(Field::opt_expr("phase", "回す角").angle().help("1 枚目の歯の向き。ラックは進む向き。空なら 0"))
            .template(serde_json::json!({"module": "1 mm", "teeth": "20"}))
            // 輪郭を足す時は、それを押し出すボディも同じ取り消し単位で足す(直すのは輪郭の欄)。
            // ボディの無い輪郭は操作「歯車の輪郭」で足す
            .companion(body::GEAR_BODY, serde_json::json!({"gear": {"$new": 0}})),
        |d| {
            let g: Gear = serde_json::from_value(d.clone())
                .map_err(|e| EvalError::InvalidData(e.to_string()))?;
            Ok(Box::new(g))
        },
    );
}

/// この crate の名乗り(歯車の輪郭とボディの種類、操作「歯車」「歯車の輪郭」)。組み立て(kmb-bundle)が 1 回だけ並べる。
pub fn module() -> kmb_core::Module {
    kmb_core::Module::new("kmb-cad-gear", |reg| {
        register(reg);
        body::register(reg);
        mech::register(reg);
    })
    .with_extension(GearCommands)
    .with_extension(mech::cam::CamCommands)
    .with_extension(mech::wrap::BeltCommands)
    .with_extension(mech::universal::JointCommands)
}

#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod tests;
