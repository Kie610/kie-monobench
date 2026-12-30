//! ボディを別の形として写した機能の動き。写す機能は、元のボディに付いた物(歯車の諸元など)を知らずに
//! 動きだけを出し、付いた物の位置が要る側が、元のボディの値にこの動きを掛けて読む。
//!
//! 面の名前を変えずに置き直しただけの形(ボディの移動・部品の位置・出現)は、置き直した行列をカーネルが
//! 覚えている([`kmb_core::Kernel::instance_of`])ので、この出力は要らない。面の名前を変えた写し
//! (パターン・ミラー)と大きさを変えた形(尺度)は新しい形になり、元との位置の違いが形から分からないので、
//! 機能が出す。

use kmb_core::kernel::{self as k, IDENTITY, Matrix4, P3};
use kmb_core::{
    BodyId, BodyTable, Context, EvalCtx, FeatureId, InputRef, Kernel, Payload, ShapeHandle, Value,
};
use serde::{Deserialize, Serialize};

/// ボディの出力 `slot`(`body` や写しの出力)の動きを入れる出力の名前。
pub fn body_move_slot(slot: &str) -> String {
    format!("body_move:{slot}")
}

/// 形の元と、元からの置き方(置き直した形でなければ自分と単位行列)。
pub(crate) fn base_of(kernel: &dyn Kernel, h: ShapeHandle) -> (ShapeHandle, Matrix4) {
    kernel.instance_of(h).unwrap_or((h, IDENTITY))
}

/// ボディを作った元のボディと、それぞれの動き。写しを元と足し合わせたボディは、元と写しの全部を並べる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyMoves(pub Vec<BodyMove>);

impl Payload for BodyMoves {
    const TYPE: &'static str = "geom.body_moves@1";
}

/// ボディ `from` を動かして写した形であること。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyMove {
    /// 写した元のボディの機能(機能の欄に入っている番号)
    pub from: FeatureId,
    /// 元のボディの形の元(置き直す前の形)の点を、写した先へ移す行列。写した後に元のボディを部品として
    /// 動かしても変わらないように、置き直す前の形から測る。裏返すことも、大きさを変えることもある
    pub matrix: Matrix4,
}

impl BodyMove {
    /// ボディ `from` の今の形 `shape` を `m` で動かして写した時の動き。
    pub fn of_copy(kernel: &dyn Kernel, from: FeatureId, shape: ShapeHandle, m: &Matrix4) -> Self {
        BodyMove {
            from,
            matrix: k::mat_mul(m, &base_of(kernel, shape).1),
        }
    }
}

/// 向き `d` を `m` で動かす(平行に動かす分は掛けない。大きさを変える `m` では長さも変わる)。
pub(crate) fn moved_direction(m: &Matrix4, d: P3) -> P3 {
    k::sub(k::transform_point(m, d), k::transform_point(m, [0.0; 3]))
}

/// 軸 `axis`・軸に直角な向き `side`(どちらも長さ 1)の円筒を `m` で動かした時の変わり方。
pub(crate) struct MovedCylinder {
    /// 動かした軸の向きと、軸に直角な向き(長さ 1)
    pub axis: P3,
    pub side: P3,
    /// 径の倍率
    pub radial: f64,
    /// 軸の向きの倍率
    pub along: f64,
}

/// 円筒を `m` で動かす。向きごとに違う倍率で、軸に直角な円が円でなくなるか、軸に直角でなくなれば `None`。
pub(crate) fn moved_cylinder(m: &Matrix4, axis: P3, side: P3) -> Option<MovedCylinder> {
    let [x, y, z] = [side, k::cross(axis, side), axis].map(|d| moved_direction(m, d));
    let size = k::dot(x, x);
    let near = |v: f64, of: f64| v.abs() < 1e-9 * of;
    let round = near(k::dot(x, y), size) && near(k::dot(y, y) - size, size);
    let square = |d| near(k::dot(d, z), (size * k::dot(z, z)).sqrt());
    (round && square(x) && square(y)).then(|| MovedCylinder {
        axis: k::normalize(z),
        side: k::normalize(x),
        radial: size.sqrt(),
        along: k::dot(z, z).sqrt(),
    })
}

/// 軸 `axis` の円筒を `m` で動かした時に、円筒でなくなる(円が楕円になるか、軸に直角でなくなる)か。
pub fn breaks_cylinder(m: &Matrix4, axis: P3) -> bool {
    let axis = k::normalize(axis);
    let side = k::Plane::from_point_normal([0.0; 3], axis).x_axis;
    moved_cylinder(m, axis, side).is_none()
}

/// ボディの移り変わりをたどるのに要る物。計算の済んだ文書([`Context`])からも、計算の途中の機能
/// ([`EvalCtx`])からも、同じたどり方をする。
pub trait BodyHistory {
    fn kernel(&self) -> &dyn Kernel;
    fn table(&self) -> &BodyTable;
    /// ボディを出した機能の出力
    fn made(&self, feature: FeatureId, slot: &str) -> Option<&Value>;
}

impl BodyHistory for Context<'_> {
    fn kernel(&self) -> &dyn Kernel {
        &**self.kernel
    }

    fn table(&self) -> &BodyTable {
        &self.report.bodies
    }

    fn made(&self, feature: FeatureId, slot: &str) -> Option<&Value> {
        self.output(feature, slot)
    }
}

impl BodyHistory for EvalCtx<'_> {
    fn kernel(&self) -> &dyn Kernel {
        self.kernel()
    }

    fn table(&self) -> &BodyTable {
        self.bodies()
    }

    fn made(&self, feature: FeatureId, slot: &str) -> Option<&Value> {
        self.on_body_line(feature, slot)
    }
}

/// 機能 `feature` が出したボディの上の点を、同じボディの後の形 `to` での位置へ移す行列([`carried`])。
pub(crate) fn carried_since(
    cx: &impl BodyHistory,
    feature: FeatureId,
    to: ShapeHandle,
) -> Option<Matrix4> {
    let Value::Shape(from) = cx.made(feature, "body")? else {
        return None;
    };
    carried_on(cx, cx.table().body_of(feature)?, *from, to)
}

/// ボディ `root`(最初の機能)の形 `from` の上の点を、同じボディの後の形 `to` での位置へ移す行列。
/// 間の機能がボディを動かした分・大きさを変えた分([`BodyMoves`])を、ボディの系譜の表の順に掛ける。
/// 出現は元のボディの移り変わりを見る。`from` の後に `to` が無ければ `None`。
///
/// ほかのボディに足された後は、足された先のボディをたどる。写しを元と足し合わせた機能では、元の形の
/// 動き(最初の物)だけを掛ける。
pub fn carried(
    cx: &impl BodyHistory,
    root: FeatureId,
    from: ShapeHandle,
    to: ShapeHandle,
) -> Option<Matrix4> {
    carried_on(cx, BodyId::new(root), from, to)
}

fn carried_on(
    cx: &impl BodyHistory,
    body: BodyId,
    from: ShapeHandle,
    to: ShapeHandle,
) -> Option<Matrix4> {
    let kernel = cx.kernel();
    let ((from, from_pose), (to, to_pose)) = (base_of(kernel, from), base_of(kernel, to));
    let start = k::rigid_inverse(&from_pose);
    if from == to {
        return Some(k::mat_mul(&to_pose, &start));
    }
    let table = cx.table();
    let mut line = table.line(body)?;
    while let Some(of) = line.of {
        line = table.line(of)?;
    }
    let shape = |state: &(FeatureId, String)| match cx.made(state.0, &state.1)? {
        Value::Shape(h) => Some((state.clone(), base_of(kernel, *h))),
        _ => None,
    };
    let at = |shapes: &[(_, (ShapeHandle, Matrix4))], base| {
        shapes.iter().rposition(|(_, (b, _))| *b == base)
    };
    let mut shapes: Vec<_> = line.states.iter().filter_map(shape).collect();
    let first = at(&shapes, from)?;
    let last = loop {
        if let Some(last) = at(&shapes, to) {
            break last;
        }
        // 足された先のボディの、足した機能からの形へ続ける
        let (by, into) = line.merged?;
        line = table.line(into)?;
        let after = line.states.iter().skip_while(|s| s.0 != by);
        shapes.extend(after.filter_map(shape));
    };
    if last < first {
        return None;
    }
    // 形の元の座標での位置を、機能ごとに次の形の元の座標へ移す
    let mut m = start;
    for pair in shapes[first..=last].windows(2) {
        let [(read, (before, before_pose)), (made, (after, after_pose))] = pair else {
            continue;
        };
        if before == after {
            continue;
        }
        let moved = cx
            .made(made.0, &body_move_slot(&made.1))
            .and_then(BodyMoves::from_value)
            .and_then(|BodyMoves(moves)| {
                moves.into_iter().find(|v| {
                    let from = InputRef::Output {
                        feature: v.from,
                        slot: "body".into(),
                    };
                    matches!(table.resolve(made.0, &from),
                        InputRef::Output { feature, slot } if (feature, &slot) == (read.0, &read.1))
                })
            });
        // 動きを出さない機能は、読んだ位置のまま形を変えている
        let step = moved.map_or(*before_pose, |v| v.matrix);
        m = k::mat_mul(&k::mat_mul(&k::rigid_inverse(after_pose), &step), &m);
    }
    Some(k::mat_mul(&to_pose, &m))
}
