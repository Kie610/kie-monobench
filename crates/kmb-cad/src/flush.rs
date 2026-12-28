//! 同じ平面で接する面の扱い。
//!
//! truck のブーリアンは、道具の面が相手の面と同じ平面に重なると失敗する
//! (上面と同じ高さから掘るポケット、縁に揃えた切り欠き、上面に載せたボスなど)。
//! SMLib も一部の重なりで失敗する(状態 1001・1006。3D の見本の総当たりで、ずらしを
//! 外すと面から押し出す 4 手が新たに誤りになり、直る手は無かった)ので、どちらの
//! カーネルにも効かせる。
//! そこで、重なる面のうち、はみ出させても結果が変わらない面だけを
//! [`EXTENSION`] だけ外へずらす。切り取りでは相手の外向きの法線と同じ向きの面
//! (材料の外へ出る)、結合では逆向きの面(相手の材料の中へ入る)がそれに当たる。
//! ただし、道具の面が相手の面からはみ出している所(縁の外へ張り出す箱・相手より高い壁)や、
//! 面の先にまた材料がある所(段の壁に揃えて下の段まで切り取る)では、ずらした分だけ形が変わる。
//! ずらして増える所を相手の網と比べ([`Added::harmless`])、変わる面はずらさない。

use crate::Operation;
use kmb_core::kernel::{self as k, FaceInfo, Mesh, P2, Profile, ProfileLoop, Segment};

/// はみ出させる量(mm)の候補。ブーリアンの許容差(0.05 mm)より大きくする(A)。
/// truck のブーリアンは寸法の組み合わせによって失敗することがある(実測)ので、
/// 失敗したら次の量で作り直す。
pub const EXTENSIONS: [f64; 4] = [0.1, 0.27, 0.53, 0.91];

const ANGLE_TOL: f64 = 1e-9;
const DIST_TOL: f64 = 1e-6;

fn should_extend(op: Operation, point: k::P3, outward: k::P3, faces: &[FaceInfo]) -> bool {
    faces.iter().filter_map(|f| f.planar).any(|p| {
        let n = k::normalize(p.normal);
        let par = k::cross(n, outward);
        let coplanar = k::dot(par, par) < ANGLE_TOL
            && k::dot(k::sub(p.point, point), outward).abs() < DIST_TOL;
        let same = k::dot(n, outward) > 0.0;
        coplanar
            && match op {
                Operation::Cut => same,
                Operation::Join => !same,
                _ => false,
            }
    })
}

/// 面をずらして道具に増える所(平面 `plane` の多角形 `outline` を、法線の向きに `lo`〜`hi` だけ
/// 伸ばした柱)。
struct Added<'a> {
    plane: &'a k::Plane,
    /// 外周と穴の折れ線
    outline: Vec<Vec<P2>>,
    lo: f64,
    hi: f64,
}

/// 増える所の縁に触れているだけの三角形を、中を通るとみなさない幅(mm)。網の頂点は単精度なので、
/// その丸めより大きく、ずらす量より十分に小さくする。
const GRAZE: f64 = 1e-3;

impl Added<'_> {
    /// 増えても結果が変わらないか。切り取りは全部が相手の外、結合は全部が相手の中にあればよい。
    /// 相手の表面が増える所の中を通らず、中の 1 点がその側にあることで見る。
    fn harmless(&self, op: Operation, target: &Mesh) -> bool {
        if target.triangles.iter().any(|t| self.crossed(target, *t)) {
            return false;
        }
        let region = |l: &Vec<P2>| ProfileLoop {
            edges: (0..l.len())
                .map(|i| k::ProfileEdge {
                    segment: Segment::Line {
                        a: l[i],
                        b: l[(i + 1) % l.len()],
                    },
                    reversed: false,
                    name: String::new(),
                    curve: None,
                })
                .collect(),
        };
        let inner = crate::regions::inner_point(&k::Region {
            outer: region(&self.outline[0]),
            holes: self.outline[1..].iter().map(region).collect(),
        });
        inner.is_some_and(|q| {
            let p = self.plane.offset((self.lo + self.hi) / 2.0).to_world(q);
            target.contains(p) == (op == Operation::Join)
        })
    }

    /// 相手の三角形 `t` が、増える所の中を通るか。
    fn crossed(&self, target: &Mesh, t: [u32; 3]) -> bool {
        let (o, n) = (self.plane.origin, self.plane.normal());
        let local = t.map(|i| {
            let d = k::sub(target.positions[i as usize].map(f64::from), o);
            [
                k::dot(d, self.plane.x_axis),
                k::dot(d, self.plane.y_axis),
                k::dot(d, n),
            ]
        });
        // 高さの範囲の中に残る部分(凸の多角形)を、平面へ映す
        let mut part = local.to_vec();
        for (side, limit) in [(1.0, self.lo + GRAZE), (-1.0, GRAZE - self.hi)] {
            let above = |p: &k::P3| side * p[2] - limit;
            let mut kept = Vec::with_capacity(part.len() + 1);
            for i in 0..part.len() {
                let (a, b) = (part[i], part[(i + 1) % part.len()]);
                let (da, db) = (above(&a), above(&b));
                if da >= 0.0 {
                    kept.push(a);
                }
                if (da >= 0.0) != (db >= 0.0) {
                    let u = da / (da - db);
                    kept.push([0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * u));
                }
            }
            part = kept;
            if part.is_empty() {
                return false;
            }
        }
        let part: Vec<P2> = part.iter().map(|p| [p[0], p[1]]).collect();
        // 三角形の辺が増える所の中を通る
        (0..part.len()).any(|i| self.passes(part[i], part[(i + 1) % part.len()]))
            // 増える所が三角形の中にすっぽり入る
            || (part.len() > 2
                && self.outline[0]
                    .iter()
                    .any(|p| k::point_in_polygon(*p, &part) && edge_distance(*p, &part) > GRAZE))
    }

    /// 線分 `a`〜`b` が、多角形の中(縁から [`GRAZE`] より内側)を通るか。縁と交わる所で線分を分け、
    /// それぞれの真ん中で見る。
    fn passes(&self, a: P2, b: P2) -> bool {
        let d = [b[0] - a[0], b[1] - a[1]];
        let mut cuts = vec![0.0, 1.0];
        for l in &self.outline {
            for i in 0..l.len() {
                let (p, q) = (l[i], l[(i + 1) % l.len()]);
                let e = [q[0] - p[0], q[1] - p[1]];
                let den = d[0] * e[1] - d[1] * e[0];
                if den == 0.0 {
                    continue;
                }
                let w = [p[0] - a[0], p[1] - a[1]];
                let u = (w[0] * e[1] - w[1] * e[0]) / den;
                let v = (w[0] * d[1] - w[1] * d[0]) / den;
                if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                    cuts.push(u);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.windows(2).any(|w| {
            let u = (w[0] + w[1]) / 2.0;
            let m = [a[0] + d[0] * u, a[1] + d[1] * u];
            k::point_in_polygon(m, &self.outline[0])
                && !self.outline[1..].iter().any(|h| k::point_in_polygon(m, h))
                && self.outline.iter().all(|l| edge_distance(m, l) > GRAZE)
        })
    }
}

/// 点から、閉じた折れ線の辺までの最短の距離。
fn edge_distance(p: P2, l: &[P2]) -> f64 {
    (0..l.len())
        .map(|i| {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = (d[0] * d[0] + d[1] * d[1]).max(1e-300);
            let u = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len).clamp(0.0, 1.0);
            (a[0] + d[0] * u - p[0]).hypot(a[1] + d[1] * u - p[1])
        })
        .fold(f64::INFINITY, f64::min)
}

/// 相手のボディ。網は、重なる面がある時だけ作る。
pub struct FlushTarget<'a> {
    pub faces: &'a [FaceInfo],
    pub mesh: &'a dyn Fn() -> Option<Mesh>,
}

/// 押し出しの範囲と輪郭を、重なる面がはみ出すように直す。はみ出させると結果が変わる面はそのまま。
pub fn extend_flush(
    profile: &Profile,
    from: f64,
    to: f64,
    op: Operation,
    target: &FlushTarget<'_>,
    ext: f64,
) -> (Profile, f64, f64) {
    if !matches!(op, Operation::Cut | Operation::Join) {
        return (profile.clone(), from, to);
    }
    let plane = profile.plane;
    let n = plane.normal();
    let mesh = std::cell::OnceCell::new();
    // 網が作れない相手では、変わらないと言い切れないのでずらさない
    let harmless = |outline: Vec<Vec<P2>>, lo: f64, hi: f64| {
        let added = Added {
            plane: &plane,
            outline,
            lo,
            hi,
        };
        mesh.get_or_init(target.mesh)
            .as_ref()
            .is_some_and(|m| added.harmless(op, m))
    };
    let cap = |lo: f64, hi: f64| {
        profile.regions.iter().all(|r| {
            let outline = std::iter::once(&r.outer)
                .chain(&r.holes)
                .map(ProfileLoop::polyline)
                .collect();
            harmless(outline, lo, hi)
        })
    };
    let mut from = from;
    let mut to = to;
    if should_extend(
        op,
        plane.offset(from).origin,
        k::scale(n, -1.0),
        target.faces,
    ) && cap(from - ext, from)
    {
        from -= ext;
    }
    if should_extend(op, plane.offset(to).origin, n, target.faces) && cap(to, to + ext) {
        to += ext;
    }
    let wall = |quad: Vec<P2>| harmless(vec![quad], from, to);
    let mut out = profile.clone();
    for r in &mut out.regions {
        extend_walls(&mut r.outer, &plane, op, target.faces, ext, &wall);
        for h in &mut r.holes {
            extend_walls(h, &plane, op, target.faces, ext, &wall);
        }
    }
    (out, from, to)
}

fn line_of(e: &k::ProfileEdge) -> Option<(P2, P2)> {
    match e.segment {
        Segment::Line { .. } => Some((e.from_point(), e.to_point())),
        _ => None,
    }
}

/// たどる向きの右側(領域の外側)を向く単位法線。
fn right_normal(a: P2, b: P2) -> P2 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]);
    [d[1] / l, -d[0] / l]
}

fn intersect(a0: P2, a1: P2, b0: P2, b1: P2) -> Option<P2> {
    let d1 = [a1[0] - a0[0], a1[1] - a0[1]];
    let d2 = [b1[0] - b0[0], b1[1] - b0[1]];
    let den = d1[0] * d2[1] - d1[1] * d2[0];
    if den.abs() < 1e-12 * (d1[0].hypot(d1[1]) * d2[0].hypot(d2[1])).max(1e-300) {
        return None;
    }
    let t = ((b0[0] - a0[0]) * d2[1] - (b0[1] - a0[1]) * d2[0]) / den;
    Some([a0[0] + t * d1[0], a0[1] + t * d1[1]])
}

/// 線分の側面が相手の面と重なるなら、その線分を外へずらし、隣の線分を延ばしてつなぐ。
/// 隣が円弧の線分や、隣と平行な線分は動かさない。ずらして増える四角 `[始点, 終点, ずらした終点,
/// ずらした始点]` が結果を変えない(`harmless`)線分だけをずらす。
fn extend_walls(
    lp: &mut ProfileLoop,
    plane: &k::Plane,
    op: Operation,
    faces: &[FaceInfo],
    ext: f64,
    harmless: &dyn Fn(Vec<P2>) -> bool,
) {
    let n = lp.edges.len();
    if n < 3 {
        return;
    }
    let lines: Vec<Option<(P2, P2)>> = lp.edges.iter().map(line_of).collect();
    let mut shift: Vec<Option<P2>> = vec![None; n];
    for i in 0..n {
        let Some((a, b)) = lines[i] else { continue };
        let (prev, next) = (lines[(i + n - 1) % n], lines[(i + 1) % n]);
        let (Some(p), Some(q)) = (prev, next) else {
            continue;
        };
        if intersect(p.0, p.1, a, b).is_none() || intersect(a, b, q.0, q.1).is_none() {
            continue;
        }
        let o = right_normal(a, b);
        let outward = k::normalize(k::add(
            k::scale(plane.x_axis, o[0]),
            k::scale(plane.y_axis, o[1]),
        ));
        if should_extend(op, plane.to_world(a), outward, faces) {
            shift[i] = Some([o[0] * ext, o[1] * ext]);
        }
    }
    // 頂点 i は辺 i の終点 = 辺 i+1 の始点。隣もずらすかで増える四角の形が変わるので、結果を変える
    // 線分を外すたびに残りを見直す
    let vertex = loop {
        if shift.iter().all(Option::is_none) {
            return;
        }
        let vertex = shifted_corners(&lines, &shift);
        let changes = (0..n).find(|&i| {
            let (Some((a, b)), Some(_)) = (lines[i], shift[i]) else {
                return false;
            };
            let (start, end) = (vertex[(i + n - 1) % n], vertex[i]);
            !harmless(vec![a, b, end.unwrap_or(b), start.unwrap_or(a)])
        });
        match changes {
            Some(i) => shift[i] = None,
            None => break vertex,
        }
    };
    for i in 0..n {
        let start = vertex[(i + n - 1) % n];
        let end = vertex[i];
        if start.is_none() && end.is_none() {
            continue;
        }
        let e = &mut lp.edges[i];
        let (mut f, mut t) = (e.from_point(), e.to_point());
        if let Some(s) = start {
            f = s;
        }
        if let Some(v) = end {
            t = v;
        }
        let (a, b) = if e.reversed { (t, f) } else { (f, t) };
        e.segment = Segment::Line { a, b };
    }
}

/// 線分 `lines` を `shift` だけ平行にずらした時の角(角 i は線分 i の終点)。どちらの隣もずらさない角は
/// `None`。
fn shifted_corners(lines: &[Option<(P2, P2)>], shift: &[Option<P2>]) -> Vec<Option<P2>> {
    let n = lines.len();
    let moved = |i: usize| {
        lines[i].map(|(a, b)| match shift[i] {
            Some(s) => ([a[0] + s[0], a[1] + s[1]], [b[0] + s[0], b[1] + s[1]]),
            None => (a, b),
        })
    };
    (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            if shift[i].is_none() && shift[j].is_none() {
                return None;
            }
            let (p, q) = (moved(i)?, moved(j)?);
            intersect(p.0, p.1, q.0, q.1)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kmb_core::kernel::{PlanarFace, Plane, Region};

    const N: [k::P3; 6] = [
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, 1.0],
    ];

    /// 0 から `size` までの箱の面と網。
    fn solid_box(size: k::P3) -> (Vec<FaceInfo>, Mesh) {
        let corner = |i: usize| [0, 1, 2].map(|c| if i >> c & 1 == 1 { size[c] } else { 0.0 });
        let faces = N
            .iter()
            .map(|n| FaceInfo {
                name: String::new(),
                planar: Some(PlanarFace {
                    point: [0, 1, 2].map(|c| if n[c] > 0.0 { size[c] } else { 0.0 }),
                    normal: *n,
                }),
                area: 0.0,
            })
            .collect();
        let quads = [
            [0, 2, 6, 4],
            [1, 3, 7, 5],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [0, 1, 3, 2],
            [4, 5, 7, 6],
        ];
        let mesh = Mesh {
            positions: (0..8).map(|i| corner(i).map(|v| v as f32)).collect(),
            triangles: quads
                .iter()
                .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
                .collect(),
            ..Default::default()
        };
        (faces, mesh)
    }

    /// 30 × 20 × 10 の箱に、角 `p`〜`q` の四角を高さ `from`〜`to` で効かせる時の、ずらした後の
    /// 角と範囲。
    fn extended(op: Operation, p: P2, q: P2, from: f64, to: f64) -> (P2, P2, f64, f64) {
        let c = [p, [q[0], p[1]], q, [p[0], q[1]]];
        let outer = ProfileLoop {
            edges: (0..4)
                .map(|i| k::ProfileEdge {
                    name: String::new(),
                    segment: Segment::Line {
                        a: c[i],
                        b: c[(i + 1) % 4],
                    },
                    reversed: false,
                    curve: None,
                })
                .collect(),
        };
        let profile = Profile {
            plane: Plane::XY,
            regions: vec![Region {
                outer,
                holes: vec![],
            }],
        };
        let (faces, mesh) = solid_box([30.0, 20.0, 10.0]);
        let target = FlushTarget {
            faces: &faces,
            mesh: &|| Some(mesh.clone()),
        };
        let (out, from, to) = extend_flush(&profile, from, to, op, &target, 0.1);
        let l = out.regions[0].outer.polyline();
        let end = |c: usize, f: fn(f64, f64) -> f64| l.iter().map(|p| p[c]).reduce(f).unwrap();
        let round = |v: f64| (v * 1e6).round() / 1e6;
        (
            [end(0, f64::min), end(1, f64::min)].map(round),
            [end(0, f64::max), end(1, f64::max)].map(round),
            round(from),
            round(to),
        )
    }

    /// 確かめること: 揃った面は、ずらしても結果が変わらない時だけずらす。
    #[test]
    fn flush_faces_move_only_where_the_result_stays_the_same() {
        use Operation::{Cut, Join};
        for (what, got, want) in [
            (
                "上の面から掘る: 上へ出す",
                extended(Cut, [5.0, 5.0], [10.0, 10.0], 5.0, 10.0),
                ([5.0, 5.0], [10.0, 10.0], 5.0, 10.1),
            ),
            (
                "角の切り欠き: 外へ出す面が 4 つ",
                extended(Cut, [0.0, 0.0], [5.0, 5.0], 0.0, 10.0),
                ([-0.1, -0.1], [5.0, 5.0], -0.1, 10.1),
            ),
            (
                "上の面に載せる: 中へ入れる",
                extended(Join, [5.0, 5.0], [10.0, 10.0], 10.0, 15.0),
                ([5.0, 5.0], [10.0, 10.0], 9.9, 15.0),
            ),
            (
                "縁の外へ張り出す: 下へずらさない",
                extended(Join, [20.0, 5.0], [35.0, 10.0], 10.0, 15.0),
                ([20.0, 5.0], [35.0, 10.0], 10.0, 15.0),
            ),
            (
                "側面に付ける: 中へ入れる",
                extended(Join, [30.0, 5.0], [35.0, 10.0], 2.0, 8.0),
                ([29.9, 5.0], [35.0, 10.0], 2.0, 8.0),
            ),
            (
                "相手より高い壁: 横へずらさない",
                extended(Join, [30.0, 5.0], [35.0, 10.0], 2.0, 15.0),
                ([30.0, 5.0], [35.0, 10.0], 2.0, 15.0),
            ),
        ] {
            assert_eq!(got, want, "{what}");
        }
    }
}
