//! 相手を指さずに作る操作(スケッチの押し出し・ねじなど)の、既定の相手のボディ。
//!
//! 決め方(上から順に、最初に見つかった物):
//! 1. スケッチが読むボディ。目で隠していても使う(スケッチを置いた面のボディは、選んだのと同じ)。
//!    ただし、アクティブな部品のボディがスケッチの平面に平らな面を持てば(2 つのボディが面を共有する
//!    所に置いたスケッチ)、アクティブな部品のボディを先にする。
//! 2. アクティブな部品に入っている、見えていて目を開けているボディの最後。
//! 3. 見えていて目を開けているボディの最後。
//!
//! 網のボディ(STL・3MF など)は結合も切り取りもできないので、どれでも数えない。
//! 目で隠したボディは 2 と 3 で数えない。全部隠れていれば相手は無し(新しいボディを作る)。
//! 目は作る時に相手を決めるのにだけ使い、文書には決めた相手を書く。形の計算は目を見ない。

use kmb_core::kernel::{self as k, Plane};
use kmb_core::{Context, FeatureId, ShapeHandle};
use kmb_interchange::visibility;

/// 同じ平面とみなす距離(mm)と、平行とみなす外積の大きさの 2 乗。
const DIST_TOL: f64 = 1e-6;
const ANGLE_TOL: f64 = 1e-9;

/// 既定の相手のボディ(そのボディの今の最後の機能)。`reads` はスケッチが読む機能、`plane` は
/// スケッチの平面(分からなければ `None`)。相手が無ければ `None`。
pub fn default_body(
    cx: &Context<'_>,
    reads: &[FeatureId],
    plane: Option<&Plane>,
) -> Option<FeatureId> {
    let mut bodies = cx.visible_bodies();
    bodies.retain(|(_, h)| !k::is_mesh(cx.kernel.as_ref(), *h));
    let eye = visibility::of(cx);
    let open: Vec<(FeatureId, ShapeHandle)> = bodies
        .iter()
        .copied()
        .filter(|(id, _)| !eye.hides(cx, *id))
        .collect();
    let active: Vec<(FeatureId, ShapeHandle)> = match cx.active_component {
        Some(c) => open
            .iter()
            .copied()
            .filter(|(id, _)| in_component(cx, *id, c))
            .collect(),
        None => Vec::new(),
    };
    let read = reads
        .iter()
        .copied()
        .find(|f| bodies.iter().any(|b| b.0 == *f));
    if let Some(r) = read {
        let in_active = cx.active_component.is_some_and(|c| in_component(cx, r, c));
        if !in_active
            && let Some(p) = plane
            && let Some(shared) = active
                .iter()
                .rev()
                .find(|(_, s)| has_face_on(cx.kernel.as_ref(), *s, p))
        {
            return Some(shared.0);
        }
        return Some(r);
    }
    active.last().or(open.last()).map(|b| b.0)
}

/// ボディ `id` が部品 `component`(その下の部品も含む)に入っているか。
fn in_component(cx: &Context<'_>, id: FeatureId, component: u64) -> bool {
    let root = kmb_core::body_root(cx.data, cx.registry, id);
    cx.data
        .components
        .iter()
        .filter(|c| c.bodies.contains(&root))
        .any(|c| under(cx, c.id, component))
}

/// 部品 `id` が `component` か、その下の部品か。
fn under(cx: &Context<'_>, mut id: u64, component: u64) -> bool {
    // 親をたどる。壊れた文書で輪になっていても、部品の数より多くはたどらない
    for _ in 0..=cx.data.components.len() {
        if id == component {
            return true;
        }
        match cx.data.component(id).and_then(|c| c.parent) {
            Some(p) => id = p,
            None => return false,
        }
    }
    false
}

/// ボディ `shape` が平面 `p` の上に平らな面を持つか(向きは問わない。面を共有する相手の面は逆向き)。
fn has_face_on(kernel: &dyn kmb_core::Kernel, shape: ShapeHandle, p: &Plane) -> bool {
    let n = k::normalize(k::cross(p.x_axis, p.y_axis));
    let Ok(faces) = kernel.faces(shape) else {
        return false;
    };
    faces.iter().filter_map(|f| f.planar).any(|f| {
        let c = k::cross(k::normalize(f.normal), n);
        k::dot(c, c) < ANGLE_TOL && k::dot(k::sub(f.point, p.origin), n).abs() < DIST_TOL
    })
}
