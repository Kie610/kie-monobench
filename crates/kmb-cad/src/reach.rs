//! 幾つもの道具をまとめて切り取り・結合した時に、対象に届いていない道具を見分ける。
//! ブーリアン(道具のボディごと)と押し出し(押し出した形の塊ごと)が使う。

use crate::{Operation, checked_boolean, piece_count, unchanged};
use kmb_core::{BooleanOp, Kernel, ShapeHandle};

/// 道具 `tools` のうち、元の対象 `target` に届いていない物の番号(小さい順)。
///
/// - `doubtful`: 届いていないかもしれない道具の番号。元の対象に当てても形が変わらない物だけを残す
///   (先の道具がもう取り除いた・足した所に重なるだけの道具は、届いているとみなす)
/// - `detached`: 結合した後に離れた塊が残ったか([`crate::detached_join`])。残っていれば、直にも
///   ほかの道具を通しても対象に付いていない道具を足す
pub fn missed_tools(
    kernel: &dyn Kernel,
    op: Operation,
    target: ShapeHandle,
    tools: &[ShapeHandle],
    mut doubtful: Vec<usize>,
    detached: bool,
) -> Vec<usize> {
    doubtful.retain(|i| misses(kernel, op, target, tools[*i]));
    if detached {
        doubtful.extend(apart(kernel, target, tools));
        doubtful.sort_unstable();
        doubtful.dedup();
    }
    doubtful
}

/// 道具 `tool` が、元の対象 `target` に当てても形を変えないか。計算できなければ、外れたとは言わない。
fn misses(kernel: &dyn Kernel, op: Operation, target: ShapeHandle, tool: ShapeHandle) -> bool {
    op.boolean()
        .and_then(|b| checked_boolean(kernel, b, target, tool).ok())
        .is_some_and(|after| unchanged(kernel, target, after))
}

/// 対象に、直にもほかの道具を通しても付いていない道具の番号。2 つを足した塊の数が別々の塊の数の和より
/// 減れば、付いているとみなす。外形の箱が離れた組は、足さずに離れていると分かる。
fn apart(kernel: &dyn Kernel, target: ShapeHandle, tools: &[ShapeHandle]) -> Vec<usize> {
    let shapes: Vec<ShapeHandle> = std::iter::once(target)
        .chain(tools.iter().copied())
        .collect();
    let measured: Option<Vec<_>> = shapes
        .iter()
        .map(|s| Some((kernel.bounds(*s).ok()?, piece_count(kernel, *s)?)))
        .collect();
    let Some(measured) = measured else {
        return Vec::new();
    };
    let joined = |i: usize, j: usize| {
        let (((alo, ahi), na), ((blo, bhi), nb)) = (measured[i], measured[j]);
        let near = (0..3).all(|k| alo[k] <= bhi[k] + 1e-6 && blo[k] <= ahi[k] + 1e-6);
        // 足せない組は、付いているとみなす(確かでない道具を名指ししない)
        near && checked_boolean(kernel, BooleanOp::Union, shapes[i], shapes[j])
            .ok()
            .and_then(|u| piece_count(kernel, u))
            .is_none_or(|n| n < na + nb)
    };
    let mut left: Vec<usize> = (1..shapes.len()).collect();
    let mut next = vec![0];
    while let Some(i) = next.pop() {
        let (found, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|j| joined(i, *j));
        next.extend(found);
        left = rest;
    }
    left.into_iter().map(|i| i - 1).collect()
}
