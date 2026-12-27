//! 内側の面を作れない小さな所のある立体のシェル。
//!
//! 壁の厚さ以下の半径で丸めた角は、内側へ動かすと丸めの半径が 0 以下になる。壁の厚さの 2 倍以下の幅の
//! 台は、向かい合う内側の面が入れ替わる。どちらも中に空所を作らないので、内側の面をそのまま動かす
//! 作り方では失敗する。ここでは、そうした丸めを角に戻し台を外した形で中の空所だけを作り、その空所を
//! 元の立体から引く。外側には丸めも台も残り、丸めの内側は角になり、台は中の詰まったまま残る。
//!
//! 見分けられない所や、作った空所が計算と合わない時は失敗にし、呼び出し側が元の理由を返す。

use super::*;
use k::{Plane, ProfileEdge, Region};

/// 長さの許し(mm)。ちょうど壁の厚さの丸めと、ちょうど 2 倍の幅の台を、つぶれる側に含める。
const SNUG: f64 = 1e-4;
/// 台の幅を測る網の粗さ(mm)。丸い側面の幅は、多くてもこの分だけ狭く測る。
const SPAN_CHORD: f64 = 1e-3;
/// 丸めの面を調べる点の数(面ごとの上限)
const SAMPLES: usize = 6;
/// 台を外す回数の上限(台の上に台が載る形は、上から 1 つずつ外す)
const BOSSES: usize = 32;

fn give_up(m: impl Into<String>) -> KernelError {
    KernelError::Failed(m.into())
}

/// 立体の面のつながりと、面の上の点。
struct Layout {
    faces: Vec<JcFace>,
    names: Vec<String>,
    /// 縁を共有する面の組
    pairs: Vec<[usize; 2]>,
    /// 面ごとの、網の頂点
    points: Vec<Vec<P3>>,
}

impl Layout {
    fn near(&self, f: usize) -> HashSet<usize> {
        self.pairs
            .iter()
            .filter_map(|&[a, b]| match (a == f, b == f) {
                (true, false) => Some(b),
                (false, true) => Some(a),
                _ => None,
            })
            .collect()
    }

    /// `use_face` の面だけをたどって、つながる組に分ける。
    fn groups(&self, use_face: &dyn Fn(usize) -> bool) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.faces.len()];
        let mut out = Vec::new();
        for start in 0..self.faces.len() {
            if seen[start] || !use_face(start) {
                continue;
            }
            seen[start] = true;
            let mut group = vec![start];
            let mut at = 0;
            while at < group.len() {
                let mut next: Vec<usize> = self.near(group[at]).into_iter().collect();
                next.sort_unstable();
                for g in next {
                    if !seen[g] && use_face(g) {
                        seen[g] = true;
                        group.push(g);
                    }
                }
                at += 1;
            }
            out.push(group);
        }
        out
    }
}

/// 壁の厚さ以下の半径の、出っ張った丸めの面。
struct Round {
    face: usize,
    /// 面の上の 1 点と、そこでの外向きの法線
    at: P3,
    normal: P3,
    radius: f64,
    /// 帯の向き(円筒の丸めの軸の向き)。角の球の面は `None`
    along: Option<P3>,
}

/// 点での主曲率(出っ張りを正とし、大きい順)と、小さい方の向き。
fn curvature(j: &[P3; 7]) -> Option<([f64; 2], P3)> {
    let [_, su, sv, suu, suv, svv, n] = *j;
    let (e, f, g) = (k::dot(su, su), k::dot(su, sv), k::dot(sv, sv));
    let (l, m, o) = (-k::dot(suu, n), -k::dot(suv, n), -k::dot(svv, n));
    let det = e * g - f * f;
    // 球の極のように、媒介変数の決め方で片方の微分がつぶれる点では、曲率を正しく求められない
    if det <= 1e-10 * e.max(g).powi(2) {
        return None;
    }
    let mean = (e * o - 2.0 * f * m + g * l) / (2.0 * det);
    let gauss = (l * o - m * m) / det;
    let d = (mean * mean - gauss).max(0.0).sqrt();
    let (big, small) = (mean + d, mean - d);
    // (II − small·I) x = 0 の x。2 本の行のうち大きい方から求める
    let (a, b, c) = (l - small * e, m - small * f, o - small * g);
    let (x, y) = if a.hypot(b) >= b.hypot(c) {
        (-b, a)
    } else {
        (-c, b)
    };
    let v = k::add(k::scale(su, x), k::scale(sv, y));
    Some(([big, small], k::normalize(v)))
}

/// 点の並びの、向き `n` への広がり。
fn span<'a>(points: impl Iterator<Item = &'a P3>, n: P3) -> f64 {
    let (lo, hi) = points.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
        let d = k::dot(*p, n);
        (lo.min(d), hi.max(d))
    });
    hi - lo
}

impl SmlibKernel {
    /// つぶれる丸めと台を除いた形で中の空所を作り、`shape` から引いたシェル。除く所が無い時や、
    /// 結果が計算と合わない時は失敗にする。
    pub(super) fn shell_past_small_parts(
        &self,
        shape: ShapeHandle,
        open: &[String],
        thickness: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        let mut made = Vec::new();
        let out = self.small_parts_shell(shape, open, thickness, tag, &mut made);
        // 途中の形は SMLib の錠を持って捨てる
        let _g = ffi::lock_wait();
        let mut s = self.lock();
        for h in made {
            if out.as_ref().ok() != Some(&h) {
                s.forget(h);
            }
        }
        out
    }

    fn small_parts_shell(
        &self,
        shape: ShapeHandle,
        open: &[String],
        t: f64,
        tag: &str,
        made: &mut Vec<ShapeHandle>,
    ) -> Result<ShapeHandle, KernelError> {
        let mut base = shape;
        for _ in 0..BOSSES {
            let Some(h) = self.without_thin_boss(base, open, t)? else {
                break;
            };
            made.push(h);
            base = h;
        }
        base = self.without_small_rounds(base, open, t, tag, made)?;
        if base == shape {
            return Err(give_up("内側でつぶれる丸めと台がありません"));
        }
        let hollow = self.offset_shell(base, open, t, tag)?;
        made.push(hollow);
        let void = self.boolean(BooleanOp::Subtract, base, hollow)?;
        made.push(void);
        let out = self.boolean(BooleanOp::Subtract, shape, void)?;
        made.push(out);
        // 空所が元の立体の中に収まっていれば、減った体積は空所の体積と同じになる
        let whole = self.volume(shape)?;
        let want = whole - (self.volume(base)? - self.volume(hollow)?);
        let got = self.volume(out)?;
        if (got - want).abs() > whole.abs() * 1e-6 {
            return Err(give_up(format!(
                "中の空所を引いた体積が合いません({got} と {want})"
            )));
        }
        let _g = ffi::lock()?;
        let s = self.lock();
        let (src, r) = (s.get(shape)?, s.get(out)?);
        check_shell(&src.brep, &r.brep, t, open.is_empty())?;
        // 内側の面は、開けない元の面のどれからも壁の厚さだけ離れている
        let inner = format!("{tag}:in:");
        let faces = r
            .brep
            .faces(ffi::FACE_INNER_POINT)
            .map_err(failed("面の列挙"))?;
        for (f, _) in faces
            .iter()
            .zip(&r.names)
            .filter(|(_, n)| n.starts_with(&inner))
        {
            for i in (0..src.names.len()).filter(|&i| !open.contains(&src.names[i])) {
                let gap = src
                    .brep
                    .face_distance(i, f.point)
                    .map_err(failed("面までの距離"))?;
                if gap < t * (1.0 - 1e-3) {
                    return Err(give_up(format!("壁が {gap} mm しか残りません")));
                }
            }
        }
        log::debug!("内側でつぶれる丸めや台を除いて、中の空所を作った");
        Ok(out)
    }

    fn layout(&self, shape: ShapeHandle) -> Result<Layout, KernelError> {
        let _g = ffi::lock()?;
        let s = self.lock();
        let sh = s.get(shape)?;
        let faces = sh.brep.faces(0).map_err(failed("面の列挙"))?;
        let edges = sh.brep.all_edges().map_err(failed("辺の列挙"))?;
        let mesh = sh
            .brep
            .mesh(SPAN_CHORD, MESH_ANGLE_DEG)
            .map_err(failed("網"))?;
        if mesh.failed_faces > 0 {
            return Err(give_up("網にできない面があります"));
        }
        let mut points = vec![Vec::new(); faces.len()];
        let mut seen = vec![false; mesh.positions.len() / 3];
        for (tri, &f) in mesh.triangles.as_chunks::<3>().0.iter().zip(&mesh.tri_face) {
            for &v in tri {
                let v = v as usize;
                if !std::mem::replace(&mut seen[v], true) {
                    let p = &mesh.positions[v * 3..v * 3 + 3];
                    points[f as usize].push([p[0].into(), p[1].into(), p[2].into()]);
                }
            }
        }
        Ok(Layout {
            faces,
            names: sh.names.clone(),
            pairs: edges.iter().map(|e| e.faces).collect(),
            points,
        })
    }

    /// 平らな面の上に載る、壁の厚さの 2 倍以下の幅の台を 1 つ外した形。無ければ `None`。
    ///
    /// 幅は、立った平らな側面に垂直な向きの広がりか、立った軸からの広がりの 2 倍で測る。どちらかが
    /// 壁の 2 倍以下なら、台のどこにも壁より深い所は無い。
    fn without_thin_boss(
        &self,
        shape: ShapeHandle,
        open: &[String],
        t: f64,
    ) -> Result<Option<ShapeHandle>, KernelError> {
        let l = self.layout(shape)?;
        let arcs = {
            let _g = ffi::lock()?;
            self.lock().arc_edges(shape)?
        };
        let is_open = |f: usize| open.contains(&l.names[f]);
        // `up` は根元の面の法線。根元の側は箱の中へ続くので、幅は `up` に垂直な向きだけで測る
        // (低くて広い台を、低いことで細いとみなさない)
        let thin = |boss: &[usize], up: P3| {
            let points = || boss.iter().flat_map(|&f| &l.points[f]);
            let flat = boss.iter().any(|&f| {
                let n = l.faces[f].normal;
                l.faces[f].planar != 0
                    && k::dot(n, up).abs() < 1e-6
                    && span(points(), n) <= 2.0 * t + SNUG
            });
            flat || arcs
                .iter()
                .filter(|a| boss.contains(&(a.f0 as usize)) || boss.contains(&(a.f1 as usize)))
                .any(|a| {
                    k::dot(k::normalize(a.axis), up).abs() > 1.0 - 1e-9
                        && points().all(|p| {
                            let r = k::cross(k::sub(*p, a.center), up);
                            k::dot(r, r).sqrt() <= t + SNUG
                        })
                })
        };
        let mut found: Option<(Vec<usize>, usize)> = None;
        for base in (0..l.faces.len()).filter(|&f| l.faces[f].planar != 0 && !is_open(f)) {
            let (p0, n) = (l.faces[base].plane_point, l.faces[base].normal);
            let near = l.near(base);
            for boss in l.groups(&|f| f != base) {
                if found.as_ref().is_some_and(|(b, _)| b.len() >= boss.len())
                    || !boss.iter().any(|f| near.contains(f))
                    || boss.iter().any(|&f| is_open(f))
                {
                    continue;
                }
                let above = boss
                    .iter()
                    .flat_map(|&f| &l.points[f])
                    .all(|p| k::dot(k::sub(*p, p0), n) >= -SNUG);
                if above && thin(&boss, n) {
                    found = Some((boss, base));
                }
            }
        }
        let Some((boss, base)) = found else {
            return Ok(None);
        };
        let before = self.volume(shape)?;
        let h = {
            let _g = ffi::lock()?;
            let mut s = self.lock();
            let sh = s.get(shape)?;
            let brep = sh
                .brep
                .remove_boss(&boss, base)
                .map_err(failed("台の削除"))?;
            let (manifold, solids, _) = brep.check().map_err(failed("立体の検査"))?;
            if !manifold || solids < 1 {
                return Err(give_up("台を外した形が閉じた立体になりません"));
            }
            let faces = brep.faces(0).map_err(failed("面の列挙"))?;
            let names = adopt(&s, &faces, &[]);
            s.put(brep, names)?
        };
        if self.volume(h)? >= before {
            let _g = ffi::lock()?;
            self.lock().forget(h);
            return Err(give_up("外した所が台ではありません"));
        }
        Ok(Some(h))
    }

    /// 壁の厚さ以下の半径で出っ張った丸めを、角に戻した形。無ければ `base` のまま。
    fn without_small_rounds(
        &self,
        base: ShapeHandle,
        open: &[String],
        t: f64,
        tag: &str,
        made: &mut Vec<ShapeHandle>,
    ) -> Result<ShapeHandle, KernelError> {
        let l = self.layout(base)?;
        let rounds = self.small_rounds(base, &l, open, t)?;
        let mut out = base;
        for group in l.groups(&|f| rounds.iter().any(|r| r.face == f)) {
            let names: Vec<String> = group.iter().map(|&f| l.names[f].clone()).collect();
            let sharp = match self.remove_blend_faces(out, &names, tag) {
                Ok(h) => {
                    made.push(h);
                    h
                }
                // 角の球を挟んで続く丸めは、面を延ばすだけでは戻せない。両側の平らな面の間を埋める
                Err(_) => {
                    let mut h = out;
                    for r in rounds.iter().filter(|r| group.contains(&r.face)) {
                        if let Some(d) = r.along {
                            h = self.fill_round(h, &l, &rounds, r, d, tag, made)?;
                        }
                    }
                    let named = self.named_by_plane(h, &l)?;
                    made.push(named);
                    named
                }
            };
            // 戻した後の形は、残した面だけでできている
            let left = self.face_names(sharp)?;
            if left
                .iter()
                .any(|n| names.contains(n) || !l.names.contains(n))
                || self.volume(sharp)? <= self.volume(out)?
            {
                return Err(give_up("丸めを角に戻せません"));
            }
            out = sharp;
        }
        Ok(out)
    }

    /// 壁の厚さ以下の半径で出っ張った、曲がった面(開ける面は除く)。
    fn small_rounds(
        &self,
        shape: ShapeHandle,
        l: &Layout,
        open: &[String],
        t: f64,
    ) -> Result<Vec<Round>, KernelError> {
        let _g = ffi::lock()?;
        let s = self.lock();
        let brep = &s.get(shape)?.brep;
        let mut out = Vec::new();
        for face in 0..l.faces.len() {
            if l.faces[face].planar != 0 || open.contains(&l.names[face]) {
                continue;
            }
            let p = &l.points[face];
            let at: Vec<P3> = (0..SAMPLES.min(p.len()))
                .map(|i| p[i * p.len() / SAMPLES.min(p.len())])
                .collect();
            let jets = brep
                .face_jets(face, &at)
                .map_err(failed("面の微分の評価"))?;
            let all: Vec<_> = jets
                .iter()
                .filter_map(|j| Some((j, curvature(j)?)))
                .collect();
            if all.is_empty() || all.iter().any(|(_, ([big, _], _))| big * (t + SNUG) < 1.0) {
                continue;
            }
            let (jet, ([big, _], along)) = all[0];
            let strip = all
                .iter()
                .all(|(_, ([_, small], _))| small.abs() < 1e-6 * big);
            out.push(Round {
                face,
                at: jet[0],
                normal: jet[6],
                radius: 1.0 / big,
                along: strip.then_some(along),
            });
        }
        Ok(out)
    }

    /// 埋めた形 `shape` の平らな面に、同じ平面の元の面の名前を付けた形。埋めた所の面と元の面は
    /// 1 枚にまとまり、どちらの名前が残るかは決まっていない。
    fn named_by_plane(&self, shape: ShapeHandle, l: &Layout) -> Result<ShapeHandle, KernelError> {
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let (brep, names) = {
            let sh = s.get(shape)?;
            let faces = sh.brep.faces(0).map_err(failed("面の列挙"))?;
            let mut names = sh.names.clone();
            for (i, f) in faces.iter().enumerate() {
                if l.names.contains(&names[i]) {
                    continue;
                }
                for (j, (g, name)) in l.faces.iter().zip(&l.names).enumerate() {
                    let Some(&at) = l.points[j].first() else {
                        continue;
                    };
                    let same = f.planar != 0
                        && g.planar != 0
                        && k::dot(f.normal, g.normal) > 1.0 - 1e-9
                        && k::dot(k::sub(f.plane_point, g.plane_point), g.normal).abs() < 1e-6;
                    if same
                        && !names.contains(name)
                        && sh.brep.face_distance(i, at).is_ok_and(|d| d < 1e-5)
                    {
                        names[i] = name.clone();
                        break;
                    }
                }
            }
            (sh.brep.copy().map_err(failed("形状の複製"))?, names)
        };
        s.put(brep, names)
    }

    /// 平らな 2 面の間の帯の丸め `r` と、2 面が出会う角の間を埋めて足した形。帯の両端は、平らな面か、
    /// 隣の帯か、帯が集まる角の球(その先の平らな面まで埋める)。
    #[allow(clippy::too_many_arguments)]
    fn fill_round(
        &self,
        body: ShapeHandle,
        l: &Layout,
        rounds: &[Round],
        r: &Round,
        d: P3,
        tag: &str,
        made: &mut Vec<ShapeHandle>,
    ) -> Result<ShapeHandle, KernelError> {
        let shape = || give_up("丸めのまわりの面が、角に戻せる形ではありません");
        let flat = |f: &usize| l.faces[*f].planar != 0;
        // 帯の両側の平らな面(帯に平行な面)
        let sides = |face: usize, d: P3| -> Vec<usize> {
            let mut v: Vec<usize> = l
                .near(face)
                .into_iter()
                .filter(|f| flat(f) && k::dot(l.faces[*f].normal, d).abs() < 1e-3)
                .collect();
            v.sort_unstable();
            v
        };
        let side = sides(r.face, d);
        let [a, b] = side[..] else {
            return Err(shape());
        };
        let mut ends = Vec::new();
        for f in l.near(r.face).into_iter().filter(|f| !side.contains(f)) {
            if flat(&f) {
                ends.push(f);
                continue;
            }
            // 隣の帯と角で突き合わせになる所は、隣の帯の両側の面から、この帯の両側を除いた 1 枚まで
            // 埋める。帯が集まる角の球では、集まる帯の両側の面から同じように選ぶ
            let mut far = HashSet::new();
            let corner = l.near(f);
            let strip = |s: &&Round| s.along.is_some();
            let meet: Vec<&Round> = match rounds.iter().filter(strip).find(|s| s.face == f) {
                Some(s) => vec![s],
                None => rounds
                    .iter()
                    .filter(strip)
                    .filter(|s| corner.contains(&s.face))
                    .collect(),
            };
            for s in meet {
                far.extend(s.along.map(|d| sides(s.face, d)).unwrap_or_default());
            }
            far.retain(|g| !side.contains(g));
            if far.len() != 1 {
                return Err(shape());
            }
            ends.extend(far);
        }
        if ends.len() != 2 {
            return Err(shape());
        }
        // 帯の軸の点を原点に、断面(軸・両側の面の足・2 面が出会う角)を帯の向きへ押し出す
        let center = k::sub(r.at, k::scale(r.normal, r.radius));
        let (na, nb) = (l.faces[a].normal, l.faces[b].normal);
        let cos = k::dot(na, nb);
        if cos.abs() > 1.0 - 1e-9 {
            return Err(shape());
        }
        // 帯の向きは、2 枚の平面の交わりの向きで正確に決め直す
        let d = k::normalize(k::cross(na, nb));
        let y = k::cross(d, na);
        let flatten = |v: P3| [k::dot(v, na) * r.radius, k::dot(v, y) * r.radius];
        let quad = [
            [0.0, 0.0],
            flatten(na),
            flatten(k::scale(k::add(na, nb), 1.0 / (1.0 + cos))),
            flatten(nb),
        ];
        let corners: Vec<P3> = quad
            .iter()
            .map(|q| k::add(center, k::add(k::scale(na, q[0]), k::scale(y, q[1]))))
            .collect();
        let middle = {
            let p = &l.points[r.face];
            p.iter().map(|p| k::dot(k::sub(*p, center), d)).sum::<f64>() / p.len().max(1) as f64
        };
        let mut reach = [middle, middle];
        let mut cuts = Vec::new();
        for f in ends {
            let (p, n) = (l.faces[f].plane_point, l.faces[f].normal);
            let nd = k::dot(n, d);
            if nd.abs() < 1e-6 {
                return Err(shape());
            }
            let s: Vec<f64> = corners
                .iter()
                .map(|c| k::dot(k::sub(p, *c), n) / nd)
                .collect();
            let (lo, hi) = s
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                    (lo.min(v), hi.max(v))
                });
            if lo > middle && reach[1] == middle {
                reach[1] = hi;
            } else if hi < middle && reach[0] == middle {
                reach[0] = lo;
            } else {
                return Err(shape());
            }
            if hi - lo > 1e-9 {
                // 斜めの端は、長めに押し出してから端の平面の外を切り落とす
                let outward = if (lo > middle) == (nd > 0.0) {
                    1.0
                } else {
                    -1.0
                };
                cuts.push((p, k::scale(n, outward)));
            }
        }
        let fill = format!("{tag}:fill{}", r.face);
        let plane = Plane {
            origin: center,
            x_axis: na,
            y_axis: y,
        };
        let mut prism = self.extrude(&loop_on(plane, &quad), reach[0], reach[1], &fill)?;
        made.push(prism);
        let size = 2.0 * (reach[1] - reach[0] + 4.0 * r.radius);
        for (p, n) in cuts {
            let foot = k::add(center, k::scale(n, k::dot(k::sub(p, center), n)));
            let x = k::normalize(k::cross(
                n,
                if n[0].abs() < 0.6 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                },
            ));
            let plane = Plane {
                origin: foot,
                x_axis: x,
                y_axis: k::cross(n, x),
            };
            let square = [[-size, -size], [size, -size], [size, size], [-size, size]];
            let away = self.extrude(&loop_on(plane, &square), 0.0, size, &fill)?;
            made.push(away);
            prism = self.boolean(BooleanOp::Subtract, prism, away)?;
            made.push(prism);
        }
        let h = self.boolean(BooleanOp::Union, body, prism)?;
        made.push(h);
        Ok(h)
    }
}

/// 点を順につないだ閉じた輪の輪郭。
fn loop_on(plane: Plane, points: &[[f64; 2]]) -> Profile {
    let n = points.len();
    Profile {
        plane,
        regions: vec![Region {
            outer: ProfileLoop {
                edges: (0..n)
                    .map(|i| ProfileEdge {
                        curve: None,
                        name: format!("e{i}"),
                        segment: Segment::Line {
                            a: points[i],
                            b: points[(i + 1) % n],
                        },
                        reversed: false,
                    })
                    .collect(),
            },
            holes: vec![],
        }],
    }
}
