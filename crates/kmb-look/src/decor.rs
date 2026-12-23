//! 形を変えずに見た目だけに効く機能の出力: 光源([`Lamp`])とデカール([`Decal`])。
//!
//! どちらもタイムラインの機能が出し、レンダリングと 3D のビューが
//! 型で読む。機能の名前は知らずに、出力の名前([`LAMP`]・[`DECAL`])と型で探す。

use kmb_core::kernel::{
    IDENTITY, P3, add, cross, dot, mat_mul, normalize, rigid_inverse, scale, sub,
};
use kmb_core::{DocumentData, FeatureId, Kernel, Mesh, Payload, Registry, ShapeHandle, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 光源の出力の名前。
pub const LAMP: &str = "lamp";
/// デカールの出力の名前。
pub const DECAL: &str = "decal";

/// 点光源かスポットライト。位置は世界の座標(mm)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lamp {
    /// スポットライトか(偽なら点光源。どの向きにも同じ明るさ)
    pub spot: bool,
    /// 光源の位置(mm)
    pub position: [f64; 3],
    /// スポットの向き(長さ 1)。点光源では使わない
    pub direction: [f64; 3],
    /// 光の色(sRGB)
    pub color: [u8; 3],
    /// 明るさ(lm。点光源の全体の光束。スポットも同じ光度で、円すいの外を切る)
    pub lumens: f64,
    /// スポットの広がりの角(度。円すいの頂角)
    pub cone_deg: f64,
    /// スポットの縁のぼかし(度。広がりの角の内側をこの幅でなめらかに暗くする)
    pub blur_deg: f64,
    /// 光源の大きさ(半径 mm。影の縁のぼけ)
    pub radius: f64,
}

impl Payload for Lamp {
    const TYPE: &'static str = "render.lamp@1";
}

/// 面に貼る絵。どこに貼るかの面(ボディと面の名前)と、面の上の置き方を持つ。置き方の面の平面
/// (中心と向き)は、描く側が今の網から決める(後の機能で面が動いても付いていく)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decal {
    /// 面を選んだ時のボディ(ボディの最初の機能は描く側が引く)
    pub body: FeatureId,
    /// 面の名前
    pub face: String,
    /// 絵のファイル(PNG・JPEG・BMP)の中身の base64
    pub image: String,
    /// 絵の中身が変わったら変わる値(描く側が覚えた絵を使えるか見る)
    pub key: u64,
    /// 絵の幅と高さ(画素)
    pub px: [u32; 2],
    /// 面の中心からずらす量(面の平面の右と上、mm)
    pub offset: [f64; 2],
    /// 絵の横の長さ(mm。縦は絵の縦横の比)
    pub width: f64,
    /// 回転(rad。面の外から見て左回りが正)
    pub angle: f64,
    /// 不透明度(0〜1)
    pub opacity: f64,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
}

impl Payload for Decal {
    const TYPE: &'static str = "render.decal@1";
}

impl Decal {
    /// 出力 `v` がデカールなら、絵の中身を除いた物(画面は文書が変わるたびに読むので、大きな絵の
    /// 中身は写さない。中身は [`Decal::image_of`])。
    pub fn without_image(v: &Value) -> Option<Decal> {
        let Value::Custom { type_key, data } = v else {
            return None;
        };
        if type_key != Self::TYPE {
            return None;
        }
        let mut small: serde_json::Map<String, serde_json::Value> = data
            .as_object()?
            .iter()
            .filter(|(k, _)| k.as_str() != "image")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        small.insert("image".into(), serde_json::Value::String(String::new()));
        serde_json::from_value(serde_json::Value::Object(small)).ok()
    }

    /// 出力 `v` がデカールなら、絵のファイルの中身の base64(写さずに読む)。
    pub fn image_of(v: &Value) -> Option<&str> {
        match v {
            Value::Custom { type_key, data } if type_key == Self::TYPE => {
                data.get("image")?.as_str()
            }
            _ => None,
        }
    }
}

/// ボディの向きの違い(回転か鏡映。行の並び)。
pub type Turn = [P3; 3];

/// 向きを変えない [`Turn`]。
pub const NO_TURN: Turn = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// 同じ部品を置いた場所のボディ 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// 置いたボディ(最初に作った機能)
    pub body: FeatureId,
    /// 元のボディ(最初に作った機能)
    pub of: FeatureId,
    /// 今の元のボディの向きから、置いたボディの向きへの違い
    pub turn: Turn,
}

/// 文書の、同じ部品を置いた場所のボディ([`crate::appearance::placed_bodies`])と、元からの向きの
/// 違い。`shown` は見えているボディの最後の機能と形。
pub fn placed(
    data: &DocumentData,
    registry: &Registry,
    kernel: &dyn Kernel,
    shown: &[(FeatureId, ShapeHandle)],
) -> Vec<Placed> {
    let pairs = crate::appearance::placed_bodies(data, registry);
    if pairs.is_empty() {
        return Vec::new();
    }
    let at: BTreeMap<_, _> = shown
        .iter()
        .filter_map(|&(id, h)| {
            let (_, m) = kernel.instance_of(h)?;
            Some((kmb_core::body_root(data, registry, id), m))
        })
        .collect();
    // 置き直していないボディ(定義の座標のまま)は単位行列
    let at = |b| at.get(&b).copied().unwrap_or(IDENTITY);
    pairs
        .into_iter()
        .map(|(body, of)| {
            let m = mat_mul(&at(body), &rigid_inverse(&at(of)));
            Placed {
                body,
                of,
                turn: std::array::from_fn(|r| std::array::from_fn(|c| m[r][c])),
            }
        })
        .collect()
}

/// ボディ(最初に作った機能)ごとの、面の名前 → デカール `T`。
pub type ByFace<T> = BTreeMap<FeatureId, BTreeMap<String, T>>;

/// 元の部品の面のデカールを、同じ部品を置いた場所 `placed` の、自分のデカールが無い面に広げる。
/// `here` は、元のデカールから置いた場所の物を作る。
pub fn spread<T: Clone>(out: &mut ByFace<T>, placed: &[Placed], here: impl Fn(T, &Placed) -> T) {
    for p in placed {
        for (face, d) in out.get(&p.of).cloned().unwrap_or_default() {
            let own = out.entry(p.body).or_default().entry(face);
            own.or_insert_with(|| here(d, p));
        }
    }
}

/// 網 `mesh` の面 `face`(`mesh.face_names` の番号)の平面: 面積で重みを付けた中心と、外向き
/// (長さ 1)。面の三角形が無いか、向きが決まらなければ `None`。
pub fn face_plane(mesh: &Mesh, face: usize) -> Option<(P3, P3)> {
    let mut area = 0.0;
    let mut center = [0.0; 3];
    let mut normal = [0.0; 3];
    for (t, f) in mesh.triangles.iter().zip(&mesh.triangle_faces) {
        if *f as usize != face {
            continue;
        }
        let [a, b, c] = t.map(|i| mesh.positions[i as usize].map(f64::from));
        let nn = cross(sub(b, a), sub(c, a));
        let w = dot(nn, nn).sqrt() * 0.5;
        if w <= 0.0 {
            continue;
        }
        area += w;
        center = add(center, scale(add(add(a, b), c), w / 3.0));
        normal = add(normal, scale(nn, 0.5));
    }
    if area <= 0.0 || dot(normal, normal).sqrt() < 0.05 * area {
        return None;
    }
    Some((scale(center, 1.0 / area), normalize(normal)))
}

/// 外向き `n` の面に、回転 0 で貼った絵の右と上の向き。絵の上は、元の部品の向きで世界の Z を面へ
/// 映した向き(面が上か下を向いていれば世界の Y)。`turn` は元の部品からの向きの違い。
pub fn upright(n: P3, turn: &Turn) -> (P3, P3) {
    // 元の部品の世界の Y・Z は、ここでは `turn` の列
    let axis = |c: usize| [turn[0][c], turn[1][c], turn[2][c]];
    let world_up = if dot(axis(2), n).abs() > 0.9 {
        axis(1)
    } else {
        axis(2)
    };
    let up = normalize(sub(world_up, scale(n, dot(world_up, n))));
    (cross(up, n), up)
}

/// 元の部品から `turn` だけ向きの違う所の、外向き `n` の面に見えている絵を、向きの違いを持たない
/// デカールとして同じ向きに貼るために、回転([`Decal::angle`])へ足す角(rad)。
pub fn turned_by(n: P3, turn: &Turn) -> f64 {
    let ((right, up), (_, seen)) = (upright(n, &NO_TURN), upright(n, turn));
    (-dot(seen, right)).atan2(dot(seen, up))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 回した部品の面に見えている絵の上の向きは、[`turned_by`] の角だけ回した普通のデカールの上と同じ。
    #[test]
    fn a_turned_part_becomes_an_angle_on_the_same_face() {
        let (s, c) = 50f64.to_radians().sin_cos();
        let about_z = [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]];
        let about_x = [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]];
        let mirror = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for turn in [NO_TURN, about_z, about_x, mirror] {
            for of in [
                [0.0, 0.0, 1.0],
                [0.0, 0.0, -1.0],
                [0.0, -1.0, 0.0],
                [0.6, 0.0, 0.8],
            ] {
                let n = turn.map(|row| dot(row, of));
                let (right, up) = upright(n, &NO_TURN);
                let (s, c) = turned_by(n, &turn).sin_cos();
                let got = add(scale(up, c), scale(right, -s));
                let (_, want) = upright(n, &turn);
                let gap = sub(got, want);
                assert!(dot(gap, gap) < 1e-18, "{turn:?} {n:?}: {got:?} {want:?}");
            }
        }
        assert!((turned_by([0.0, 0.0, 1.0], &about_z) - 50f64.to_radians()).abs() < 1e-12);
    }

    #[test]
    fn a_decal_is_read_without_copying_its_picture() {
        let d = Decal {
            body: FeatureId(3),
            face: "f2:end".into(),
            image: "QUJD".into(),
            key: 7,
            px: [4, 2],
            offset: [1.0, 2.0],
            width: 30.0,
            angle: 0.5,
            opacity: 0.8,
            flip_h: false,
            flip_v: true,
        };
        let v = d.to_value();
        assert_eq!(Decal::image_of(&v), Some("QUJD"));
        let light = Decal::without_image(&v).unwrap();
        assert_eq!(light.image, "");
        assert_eq!(light.face, "f2:end");
        assert_eq!(Decal::from_value(&v), Some(d));
        let lamp = Lamp {
            spot: false,
            position: [0.0; 3],
            direction: [0.0, 0.0, -1.0],
            color: [255; 3],
            lumens: 800.0,
            cone_deg: 45.0,
            blur_deg: 10.0,
            radius: 5.0,
        };
        assert!(Decal::without_image(&lamp.to_value()).is_none());
    }
}
