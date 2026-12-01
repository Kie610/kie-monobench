//! 辺の曲線と面の微分の評価。曲率のくしと辺をまたぐ面のつながりの検査が使う。
use super::*;
use k::{CurveJet, SurfaceJet};

impl SmlibKernel {
    pub(super) fn edge_jets_of(
        &self,
        shape: ShapeHandle,
        faces: &[String; 2],
        count: usize,
    ) -> Result<Vec<CurveJet>, KernelError> {
        self.require_brep(shape, "辺の曲線の評価")?;
        if let Some((k, inner)) = self.imported(shape) {
            return k.edge_jets(inner, faces, count);
        }
        let _g = ffi::lock()?;
        let s = self.lock();
        let sh = s.get(shape)?;
        let f0 = face_index(sh, &faces[0])?;
        let f1 = face_index(sh, &faces[1])?;
        let raw = sh
            .brep
            .edge_jets(f0, f1, count)
            .map_err(failed("辺の曲線の評価"))?;
        Ok(raw
            .into_iter()
            .map(|[p, d1, d2]| CurveJet { p, d1, d2 })
            .collect())
    }

    pub(super) fn face_jets_of(
        &self,
        shape: ShapeHandle,
        face: &str,
        points: &[P3],
    ) -> Result<Vec<SurfaceJet>, KernelError> {
        self.require_brep(shape, "面の微分の評価")?;
        if let Some((k, inner)) = self.imported(shape) {
            return k.face_jets(inner, face, points);
        }
        let _g = ffi::lock()?;
        let s = self.lock();
        let sh = s.get(shape)?;
        let i = face_index(sh, face)?;
        let raw = sh
            .brep
            .face_jets(i, points)
            .map_err(failed("面の微分の評価"))?;
        Ok(raw
            .into_iter()
            .map(|[p, su, sv, suu, suv, svv, outward]| SurfaceJet {
                p,
                su,
                sv,
                suu,
                suv,
                svv,
                outward,
            })
            .collect())
    }
}

/// 面の名前の添字。無ければ参照切れとして断る(別の面で代えない)。
fn face_index(sh: &Shape, name: &str) -> Result<usize, KernelError> {
    sh.names
        .iter()
        .position(|n| n == name)
        .ok_or_else(|| KernelError::Failed(format!("面 {name} がありません")))
}
