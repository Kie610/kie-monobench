//! 形の上のいちばん近い点と、点の内外。測る道具が網で見つけた近い所を形そのもので詰めるのと、
//! AI が作った形の点の内外を確かめるのに使う。
use super::*;
use k::{ClosestPoint, PointSide, ShapePart};

impl SmlibKernel {
    pub(super) fn closest_on(
        &self,
        shape: ShapeHandle,
        part: &ShapePart,
        p: P3,
    ) -> Result<ClosestPoint, KernelError> {
        self.require_brep(shape, "いちばん近い点")?;
        if let Some((k, inner)) = self.imported(shape) {
            return k.closest_point(inner, part, p);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        match part {
            ShapePart::Edge { at } => {
                let edge = edge_near(&mut s, shape, *at)?;
                let (point, distance) = s
                    .get(shape)?
                    .brep
                    .edge_closest(edge, p)
                    .map_err(failed("辺のいちばん近い点"))?;
                Ok(ClosestPoint {
                    point,
                    distance,
                    face: None,
                    normal: None,
                })
            }
            ShapePart::Face { name } => {
                let sh = s.get(shape)?;
                let i = sh
                    .names
                    .iter()
                    .position(|n| n == name)
                    .ok_or_else(|| KernelError::Failed(format!("面 {name} がありません")))?;
                on_face(sh, i, p)
            }
            ShapePart::Body => {
                let sh = s.get(shape)?;
                let (_, i, _) = nearest_faces(sh, p)?
                    .into_iter()
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .ok_or_else(|| KernelError::Failed("面がありません".into()))?;
                on_face(sh, i, p)
            }
        }
    }

    /// 点 `at` を通る辺(`at` にいちばん近い辺)の、曲線の長さ。
    pub(super) fn edge_length_at(&self, shape: ShapeHandle, at: P3) -> Result<f64, KernelError> {
        self.require_brep(shape, "辺の長さ")?;
        if let Some((k, inner)) = self.imported(shape) {
            return k.edge_length(inner, at);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let edge = edge_near(&mut s, shape, at)?;
        s.get(shape)?
            .brep
            .edge_length(edge)
            .map_err(failed("辺の長さ"))
    }

    /// 面のいちばん近い点 `q` と、そこでの外向きの法線 `n` から、`p - q` が `n` と同じ向きなら外。
    /// いちばん近い点が辺や頂点(いくつもの面が同じ距離)なら、`p - q` の向きにいちばんそろう法線の
    /// 面で決める(出っ張った角の外の点は、どちらかの面の法線と鋭い角をなす)。
    pub(super) fn classify_at(
        &self,
        shape: ShapeHandle,
        p: P3,
        tolerance: f64,
    ) -> Result<PointSide, KernelError> {
        self.require_solid(shape, "点の内外")?;
        if let Some((k, inner)) = self.imported(shape) {
            return k.classify_point(inner, p, tolerance);
        }
        let _g = ffi::lock()?;
        let s = self.lock();
        let sh = s.get(shape)?;
        let near = nearest_faces(sh, p)?;
        let least = near.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
        if !least.is_finite() {
            return Err(KernelError::Failed("面がありません".into()));
        }
        if least <= tolerance {
            return Ok(PointSide::Boundary);
        }
        let mut best: Option<f64> = None;
        for (d, i, q) in &near {
            if *d > least * (1.0 + 1e-6) + 1e-9 {
                continue;
            }
            let Ok(n) = sh.brep.face_normal(*i, *q) else {
                continue;
            };
            let v = k::scale(k::sub(p, *q), 1.0 / d);
            let c = k::dot(v, n) / k::dot(n, n).sqrt();
            if best.is_none_or(|b| c.abs() > b.abs()) {
                best = Some(c);
            }
        }
        match best {
            Some(c) if c > 0.0 => Ok(PointSide::Outside),
            Some(_) => Ok(PointSide::Inside),
            None => Err(KernelError::Failed(
                "面の向きを求められず、点の内外を決められません".into(),
            )),
        }
    }
}

/// 面ごとの、点 `p` にいちばん近い点(距離・面の番号・点)。求められない面は飛ばす。
fn nearest_faces(sh: &Shape, p: P3) -> Result<Vec<(f64, usize, P3)>, KernelError> {
    Ok((0..sh.names.len())
        .filter_map(|i| {
            let (q, d) = sh.brep.face_closest(i, p).ok()?;
            Some((d, i, q))
        })
        .collect())
}

fn on_face(sh: &Shape, i: usize, p: P3) -> Result<ClosestPoint, KernelError> {
    let (point, distance) = sh
        .brep
        .face_closest(i, p)
        .map_err(failed("面のいちばん近い点"))?;
    let normal = sh.brep.face_normal(i, point).ok().map(|n| {
        let l = k::dot(n, n).sqrt();
        k::scale(n, 1.0 / l)
    });
    Ok(ClosestPoint {
        point,
        distance,
        face: Some(sh.names[i].clone()),
        normal,
    })
}

/// 点 `at` にいちばん近い辺の番号(形ごとに覚えておく)。
fn edge_near(s: &mut Store, shape: ShapeHandle, at: P3) -> Result<usize, KernelError> {
    let key = (shape.0, at.map(f64::to_bits));
    if let Some(&i) = s.edges.near.get(&key) {
        return Ok(i);
    }
    let i = s
        .get(shape)?
        .brep
        .edge_near(at)
        .map_err(failed("辺を探す"))?;
    s.edges.near.insert(key, i);
    Ok(i)
}
