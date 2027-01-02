//! カーネルの丸めが、選んだ辺から離れた所の形を壊していないか確かめる。
//!
//! カーネルは選んだ辺の両側の面だけを切り詰める。丸めの幅の中に別の形があると、閉じた立体のまま
//! 違う形を返すことがある: 面の上に載った出っ張りが丸ごと消える、薄い壁の向こうの空洞の面と
//! 丸めの面が交わったまま残る(中身の体積が合わない)。辺の端の処理を誤ると、角を大きく切り落とした形も
//! 返す([`volume`])。どれも形の検査では分からないので、ここで見る。

use super::*;
use kmb_cad::pieces::whole;
use std::collections::HashSet;

/// 面が選んだ辺に触れているとみなす距離(mm)。網と折れ線のずれより大きい
const TOUCH: f64 = 0.01;
/// 頂点が丸めで削る(足す)範囲の外にあるとみなす量(mm)
const BEYOND: f64 = 1e-3;
/// 2 つの面が突き抜けているとみなす深さ(mm)。網のずれ([`OUTLINE_TOL`])より大きい
const THROUGH: f64 = 0.005;

type Triangle = [P3; 3];

/// 網の三角形を、面の番号([`k::Mesh::face_names`])ごとに集める。
fn by_face(mesh: &k::Mesh) -> Vec<Vec<Triangle>> {
    let mut out = vec![Vec::new(); mesh.face_names.len()];
    for (t, f) in mesh.triangles.iter().zip(&mesh.triangle_faces) {
        if let Some(v) = out.get_mut(*f as usize) {
            v.push(t.map(|i| mesh.positions[i as usize].map(f64::from)));
        }
    }
    out
}

/// 点の集まりの箱を `grow` だけ広げた範囲。
fn bounds(points: &[P3], grow: f64) -> (P3, P3) {
    points.iter().fold(
        ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
        |(lo, hi), p| {
            (
                std::array::from_fn(|i| lo[i].min(p[i] - grow)),
                std::array::from_fn(|i| hi[i].max(p[i] + grow)),
            )
        },
    )
}

fn overlap(a: &(P3, P3), b: &(P3, P3)) -> bool {
    (0..3).all(|i| a.0[i] <= b.1[i] && b.0[i] <= a.1[i])
}

/// 点 `p` から折れ線 `line` までの距離。
pub(super) fn distance(line: &[P3], p: P3) -> f64 {
    line.windows(2)
        .map(|w| {
            let d = k::sub(w[1], w[0]);
            let t = k::dot(k::sub(p, w[0]), d) / k::dot(d, d).max(1e-300);
            let q = k::add(w[0], k::scale(d, t.clamp(0.0, 1.0)));
            let v = k::sub(p, q);
            k::dot(v, v).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// 線分 `a`–`b` が三角形 `t` の中を、両端とも [`THROUGH`] より深く突き抜けるか。
fn pierces(a: P3, b: P3, t: &Triangle) -> bool {
    let n = k::cross(k::sub(t[1], t[0]), k::sub(t[2], t[0]));
    let len = k::dot(n, n).sqrt();
    if len < 1e-12 {
        return false;
    }
    let n = k::scale(n, 1.0 / len);
    let (da, db) = (k::dot(k::sub(a, t[0]), n), k::dot(k::sub(b, t[0]), n));
    if da * db >= 0.0 || da.abs().min(db.abs()) < THROUGH {
        return false;
    }
    let p = k::add(a, k::scale(k::sub(b, a), da / (da - db)));
    (0..3).all(|i| {
        let side = k::cross(k::sub(t[(i + 1) % 3], t[i]), k::sub(p, t[i]));
        k::dot(side, n) >= 0.0
    })
}

fn cross(a: &Triangle, b: &Triangle) -> bool {
    (0..3).any(|i| pierces(a[i], a[(i + 1) % 3], b) || pierces(b[i], b[(i + 1) % 3], a))
}

/// 辺 `edges`(大きさ `shapes`)を丸めた形 `after` で、選んだ辺に触れていない形が元のまま残っているか。
/// `mesh` は丸める前の網。近くに別の形が無ければ、`after` の網は作らない。
pub(super) fn check(
    kernel: &dyn kmb_core::Kernel,
    body: kmb_core::ShapeHandle,
    mesh: &k::Mesh,
    faces: &[FaceInfo],
    edges: &[EdgeInfo],
    shapes: &[Shape],
    after: kmb_core::ShapeHandle,
) -> Result<(), kmb_core::KernelError> {
    let normal = |name: &str| {
        let f = faces.iter().find(|f| f.name == name)?;
        f.planar.map(|p| p.normal)
    };
    let lines: Vec<Vec<P3>> = edges.iter().map(|e| e.polyline(64)).collect();
    // 丸めが届きうる範囲(面の上の幅。平らでない面は角度が場所で変わるので、大きさの 2 倍まで見る)
    let reach: Vec<(P3, P3)> = edges
        .iter()
        .zip(shapes)
        .zip(&lines)
        .map(|((e, shape), line)| {
            let w = match (normal(&e.faces[0]), normal(&e.faces[1])) {
                (Some(a), Some(b)) => {
                    let (wa, wb) = shape.widths(k::dot(a, b));
                    wa.max(wb)
                }
                _ => 2.0 * shape.size(),
            };
            bounds(line, w)
        })
        .collect();
    let chosen: HashSet<&str> = edges
        .iter()
        .flat_map(|e| e.faces.iter().map(String::as_str))
        .collect();
    let before = by_face(mesh);
    let near: Vec<(&str, &Vec<Triangle>)> = mesh
        .face_names
        .iter()
        .map(String::as_str)
        .zip(&before)
        .filter(|(n, _)| !chosen.contains(n))
        .filter(|(_, ts)| {
            ts.iter().any(|t| {
                let b = bounds(t, 0.0);
                reach.iter().any(|r| overlap(r, &b))
            })
        })
        .collect();
    if near.is_empty() {
        return Ok(());
    }
    let out = kernel.mesh(after, OUTLINE_TOL)?;
    let all = by_face(&out);
    let left: HashSet<&str> = out.face_names.iter().map(|n| whole(n)).collect();
    for (name, ts) in near.iter().filter(|(n, _)| !left.contains(whole(n))) {
        let points = || ts.iter().flatten().copied();
        // 選んだ辺に触れる面は、丸めが端まで進んで飲み込むことがある
        if points().any(|p| lines.iter().any(|l| distance(l, p) < TOUCH)) {
            continue;
        }
        // 丸めの範囲の中で削り取られた(埋もれた)物だけが消えてよい。三角形の真ん中も見るのは、縁の
        // 点がどれも面の上にあって、間だけが範囲を外れる形(壁を抜ける穴)があるため
        let middles = ts
            .iter()
            .map(|t| k::scale(k::add(k::add(t[0], t[1]), t[2]), 1.0 / 3.0));
        let lost = points().chain(middles).any(|p| {
            let Some(e) = nearest(edges, &lines, p) else {
                return false;
            };
            !within(kernel, body, faces, e, p) || stays(&all, e.convex, p)
        });
        if lost {
            return Err(kmb_core::KernelError::Failed(format!(
                "辺の近くにある別の形(面 {name})が、仕上げの幅に飲み込まれて消えます"
            )));
        }
    }
    // 丸めでできた面と、それに接していない面が交わっていないか
    let old: HashSet<&str> = mesh.face_names.iter().map(|n| whole(n)).collect();
    let near: HashSet<&str> = near.iter().map(|(n, _)| whole(n)).collect();
    let mut joined = kernel.edges(after)?;
    joined.extend(kernel.arc_edges(after)?);
    joined.extend(kernel.curve_edges(after)?);
    let named = || out.face_names.iter().zip(&all);
    for (new, ts) in named().filter(|(n, _)| !old.contains(whole(n))) {
        let span = bounds(&ts.iter().flatten().copied().collect::<Vec<_>>(), 0.0);
        for (other, us) in named().filter(|(n, _)| near.contains(whole(n))) {
            if joined
                .iter()
                .any(|e| e.faces.contains(new) && e.faces.contains(other))
            {
                continue;
            }
            let us: Vec<_> = us
                .iter()
                .map(|u| (u, bounds(u, 0.0)))
                .filter(|(_, b)| overlap(b, &span))
                .collect();
            let hit = ts.iter().any(|t| {
                let b = bounds(t, 0.0);
                us.iter().any(|(u, c)| overlap(&b, c) && cross(t, u))
            });
            if hit {
                return Err(kmb_core::KernelError::Failed(format!(
                    "壁の向こうの面 {other} まで突き抜けます"
                )));
            }
        }
    }
    Ok(())
}

/// 辺 `edges`(大きさ `shapes`)を丸めた形 `after` の体積の変わり方が、選んだ辺の仕上げで変わりうる量
/// ([`room`])に収まっているか。
pub(super) fn volume(
    kernel: &dyn kmb_core::Kernel,
    body: kmb_core::ShapeHandle,
    faces: &[FaceInfo],
    edges: &[EdgeInfo],
    shapes: &[Shape],
    after: kmb_core::ShapeHandle,
) -> Result<(), kmb_core::KernelError> {
    let (v0, v1) = (kernel.volume(body)?, kernel.volume(after)?);
    let normal = |name: &String| {
        let f = faces.iter().find(|f| &f.name == name)?;
        f.planar.map(|p| p.normal)
    };
    let room: f64 = edges
        .iter()
        .zip(shapes)
        .map(|(e, s)| {
            let cos = normal(&e.faces[0])
                .zip(normal(&e.faces[1]))
                .map(|(a, b)| k::dot(a, b));
            room(&e.polyline(64), *s, cos)
        })
        .sum();
    if (v1 - v0).abs() > room + 1e-6 * v0.abs().max(1.0) {
        return Err(kmb_core::KernelError::Failed(format!(
            "仕上げた後の体積が {v0:.1} mm³ から {v1:.1} mm³ に変わり、選んだ辺の仕上げで変わる量を超えます"
        )));
    }
    Ok(())
}

/// 折れ線 `line` の辺の仕上げで変わりうる体積の上限(mm³)。断面は、辺と両側の面の幅の端を結ぶ三角形に
/// 収まるので、平らな面の間では 幅² / 2 より小さい。その 2 倍に、端の先へ延びる分(両端で幅 1 つずつ)を
/// 足す。`cos` は両面の法線の内積で、平らでない面は `None`(角度が場所で変わるので、165° の折れまで
/// 入る 8 倍にする)。
fn room(line: &[P3], shape: Shape, cos: Option<f64>) -> f64 {
    let (wa, wb) = shape.widths(cos.unwrap_or(0.0));
    let w = wa.max(wb);
    let len: f64 = line
        .windows(2)
        .map(|p| {
            let d = k::sub(p[1], p[0]);
            k::dot(d, d).sqrt()
        })
        .sum();
    let most = if cos.is_some() { 1.0 } else { 8.0 };
    most * w * w * (len + 2.0 * w)
}

/// 点 `p` にいちばん近い選んだ辺。
fn nearest<'a>(edges: &'a [EdgeInfo], lines: &[Vec<P3>], p: P3) -> Option<&'a EdgeInfo> {
    edges
        .iter()
        .zip(lines)
        .min_by(|a, b| distance(a.1, p).total_cmp(&distance(b.1, p)))
        .map(|(e, _)| e)
}

/// 消えた面の点 `p` が、丸めた後の形 `after` の消えてはいけない側に、[`THROUGH`] より深く入っているか。
/// 出っ張った辺では、点のまわりが削られずに中身のまま(くぼみが埋まった)。へこんだ辺では、点が
/// 足した分に埋もれずに外へ出たまま(出っ張りが無くなった)。
fn stays(after: &[Vec<Triangle>], convex: bool, p: P3) -> bool {
    let all = || after.iter().flatten();
    // 網の辺や頂点に当たりにくい、斜めの向き
    let ray = [0.381_966, 0.272_019, 0.883_204];
    let hits = all().filter(|t| ahead(t, p, ray)).count();
    (hits % 2 == 1) == convex && all().all(|t| off(t, p) > THROUGH)
}

/// 点 `p` から `ray` の向きへ進むと三角形 `t` に当たるか。
fn ahead(t: &Triangle, p: P3, ray: P3) -> bool {
    let (e, f) = (k::sub(t[1], t[0]), k::sub(t[2], t[0]));
    let h = k::cross(ray, f);
    let det = k::dot(e, h);
    if det.abs() < 1e-300 {
        return false;
    }
    let s = k::sub(p, t[0]);
    let u = k::dot(s, h) / det;
    let q = k::cross(s, e);
    let v = k::dot(ray, q) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && k::dot(f, q) / det > 0.0
}

/// 点 `p` から三角形 `t` までの距離。
fn off(t: &Triangle, p: P3) -> f64 {
    let n = k::cross(k::sub(t[1], t[0]), k::sub(t[2], t[0]));
    let len = k::dot(n, n).sqrt();
    let above = len > 1e-12
        && (0..3).all(|i| {
            let side = k::cross(k::sub(t[(i + 1) % 3], t[i]), k::sub(p, t[i]));
            k::dot(side, n) >= 0.0
        });
    if above {
        (k::dot(k::sub(p, t[0]), n) / len).abs()
    } else {
        distance(&[t[0], t[1], t[2], t[0]], p)
    }
}

/// 点 `p` が、いちばん近い選んだ辺 `e` の丸めで無くなってよい所にあるか。出っ張った辺では両側の面より中、
/// へこんだ辺では両側の面より外。外れていれば、削る(足す)範囲に入らない形の点。
fn within(
    kernel: &dyn kmb_core::Kernel,
    body: kmb_core::ShapeHandle,
    faces: &[FaceInfo],
    e: &EdgeInfo,
    p: P3,
) -> bool {
    e.faces.iter().all(|name| {
        // 面からの高さ(外向きが正)。測れない面は数えない
        let plane = faces
            .iter()
            .find(|f| &f.name == name)
            .and_then(|f| f.planar);
        let height = match plane {
            Some(q) => Some(k::dot(k::sub(p, q.point), q.normal)),
            None => kernel
                .face_jets(body, name, &[p])
                .ok()
                .and_then(|j| Some(k::dot(k::sub(p, j.first()?.p), j.first()?.normal()?))),
        };
        height.is_none_or(|h| if e.convex { h < BEYOND } else { h > -BEYOND })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_covers_every_section_but_not_a_lost_corner() {
        let line = [[0.0; 3], [10.0, 0.0, 0.0]];
        // 両面の法線の間の角 φ の辺の、断面の面積
        for deg in [5.0_f64, 30.0, 90.0, 150.0, 175.0] {
            let phi = deg.to_radians();
            let t = (phi / 2.0).tan();
            for (shape, area) in [
                (Shape::Round(2.0), 4.0 * (t - phi / 2.0)),
                (Shape::Flat(2.0), 2.0 * phi.sin()),
            ] {
                let most = room(&line, shape, Some(phi.cos()));
                assert!(area * 10.0 < most, "{deg}° {area} {most}");
                if deg <= 165.0 {
                    assert!(area * 10.0 < room(&line, shape, None), "{deg}° {area}");
                }
            }
        }
        // 幅 0.5 mm の面取りで 160 mm³ は変わらない
        assert!(room(&line, Shape::Flat(0.5), None) < 160.0);
    }
}
