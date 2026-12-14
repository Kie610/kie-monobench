//! ボディの円筒の面を見分ける共通部(ねじ・円筒への巻き付けが使う)。
use kmb_core::ShapeHandle;
use kmb_core::kernel::{self as k, P3};

/// 平らな面と直角に交わる円筒の面(面の径・軸・長さ・内か外か)。ねじ・巻き付けが使う。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cylinder {
    pub diameter: f64,
    /// 軸の上の点(円の中心の 1 つ)
    pub center: P3,
    pub axis: P3,
    /// 軸の向きの長さ(両端の円の中心の間。片端しか分からなければ 0)
    pub length: f64,
    /// 穴の円筒(内側の面)か。内ねじ・筒の内壁への巻き付けになる
    pub internal: bool,
}

/// ボディ `body` の面 `face` の円筒。平らな面と直角に交わる円筒でなければ理由を返す。
pub fn cylinder_of(
    kernel: &dyn kmb_core::Kernel,
    body: ShapeHandle,
    face: &str,
) -> Result<Cylinder, String> {
    let edges: Vec<_> = kernel
        .arc_edges(body)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|e| e.faces[1] == face)
        .filter_map(|e| Some((e.arc?, e.convex)))
        .collect();
    let arcs: Vec<_> = edges.iter().map(|e| e.0).collect();
    let Some((first, convex)) = edges.first().copied() else {
        return Err(
            "円筒の面をクリックしてください(平らな面と直角に交わる円筒の面だけ使えます)".into(),
        );
    };
    let axis = k::normalize(first.axis);
    let along = |c: P3| k::dot(k::sub(c, first.center), axis);
    let (lo, hi) = arcs.iter().fold((0.0f64, 0.0f64), |(lo, hi), a| {
        let t = along(a.center);
        (lo.min(t), hi.max(t))
    });
    Ok(Cylinder {
        diameter: first.radius * 2.0,
        center: first.center,
        axis,
        length: hi - lo,
        internal: first.inside != convex,
    })
}
