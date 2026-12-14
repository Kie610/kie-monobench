//! 曲線の曲率のくしと、辺をまたぐ面のつながりを求める純関数。
//!
//! 計算は文書に触らない。曲線は点と 1 階・2 階の微分([`CurveJet`])、面は点と 1 階・2 階の偏微分と
//! 外向きの法線([`SurfaceJet`])で受け取り、画面に重ねる棘の線と、辺のつながりの区分・数を返す。
//! どこで評価するか(点の並び)は呼ぶ側が決める。ボディの辺は [`body_edge_comb`]・
//! [`body_edge_continuity`] が形状カーネルの口で辺と両側の面を評価してから同じ計算に渡す。くしの棘は曲線に沿って
//! 等しい間隔で並べ、曲率に応じて密にしない(`docs/避ける形.md`)。
//!
//! 長さは mm、曲率は 1/mm、角度は deg。

mod body;
mod comb;
mod continuity;
mod vec;

pub use body::{body_edge_comb, body_edge_continuity, body_edge_samples};
pub use comb::{Comb, CombScale, CombSpine, comb, curvature};
pub use continuity::{
    Continuity, EdgeContinuity, EdgeSample, SampleContinuity, Tolerances, edge_continuity,
    normal_curvature, sample_continuity,
};
pub use kmb_core::kernel::{CurveJet, SurfaceJet};

#[cfg(test)]
mod tests;
