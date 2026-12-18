//! ねじの見せ方の印。ねじを付ける機能(ねじの属性・ねじ穴)が出力 [`THREAD_MARKS_OUTPUT`] に入れ、
//! 3D のビューが読んで、その円筒の面にねじ山の陰影を付ける(形は変えない)。
//!
//! 面は名前でなく円筒の幾何(軸・半径・軸の向きの範囲)で示す。後の機能で面の名前が分かれても、
//! 同じ円筒が残っていれば付いていく。

use kmb_core::kernel::{IDENTITY, Matrix4, mat_mul, rigid_inverse, transform_point};
use kmb_core::{FeatureId, Kernel, Payload, ShapeHandle};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// ねじの見せ方の印を入れる出力の名前。
pub const THREAD_MARKS_OUTPUT: &str = "thread_marks";

/// ねじを付けた円筒 1 つ(mm)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThreadMark {
    /// 軸の上の、ねじの始まりの点
    pub start: [f64; 3],
    /// 軸の向き(長さ 1。始まりからねじの続く向き)
    pub axis: [f64; 3],
    /// ねじの長さ(軸の向き)
    pub length: f64,
    /// 面の半径(おねじは外径、めねじは下穴の半径)
    pub radius: f64,
    pub pitch: f64,
    /// めねじ(穴)か
    pub internal: bool,
}

/// 機能 1 つが出す印の一覧。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ThreadMarks {
    pub marks: Vec<ThreadMark>,
}

impl Payload for ThreadMarks {
    const TYPE: &'static str = "cad.thread_marks@1";
}

impl ThreadMark {
    /// 行列 `m`(回転・平行移動・鏡映)で動かした印。
    pub fn moved(&self, m: &Matrix4) -> ThreadMark {
        let tip = transform_point(m, kmb_core::kernel::add(self.start, self.axis));
        let start = transform_point(m, self.start);
        ThreadMark {
            start,
            axis: kmb_core::kernel::normalize(kmb_core::kernel::sub(tip, start)),
            ..*self
        }
    }
}

/// 見えているボディ 1 つ: 最後の機能・今の形・最初の機能。
pub type ShownBody = (FeatureId, ShapeHandle, FeatureId);

/// ねじの印を出した機能 1 つ: その機能のボディの最初の機能・その機能が出した形・印。
pub type MarkSource<'a> = (FeatureId, Option<ShapeHandle>, &'a ThreadMarks);

/// 形の元と、元からの置き方(置き直した形でなければ自分と単位行列)。
fn base_of(kernel: &dyn Kernel, h: ShapeHandle) -> (ShapeHandle, Matrix4) {
    kernel.instance_of(h).unwrap_or((h, IDENTITY))
}

/// ボディ(最後の機能)ごとのねじの印。
///
/// 印は、それを出した機能のボディに付ける。同じ形を置き直したボディ(同じ部品をいくつも置いた物、
/// 同じ形を写した物。カーネルの置き直した形の元が同じ)にも、置き方の違いだけ動かして付ける。
/// ねじは部品の形の一部なので、どの置き場所の面に付けても、同じ部品の全部の置き場所に出す。
/// 印を出した後にボディを動かした分(ジョイントなど)も、形の置き方の違いとして付いて行く。
pub fn marks_by_body(
    kernel: &dyn Kernel,
    bodies: &[ShownBody],
    sources: &[MarkSource<'_>],
) -> BTreeMap<FeatureId, Vec<ThreadMark>> {
    let placed: Vec<(ShapeHandle, Matrix4)> = bodies.iter().map(|b| base_of(kernel, b.1)).collect();
    let mut out: BTreeMap<FeatureId, Vec<ThreadMark>> = BTreeMap::new();
    for (root, made, marks) in sources {
        let Some(owner) = bodies.iter().position(|b| b.2 == *root) else {
            continue;
        };
        let (base, m) = placed[owner];
        // 持ち主の今の形の上の印(印を出した形の後に形を変えていれば、出した時の位置のまま)
        let here: Vec<ThreadMark> = match made.map(|h| base_of(kernel, h)) {
            Some((b, mf)) if b == base => {
                let to = mat_mul(&m, &rigid_inverse(&mf));
                marks.marks.iter().map(|k| k.moved(&to)).collect()
            }
            _ => marks.marks.clone(),
        };
        for (i, b) in bodies.iter().enumerate() {
            if i == owner {
                out.entry(b.0).or_default().extend(here.iter().copied());
            } else if b.2 != *root && placed[i].0 == base {
                let to = mat_mul(&placed[i].1, &rigid_inverse(&m));
                out.entry(b.0)
                    .or_default()
                    .extend(here.iter().map(|k| k.moved(&to)));
            }
        }
    }
    out
}
