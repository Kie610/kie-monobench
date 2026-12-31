//! 幾つもの道具をまとめて切り取り・結合した時に、対象に届いていない道具を見分ける。
//! ブーリアン(道具のボディごと)と、押し出し・回転(作った形の塊ごと)が使う。

use crate::{Operation, Recipe, checked_boolean, piece_count, unchanged};
use kmb_core::kernel::P3;
use kmb_core::{BooleanOp, Kernel, Mesh, ShapeHandle, WarningArg, WarningMessage};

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

/// まとめて作った `count` 個の塊のうち、対象 `before` に届いていない塊の数。塊が 1 つの時と、結合・
/// 切り取りでない時は 0。塊の形を作れず確かめられない時は `None`。
///
/// - `detached`: 結合した後に離れた塊が残ったか([`crate::detached_join`])
/// - `surely(i, 網)`: 塊 `i` が対象の形を変えると、対象の網を見るだけで言い切れるか([`point_changes`])。
///   言い切れた塊は、1 つずつ当てるブーリアンを省く
/// - `tool(i)`: 塊 `i` だけの形
pub fn missed_lumps(
    kernel: &dyn Kernel,
    op: Operation,
    before: ShapeHandle,
    count: usize,
    detached: bool,
    surely: impl Fn(usize, &Mesh) -> bool,
    tool: impl Fn(usize) -> Option<ShapeHandle>,
) -> Option<usize> {
    if count < 2 || !matches!(op, Operation::Join | Operation::Cut) {
        return Some(0);
    }
    let doubtful: Vec<usize> = match kernel.mesh(before, 0.05) {
        Ok(mesh) => (0..count).filter(|i| !surely(*i, &mesh)).collect(),
        Err(_) => (0..count).collect(),
    };
    if doubtful.is_empty() && !detached {
        return Some(0);
    }
    // 離れた塊が残った時は塊どうしのつながりも見るので全部を、そうでなければ疑わしい塊だけを作る
    let (wanted, doubtful): (Vec<usize>, Vec<usize>) = if detached {
        ((0..count).collect(), doubtful)
    } else {
        let all = (0..doubtful.len()).collect();
        (doubtful, all)
    };
    let tools = wanted.into_iter().map(tool).collect::<Option<Vec<_>>>()?;
    Some(missed_tools(kernel, op, before, &tools, doubtful, detached).len())
}

/// 道具の中の点 `p` があるだけで、切り取り・結合が対象の形を変えると言えるか(切り取りは対象の中の点、
/// 結合は対象の外の点)。`target` は対象の網。
pub fn point_changes(op: Operation, target: &Mesh, p: P3) -> bool {
    target.contains(p) == (op == Operation::Cut)
}

/// 押し出し・回転の作り方を、輪郭の領域ごとに新しいボディとして作る作り方へ分ける。ほかの作り方は
/// 入れない。
pub fn region_lumps(recipe: &Recipe) -> Vec<Recipe> {
    let parts = match recipe {
        Recipe::Many { parts } => parts.as_slice(),
        one => std::slice::from_ref(one),
    };
    let mut out = Vec::new();
    for part in parts {
        let (Recipe::Extrude { profile, .. }
        | Recipe::LeaningWall { profile, .. }
        | Recipe::Revolve { profile, .. }) = part
        else {
            continue;
        };
        for r in &profile.regions {
            let mut one = part.clone();
            if let Recipe::Extrude {
                operation, profile, ..
            }
            | Recipe::LeaningWall {
                operation, profile, ..
            }
            | Recipe::Revolve {
                operation, profile, ..
            } = &mut one
            {
                *operation = Operation::New;
                profile.regions = vec![r.clone()];
            }
            out.push(one);
        }
    }
    out
}

/// まとめて作った `total` 個の形のうち `missed` 個が対象に届いていない注意。`id` は訳の鍵、`made` は
/// 訳が無い時の文の頭(「押し出した」など)。
pub fn lumps_unreached(id: &str, made: &str, total: usize, missed: usize) -> WarningMessage {
    let n = |v: usize| WarningArg::Number(v as f64);
    WarningMessage {
        id: id.into(),
        fallback: format!(
            "{made} {total} 個の形のうち {missed} 個が、対象のボディに届いていません。位置か大きさを見直してください"
        ),
        args: [("total".into(), n(total)), ("missed".into(), n(missed))].into(),
    }
}
