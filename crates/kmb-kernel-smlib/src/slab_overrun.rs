//! 面を動かす板が、動かす面の隣の面を越えた所の見分けと直し。
//!
//! 板は、動かす面のまわりの面をどこまでも延ばして閉じる。止まり穴の口の円錐を広げて、円錐の下の円筒の
//! 壁を呑み込むと、延ばした円筒が穴の底を突き抜け、底の下に輪の形の溝を掘る。溝の内側の壁は、円筒の面の
//! 続きなのに表裏が逆になる。ポケットの壁のように正しく延びた面は、元の面と同じ向きを向く。

use super::*;
use k::{Plane, ProfileEdge, Region};

/// 面の上にあるとみなす隔たり(mm)
const ON_FACE: f64 = 1e-6;
/// 元の面より外へ延びた所とみなす隔たり(mm)
const BEYOND: f64 = 1e-5;

/// なめらかにつながるとみなす、法線の向きの余弦(2°)
const SMOOTH_COS: f64 = 0.999_39;

/// 隣の面を越えて、表裏が逆の面ができた所。
pub(super) struct Overrun {
    /// 越えられた面(元の形の面の添字)
    face: usize,
    pub at: P3,
}

/// 先の平らな面までで止めて、板を引いた形。
pub(super) struct ToEnd {
    pub shape: ShapeHandle,
    /// 先の面までの、板の体積
    pub slab_volume: f64,
    /// 先の面の平面(面の上の点と、外向きの法線)
    pub plane: (P3, P3),
}

/// 板の面の名前 `name` が元の形の面の続きなら、その面の添字(同じ名前の面が分かれた時の番号は外す)。
fn source(names: &[String], name: &str) -> Option<usize> {
    let find = |n: &str| names.iter().position(|m| m == n);
    find(name).or_else(|| find(name.rsplit_once('#')?.0))
}

/// 板の縁の面(動かさない面の続き)と、その元の面の添字の組。
pub(super) fn sides(src: &Shape, slab: &Shape, moved: &[String]) -> Vec<(usize, usize)> {
    slab.names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| Some((i, source(&src.names, n)?)))
        .filter(|(_, j)| !moved.contains(&src.names[*j]))
        .collect()
}

/// 板 `slab` を足し引きした `result` の面のうち、元の形の面の続きなのに表裏が逆の物(最初の 1 つ)。
pub(super) fn first(
    src: &Shape,
    slab: &Shape,
    result: &Shape,
    moved: &[String],
) -> Result<Option<Overrun>, KernelError> {
    let gap = |b: &Brep, i: usize, p: P3| b.face_distance(i, p).map_err(failed("面までの距離"));
    let normal = |b: &Brep, i: usize, p: P3| b.face_normal(i, p).map_err(failed("面の向き"));
    let sides = sides(src, slab, moved);
    if sides.is_empty() {
        return Ok(None);
    }
    let faces = result
        .brep
        .faces(ffi::FACE_INNER_POINT)
        .map_err(failed("面の列挙"))?;
    for (r, f) in faces.iter().enumerate() {
        for &(i, j) in &sides {
            if gap(&slab.brep, i, f.point)? < ON_FACE
                && gap(&src.brep, j, f.point)? > BEYOND
                && k::dot(
                    normal(&result.brep, r, f.point)?,
                    normal(&src.brep, j, f.point)?,
                ) < -0.5
            {
                return Ok(Some(Overrun {
                    face: j,
                    at: f.point,
                }));
            }
        }
    }
    Ok(None)
}

/// 板が、まわりの面の続きでない縁(動かす面に垂直な壁)で閉じて、その壁が `result` に残ったか。
/// 動かす面がまわりの面と角で出会う時は、縁はまわりの面を延ばした所に来るはずで、どのまわりの面とも
/// 向きの違う壁は、宙に浮いた余りになる(小さな円錐の面が、向かい合う側と交わる所を越えるまで動かした時
/// など)。まわりの面になめらかにつながる面では、動かした分の段がその壁になるので正しい。
pub(super) fn bare_rim(
    src: &Shape,
    result: &Shape,
    moved: &[String],
    tag: &str,
) -> Result<bool, KernelError> {
    let rim = format!("{tag}:face");
    let rims: Vec<usize> = (0..result.names.len())
        .filter(|&i| result.names[i].split('#').next() == Some(rim.as_str()))
        .collect();
    if rims.is_empty() {
        return Ok(false);
    }
    let normal = |b: &Brep, f: usize, p: P3| b.face_normal(f, p).map_err(failed("面の向き"));
    let is_moved = |f: usize| src.names.get(f).is_some_and(|n| moved.contains(n));
    let mut around = Vec::new();
    for e in src.brep.all_edges().map_err(failed("辺の列挙"))? {
        let [a, b] = e.faces;
        if is_moved(a) == is_moved(b) || a >= src.names.len() || b >= src.names.len() {
            continue;
        }
        let p = e.points[e.points.len() / 2];
        if k::dot(normal(&src.brep, a, p)?, normal(&src.brep, b, p)?) > SMOOTH_COS {
            return Ok(false);
        }
        around.push(if is_moved(a) { b } else { a });
    }
    let faces = result
        .brep
        .faces(ffi::FACE_INNER_POINT)
        .map_err(failed("面の列挙"))?;
    for r in rims {
        let p = faces[r].point;
        let n = normal(&result.brep, r, p)?;
        let mut continues = false;
        for &j in &around {
            continues |= k::dot(n, normal(&src.brep, j, p)?).abs() > SMOOTH_COS;
        }
        if !continues {
            return Ok(true);
        }
    }
    Ok(false)
}

impl SmlibKernel {
    /// 越えられた面の先の平らな面(止まり穴の底など)でボディを 2 つに切り、動かす面のある側だけから板を
    /// 引いて、元どおりにつなぐ。先の面より奥は削らないので、溝ができない。先の面が平らでない時は `None`。
    ///
    /// 板の方を先の面で切り落とすと、体積は合うが、SMLib が切り口の円の辺に古い頂点を残し、網が崩れる。
    pub(super) fn subtract_to_end(
        &self,
        shape: ShapeHandle,
        slab: ShapeHandle,
        over: &Overrun,
        moved: &[String],
        tag: &str,
    ) -> Result<Option<ToEnd>, KernelError> {
        let Some((name, point, normal)) = self.flat_end(shape, over, moved)? else {
            return Ok(None);
        };
        let mut made = Vec::new();
        let out = (|| {
            let (lo, hi) = self.bounds(shape)?;
            let d = k::sub(hi, lo);
            let reach = k::dot(d, d).sqrt() + 1.0;
            let middle = k::scale(k::add(lo, hi), 0.5);
            let up = k::dot(k::sub(middle, point), normal);
            let foot = k::sub(middle, k::scale(normal, up));
            let cut = format!("{tag}:cut");
            let mut keep = |h: ShapeHandle| {
                made.push(h);
                h
            };
            let half = keep(self.half_box(foot, normal, reach, &cut)?);
            // 切り口は先の面の続きなので、つないだ後に残る所はその面の名前にする
            let half = keep(self.rename_faces(half, &[(format!("{cut}:start"), name)])?);
            let near = keep(self.boolean(BooleanOp::Intersect, shape, half)?);
            let far = keep(self.boolean(BooleanOp::Subtract, shape, half)?);
            let near = keep(self.boolean(BooleanOp::Subtract, near, slab)?);
            let whole = keep(self.boolean(BooleanOp::Union, far, near)?);
            let (got, want) = (self.volume(whole)?, self.volume(near)? + self.volume(far)?);
            if (got - want).abs() > want.abs() * 1e-6 {
                return Err(KernelError::Failed(format!(
                    "切った所をつなげません(体積 {got} と {want})"
                )));
            }
            let used = keep(self.boolean(BooleanOp::Intersect, slab, half)?);
            Ok(ToEnd {
                shape: whole,
                slab_volume: self.volume(used)?,
                plane: (point, normal),
            })
        })();
        let _g = ffi::lock_wait();
        let mut s = self.lock();
        for h in made {
            if out.as_ref().ok().map(|r| r.shape) != Some(h) {
                s.forget(h);
            }
        }
        out.map(Some)
    }

    /// 越えられた面の隣の平らな面のうち、越えた所がその奥にある物(名前・面の上の点・外向きの法線)。
    fn flat_end(
        &self,
        shape: ShapeHandle,
        over: &Overrun,
        moved: &[String],
    ) -> Result<Option<(String, P3, P3)>, KernelError> {
        let _g = ffi::lock()?;
        let s = self.lock();
        let src = s.get(shape)?;
        let faces = src.brep.faces(0).map_err(failed("面の列挙"))?;
        let edges = src.brep.all_edges().map_err(failed("辺の列挙"))?;
        Ok(edges
            .iter()
            .filter(|e| e.faces.contains(&over.face))
            .flat_map(|e| e.faces)
            .filter_map(|g| Some((g, faces.get(g)?)))
            .find(|(g, f)| {
                f.planar != 0
                    && !moved.contains(&src.names[*g])
                    && k::dot(k::sub(over.at, f.plane_point), f.normal) < -ON_FACE
            })
            .map(|(g, f)| (src.names[g].clone(), f.plane_point, k::normalize(f.normal))))
    }

    /// 点 `foot` を中心に、向き `n` へ `reach` の厚みを持つ、一辺 `2 × reach` の箱。
    fn half_box(&self, foot: P3, n: P3, reach: f64, tag: &str) -> Result<ShapeHandle, KernelError> {
        let side = if n[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let x = k::normalize(k::cross(side, n));
        let c = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
            .map(|q: [f64; 2]| q.map(|v| v * reach));
        let edges = (0..4)
            .map(|i| ProfileEdge {
                curve: None,
                name: format!("q{i}"),
                segment: Segment::Line {
                    a: c[i],
                    b: c[(i + 1) % 4],
                },
                reversed: false,
            })
            .collect();
        let profile = Profile {
            plane: Plane {
                origin: foot,
                x_axis: x,
                y_axis: k::cross(n, x),
            },
            regions: vec![Region {
                outer: ProfileLoop { edges },
                holes: vec![],
            }],
        };
        self.extrude(&profile, 0.0, reach, tag)
    }
}
