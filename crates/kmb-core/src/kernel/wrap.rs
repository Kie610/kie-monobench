//! 平らな領域を円筒の面へ巻き付ける時の座標([`CylinderWrap`])。
//!
//! 平らな座標 (s, a) の s を面の半径で測った弧の長さ、a を軸の向きの位置とみなし、円筒の上の点へ
//! 写す。巻き付けの立体([`Kernel::wrap_solid`])と、同じ写し方で平らな経路を回転軸へ巻く加工が
//! この式を共有する。

use super::*;

/// 円筒への巻き付けの座標。平らな座標 (s, a) を、角度 `s / radius`・軸の向きの位置 `a`・
/// 軸からの距離 `r` の点へ写す。
///
/// `e1` が角度 0 の向き、`e2` が角度の増える向きで、どちらも軸に直角な単位の向き。
/// `e1`・`e2`・`axis` の右手・左手は問わない(筒の内側の壁へ、外から見て読める向きに巻くと
/// 左手になる)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CylinderWrap {
    /// 軸の上の点。a = 0・角度 0 の線はこの点から `e1` の向きにある。
    pub origin: P3,
    /// 軸の単位の向き。a が増える向き。
    pub axis: P3,
    pub e1: P3,
    pub e2: P3,
    /// 弧の長さを測る面の半径(mm)。
    pub radius: f64,
}

impl CylinderWrap {
    /// (s, a) を軸から `r` 離れた円筒の上へ写した点。
    pub fn point(&self, s: f64, a: f64, r: f64) -> P3 {
        let (sin, cos) = (s / self.radius).sin_cos();
        add(
            add(self.origin, scale(self.axis, a)),
            add(scale(self.e1, r * cos), scale(self.e2, r * sin)),
        )
    }

    /// [`CylinderWrap::point`] を s と a で微分した向き(軸から `r` の円筒の上)。
    pub fn derivatives(&self, s: f64, r: f64) -> (P3, P3) {
        let (sin, cos) = (s / self.radius).sin_cos();
        let k = r / self.radius;
        (
            add(scale(self.e1, -k * sin), scale(self.e2, k * cos)),
            self.axis,
        )
    }

    /// 空間の点を (s, a, 軸からの距離) へ戻す。角度は -π〜π(s は -π·radius〜π·radius)。
    pub fn inverse(&self, p: P3) -> (f64, f64, f64) {
        let d = sub(p, self.origin);
        let a = dot(d, self.axis);
        let (x, y) = (dot(d, self.e1), dot(d, self.e2));
        (y.atan2(x) * self.radius, a, x.hypot(y))
    }

    /// `e1`・`e2`・`axis` が右手の組か(`e1 × e2` が `axis` の向き)。
    pub fn right_handed(&self) -> bool {
        dot(cross(self.e1, self.e2), self.axis) > 0.0
    }

    /// 向きが単位で互いに直角か、半径が正かを確かめる。誤りなら理由。
    pub fn problem(&self) -> Option<&'static str> {
        let unit = |v: P3| (dot(v, v).sqrt() - 1.0).abs() < 1e-6;
        if !(self.radius.is_finite() && self.radius > 0.0) {
            return Some("巻き付ける面の半径は 0 より大きくしてください");
        }
        if !(unit(self.axis) && unit(self.e1) && unit(self.e2)) {
            return Some("巻き付けの向きが単位の長さではありません");
        }
        let tiny = |x: f64| x.abs() < 1e-6;
        if !(tiny(dot(self.axis, self.e1))
            && tiny(dot(self.axis, self.e2))
            && tiny(dot(self.e1, self.e2)))
        {
            return Some("巻き付けの向きが互いに直角ではありません");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(left: bool) -> CylinderWrap {
        CylinderWrap {
            origin: [1.0, 2.0, 3.0],
            axis: [0.0, 0.0, 1.0],
            e1: [1.0, 0.0, 0.0],
            e2: [0.0, if left { -1.0 } else { 1.0 }, 0.0],
            radius: 10.0,
        }
    }

    /// 確かめること: 弧の長さが面の半径で角度になり、軸の向きはそのまま。戻すと元の (s, a, r)。
    #[test]
    fn point_and_inverse() {
        let w = wrap(false);
        let q = std::f64::consts::FRAC_PI_2 * 10.0;
        let p = w.point(q, 4.0, 12.0);
        assert!((p[0] - 1.0).abs() < 1e-12 && (p[1] - 14.0).abs() < 1e-12);
        assert!((p[2] - 7.0).abs() < 1e-12);
        let (s, a, r) = w.inverse(w.point(3.0, -2.0, 9.5));
        assert!((s - 3.0).abs() < 1e-12 && (a + 2.0).abs() < 1e-12 && (r - 9.5).abs() < 1e-12);
        assert!(w.right_handed() && !wrap(true).right_handed());
        assert!(w.problem().is_none());
        assert!(CylinderWrap { radius: 0.0, ..w }.problem().is_some());
    }

    /// 確かめること: s の微分は差分と合う(軸から r の円筒では r / radius 倍)。
    #[test]
    fn derivative_matches_difference() {
        let w = wrap(true);
        let (ds, da) = w.derivatives(2.0, 12.0);
        let h = 1e-6;
        let d = sub(w.point(2.0 + h, 1.0, 12.0), w.point(2.0 - h, 1.0, 12.0));
        for i in 0..3 {
            assert!((d[i] / (2.0 * h) - ds[i]).abs() < 1e-6);
        }
        assert_eq!(da, w.axis);
    }

    /// 確かめること: 巻き付けを作れないカーネルは、対応していない誤りを返す(既定の実装)。
    #[test]
    fn default_is_unsupported() {
        let r = NullKernel.wrap_solid(&[], &wrap(false), 9.0, 11.0, "w");
        assert!(matches!(r, Err(KernelError::Unsupported(_))));
    }
}
