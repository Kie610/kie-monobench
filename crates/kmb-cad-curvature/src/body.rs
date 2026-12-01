//! ボディの辺 1 本のくしとつながり。形状カーネルの口([`Kernel::edge_jets`]・[`Kernel::face_jets`])で
//! 辺の曲線と両側の面を評価し、純関数の [`comb`]・[`edge_continuity`] に渡す。
//!
//! 辺は両側の面の名前の組で指す(`EdgeInfo::faces` と同じ)。点は辺に沿って等しい間隔で
//! `count` 点(両端を含む)取る。

use kmb_core::kernel::{Kernel, KernelError, P3, ShapeHandle};

use crate::comb::{Comb, CombScale, comb};
use crate::continuity::{EdgeContinuity, EdgeSample, Tolerances, edge_continuity};
use crate::vec::unit;

/// 辺 `faces` のくし。ボディの辺は空間の曲線なので、棘は主法線の反対へ立て、曲率に符号を付けない。
pub fn body_edge_comb(
    kernel: &dyn Kernel,
    shape: ShapeHandle,
    faces: &[String; 2],
    count: usize,
    how: CombScale,
) -> Result<Comb, KernelError> {
    let jets = kernel.edge_jets(shape, faces, count)?;
    Ok(comb(&jets, None, how))
}

/// 辺 `faces` の点ごとの評価: 辺の上の点と接線、その点での両側の面(`faces[0]`・`faces[1]` の順)。
pub fn body_edge_samples(
    kernel: &dyn Kernel,
    shape: ShapeHandle,
    faces: &[String; 2],
    count: usize,
) -> Result<Vec<EdgeSample>, KernelError> {
    let jets = kernel.edge_jets(shape, faces, count)?;
    let points: Vec<P3> = jets.iter().map(|j| j.p).collect();
    let a = kernel.face_jets(shape, &faces[0], &points)?;
    let b = kernel.face_jets(shape, &faces[1], &points)?;
    if a.len() != jets.len() || b.len() != jets.len() {
        return Err(KernelError::Failed(
            "面の評価の数が辺の点の数と合いません".into(),
        ));
    }
    Ok(jets
        .iter()
        .zip(a.into_iter().zip(b))
        .map(|(j, (fa, fb))| EdgeSample {
            p: j.p,
            // 接線は辺を横切る向きを決めるだけなので、速さが 0 の点は 0 のまま渡し、その点の
            // 曲率を求めない(区分は接線までで止まる)
            tangent: unit(j.d1).unwrap_or(j.d1),
            faces: [fa, fb],
        })
        .collect())
}

/// 辺 `faces` の両側の面のつながり。
pub fn body_edge_continuity(
    kernel: &dyn Kernel,
    shape: ShapeHandle,
    faces: &[String; 2],
    count: usize,
    tol: &Tolerances,
) -> Result<EdgeContinuity, KernelError> {
    let samples = body_edge_samples(kernel, shape, faces, count)?;
    Ok(edge_continuity(&samples, tol))
}
