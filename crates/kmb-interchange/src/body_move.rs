//! ボディを別の形として写した機能の動き。写す機能は、元のボディに付いた物(歯車の諸元など)を知らずに
//! 動きだけを出し、付いた物の位置が要る側が、元のボディの値にこの動きを掛けて読む。
//!
//! 面の名前を変えずに置き直しただけの形(ボディの移動・部品の位置・出現)は、置き直した行列をカーネルが
//! 覚えている([`kmb_core::Kernel::instance_of`])ので、この出力は要らない。面の名前を変えた写し
//! (パターン・ミラー)と大きさを変えた形(尺度)は新しい形になり、元との位置の違いが形から分からないので、
//! 機能が出す。

use kmb_core::kernel::{self as k, IDENTITY, Matrix4, P3};
use kmb_core::{BodyId, Context, FeatureId, InputRef, Kernel, Payload, ShapeHandle, Value};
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

/// ボディ `root`(最初の機能)の形 `from` の上の点を、同じボディの後の形 `to` での位置へ移す行列。
/// 間の機能がボディを動かした分・大きさを変えた分([`BodyMoves`])を、ボディの系譜の表の順に掛ける。
/// 出現は元のボディの移り変わりを見る。`from` の後に `to` が無ければ `None`。
///
/// 写しを元と足し合わせた機能では、元の形の動き(最初の物)だけを掛ける。
pub fn carried(
    cx: &Context<'_>,
    root: FeatureId,
    from: ShapeHandle,
    to: ShapeHandle,
) -> Option<Matrix4> {
    let kernel = &**cx.kernel;
    let ((from, from_pose), (to, to_pose)) = (base_of(kernel, from), base_of(kernel, to));
    let start = k::rigid_inverse(&from_pose);
    if from == to {
        return Some(k::mat_mul(&to_pose, &start));
    }
    let table = &cx.report.bodies;
    let mut line = table.line(BodyId::new(root))?;
    while let Some(of) = line.of {
        line = table.line(of)?;
    }
    let shapes: Vec<_> = line
        .states
        .iter()
        .filter_map(|state| match cx.output(state.0, &state.1)? {
            Value::Shape(h) => Some((state, base_of(kernel, *h))),
            _ => None,
        })
        .collect();
    let at = |base| shapes.iter().rposition(|(_, (b, _))| *b == base);
    let (first, last) = (at(from)?, at(to)?);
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
            .output(made.0, &body_move_slot(&made.1))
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
