//! SMLib(NVIDIA usd-brep 1.0.0 のカーネル)による形状カーネル。kmb-core の [`Kernel`] を実装する。
//!
//! SMLib は C++ の API なので、C の薄い中継層(shim/jc_smlib.cpp)を通して呼ぶ。
//! 中継層は形の操作と問い合わせだけを行い、面の名前の決め方はここで行う。
//!
//! 面の名前: 面ごとに整数のタグ(SMLib の属性)を付け、タグと名前の対応をここで持つ。
//! SMLib はブーリアンで面が分かれたり移ったりしても属性を引き継ぐので、名前もついてくる。
//! 1 つの面が分かれた時は、truck 版と同じく位置の順に `#0`、`#1` … を付ける。
//! タグを失った面は、入力の平面と同じ平面かどうかで名前を探す(見つからなければ `unnamed`)。
//!
//! 円の側面: truck 版は円を 2 つに分けて `.a`、`.b` の 2 面にするが、こちらは 1 面
//! (`f1:side:e9`)。文書が名前で指すのは平らな面だけなので、保存済みの文書には響かない。
//!
//! STEP: 書き出しは中継層(shim/jc_step.cpp、smlibpy の書き出しを移したもの)で行う。
//! 読み込みは、まず自前の読み手(step_in.rs)で面と辺を SMLib の面に写して立体を組む(足し引き・
//! 穴・フィレットに使える)。組めない STEP(対応していない曲面・閉じない殻など)は
//! [`SmlibKernel::with_step_import`] で渡した別のカーネル(組み立てでは truck)に任せ、その形は
//! そのカーネルが持つ(網として表示・計測・加工に使える)。

mod draft_close;
mod ffi;
mod iges_in;
mod jets;
mod names;
mod query;
mod shell_small;
mod skin;
mod slab_overrun;
mod step_in;
mod surface;
mod wrap;

// SMLib 本体の静的ライブラリをリンクさせる(Rust から直接は使わない)
extern crate smlib_sys;

use ffi::{Brep, JcFace, JcPlane, JcSegment};
use kmb_core::kernel::{
    self as k, BooleanOp, EdgeBlend, EdgeInfo, FaceInfo, Kernel, KernelError, MassProps, Mesh, P2,
    P3, PlanarFace, Profile, ProfileEdge, ProfileLoop, Seam, Segment, ShapeHandle, dedupe_names,
};
use names::{
    adopt, blend_names, offset_slab_names, points, polyline_distance, prefer_target_names,
    shell_names,
};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// 体積の計算の相対精度(SmApiBrepComputeVolume)。
const VOLUME_ACCURACY: f64 = 1e-7;
/// 網の、隣り合う三角形の法線の角度の上限(度)。usd-brep の KNOWN_ISSUES にある
/// 「フィレット近くで三角形が裏返る」を避けるため 15° にする。
const MESH_ANGLE_DEG: f64 = 15.0;

struct Shape {
    brep: Brep,
    /// 面ごとの名前。`brep.faces(..)` の順。
    names: Vec<String>,
    /// 片側だけの縁の名前(all_edges の順)。
    rims: Vec<Option<String>>,
}

#[derive(Default)]
struct Store {
    next: u64,
    shapes: HashMap<u64, Shape>,
    tag_names: Vec<String>,
    tags: HashMap<String, i64>,
    /// 作った網(形と許容差ごと)。形は作った後に変わらないので、同じ網を加工ごとに作り直さない
    meshes: HashMap<(u64, u64), Mesh>,
    /// 面の一覧(形ごと)。面積は SMLib が積分で求めるので、穴の多い形では 1 回に 1 秒を超える。
    /// ツールバーが毎フレーム使える操作を調べる時にも呼ばれるので、形ごとに 1 回だけ求める
    faces: HashMap<u64, Vec<FaceInfo>>,
    /// 体積(形ごと)。面取り・フィレットはブーリアンのたびに前後の体積を比べるので、
    /// 前の結果の体積を求め直さない(SMLib は積分で求めるので、1 回に 0.1 秒ほどかかる)
    volumes: HashMap<u64, f64>,
    /// 体積・表面積・外形・重心(形ごと)。AI が設計を調べるたびにボディごとの質量を聞くので、
    /// ボディが千あると 1 回に数十秒かかっていた。形は作った後に変わらないので 1 回だけ求める
    masses: HashMap<u64, MassProps>,
    /// 辺の一覧(形ごと)。画面は辺と頂点の当たり判定にボディの辺を全部数え、歯車のように辺の多い形では
    /// 円の辺の判定だけで debug で 6 秒かかった。曲がった辺はまっすぐな辺と円の辺を除いて求めるので、
    /// ここに控えた物を使い回し、同じ形の辺を 2 度数えない(箱に入れ、カーネルの大きさを増やさない)
    edges: Box<EdgeStore>,
}

#[derive(Default)]
struct EdgeStore {
    lists: HashMap<u64, EdgeLists>,
    /// 円の辺を SMLib で数えた回数。試験で、控えが効いて 2 度数えないことを確かめる
    arc_passes: u64,
    /// 点で指した辺の番号(形と点ごと)。測る道具は同じ辺の近い点を何度も聞くので、辺を探し直さない
    near: HashMap<(u64, [u64; 3]), usize>,
}

/// 1 つの形の辺の一覧の控え。求めた物だけを持つ。答えの 3 つ([`Kernel::edges`]・[`Kernel::arc_edges`]・
/// [`Kernel::curve_edges`])は SMLib の錠を取らずに返せる(重い計算の間も、画面が辺を聞いて待たない)。
#[derive(Default)]
struct EdgeLists {
    /// SMLib のまっすぐな辺・円の辺(曲がった辺は、この 2 つを除いて求める)
    straight: Option<Vec<ffi::JcEdge>>,
    arcs: Option<Vec<ffi::JcArcEdge>>,
    edges: Option<Vec<EdgeInfo>>,
    arc_edges: Option<Vec<EdgeInfo>>,
    curve_edges: Option<Vec<EdgeInfo>>,
}

impl Store {
    fn tag(&mut self, name: &str) -> i64 {
        if let Some(&t) = self.tags.get(name) {
            return t;
        }
        let t = self.tag_names.len() as i64;
        self.tag_names.push(name.to_string());
        self.tags.insert(name.to_string(), t);
        t
    }

    fn get(&self, h: ShapeHandle) -> Result<&Shape, KernelError> {
        self.shapes.get(&h.0).ok_or(KernelError::UnknownShape(h))
    }

    /// 形 `h` のまっすぐな辺(SMLib の順)。初めての時だけ数えて控える。
    fn straight_edges(&mut self, h: ShapeHandle) -> Result<Vec<ffi::JcEdge>, KernelError> {
        if let Some(v) = self.edges.lists.get(&h.0).and_then(|l| l.straight.as_ref()) {
            return Ok(v.clone());
        }
        let v = self.get(h)?.brep.edges().map_err(failed("辺の列挙"))?;
        self.edges.lists.entry(h.0).or_default().straight = Some(v.clone());
        Ok(v)
    }

    /// 形 `h` の円の辺(SMLib の順)。初めての時だけ数えて控える。
    fn arc_edges(&mut self, h: ShapeHandle) -> Result<Vec<ffi::JcArcEdge>, KernelError> {
        if let Some(v) = self.edges.lists.get(&h.0).and_then(|l| l.arcs.as_ref()) {
            return Ok(v.clone());
        }
        let v = self
            .get(h)?
            .brep
            .arc_edges()
            .map_err(failed("円の辺の列挙"))?;
        self.edges.arc_passes += 1;
        self.edges.lists.entry(h.0).or_default().arcs = Some(v.clone());
        Ok(v)
    }

    /// 途中の形 `h` を、控えごと捨てる(SMLib の錠を持って呼ぶ)。
    fn forget(&mut self, h: ShapeHandle) {
        self.shapes.remove(&h.0);
        self.faces.remove(&h.0);
        self.volumes.remove(&h.0);
        self.masses.remove(&h.0);
        self.edges.lists.remove(&h.0);
    }

    /// 名前をタグとして形状に書き込み、しまう。
    fn put(&mut self, mut brep: Brep, names: Vec<String>) -> Result<ShapeHandle, KernelError> {
        let tags: Vec<i64> = names.iter().map(|n| self.tag(n)).collect();
        brep.set_tags(&tags).map_err(failed("面の名前付け"))?;
        self.next += 1;
        let id = self.next;
        self.shapes.insert(
            id,
            Shape {
                brep,
                names,
                rims: Vec::new(),
            },
        );
        Ok(ShapeHandle(id))
    }
}

/// ほかの文書の計算が SMLib を使っている間を作る(試験と動作確認用)。捨てるか `limit` が過ぎる
/// まで、別の糸で SMLib の錠を持ち続ける。錠を待たない呼び出しは、その間 [`KernelError::Busy`] で
/// 戻る。待った呼び出しは錠が空いてから戻るので、戻った時に [`Occupied::still_held`] が偽になる
/// (時間で見ずに、待ったかを確かめられる)。
pub struct Occupied {
    release: Option<std::sync::mpsc::Sender<()>>,
    holder: Option<std::thread::JoinHandle<()>>,
    held: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// 錠を取ってから戻る([`Occupied`])。
pub fn occupy(limit: std::time::Duration) -> Occupied {
    use std::sync::atomic::Ordering;
    let (taken, wait_taken) = std::sync::mpsc::channel();
    let (release, wait_release) = std::sync::mpsc::channel::<()>();
    let held = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let flag = held.clone();
    let holder = std::thread::spawn(move || {
        let g = ffi::lock_wait();
        let _ = taken.send(());
        let _ = wait_release.recv_timeout(limit);
        flag.store(false, Ordering::SeqCst);
        drop(g);
    });
    wait_taken.recv().expect("錠を持つ糸が止まった");
    Occupied {
        release: Some(release),
        holder: Some(holder),
        held,
    }
}

impl Occupied {
    /// まだ錠を持っているか。
    pub fn still_held(&self) -> bool {
        self.held.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Drop for Occupied {
    fn drop(&mut self) {
        drop(self.release.take());
        if let Some(h) = self.holder.take() {
            let _ = h.join();
        }
    }
}

/// SMLib による [`Kernel`] の実装。
#[derive(Default)]
pub struct SmlibKernel {
    store: Mutex<Store>,
    /// STEP の読み込みを任せるカーネル
    step_import: Option<Box<dyn Kernel>>,
    /// 読み込んだ形: こちらの番号 → 任せたカーネルの番号
    imported: Mutex<HashMap<u64, ShapeHandle>>,
    /// 出現の表([`Kernel::instance`])。出現は写して動かした形を持つ(B-rep は共有しない)
    instances: Mutex<k::Instances>,
}

impl Drop for SmlibKernel {
    fn drop(&mut self) {
        let _g = ffi::lock_wait();
        self.store
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .shapes
            .clear();
    }
}

fn failed(what: &'static str) -> impl Fn(String) -> KernelError {
    move |m| KernelError::Failed(format!("{what}: {m}"))
}

/// 輪郭を、穴を除いた輪郭と、穴ごとの輪郭(反時計回りに直した物)に分ける。
fn without_holes(profile: &Profile) -> (Profile, Vec<Profile>) {
    let region = |outer: &ProfileLoop| {
        let mut outer = outer.clone();
        if outer.signed_area() < 0.0 {
            outer.reverse();
        }
        k::Region {
            outer,
            holes: vec![],
        }
    };
    let of = |regions| Profile {
        plane: profile.plane,
        regions,
    };
    let regions = &profile.regions;
    (
        of(regions.iter().map(|r| region(&r.outer)).collect()),
        regions
            .iter()
            .flat_map(|r| &r.holes)
            .map(|l| of(vec![region(l)]))
            .collect(),
    )
}

/// ロフトの断面を、穴を除いた外側の断面と、穴ごとの断面の並び(反時計回りに直した穴)に分ける。
/// 穴は断面ごとに同じ数とし、前の断面の穴にいちばん近い穴を同じ穴とみなす。
fn hollow(sections: &[k::Profile]) -> Result<(Vec<k::Profile>, Vec<Vec<k::Profile>>), String> {
    let count = |p: &k::Profile| p.regions.first().map_or(0, |r| r.holes.len());
    let n = sections.first().map_or(0, count);
    let mut outer = sections.to_vec();
    for p in &mut outer {
        for r in &mut p.regions {
            r.holes.clear();
        }
    }
    if n == 0 {
        // 最初の断面に穴が無く、ほかにある時も数の違いとして止める
        if let Some(i) = sections.iter().position(|p| count(p) != 0) {
            return Err(format!(
                "断面 {} には穴が {} つ、断面 1 には穴がありません。中空にする時はどの断面にも同じ数の穴を描いてください",
                i + 1,
                count(&sections[i])
            ));
        }
        return Ok((outer, vec![]));
    }
    let centroid = |p: &k::Profile, l: &k::ProfileLoop| -> P3 {
        let pts = l.polyline();
        let mut c = [0.0; 3];
        for q in &pts {
            let w = p.plane.to_world(*q);
            for d in 0..3 {
                c[d] += w[d] / pts.len() as f64;
            }
        }
        c
    };
    let as_profile = |p: &k::Profile, l: &k::ProfileLoop| {
        let mut l = l.clone();
        if l.signed_area() < 0.0 {
            l.reverse();
        }
        k::Profile {
            plane: p.plane,
            regions: vec![k::Region {
                outer: l,
                holes: vec![],
            }],
        }
    };
    let mut holes: Vec<Vec<k::Profile>> = sections[0].regions[0]
        .holes
        .iter()
        .map(|l| vec![as_profile(&sections[0], l)])
        .collect();
    let mut last: Vec<P3> = sections[0].regions[0]
        .holes
        .iter()
        .map(|l| centroid(&sections[0], l))
        .collect();
    for (i, p) in sections.iter().enumerate().skip(1) {
        if count(p) != n {
            return Err(format!(
                "断面 {} には穴が {} つ、断面 1 には {n} つあります。中空にする時はどの断面にも同じ数の穴を描いてください",
                i + 1,
                count(p)
            ));
        }
        let mut free: Vec<(P3, &k::ProfileLoop)> = p.regions[0]
            .holes
            .iter()
            .map(|l| (centroid(p, l), l))
            .collect();
        for (j, at) in last.iter_mut().enumerate() {
            let dist = |c: P3| {
                let d = k::sub(c, *at);
                k::dot(d, d)
            };
            let best = (0..free.len())
                .min_by(|a, b| dist(free[*a].0).total_cmp(&dist(free[*b].0)))
                .expect("穴の数は同じ");
            let (c, l) = free.swap_remove(best);
            holes[j].push(as_profile(p, l));
            *at = c;
        }
    }
    Ok((outer, holes))
}

impl SmlibKernel {
    pub fn new() -> Self {
        Self::default()
    }

    /// STEP の読み込みを別のカーネルに任せる。読み込んだ形への問い合わせ(面・網・体積など)も
    /// そのカーネルが答える。足し引きは、任せたカーネルが対応していればそのカーネルの中で行う。
    pub fn with_step_import(mut self, kernel: impl Kernel + 'static) -> Self {
        self.step_import = Some(Box::new(kernel));
        self
    }

    /// 形を行列で写して動かした複製(面の名前の末尾に `suffix` を足す)。
    fn moved_copy(
        &self,
        shape: ShapeHandle,
        m: &k::Matrix4,
        suffix: &str,
    ) -> Result<ShapeHandle, KernelError> {
        if let Some(why) = k::placement_problem(m) {
            return Err(KernelError::Failed(why.into()));
        }
        if let Some((k, inner)) = self.imported(shape) {
            let h = k.transform(inner, m, suffix)?;
            return Ok(self.adopt_imported(h));
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let (mut brep, names) = {
            let src = s.get(shape)?;
            let names: Vec<String> = src.names.iter().map(|n| format!("{n}{suffix}")).collect();
            (src.brep.copy().map_err(failed("形状の複製"))?, names)
        };
        brep.transform(m).map_err(failed("移動"))?;
        // 移動で面の並びは変わらない(面の数で確かめる)
        let count = brep.faces(0).map_err(failed("面の列挙"))?.len();
        if count != names.len() {
            return Err(KernelError::Failed("移動で面の数が変わりました".into()));
        }
        let rims = s
            .get(shape)?
            .rims
            .iter()
            .map(|n| n.as_ref().map(|n| format!("{n}{suffix}")))
            .collect();
        let h = s.put(brep, names)?;
        s.shapes.get_mut(&h.0).expect("しまった形").rims = rims;
        Ok(h)
    }

    /// 読み込んだ形なら、任せたカーネルとその中の番号。
    fn imported(&self, h: ShapeHandle) -> Option<(&dyn Kernel, ShapeHandle)> {
        let inner = *self
            .imported
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&h.0)?;
        Some((self.step_import.as_deref()?, inner))
    }

    /// 任せたカーネルの形をこちらの番号で包む。
    fn adopt_imported(&self, inner: ShapeHandle) -> ShapeHandle {
        let mut s = self.lock();
        s.next += 1;
        let id = s.next;
        self.imported
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, inner);
        ShapeHandle(id)
    }

    /// 持っている形状の数。テストと動作確認用。
    pub fn shape_count(&self) -> usize {
        self.lock().shapes.len()
    }

    /// 控えた辺の答え。`pick` で 3 つのどれかを選ぶ。
    fn cached_edges(
        &self,
        shape: ShapeHandle,
        pick: fn(&EdgeLists) -> &Option<Vec<EdgeInfo>>,
    ) -> Option<Vec<EdgeInfo>> {
        self.lock()
            .edges
            .lists
            .get(&shape.0)
            .and_then(|l| pick(l).clone())
    }

    /// 円の辺を SMLib で数えた回数(全部の形の合計)。テスト用: 控えが効いて同じ形を 2 度数えないことを確かめる。
    pub fn arc_edge_passes(&self) -> u64 {
        self.lock().edges.arc_passes
    }

    /// 閉じた正しい立体か、立体の数、空洞の数。動作確認用。
    pub fn check(&self, h: ShapeHandle) -> Result<(bool, i64, i64), KernelError> {
        let _g = ffi::lock()?;
        let s = self.lock();
        s.get(h)?.brep.check().map_err(failed("立体の検査"))
    }

    /// スイープ・ロフトの曲面の網を縫って立体にし、面に名前を付ける。
    fn skin_solid(
        &self,
        surfaces: Vec<skin::Surface>,
        tag: &str,
        what: &'static str,
    ) -> Result<ShapeHandle, KernelError> {
        let n = surfaces.len() as i64;
        let patches: Vec<ffi::Patch> = surfaces
            .iter()
            .enumerate()
            .map(|(i, s)| s.patch(i as i64))
            .collect();
        let _g = ffi::lock()?;
        let brep = ffi::patch_solid(&patches, n, n + 1).map_err(failed(what))?;
        let faces = brep
            .faces(ffi::FACE_INNER_POINT)
            .map_err(failed("面の列挙"))?;
        let names: Vec<String> = faces
            .iter()
            .map(|f| match f.tag {
                t if t == n => format!("{tag}:start"),
                t if t == n + 1 => format!("{tag}:end"),
                t if (0..n).contains(&t) => surfaces[t as usize].name.clone(),
                _ => format!("{tag}:unnamed"),
            })
            .collect();
        let names = dedupe_names(names, &points(&faces));
        self.lock().put(brep, names)
    }

    /// 張った立体が、裏返っていない(体積が正の)物か確かめる。面が自分と交わって表裏が打ち消し合う形も、
    /// カーネルは閉じた立体として返す。
    fn not_inside_out(
        &self,
        h: ShapeHandle,
        what: &'static str,
    ) -> Result<ShapeHandle, KernelError> {
        let v = self.volume(h)?;
        if v > 1e-9 {
            return Ok(h);
        }
        Err(KernelError::Failed(format!(
            "{what}の面が自分と交わり、中身のある立体になりません(輪郭や断面の位置と向きを確かめてください)"
        )))
    }

    /// STEP を自前で読み、SMLib の面で閉じた立体に組む(M56)。面の名前は `step{殻}:f{面}`。
    fn import_step_solid(&self, step: &str) -> Result<ShapeHandle, String> {
        let model = step_in::read(step)?;
        let faces: Vec<ffi::StepFace> = model
            .faces
            .iter()
            .enumerate()
            .map(|(i, f)| step_face(f, i as i64))
            .collect();
        let _g = ffi::lock().map_err(|e| e.to_string())?;
        let brep = ffi::step_solid(&faces, STEP_TOLERANCE).map_err(|(i, e)| match i {
            Some(i) => format!("面 {}: {e}", model.faces[i].name),
            None => e,
        })?;
        // 空洞の殻は、書いた CAD によって面の向きの付け方が違う(空洞を空洞として読む直しの
        // 記録 docs/機能/2026-10-22-STEPの空洞を空洞として読む-44mk8x.md)。数が合わなければ網で読む
        let (manifold, solids, voids) = brep.check()?;
        if !manifold || solids < 1 || voids != model.voids.len() as i64 {
            return Err(format!(
                "縫った形が正しい立体になりません(多様体 {manifold}、立体 {solids}、空洞 {voids}、STEP の空洞 {})",
                model.voids.len()
            ));
        }
        let found = brep.faces(ffi::FACE_INNER_POINT)?;
        let names: Vec<String> = found
            .iter()
            .map(|f| {
                usize::try_from(f.tag)
                    .ok()
                    .and_then(|t| model.faces.get(t))
                    .map_or_else(|| "step:unnamed".to_string(), |m| m.name.clone())
            })
            .collect();
        let names = dedupe_names(names, &points(&found));
        log::info!(
            "STEP を SMLib の立体に組みました(面 {} 枚 → {} 枚)",
            model.faces.len(),
            found.len()
        );
        self.lock().put(brep, names).map_err(|e| e.to_string())
    }

    /// どの面も厚みの分だけ動かして作るシェル。動かした面を作れない所や、面どうしが入れ替わる所が
    /// あれば失敗にする。
    fn offset_shell(
        &self,
        shape: ShapeHandle,
        open: &[String],
        thickness: f64,
        tag: &str,
        corner: InnerCorner,
    ) -> Result<ShapeHandle, KernelError> {
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let (result, src_faces, src_names) = {
            let src = s.get(shape)?;
            let idx =
                open.iter()
                    .map(|n| {
                        src.names.iter().position(|m| m == n).ok_or_else(|| {
                            KernelError::Failed(format!("開ける面 {n} がありません"))
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
            let made = |flags: i32| -> Result<(Brep, Option<P3>), KernelError> {
                let r = (src.brep.shell_with(&idx, -thickness, flags))
                    .map_err(|m| KernelError::Failed(format!("シェルを作れませんでした。{m}")))?;
                check_shell(&src.brep, &r, thickness, idx.is_empty())?;
                let torn = torn_face(&r, thickness)?;
                Ok((r, torn))
            };
            let (mut r, mut torn) = made(corner.flags())?;
            if torn.is_some() && corner == InnerCorner::Sharp {
                // 自己交差を扱わない作り方では、同じ形でも正しく切れることがある
                (r, torn) = made(1)?;
            }
            if let Some(at) = torn {
                return Err(KernelError::Failed(format!(
                    "({:.1}, {:.1}, {:.1}) mm を通る内側の面を、隣の内側の面との境で正しく切れません。太さの近い丸い所どうしが交わっていれば、片方の太さを変えると作れることがあります",
                    at[0], at[1], at[2]
                )));
            }
            // 動かした面は元の面のタグを受け継ぐ。元の面の上にある物は、分かれた外側の面
            let mut moved = Vec::new();
            for f in r.faces(ffi::FACE_INNER_POINT).map_err(failed("面の列挙"))? {
                let from = (f.tag >= 0)
                    .then(|| s.tag_names.get(f.tag as usize))
                    .flatten()
                    .and_then(|n| src.names.iter().position(|m| m == n));
                let Some(from) = from.filter(|i| !idx.contains(i)) else {
                    continue;
                };
                let d = src
                    .brep
                    .face_distance(from, f.point)
                    .map_err(failed("面までの距離"))?;
                if d > thickness.abs() / 2.0 {
                    moved.push(f.point);
                }
            }
            check_wall(src, open, &moved, thickness)?;
            if corner == InnerCorner::Round {
                check_rooms(src, &r, open, thickness)?;
            }
            let f = src.brep.faces(0).map_err(failed("面の列挙"))?;
            (r, f, src.names.clone())
        };
        let faces = result.faces(0).map_err(failed("面の列挙"))?;
        let names = shell_names(&s, &faces, &src_faces, &src_names, tag);
        s.put(result, names)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// 元の形のへこんだ辺(穴や切り欠きの縁、台の根元)のまわりで、動かした面どうしをつなぐ形。
#[derive(Clone, Copy, PartialEq)]
enum InnerCorner {
    /// 面を延ばして角で交わらせる
    Sharp,
    /// 辺から壁の厚さだけ離れた丸みでつなぐ。面を延ばさないので、延ばした面の交わりを求められない
    /// 形(平面で割った球や、球の根元に掛かる穴)でも作れることがある
    Round,
}

impl InnerCorner {
    /// [`Brep::shell_with`] の指定
    fn flags(self) -> i32 {
        match self {
            InnerCorner::Sharp => 3,
            InnerCorner::Round => 2,
        }
    }
}

/// シェルの結果を確かめる。SMLib は厚みで内側の面同士が重なる形(穴とポケットが近い等)で、
/// 体積が 0 の不正な形を返すことがある。その時は崩れた形を出さずに理由を返す。
///
/// 面を開けない(`closed`)時は、元の境界(外の殻と、元からある閉じた空洞の殻)がどれも厚みの壁に
/// なるので、空洞は「元の空洞の数 + 元の立体の数」だけできる。足りなければ中に空洞ができていない
/// (元から空洞のある体で、元の空洞の壁が消える・元の空洞が埋まる形を返すことがある)。
fn check_shell(
    src: &ffi::Brep,
    r: &ffi::Brep,
    thickness: f64,
    closed: bool,
) -> Result<(), KernelError> {
    let bad = || KernelError::Failed("厚みで内側の面同士が重なる所があります".into());
    let (manifold, solids, voids) = r.check().map_err(failed("立体の検査"))?;
    if closed {
        let (_, solids0, voids0) = src.check().map_err(failed("立体の検査"))?;
        if voids < solids0 + voids0 {
            return Err(KernelError::Failed(if voids0 > 0 {
                "元からある空洞の壁が消えるか空洞が埋まり、中に閉じた空洞を作れません".into()
            } else {
                "中に閉じた空洞を作れません".into()
            }));
        }
    }
    if !manifold || solids < 1 {
        return Err(bad());
    }
    let v = r.mass(VOLUME_ACCURACY).map_err(failed("体積"))?.volume;
    let v0 = src.mass(VOLUME_ACCURACY).map_err(failed("体積"))?.volume;
    // 内側へ厚みを付けた殻は元より小さい。外側なら 0 より大きければよい
    if !v.is_finite() || v <= 1e-9 || (thickness > 0.0 && v >= v0) {
        return Err(bad());
    }
    Ok(())
}

/// 縁と中身の合わない面があれば、その面の上の点。
///
/// 太さの近い円筒どうしの内側の面は、交わりの線が 1 点で枝分かれする。SMLib はその先の枝を選び違えた
/// 縁で面を切ることがあり、立体の検査は通るのに体積がずれる。その面は、面の式から測る面積と、縁の中を
/// 埋めた網の面積が合わない。網の粗さによる差は網を細かくすると縮むので、縮まない差だけを数える。
fn torn_face(r: &Brep, thickness: f64) -> Result<Option<P3>, KernelError> {
    let faces = r
        .faces(ffi::FACE_AREA | ffi::FACE_INNER_POINT)
        .map_err(failed("面の列挙"))?;
    let gaps = |chord: f64, angle: f64| -> Result<Vec<f64>, KernelError> {
        let m = r.mesh(chord, angle).map_err(failed("面の網"))?;
        let at =
            |v: u32| -> P3 { std::array::from_fn(|i| f64::from(m.positions[v as usize * 3 + i])) };
        let mut area = vec![0.0; faces.len()];
        for (t, &f) in m.triangles.as_chunks().0.iter().zip(&m.tri_face) {
            let [a, b, c] = t.map(at);
            let n = k::cross(k::sub(b, a), k::sub(c, a));
            area[f as usize] += k::dot(n, n).sqrt() / 2.0;
        }
        // 網にできなかった面は比べない
        Ok(faces
            .iter()
            .zip(area)
            .map(|(f, a)| if a > 0.0 { (f.area - a).abs() } else { 0.0 })
            .collect())
    };
    let chord = thickness.abs() / 50.0;
    let wide = |i: usize, gap: f64| gap > faces[i].area * 3e-3;
    let rough = gaps(chord, 5.0)?;
    if !(0..faces.len()).any(|i| wide(i, rough[i])) {
        return Ok(None);
    }
    let fine = gaps(chord / 9.0, 5.0 / 3.0)?;
    Ok((0..faces.len())
        .find(|&i| wide(i, fine[i]) && fine[i] > rough[i] / 2.0)
        .map(|i| {
            log::debug!("シェルの面 {i} の面積が網と {} mm² 合わない", fine[i]);
            faces[i].point
        }))
}

/// 動かした面の上の点 `points` が、開けない元の面のどれからも壁の厚さだけ離れていること。
///
/// 壁の厚さの 2 倍以下の幅の所では、向かい合う面が動いた先で入れ替わる。SMLib はその裏返った面を
/// 消し切れず、閉じた立体として返すことがまれにある(面をたどる順がメモリの番地で変わるため)。
/// 立体の検査と体積の大小では見分けられないので、壁の厚さそのものを測る。
fn check_wall(
    src: &Shape,
    open: &[String],
    points: &[P3],
    thickness: f64,
) -> Result<(), KernelError> {
    let t = thickness.abs();
    let kept: Vec<usize> = (0..src.names.len())
        .filter(|&i| !open.contains(&src.names[i]))
        .collect();
    let gaps = src
        .brep
        .face_gaps(&kept, points, t)
        .map_err(failed("面までの距離"))?;
    let gap = gaps.into_iter().fold(t, f64::min);
    if gap < t * (1.0 - 1e-3) {
        log::debug!("シェルの壁が {gap} mm しか残らない所がある(厚さ {t} mm)");
        return Err(KernelError::Failed(
            "厚みで内側の面同士が重なる所があります".into(),
        ));
    }
    Ok(())
}

/// 空所が 1 つも欠けていないこと。
///
/// 面を延ばさない作り方では、細いくびれで空所が 2 つに分かれる形の、片方の空所だけを作ることがある。
/// 立体の検査と壁の厚さでは見分けられない。開けない面の上の点を壁の厚さより少し深く内へ動かし、どの
/// 開けない面からも壁の厚さより離れた立体の中の点に着けば、そこは空所の中の縁のすぐそばなので、結果の
/// 面が近くにあるはず。少し深くするのは、向かい合う壁がちょうど触れる所(厚さ 0 の空所)を数えないため。
fn check_rooms(src: &Shape, r: &Brep, open: &[String], thickness: f64) -> Result<(), KernelError> {
    /// 1 つの面で調べる三角形の数の上限(大きい順)
    const TRIANGLES: usize = 12;
    /// 空所の縁から中へ入る深さ(壁の厚さに対する割合)
    const DEEP: f64 = 0.02;
    let fail = failed("空所の縁の確かめ");
    let m = (src.brep.mesh(thickness / 10.0, 15.0)).map_err(&fail)?;
    let at = |v: u32| -> P3 { std::array::from_fn(|i| f64::from(m.positions[v as usize * 3 + i])) };
    let mut pieces: Vec<Vec<(f64, [P3; 3])>> = vec![Vec::new(); src.names.len()];
    for (t, &f) in m.triangles.as_chunks().0.iter().zip(&m.tri_face) {
        let [a, b, c] = t.map(at);
        let n = k::cross(k::sub(b, a), k::sub(c, a));
        pieces[f as usize].push((k::dot(n, n), [a, b, c]));
    }
    let kept: Vec<usize> = (0..src.names.len())
        .filter(|&i| !open.contains(&src.names[i]))
        .collect();
    let mut points = Vec::new();
    for &f in &kept {
        pieces[f].sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, corners) in pieces[f].iter().take(TRIANGLES) {
            // 三角形の中ほどと、角に寄せた 3 点
            for w in [
                [1.0, 1.0, 1.0],
                [8.0, 1.0, 1.0],
                [1.0, 8.0, 1.0],
                [1.0, 1.0, 8.0],
            ] {
                let sum: f64 = w.iter().sum();
                let p = std::array::from_fn(|i| {
                    (0..3).map(|j| corners[j][i] * w[j]).sum::<f64>() / sum
                });
                let (p, _) = src.brep.face_closest(f, p).map_err(&fail)?;
                let n = src.brep.face_normal(f, p).map_err(&fail)?;
                points.push(k::sub(
                    p,
                    k::scale(k::normalize(n), (1.0 + DEEP) * thickness),
                ));
            }
        }
    }
    let reach = 2.0 * thickness;
    let gaps = (src.brep.face_gaps(&kept, &points, reach)).map_err(&fail)?;
    let rims: Vec<P3> = (points.into_iter().zip(gaps))
        .filter(|(_, gap)| *gap >= thickness * (1.0 + DEEP / 2.0))
        .map(|(p, _)| p)
        .collect();
    let faces: Vec<usize> = (0..r.faces(0).map_err(&fail)?.len()).collect();
    let off = (r.face_gaps(&faces, &rims, reach)).map_err(&fail)?;
    for (p, off) in rims.into_iter().zip(off) {
        if off > thickness * 0.1 && query::side_of(src, p, 1e-6)? == k::PointSide::Inside {
            log::debug!("シェルの空所の中のはずの {p:?} が、結果の面から {off} mm 離れている");
            return Err(KernelError::Failed("作れない空所があります".into()));
        }
    }
    Ok(())
}

fn jc_plane(p: &k::Plane) -> JcPlane {
    JcPlane {
        origin: p.origin,
        x_axis: k::normalize(p.x_axis),
        y_axis: k::normalize(p.y_axis),
    }
}

/// 高さ `h`、テーパー角 `taper` の押し出しで、輪郭の細い所が途中で閉じる時の説明。壁の寄る量は
/// 高さ × tan(角) なので、同じ高さまで作れる角度も分かる。勧める値は作れる側へ切り捨てる。
fn narrow_part_closes(c: &draft_close::Closing, h: f64, taper: f64) -> String {
    let reach = (c.reach * 100.0).floor() / 100.0;
    let angle = (c.reach * taper.abs().tan() / h.abs()).atan().to_degrees();
    let angle = (angle * 10.0).floor() / 10.0;
    let mut fix = Vec::new();
    if reach > 0.0 {
        fix.push(format!("輪郭の平面からの距離を {reach:.2} mm 以下にする"));
    }
    if angle > 0.0 {
        fix.push(format!("テーパー角を {angle:.1} 度以下にする"));
    }
    fix.push("その所の幅を広げる".into());
    format!(
        "テーパーの押し出しを作れません。輪郭の細い所の壁が途中で出会うためです(輪郭の座標 ({:.1}, {:.1}) のあたりが、輪郭の平面から {:.2} mm で閉じます)。{}と作れます",
        c.at[0],
        c.at[1],
        c.reach,
        fix.join("か、")
    )
}

/// 輪郭を中継層の区間の並びにする。ループごとの区間の数も返す。
fn segments(loops: &[&ProfileLoop]) -> (Vec<JcSegment>, Vec<u32>) {
    let mut segs = Vec::new();
    let mut lens = Vec::new();
    for lp in loops {
        for e in &lp.edges {
            let mut s = JcSegment::default();
            match e.segment {
                Segment::Line { a, b } => {
                    s.kind = ffi::SEG_LINE;
                    (s.a, s.b) = (a, b);
                }
                Segment::Arc {
                    center,
                    radius,
                    start,
                    end,
                } => {
                    s.kind = ffi::SEG_ARC;
                    s.center = center;
                    s.radius = radius;
                    (s.start, s.end) = (start, end);
                }
                Segment::Circle { center, radius } => {
                    s.kind = ffi::SEG_CIRCLE;
                    s.center = center;
                    s.radius = radius;
                }
            }
            segs.push(s);
        }
        lens.push(lp.edges.len() as u32);
    }
    (segs, lens)
}

/// 輪郭を中継層の区間の並びにし、同じ元の曲線から続く辺(楕円・スプラインなどを線分と円弧で
/// 近づけた物)を 1 本の有理 B スプラインにまとめる([`ProfileLoop::pieces`])。押し出しの側面が
/// 曲線ごとに 1 枚の面になる。区間が指す節点と制御点は `data` が持つので、中継層へ渡し終わるまで
/// この値を生かしておく。
struct CurveOutline {
    segs: Vec<JcSegment>,
    lens: Vec<u32>,
    /// 曲線にまとめた辺の名前から、まとめた曲線の名前(面の名前に使う)
    merged: HashMap<String, String>,
    _data: Vec<Vec<f64>>,
}

fn curve_segments(loops: &[&ProfileLoop]) -> CurveOutline {
    let mut out = CurveOutline {
        segs: Vec::new(),
        lens: Vec::new(),
        merged: HashMap::new(),
        _data: Vec::new(),
    };
    for lp in loops {
        let pieces = lp.pieces();
        let before = out.segs.len();
        for piece in pieces {
            match piece {
                k::LoopPiece::Edge(i) => {
                    let (mut one, _) = segments(&[&ProfileLoop {
                        edges: vec![lp.edges[i].clone()],
                    }]);
                    out.segs.append(&mut one);
                }
                k::LoopPiece::Curve { name, curve, edges } => {
                    let knots = curve.knots.clone();
                    let points: Vec<f64> = curve
                        .ctrl
                        .iter()
                        .enumerate()
                        .flat_map(|(i, c)| {
                            [c[0], c[1], curve.weights.get(i).copied().unwrap_or(1.0)]
                        })
                        .collect();
                    let s = JcSegment {
                        kind: ffi::SEG_NURBS,
                        degree: curve.degree as u32,
                        count: curve.ctrl.len() as u32,
                        knots: knots.as_ptr(),
                        points: points.as_ptr(),
                        ..JcSegment::default()
                    };
                    out._data.push(knots);
                    out._data.push(points);
                    out.segs.push(s);
                    for i in edges {
                        out.merged.insert(lp.edges[i].name.clone(), name.clone());
                    }
                }
            }
        }
        out.lens.push((out.segs.len() - before) as u32);
    }
    out
}

/// 回転軸に辺で 2 か所以上載るループ(半円の輪を直径の軸で回す時など)を、軸から軸までの線ごとに
/// 軸の上の線で閉じたループに分け、囲む面積の大きい順に並べる(先頭が外側で、残りはその中の空洞)。
/// 分けないと SMLib は軸で切れた殻をそれぞれ別の立体にし、中空の球が外の球と内の球の 2 つの立体に
/// なって、空洞の分が体積に足される。軸に載る所が 1 か所以下なら分けない(殻は 1 つに閉じる)。
fn split_on_axis(lp: &ProfileLoop, on_axis: &dyn Fn(P2) -> bool) -> Vec<ProfileLoop> {
    let n = lp.edges.len();
    let axis: Vec<bool> = lp
        .edges
        .iter()
        .map(|e| matches!(e.segment, Segment::Line { a, b } if on_axis(a) && on_axis(b)))
        .collect();
    let Some(first) = (0..n).find(|&i| axis[(i + n - 1) % n] && !axis[i]) else {
        return vec![lp.clone()];
    };
    let mut chains: Vec<Vec<ProfileEdge>> = Vec::new();
    let mut cur = Vec::new();
    for i in (first..first + n).map(|i| i % n) {
        if !axis[i] {
            cur.push(lp.edges[i].clone());
        } else if !cur.is_empty() {
            chains.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        chains.push(cur);
    }
    if chains.len() < 2 {
        return vec![lp.clone()];
    }
    let mut out: Vec<ProfileLoop> = chains
        .into_iter()
        .map(|mut edges| {
            let (from, to) = (edges[0].from_point(), edges[edges.len() - 1].to_point());
            edges.push(ProfileEdge {
                curve: None,
                name: format!("{}:axis", edges[0].name),
                segment: Segment::Line { a: to, b: from },
                reversed: false,
            });
            ProfileLoop { edges }
        })
        .collect();
    out.sort_by(|a, b| b.signed_area().abs().total_cmp(&a.signed_area().abs()));
    out
}

/// 途中で回転軸に接する円と円弧を、接する点で 2 つの円弧に分ける。`toward` は平面の中で軸へ向かう
/// 向き、`on_axis` は点が軸に載るか。分けないと、接する点が面の途中に来る。形と体積は正しくても、
/// 軸を通る平面で切る時に、SMLib がその点を通る交わりの線をつなげられずに失敗する。
fn split_where_touching(lp: &ProfileLoop, toward: P2, on_axis: &dyn Fn(P2) -> bool) -> ProfileLoop {
    use std::f64::consts::{PI, TAU};
    let touch = toward[1].atan2(toward[0]);
    let split = |e: &ProfileEdge| -> Option<[ProfileEdge; 2]> {
        let (center, radius, start, end) = match e.segment {
            Segment::Circle { center, radius } => (center, radius, touch, touch + TAU),
            Segment::Arc {
                center,
                radius,
                start,
                end,
            } => (center, radius, start, end),
            Segment::Line { .. } => return None,
        };
        let round = (end - start).abs() > TAU - 1e-9;
        if e.curve.is_some()
            || !on_axis([
                center[0] + toward[0] * radius,
                center[1] + toward[1] * radius,
            ])
        {
            return None;
        }
        // 一周する円は、接する点から始めて反対側で分ける
        let at = if round && ((touch - start + 1e-6).rem_euclid(TAU) < 2e-6) {
            start + PI
        } else {
            start + (touch - start).rem_euclid(TAU)
        };
        // 弧の端が接する点なら、もう分かれている
        if (at - start) * radius < 1e-6 || (end - at) * radius < 1e-6 {
            return None;
        }
        let part = |start: f64, end: f64| ProfileEdge {
            segment: Segment::Arc {
                center,
                radius,
                start,
                end,
            },
            ..e.clone()
        };
        let halves = [part(start, at), part(at, end)];
        Some(if e.reversed {
            let [a, b] = halves;
            [b, a]
        } else {
            halves
        })
    };
    let edges = lp.edges.iter().flat_map(|e| match split(e) {
        Some(halves) => halves.to_vec(),
        None => vec![e.clone()],
    });
    ProfileLoop {
        edges: edges.collect(),
    }
}

/// 回した形の始まりと終わりの面がほとんど重なるとみなす、いちばん広い所での間(mm)。
const THIN_SWEEP: f64 = 0.02;
/// 同じく、0 度か 360 度までの角度(rad)。軸から遠い輪郭は、間が広くてもこの角度より近いと閉じない。
const THIN_ANGLE: f64 = 1e-3;

/// 閉じた立体を 1 つ以上囲む形か。
fn is_closed_solid(brep: &ffi::Brep) -> Result<bool, KernelError> {
    let (manifold, solids, _) = brep.check().map_err(failed("立体の検査"))?;
    Ok(manifold && solids >= 1)
}

/// 面 `n` 枚のうち、`keep` に無い面。
fn keep_mask(keep: &[usize], n: usize) -> Vec<bool> {
    (0..n).map(|i| !keep.contains(&i)).collect()
}

/// 面 `keep` を `distance` だけ動かした板 `slab` が、動かす面に接していない面(`apart`)まで取り込んだか。
/// カーネルは、面のそばに載った出っ張りを丸ごと含めた板を、閉じた立体として返すことがある。
/// 動かした先の面は、離れた面とちょうど重なってよい。
fn takes_in(
    src: &ffi::Brep,
    slab: &ffi::Brep,
    keep: &[usize],
    apart: &[bool],
    distance: f64,
) -> Result<bool, KernelError> {
    let gap = |i: usize, p: P3| src.face_distance(i, p).map_err(failed("面までの距離"));
    for f in slab
        .faces(ffi::FACE_INNER_POINT)
        .map_err(failed("面の列挙"))?
    {
        let mut near = f64::INFINITY;
        for &i in keep {
            near = near.min(gap(i, f.point)?);
        }
        if (near - distance).abs() < 1e-5 {
            continue;
        }
        for i in (0..apart.len()).filter(|i| apart[*i]) {
            if gap(i, f.point)? < 1e-6 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// 2 つの輪が触れるとみなす距離(mm)。スケッチが線の端をまとめる距離より広い。
const LOOPS_TOUCH: f64 = 1e-4;

/// 外周に触れる穴を寄せる量(mm)。スケッチが点を同じとみなす距離。
const HOLE_NUDGE: f64 = 1e-6;

/// 2 つの輪が点で触れる所。角が相手の線に乗る所と、円弧が相手の線に接する所を見る。
fn touches<'a>(a: &'a ProfileLoop, b: &'a ProfileLoop) -> impl Iterator<Item = [f64; 2]> + 'a {
    let corners = |a: &'a ProfileLoop, b: &'a ProfileLoop| {
        let on = move |p: &[f64; 2]| b.edges.iter().any(|e| e.segment.distance(*p) < LOOPS_TOUCH);
        a.edges.iter().map(|e| e.from_point()).filter(on)
    };
    // 円弧の中心から相手の線へいちばん近い向きの、円弧の上の点
    let tangent = |a: &'a ProfileLoop, b: &'a ProfileLoop| {
        a.edges.iter().flat_map(move |e| {
            let (Segment::Arc { center, radius, .. } | Segment::Circle { center, radius }) =
                e.segment
            else {
                return Vec::new();
            };
            let mut found = Vec::new();
            for f in &b.edges {
                let q = match f.segment {
                    Segment::Line { a, b } => {
                        let d = [b[0] - a[0], b[1] - a[1]];
                        let l2 = (d[0] * d[0] + d[1] * d[1]).max(f64::MIN_POSITIVE);
                        let t = ((center[0] - a[0]) * d[0] + (center[1] - a[1]) * d[1]) / l2;
                        [a[0] + t * d[0], a[1] + t * d[1]]
                    }
                    Segment::Arc { center, .. } | Segment::Circle { center, .. } => center,
                };
                let (dx, dy) = (q[0] - center[0], q[1] - center[1]);
                let far = dx.hypot(dy).max(f64::MIN_POSITIVE);
                found.extend([1.0, -1.0].into_iter().find_map(|side| {
                    let k = side * radius / far;
                    let p = [center[0] + dx * k, center[1] + dy * k];
                    let on = |s: &Segment| s.distance(p) < LOOPS_TOUCH;
                    (on(&f.segment) && on(&e.segment)).then_some(p)
                }));
            }
            found
        })
    };
    corners(a, b).chain(corners(b, a)).chain(tangent(a, b))
}

/// 2 つの輪が点で触れるか。
fn loops_touch(a: &ProfileLoop, b: &ProfileLoop) -> bool {
    touches(a, b).next().is_some()
}

/// 穴が外周に触れる所(最初の 1 つ)。
fn hole_on_rim(profile: &Profile) -> Option<[f64; 2]> {
    let mut regions = profile.regions.iter();
    regions.find_map(|r| r.holes.iter().find_map(|h| touches(&r.outer, h).next()))
}

/// 外周に触れる穴を、触れる所から離れる向きへ [`HOLE_NUDGE`] だけ寄せた物。丸めの分だけ外周の外へ出た
/// 穴は、交わりの線がつながらず引けないことがある。
fn nudged_hole(outer: &ProfileLoop, hole: &ProfileLoop) -> ProfileLoop {
    let points = hole.polyline();
    let n = points.len().max(1) as f64;
    let sum = points
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    let mid = [sum[0] / n, sum[1] / n];
    let mut by = [0.0, 0.0];
    let mut seen: Vec<[f64; 2]> = Vec::new();
    for p in touches(outer, hole) {
        let far = |q: &[f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
        if seen.iter().any(|q| far(q) < LOOPS_TOUCH * 100.0) {
            continue;
        }
        let d = far(&mid).max(f64::MIN_POSITIVE);
        by = [
            by[0] + (mid[0] - p[0]) / d * HOLE_NUDGE,
            by[1] + (mid[1] - p[1]) / d * HOLE_NUDGE,
        ];
        seen.push(p);
    }
    let moved = |p: [f64; 2]| [p[0] + by[0], p[1] + by[1]];
    let mut out = hole.clone();
    for e in &mut out.edges {
        // 元の曲線は動かさないので、動かした辺には添えない
        e.curve = None;
        match &mut e.segment {
            Segment::Line { a, b } => (*a, *b) = (moved(*a), moved(*b)),
            Segment::Arc { center, .. } | Segment::Circle { center, .. } => {
                *center = moved(*center)
            }
        }
    }
    out
}

/// 領域の穴どうし、または穴と外周が触れるか。
fn holes_touch(r: &k::Region) -> bool {
    (0..r.holes.len()).any(|i| {
        loops_touch(&r.outer, &r.holes[i]) || (0..i).any(|j| loops_touch(&r.holes[i], &r.holes[j]))
    })
}

/// 輪が囲む面積(符号なし)。円弧を折れ線で近づけず、弦と、弦と弧の間に分けて足す。
fn loop_area(l: &ProfileLoop) -> f64 {
    l.edges
        .iter()
        .map(|e| {
            let (a, b) = (e.from_point(), e.to_point());
            let chord = (a[0] * b[1] - a[1] * b[0]) / 2.0;
            let bow = match e.segment {
                Segment::Line { .. } => 0.0,
                Segment::Arc {
                    radius, start, end, ..
                } => {
                    let sweep = k::arc_sweep(start, end);
                    radius * radius / 2.0 * (sweep - sweep.sin())
                }
                Segment::Circle { radius, .. } => std::f64::consts::PI * radius * radius,
            };
            chord + if e.reversed { -bow } else { bow }
        })
        .sum::<f64>()
        .abs()
}

/// 触れ合う穴のある輪郭を 1 枚の面から押し出した形に、穴が全部あるか(体積の違いが、いちばん小さい
/// 穴の体積の半分より小さい)。
fn holes_are_cut(brep: &ffi::Brep, profile: &Profile, height: f64) -> Result<bool, KernelError> {
    let holes = || profile.regions.iter().flat_map(|r| &r.holes).map(loop_area);
    let outers = profile.regions.iter().map(|r| loop_area(&r.outer));
    let want = outers.sum::<f64>() - holes().sum::<f64>();
    let got = brep.volume(VOLUME_ACCURACY).map_err(failed("体積"))?;
    Ok((got / height - want).abs() < holes().fold(f64::MAX, f64::min) / 2.0)
}

/// 輪郭の領域(外形と穴)を 1 つずつ押し出し、足して 1 つの形にする。穴どうしや穴と外周が触れる
/// 領域は、外形を押し出してから穴を 1 つずつ引く。`nudge` なら、外周に触れる穴を丸めの分だけ中へ寄せる。
/// 呼ぶ側が SMLib の錠を持つ。
fn extrude_regions_one_by_one(
    profile: &Profile,
    from: f64,
    to: f64,
    nudge: bool,
) -> Result<ffi::Brep, KernelError> {
    let plane = jc_plane(&profile.plane);
    let prism = |loops: &[&ProfileLoop]| {
        let o = curve_segments(loops);
        ffi::extrude(&plane, &o.segs, &o.lens, from, to).map_err(failed("押し出し"))
    };
    let mut out: Option<ffi::Brep> = None;
    for r in &profile.regions {
        let b = if holes_touch(r) {
            let mut b = prism(&[&r.outer])?;
            for h in &r.holes {
                let moved = nudge.then(|| nudged_hole(&r.outer, h));
                b.boolean(prism(&[moved.as_ref().unwrap_or(h)])?, 1)
                    .map_err(failed("触れ合う穴の切り取り"))?;
            }
            b
        } else {
            let loops: Vec<&ProfileLoop> = std::iter::once(&r.outer).chain(&r.holes).collect();
            prism(&loops)?
        };
        match out.as_mut() {
            None => out = Some(b),
            Some(acc) => acc.boolean(b, 0).map_err(failed("押し出した領域の結合"))?,
        }
    }
    out.ok_or_else(|| KernelError::Failed("閉じた輪郭がありません".into()))
}

fn all_loops(profile: &Profile) -> Vec<&ProfileLoop> {
    profile
        .regions
        .iter()
        .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
        .collect()
}

/// 輪郭の角どうしの、いちばん狭い隔たり(mm)。SMLib が面を作れないことのある 0.005 mm 以下の時だけ返す
/// (ほぼ一周の円弧の切れ目など。失敗した理由に添える)。
fn narrow_gap(loops: &[&ProfileLoop]) -> Option<f64> {
    let corners: Vec<[f64; 2]> = loops
        .iter()
        .filter(|l| l.edges.len() > 1)
        .flat_map(|l| l.edges.iter().map(|e| e.from_point()))
        .collect();
    corners
        .iter()
        .enumerate()
        .flat_map(|(i, a)| {
            corners[i + 1..]
                .iter()
                .map(move |b| (a[0] - b[0]).hypot(a[1] - b[1]))
        })
        // 領域どうしが同じ点で接しているのは、狭い切れ目ではない
        .filter(|d| (1e-9..=5e-3).contains(d))
        .min_by(f64::total_cmp)
}

fn nearest_edge<'a>(loops: &[&'a ProfileLoop], q: [f64; 2]) -> Option<(&'a str, f64)> {
    loops
        .iter()
        .flat_map(|l| &l.edges)
        .map(|e| (e.name.as_str(), e.segment.distance(q)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// 曲線のまま作った側面の上の点と、その曲線を近づけた辺との隔たりの上限(mm)。近似の許容差
/// (スケッチの 0.002 mm)より広く、隣の別の辺と取り違えない程度に狭くする。
const CURVE_FACE_GAP: f64 = 0.02;

/// STEP の面を切り抜く時の許容差(mm)。
const STEP_TOLERANCE: f64 = 1e-3;

/// 読んだ STEP の面を中継層の形にする。
fn step_face(f: &step_in::StepFace, tag: i64) -> ffi::StepFace {
    use step_in::Surf;
    let fr = |f: &step_in::Frame| {
        let mut m = [0.0; 12];
        for (i, v) in [f.o, f.x, f.y, f.z].iter().enumerate() {
            m[i * 3..i * 3 + 3].copy_from_slice(v);
        }
        m
    };
    let (surface, frame) = match &f.surface {
        Surf::Plane(a) => (ffi::StepSurface::Plane, fr(a)),
        Surf::Cylinder(a, r) => (ffi::StepSurface::Cylinder(*r), fr(a)),
        Surf::Cone(a, r, t) => {
            // 円すいは面の高さの範囲だけの有限の円すいにする。無限の円すいのまま切り抜くと、
            // 先の点まで届く面の面積と体積が 1% ほど大きくなった(試験の cone-point*.step。
            // 有限にすると合う)。高さは軸に沿った距離で、頂点は -r / tan(t)。
            let apex = -r / t.tan();
            let height = |p: &[f64]| k::dot(k::sub([p[0], p[1], p[2]], a.o), a.z);
            let hs = f
                .loops
                .iter()
                .flatten()
                .flat_map(|c| c.pts.iter().map(|p| height(p)))
                .chain(f.points.iter().map(|p| height(p)));
            let (mut lo, mut hi) =
                hs.fold((f64::MAX, f64::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
            // 縁が 1 つの高さだけ(底の円だけの、先の点まで届く面)なら頂点まで
            if hi - lo < STEP_TOLERANCE {
                lo = lo.min(apex);
                hi = hi.max(apex);
            }
            // 切り抜く曲線が曲面の端に乗らないよう少し広げる(頂点より先には広げない)
            lo = (lo - STEP_TOLERANCE * 10.0).max(apex);
            hi += STEP_TOLERANCE * 10.0;
            let mut b = fr(a);
            for (v, z) in b.iter_mut().zip(a.z) {
                *v += z * lo;
            }
            let radius = |h: f64| (r + h * t.tan()).max(0.0);
            (ffi::StepSurface::Cone(radius(lo), radius(hi), hi - lo), b)
        }
        Surf::Sphere(a, r) => (ffi::StepSurface::Sphere(*r), fr(a)),
        Surf::Torus(a, r1, r2) => (ffi::StepSurface::Torus(*r1, *r2), fr(a)),
        Surf::BSpline(s) => (
            ffi::StepSurface::BSpline(ffi::Patch {
                degree_u: s.degree_u as u32,
                degree_v: s.degree_v as u32,
                knots_u: s.knots_u.clone(),
                knots_v: s.knots_v.clone(),
                points: s.pts.clone(),
                tag: 0,
                caps: 0,
            }),
            [0.0; 12],
        ),
    };
    ffi::StepFace {
        surface,
        frame,
        same_sense: f.same_sense,
        loops: f
            .loops
            .iter()
            .map(|l| {
                l.iter()
                    .map(|c| ffi::Curve {
                        degree: c.degree as u32,
                        knots: c.knots.clone(),
                        points: c.pts.clone(),
                    })
                    .collect()
            })
            .collect(),
        points: f.points.clone(),
        tag,
    }
}

fn near(a: P3, b: P3) -> bool {
    let d = k::sub(a, b);
    k::dot(d, d) < 1e-12
}

impl Kernel for SmlibKernel {
    fn name(&self) -> &str {
        "smlib"
    }

    fn import_mesh(&self, mesh: &Mesh, tag: &str) -> Result<ShapeHandle, KernelError> {
        let k = self
            .step_import
            .as_deref()
            .ok_or_else(|| KernelError::Unsupported("網のボディ".into()))?;
        Ok(self.adopt_imported(k.import_mesh(mesh, tag)?))
    }

    fn body_kind(&self, shape: ShapeHandle) -> Result<k::BodyKind, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.body_kind(inner);
        }
        let _g = ffi::lock()?;
        let store = self.lock();
        let shape = store.get(shape)?;
        // 開いた縁を持つ面が混ざる時は、閉じた部分だけの体積を返さない。
        Ok(
            if shape.rims.iter().any(Option::is_some)
                || shape.brep.is_sheet().map_err(failed("ボディの種類"))?
            {
                k::BodyKind::Sheet
            } else {
                k::BodyKind::Solid
            },
        )
    }

    fn planar_sheet(&self, profile: &Profile, tag: &str) -> Result<ShapeHandle, KernelError> {
        surface::planar(self, profile, tag)
    }

    fn patch_sheet(
        &self,
        boundary: &[k::BoundarySegment],
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        surface::patch(self, boundary, tag)
    }

    fn thicken(
        &self,
        sheet: ShapeHandle,
        thickness: f64,
        side: k::ThickenSide,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        surface::thicken(self, sheet, thickness, side, tag)
    }

    fn extrude(
        &self,
        profile: &Profile,
        from: f64,
        to: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        if !(to - from).is_finite() || to <= from {
            return Err(KernelError::Failed(
                "押し出しの距離は 0 より大きくしてください".into(),
            ));
        }
        if profile.regions.is_empty() {
            return Err(KernelError::Failed("閉じた輪郭がありません".into()));
        }
        let loops = all_loops(profile);
        let outline = curve_segments(&loops);
        let plane = profile.plane;
        let n = k::normalize(plane.normal());
        let _g = ffi::lock()?;
        let many = profile.regions.len() > 1;
        let touching = profile.regions.iter().any(holes_touch);
        let whole = ffi::extrude(&jc_plane(&plane), &outline.segs, &outline.lens, from, to)
            .map_err(|m| match narrow_gap(&loops) {
                Some(gap) => failed("押し出し")(format!(
                    "{m}。輪郭の中に、端どうしが {gap:.4} mm しか離れていない所があります。0.01 mm 以上あけるか、つないでください"
                )),
                None => failed("押し出し")(m),
            });
        // 点や辺で触れる領域と穴をまとめて 1 枚の面から押し出すと、面を作れない・閉じた立体に
        // ならない(環境によって起きる)・閉じた立体のまま触れ合う穴の一部が埋まる、ことがある
        let sound = match &whole {
            Ok(b) => is_closed_solid(b)? && (!touching || holes_are_cut(b, profile, to - from)?),
            Err(_) => false,
        };
        let brep = if sound {
            whole?
        } else {
            // 領域ごとに押し出して足し、それでも駄目なら止める。触れ合う所は 1 本の辺を 4 つの面が
            // 分け合うので、辺が 2 つの面だけの物であることは求めない(ブーリアンの結果と同じ)
            let rim = hole_on_rim(profile);
            let apart = (many || touching).then(|| {
                extrude_regions_one_by_one(profile, from, to, false).or_else(|e| match rim {
                    Some(_) => extrude_regions_one_by_one(profile, from, to, true),
                    None => Err(e),
                })
            });
            match (apart, whole) {
                (Some(Ok(b)), _) if b.check().map_err(failed("立体の検査"))?.1 >= 1 => b,
                _ if rim.is_some() => {
                    let [x, y] = rim.unwrap_or_default();
                    return Err(KernelError::Failed(format!(
                        "穴が外形の縁に点 ({x:.2}, {y:.2}) で接していて、押し出せませんでした。穴を縁から 0.01 mm 以上離すか、縁をまたぐ所まで動かしてください"
                    )));
                }
                (_, Err(e)) => return Err(e),
                _ => {
                    return Err(KernelError::Failed(
                        "押し出しの結果が閉じた立体になりませんでした(輪郭が辺や点で接している所を確かめてください)"
                            .into(),
                    ));
                }
            }
        };
        // 平面の代表点は外形の箱の中心: 線分を押し出した側面(平行四辺形)では面の中心になる
        let faces = brep
            .faces(ffi::FACE_INNER_POINT_CURVED)
            .map_err(failed("面の列挙"))?;
        let names: Vec<String> = faces
            .iter()
            .map(|f| {
                if f.planar != 0 && k::dot(f.normal, n).abs() > 1.0 - 1e-9 {
                    let h = k::dot(k::sub(f.plane_point, plane.origin), n);
                    if (h - from).abs() < 1e-6 {
                        return format!("{tag}:start");
                    }
                    if (h - to).abs() < 1e-6 {
                        return format!("{tag}:end");
                    }
                }
                match nearest_edge(&loops, plane.to_local(f.point)) {
                    // 曲線にまとめた辺の面は曲線の上にあり、近づけた辺から許容差ほど離れる
                    Some((e, d)) if d < CURVE_FACE_GAP && outline.merged.contains_key(e) => {
                        format!("{tag}:side:{}", outline.merged[e])
                    }
                    Some((e, d)) if d < 1e-3 => format!("{tag}:side:{e}"),
                    _ => format!("{tag}:face"),
                }
            })
            .collect();
        let names = dedupe_names(names, &points(&faces));
        self.lock().put(brep, names)
    }

    fn extrude_taper(
        &self,
        profile: &Profile,
        from: f64,
        to: f64,
        taper: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        if !(to - from).is_finite() || to <= from {
            return Err(KernelError::Failed(
                "押し出しの距離は 0 より大きくしてください".into(),
            ));
        }
        if from > 1e-9 || to < -1e-9 {
            return Err(KernelError::Failed(
                "テーパーの押し出しは輪郭の平面から始めてください".into(),
            ));
        }
        if !taper.is_finite() || taper.abs() >= std::f64::consts::FRAC_PI_2 {
            return Err(KernelError::Failed(
                "テーパー角は -90 度から 90 度の間にしてください".into(),
            ));
        }
        if profile.regions.is_empty() {
            return Err(KernelError::Failed("閉じた輪郭がありません".into()));
        }
        // 外周は離れるほど細く、穴は逆に太く。SMLib の角度は押し出す向きから測り、正は内へ、負は外へ
        // 傾く(ヘッダーの「90〜180 は外」は当たらない。2026-10-19 に体積で確かめた)
        let deg = taper.to_degrees();
        let mut loops = Vec::new();
        let mut drafts = Vec::new();
        let mut holes = Vec::new();
        for r in &profile.regions {
            loops.push(&r.outer);
            drafts.push(deg);
            holes.push(0);
            for h in &r.holes {
                loops.push(h);
                drafts.push(-deg);
                holes.push(1);
            }
        }
        let (segs, lens) = segments(&loops);
        let plane = profile.plane;
        let n = k::normalize(plane.normal());
        let _g = ffi::lock()?;
        // 輪郭の平面から表へ・裏へ、それぞれ傾けて作り、両方あれば足す
        let mut brep: Option<ffi::Brep> = None;
        for h in [to, from] {
            if h.abs() < 1e-9 {
                continue;
            }
            let made = ffi::extrude_taper(&jc_plane(&plane), &segs, &lens, h, &drafts, &holes);
            // 輪郭の細い所(幅 2 の腕など)の壁が途中で出会うと、SMLib は成功と返して閉じていない
            // 形を出すか、失敗する。閉じていない形をそのまま切り取りに使うと何も削らずに通る
            let closed = match &made {
                Ok(piece) => {
                    let (manifold, solids, _) = piece.check().map_err(failed("立体の検査"))?;
                    manifold && solids >= 1
                }
                Err(_) => false,
            };
            let piece = match made {
                Ok(piece) if closed => piece,
                made => {
                    if let Some(c) = draft_close::closing(&plane, &loops, &drafts, h) {
                        return Err(KernelError::Failed(narrow_part_closes(&c, h, taper)));
                    }
                    made.map_err(failed("テーパーの押し出し"))?;
                    return Err(KernelError::Failed(
                        "テーパーの押し出しが閉じた立体になりません(輪郭の細い所の壁が途中で出会う時に起きます。テーパー角か距離を小さくしてください)".into(),
                    ));
                }
            };
            brep = Some(match brep {
                None => piece,
                Some(mut b) => {
                    b.boolean(piece, 0)
                        .map_err(failed("テーパーの押し出しの和"))?;
                    b
                }
            });
        }
        let brep = brep.ok_or_else(|| KernelError::Failed("押し出しの距離が 0 です".into()))?;
        let faces = brep
            .faces(ffi::FACE_INNER_POINT_CURVED)
            .map_err(failed("面の列挙"))?;
        let tan = taper.tan().abs();
        let names: Vec<String> = faces
            .iter()
            .map(|f| {
                let h = k::dot(k::sub(f.point, plane.origin), n);
                if f.planar != 0 && k::dot(f.normal, n).abs() > 1.0 - 1e-9 {
                    let at = k::dot(k::sub(f.plane_point, plane.origin), n);
                    if (at - from).abs() < 1e-6 {
                        return format!("{tag}:start");
                    }
                    if (at - to).abs() < 1e-6 {
                        return format!("{tag}:end");
                    }
                }
                // 傾いた側面の中の点は、輪郭の線から高さ × tan(傾き) ほど離れる
                let q = plane.to_local(k::sub(f.point, k::scale(n, h)));
                match nearest_edge(&loops, q) {
                    Some((e, d)) if d < h.abs() * tan + 1e-3 => format!("{tag}:side:{e}"),
                    _ => format!("{tag}:face"),
                }
            })
            .collect();
        let names = dedupe_names(names, &points(&faces));
        self.lock().put(brep, names)
    }

    fn revolve(
        &self,
        profile: &Profile,
        axis_origin: P3,
        axis_dir: P3,
        angle: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        if !angle.is_finite() || angle <= 1e-9 {
            return Err(KernelError::Failed(
                "回転の角度は 0 より大きくしてください".into(),
            ));
        }
        if profile.regions.is_empty() {
            return Err(KernelError::Failed("閉じた輪郭がありません".into()));
        }
        let plane = profile.plane;
        let a = k::normalize(axis_dir);
        if k::dot(a, plane.normal()).abs() > 1e-6
            || k::dot(k::sub(axis_origin, plane.origin), plane.normal()).abs() > 1e-6
        {
            return Err(KernelError::Failed(
                "回転軸はスケッチの平面の上に置いてください".into(),
            ));
        }
        // 平面の中で軸に直交する向き。輪郭がある側を正にする
        let mut u = k::cross(plane.normal(), a);
        let pts: Vec<P3> = profile
            .regions
            .iter()
            .flat_map(|r| r.outer.polyline())
            .map(|p| plane.to_world(p))
            .collect();
        let sum: f64 = pts.iter().map(|p| k::dot(k::sub(*p, axis_origin), u)).sum();
        if sum < 0.0 {
            u = k::scale(u, -1.0);
        }
        // 弧の膨らみは折れ線の点の間で軸を越えることがあるので、軸の側へいちばん張り出した点も見る。
        // 軸に接する弧の計算の誤差で断らないよう、軸に載るとみなす幅(1e-6)を許す
        let toward = {
            let (o, t) = (
                plane.to_local(axis_origin),
                plane.to_local(k::sub(axis_origin, u)),
            );
            [t[0] - o[0], t[1] - o[1]]
        };
        let bulges: Vec<f64> = profile
            .regions
            .iter()
            .flat_map(|r| &r.outer.edges)
            .filter_map(|e| {
                let (Segment::Arc { center, radius, .. } | Segment::Circle { center, radius }) =
                    e.segment
                else {
                    return None;
                };
                let q = [
                    center[0] + toward[0] * radius,
                    center[1] + toward[1] * radius,
                ];
                // 張り出した点が弧の張る角の外なら、弧の端が折れ線の点に入っている
                (e.segment.distance(q) < 1e-9)
                    .then(|| k::dot(k::sub(plane.to_world(q), axis_origin), u))
            })
            .collect();
        if pts
            .iter()
            .any(|p| k::dot(k::sub(*p, axis_origin), u) < -1e-9)
            || bulges.iter().any(|d| *d < -1e-6)
        {
            return Err(KernelError::Failed(
                "輪郭が回転軸をまたいでいます(軸の両側に輪郭があります。軸を「自動」か、輪郭の辺が乗る軸にしてください)".into(),
            ));
        }
        let full = angle >= std::f64::consts::TAU - 1e-9;
        let end_plane_normal = {
            let r = k::rotation(axis_origin, a, angle);
            k::sub(
                k::transform_point(&r, plane.normal()),
                k::transform_point(&r, [0.0; 3]),
            )
        };
        // 中に別の領域を持つ領域の穴を先に引き、中の領域は後から足す(先に足すと、穴と一緒に引かれる)
        let mut regions: Vec<&k::Region> = profile.regions.iter().collect();
        regions.sort_by(|a, b| {
            let area = |r: &k::Region| r.outer.signed_area().abs();
            area(b).total_cmp(&area(a))
        });
        let loops = all_loops(profile);
        let (o2, a2) = {
            let o = plane.to_local(axis_origin);
            let t = plane.to_local(k::add(axis_origin, a));
            (o, [t[0] - o[0], t[1] - o[1]])
        };
        let on_axis = |p: P2| ((p[0] - o2[0]) * a2[1] - (p[1] - o2[1]) * a2[0]).abs() < 1e-6;
        let mut parts: Vec<ProfileLoop> = Vec::new();
        let mut holes: Vec<i32> = Vec::new();
        for r in regions {
            // 軸で分けた外周は、いちばん大きい物が外側で、残りはその中の空洞になる
            for (i, l) in split_on_axis(&r.outer, &on_axis).into_iter().enumerate() {
                parts.push(l);
                holes.push(i32::from(i > 0));
            }
            for h in &r.holes {
                parts.push(h.clone());
                holes.push(1);
            }
        }
        if full {
            for l in &mut parts {
                *l = split_where_touching(l, toward, &on_axis);
            }
        }
        let (segs, lens) = segments(&parts.iter().collect::<Vec<_>>());
        let _g = ffi::lock()?;
        // 始まりと終わりの面がほとんど重なる角度では、SMLib は失敗するか、成功と返して閉じていない
        // 形(体積が 0 や負)を出す。角が線で触れ合う輪郭も閉じた立体と数えないので、重なる時だけ見る
        let reach = pts
            .iter()
            .map(|p| k::dot(k::sub(*p, axis_origin), u))
            .fold(0.0, f64::max);
        let short = angle.min(std::f64::consts::TAU - angle);
        let gap = short * reach;
        let thin = !full && (gap < THIN_SWEEP || short < THIN_ANGLE);
        let too_thin = || {
            KernelError::Failed(format!(
                "{:.6} 度の回転は閉じた立体になりません(始まりと終わりの面の間が、いちばん広い所でも {gap:.6} mm です。0 度や 360 度からもう少し離すか、一周なら 360 度にしてください)",
                angle.to_degrees()
            ))
        };
        // 穴や 2 つ目の領域はループごとの形の足し引きで作る。ほとんど重なる面の足し引きは SMLib が
        // 無効な指し先を読んで落ちることがあるので、渡さない
        if thin && parts.len() > 1 {
            return Err(too_thin());
        }
        let made = ffi::revolve(
            &jc_plane(&plane),
            &segs,
            &lens,
            &holes,
            axis_origin,
            a,
            angle,
        );
        if !full && made.is_err() && bulges.iter().any(|d| d.abs() <= 1e-6) {
            return Err(KernelError::Failed(
                "輪郭の丸い所が回転軸に 1 点で触れているので、一周しない角度では作れません(輪郭を軸から少し離すか、360 度にしてください)".into(),
            ));
        }
        if thin {
            let closed = match &made {
                Ok(b) => is_closed_solid(b)?,
                Err(_) => false,
            };
            if !closed {
                return Err(too_thin());
            }
        }
        let brep = made.map_err(failed("回転"))?;
        let faces = brep
            .faces(ffi::FACE_INNER_POINT)
            .map_err(failed("面の列挙"))?;
        // 名前の決め方は kmb-kernel-truck と同じ: 面の点を回転の前の平面へ戻し、近い区間を探す
        let names: Vec<String> = faces
            .iter()
            .map(|f| {
                let p = f.point;
                let d = k::sub(p, axis_origin);
                let h = k::dot(d, a);
                let radial = k::sub(d, k::scale(a, h));
                let r = k::dot(radial, radial).sqrt();
                let to_start = k::dot(d, plane.normal()).abs();
                let to_end = k::dot(d, end_plane_normal).abs();
                let on_end = !full && to_end < 1e-3;
                // わずかな角度では両方の平面に近いので、近い方の面と見る
                let on_start =
                    to_start < 1e-3 && k::dot(d, u) > 0.0 && !(on_end && to_end < to_start);
                let q = plane.to_local(k::add(axis_origin, k::add(k::scale(a, h), k::scale(u, r))));
                let (best, dist) = nearest_edge(&loops, q).unwrap_or(("", f64::INFINITY));
                if dist > 1e-2 && (on_start || on_end) {
                    if on_start {
                        format!("{tag}:start")
                    } else {
                        format!("{tag}:end")
                    }
                } else {
                    format!("{tag}:side:{best}")
                }
            })
            .collect();
        let names = dedupe_names(names, &points(&faces));
        self.lock().put(brep, names)
    }

    fn sweep(
        &self,
        profile: &Profile,
        path: &k::PlanarPath,
        twist: f64,
        scale: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        let solid = |profile: &Profile| {
            let surfaces =
                skin::sweep(profile, path, twist, scale, tag).map_err(KernelError::Failed)?;
            let h = self.skin_solid(surfaces, tag, "スイープ")?;
            self.not_inside_out(h, "スイープ")
        };
        let (outer, holes) = without_holes(profile);
        if holes.is_empty() || !skin::is_closed(path) {
            return solid(profile);
        }
        // 閉じた経路では外の壁と穴の壁をつなぐ端の面が無く、縫うと穴の中も中身のある立体になる。
        // 穴は別に掃引して引く
        let mut h = solid(&outer)?;
        for hole in &holes {
            h = self.boolean(BooleanOp::Subtract, h, solid(hole)?)?;
        }
        Ok(h)
    }

    fn wrap_solid(
        &self,
        regions: &[k::Region],
        wrap: &k::CylinderWrap,
        from: f64,
        to: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        let built = wrap::faces(regions, wrap, from, to, tag).map_err(KernelError::Failed)?;
        let _g = ffi::lock()?;
        let brep = ffi::step_solid(&built.faces, wrap::SEW_TOLERANCE).map_err(|(i, e)| {
            let at = i.and_then(|i| built.names.get(i));
            KernelError::Failed(match at {
                Some(n) => format!("巻き付けの面 {n} を縫えません: {e}"),
                None => format!("巻き付けの面を縫えません: {e}"),
            })
        })?;
        if !is_closed_solid(&brep)? {
            return Err(KernelError::Failed(
                "巻き付けた形が閉じた立体になりませんでした(輪郭が自分と交わる所を確かめてください)"
                    .into(),
            ));
        }
        let faces = brep
            .faces(ffi::FACE_INNER_POINT_CURVED)
            .map_err(failed("面の列挙"))?;
        let names: Vec<String> = faces
            .iter()
            .map(|f| {
                usize::try_from(f.tag)
                    .ok()
                    .and_then(|t| built.names.get(t))
                    .cloned()
                    .unwrap_or_else(|| format!("{tag}:face"))
            })
            .collect();
        let names = dedupe_names(names, &points(&faces));
        self.lock().put(brep, names)
    }

    fn helical_sweep(
        &self,
        profile: &Profile,
        helix: &k::Helix,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        let surfaces = skin::helical_sweep(profile, helix, tag).map_err(KernelError::Failed)?;
        self.skin_solid(surfaces, tag, "らせんの掃引")
    }

    fn loft(
        &self,
        sections: &[Profile],
        rails: &[k::PlanarPath],
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        let (outer, holes) = hollow(sections).map_err(KernelError::Failed)?;
        let surfaces = skin::loft(&outer, rails, tag).map_err(KernelError::Failed)?;
        let mut h = self.skin_solid(surfaces, tag, "ロフト")?;
        // 穴は穴どうしを別にロフトして引く(ガイドレールは外側だけを導く)
        for (j, hole) in holes.iter().enumerate() {
            let surfaces = skin::loft(hole, &[], tag)
                .map_err(|e| KernelError::Failed(format!("穴 {} のロフト: {e}", j + 1)))?;
            let tool = self.skin_solid(surfaces, &format!("{tag}:hole{}", j + 1), "ロフトの穴")?;
            h = self.boolean(BooleanOp::Subtract, h, tool)?;
        }
        self.not_inside_out(h, "ロフト")
    }

    fn loft_to_point(
        &self,
        sections: &[Profile],
        point: P3,
        at_start: bool,
        rails: &[k::PlanarPath],
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        let (outer, holes) = hollow(sections).map_err(KernelError::Failed)?;
        if !holes.is_empty() {
            return Err(KernelError::Failed(
                "点へのロフトには穴の無い輪郭を選んでください".into(),
            ));
        }
        let surfaces = skin::loft_to_point(&outer, point, at_start, rails, tag)
            .map_err(KernelError::Failed)?;
        self.skin_solid(surfaces, tag, "点へのロフト")
    }

    fn boolean(
        &self,
        op: BooleanOp,
        target: ShapeHandle,
        tool: ShapeHandle,
    ) -> Result<ShapeHandle, KernelError> {
        self.require_solid(target, "足し引き")?;
        self.require_solid(tool, "足し引き")?;
        match (self.imported(target), self.imported(tool)) {
            (None, None) => {}
            (Some((k, a)), Some((_, b))) => {
                let h = k.boolean(op, a, b)?;
                return Ok(self.adopt_imported(h));
            }
            _ => {
                return Err(KernelError::Failed(
                    "網のボディは足し引きに使えません(三角形の網で、面と辺の形を持たないため)"
                        .into(),
                ));
            }
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let (mut result, tool_copy) = {
            let t = s.get(target)?;
            let u = s.get(tool)?;
            // 入力は他の機能も使うので、複製に対して演算する(失敗すると壊れることがある)
            (
                t.brep.copy().map_err(failed("形状の複製"))?,
                u.brep.copy().map_err(failed("形状の複製"))?,
            )
        };
        let code = match op {
            BooleanOp::Union => 0,
            BooleanOp::Subtract => 1,
            BooleanOp::Intersect => 2,
        };
        result
            .boolean(tool_copy, code)
            .map_err(failed("ブーリアン"))?;
        // 代表点(同じ名前の面の並べ替えにだけ使う)は、安い外形の箱の中心で足りる
        let faces = result.faces(0).map_err(failed("面の列挙"))?;
        // SMLib は成功と返しても、立体を 1 つも囲まない形(殻が裏返り体積が 0)を返すことがある。
        // 幅 0.01 mm ほどの細い面の縁を、相手の面が横切る時など(docs/機能/ の「ブーリアンの結果が
        // 立体か確かめる」)。空でないのに立体が無ければ、壊れた形を出さずに失敗にする
        if !faces.is_empty() {
            let (_, solids, _) = result.check().map_err(failed("立体の検査"))?;
            if solids < 1 {
                return Err(KernelError::Failed(
                    "ブーリアンの結果が閉じた立体になりませんでした(ごく細い面の近くで交わっています)"
                        .into(),
                ));
            }
        }
        let mut sources = Vec::new();
        if std::env::var_os("JC_SMLIB_DEBUG").is_some() {
            eprintln!(
                "boolean {op:?}: 面 {} 枚、タグの無い面 {} 枚",
                faces.len(),
                faces.iter().filter(|f| f.tag < 0).count()
            );
        }
        if faces.iter().any(|f| f.tag < 0) {
            // タグを失った面があれば、入力の同じ平面を探す
            for h in [target, tool] {
                let sh = s.get(h)?;
                let f = sh.brep.faces(0).map_err(failed("面の列挙"))?;
                sources.push((f, sh.names.clone()));
            }
        }
        let src: Vec<(&[JcFace], &[String])> = sources
            .iter()
            .map(|(f, n)| (f.as_slice(), n.as_slice()))
            .collect();
        let mut names = adopt(&s, &faces, &src);
        prefer_target_names(&s, &result, &faces, &mut names, target, tool)?;
        s.put(result, names)
    }

    fn transform(
        &self,
        shape: ShapeHandle,
        m: &k::Matrix4,
        suffix: &str,
    ) -> Result<ShapeHandle, KernelError> {
        if suffix.is_empty() && k::is_rigid(m) {
            return self.instance(shape, m);
        }
        self.moved_copy(shape, m, suffix)
    }

    fn instance(&self, shape: ShapeHandle, m: &k::Matrix4) -> Result<ShapeHandle, KernelError> {
        k::place_instance(&self.instances, shape, m, |b, m| self.moved_copy(b, m, ""))
    }

    fn instance_of(&self, shape: ShapeHandle) -> Option<(ShapeHandle, k::Matrix4)> {
        self.instances
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .of(shape)
    }

    fn extrude_faces(
        &self,
        shape: ShapeHandle,
        faces: &[String],
        from: f64,
        to: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        self.require_brep(shape, "面の縁のままの押し出し")?;
        if self.imported(shape).is_some() {
            return Err(KernelError::Unsupported(
                "網のボディは面の縁のままの押し出しに使えません(三角形の網で、面と辺の形を持たないため)".into(),
            ));
        }
        if !(to - from).is_finite() || to <= from {
            return Err(KernelError::Failed(
                "押し出しの距離は 0 より大きくしてください".into(),
            ));
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let (brep, n, origin) = {
            let src = s.get(shape)?;
            let idx = faces
                .iter()
                .map(|f| {
                    src.names
                        .iter()
                        .position(|m| m == f)
                        .ok_or_else(|| KernelError::Failed(format!("押し出す面 {f} がありません")))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let info = src.brep.faces(0).map_err(failed("面の列挙"))?;
            let first = &info[idx[0]];
            if first.planar == 0 {
                return Err(KernelError::Failed(format!(
                    "面 {} は平らではありません",
                    faces[0]
                )));
            }
            let b = src
                .brep
                .extrude_faces(&idx, from, to)
                .map_err(failed("面の押し出し"))?;
            (b, k::normalize(first.normal), first.plane_point)
        };
        let out = brep
            .faces(ffi::FACE_INNER_POINT_CURVED)
            .map_err(failed("面の列挙"))?;
        let mut side = 0;
        let names: Vec<String> = out
            .iter()
            .map(|f| {
                if f.planar != 0 && k::dot(f.normal, n).abs() > 1.0 - 1e-9 {
                    let h = k::dot(k::sub(f.plane_point, origin), n);
                    if (h - from).abs() < 1e-6 {
                        return format!("{tag}:start");
                    }
                    if (h - to).abs() < 1e-6 {
                        return format!("{tag}:end");
                    }
                }
                side += 1;
                format!("{tag}:side:s{side}")
            })
            .collect();
        let names = dedupe_names(names, &points(&out));
        s.put(brep, names)
    }

    fn shell(
        &self,
        shape: ShapeHandle,
        open: &[String],
        thickness: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        self.require_solid(shape, "シェル")?;
        if self.imported(shape).is_some() {
            return Err(KernelError::Failed(
                "網のボディはシェルに使えません(三角形の網で、面と辺の形を持たないため)".into(),
            ));
        }
        let first = match self.offset_shell(shape, open, thickness, tag, InnerCorner::Sharp) {
            // 外へ厚みを付ける時は、丸くつなぐと外から見える角が丸くなるので、ほかの作り方をしない
            Err(KernelError::Failed(m)) if thickness > 0.0 => m,
            r => return r,
        };
        // 内側でつぶれる丸めや細い台があるだけなら、そこを除いて中の空所を作れる。それでも作れなければ、
        // へこんだ辺のまわりを丸くつなぐ。錠が空かずに止まった時は、呼び出し側がやり直せるようにそのまま返す
        match self.shell_past_small_parts(shape, open, thickness, tag) {
            Err(KernelError::Failed(m)) => {
                log::debug!("つぶれる所を除いたシェルも作れませんでした: {m}");
            }
            r => return r,
        }
        match self.offset_shell(shape, open, thickness, tag, InnerCorner::Round) {
            Err(KernelError::Failed(m)) => {
                log::debug!("へこんだ辺を丸くつなぐシェルも作れませんでした: {m}");
                Err(KernelError::Failed(first))
            }
            r => r,
        }
    }

    fn offset_faces(
        &self,
        shape: ShapeHandle,
        faces: &[String],
        distance: f64,
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        self.require_solid(shape, "面のオフセット")?;
        if self.imported(shape).is_some() {
            return Err(KernelError::Failed(
                "網のボディは面のオフセットに使えません(三角形の網で、面と辺の形を持たないため)"
                    .into(),
            ));
        }
        if faces.is_empty() {
            return Err(KernelError::Failed("オフセットする面がありません".into()));
        }
        if distance.abs() < 1e-9 {
            return Ok(shape);
        }
        let before = self.volume(shape)?;
        // 選んだ面だけを残して残りを開けたシェルが、面と動かした先の間の板になる(SMLib に面を 1 つ
        // だけ動かす関数は無い)。外へなら板を足し、内へなら板を引く
        let (slab, mut slab_volume, settled) = {
            let _g = ffi::lock()?;
            let mut s = self.lock();
            let (slab, slab_volume, settled, slab_faces, src_faces, src_names) = {
                let src = s.get(shape)?;
                let keep = faces
                    .iter()
                    .map(|n| {
                        src.names.iter().position(|m| m == n).ok_or_else(|| {
                            KernelError::Failed(format!("オフセットする面 {n} がありません"))
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let open: Vec<usize> = (0..src.names.len()).filter(|i| !keep.contains(i)).collect();
                // 前のオフセットでできた面(SMLib が B-spline で近似した面)は、凸の辺を延ばす指定では
                // 板が崩れることがある。崩れたら指定を外して作り直す
                let mut found = None;
                // 動かす面に接していない面(面の上に載った出っ張りなど)
                let mut apart: Vec<bool> = keep_mask(&keep, src.names.len());
                for e in src.brep.all_edges().map_err(failed("辺の列挙"))? {
                    if e.faces.iter().any(|f| keep.contains(f)) {
                        e.faces.iter().for_each(|f| apart[*f] = false);
                    }
                }
                for flags in [3, 2, 1, 0] {
                    let Ok(slab) = src.brep.shell_with(&open, distance, flags) else {
                        continue;
                    };
                    let (manifold, solids, _) = slab.check().map_err(failed("立体の検査"))?;
                    let v = slab.mass(VOLUME_ACCURACY).map_err(failed("体積"))?.volume;
                    if std::env::var_os("JC_SMLIB_DEBUG").is_some() {
                        eprintln!(
                            "offset slab {flags}: manifold {manifold} solids {solids} volume {v}"
                        );
                    }
                    if manifold
                        && solids >= 1
                        && v.is_finite()
                        && v > 1e-9
                        && !takes_in(&src.brep, &slab, &keep, &apart, distance.abs())?
                    {
                        found = Some((slab, v, flags & 2 != 0));
                        break;
                    }
                }
                let Some((slab, v, settled)) = found else {
                    return Err(KernelError::Failed(
                        "面を動かした形を作れません(動かす量が大きすぎるか、まわりの面と重なります)"
                            .into(),
                    ));
                };
                let f = slab.faces(0).map_err(failed("面の列挙"))?;
                let sf = src.brep.faces(0).map_err(failed("面の列挙"))?;
                (slab, v, settled, f, sf, src.names.clone())
            };
            let names = offset_slab_names(&s, &slab_faces, &src_faces, &src_names, faces, tag);
            (s.put(slab, names)?, slab_volume, settled)
        };
        let op = if distance > 0.0 {
            BooleanOp::Union
        } else {
            BooleanOp::Subtract
        };
        let mut r = self.boolean(op, shape, slab);
        if let Ok(h) = r {
            let _g = ffi::lock()?;
            let mut s = self.lock();
            if slab_overrun::bare_rim(s.get(shape)?, s.get(h)?, faces, tag)? {
                s.forget(h);
                s.forget(slab);
                return Err(KernelError::Failed(
                    "面を動かした形を作れません(動かす量が大きすぎるか、まわりの面と重なります)"
                        .into(),
                ));
            }
        }
        // 板が隣の面を越えて止まり穴の底などの奥まで延びていれば、そこで止めて作り直す
        let mut end = None;
        while let Ok(h) = r {
            let over = {
                let _g = ffi::lock()?;
                let s = self.lock();
                slab_overrun::first(s.get(shape)?, s.get(slab)?, s.get(h)?, faces)?
            };
            let Some(over) = over else { break };
            let again = if distance < 0.0 && end.is_none() {
                self.subtract_to_end(shape, slab, &over, faces, tag)
            } else {
                Ok(None)
            };
            {
                let _g = ffi::lock_wait();
                self.lock().forget(h);
            }
            r = match again {
                Ok(Some(to_end)) => {
                    slab_volume = to_end.slab_volume;
                    end = Some(to_end.plane);
                    Ok(to_end.shape)
                }
                Err(KernelError::Busy) => Err(KernelError::Busy),
                Ok(None) | Err(_) => {
                    let _g = ffi::lock_wait();
                    self.lock().forget(slab);
                    let [x, y, z] = over.at;
                    return Err(KernelError::Failed(format!(
                        "面を動かすと({x:.3}, {y:.3}, {z:.3}) mm の近くで隣の面を越えます(隣の面が残るよう、動かす量を小さくしてください)"
                    )));
                }
            };
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let slab = s.shapes.remove(&slab.0).expect("今置いた");
        let h = r.map_err(|e| KernelError::Failed(format!("面を動かした形の足し引き: {e}")))?;
        // 内へ動かした面どうしが向かい合う壁にちょうど届くと、板が元の形を丸ごと覆い、引いた後に
        // 厚み 0 の殻(体積がほぼ 0)が残る。立体の無い形を返さずに断る
        let (manifold, solids, _) = s.get(h)?.brep.check().map_err(failed("立体の検査"))?;
        let after = s
            .get(h)?
            .brep
            .mass(VOLUME_ACCURACY)
            .map_err(failed("体積"))?
            .volume;
        // 内へ動かす時、動かした先の面は、動かした面の元の位置から距離の分だけ離れている。近い面が
        // 残ったら、向かい合う面を越えて入れ替わった形(壁の裏返った形)なので断る。動かさない面と
        // その続き(ポケットの壁、面に載ったボスの側面)は近くに残ってよい。その時は、引いた板が元の
        // 形の中に収まっていることを体積で確かめる(はみ出していれば、向かい合う面を突き抜けている)。
        // 自己交差を扱わない指定で作った板(`settled` でない)は、延ばした壁どうしが重なったまま閉じた
        // 立体として返ることがあり、体積でも見分けられないので認めない
        let mut crossed = None;
        let mut beside = false;
        if distance < 0.0 {
            let src = s.get(shape)?;
            // 板の縁の面: 動かさない面の続き(ポケットの壁など)
            let sides = slab_overrun::sides(src, &slab, faces);
            let keep: Vec<usize> = faces
                .iter()
                .filter_map(|n| src.names.iter().position(|m| m == n))
                .collect();
            let unmoved = |p: P3| -> Result<bool, KernelError> {
                if end.is_some_and(|(q, n)| k::dot(k::sub(p, q), n).abs() < 1e-6) {
                    return Ok(true);
                }
                let on = |b: &ffi::Brep, i: usize| {
                    let gap = b.face_distance(i, p).map_err(failed("面までの距離"))?;
                    Ok::<_, KernelError>(gap < 1e-6)
                };
                for i in (0..src.names.len()).filter(|i| !keep.contains(i)) {
                    if on(&src.brep, i)? {
                        return Ok(true);
                    }
                }
                for &(i, _) in &sides {
                    if on(&slab.brep, i)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            for f in s
                .get(h)?
                .brep
                .faces(ffi::FACE_INNER_POINT)
                .map_err(failed("面の列挙"))?
            {
                let mut near = false;
                for &i in &keep {
                    let gap = src
                        .brep
                        .face_distance(i, f.point)
                        .map_err(failed("面までの距離"))?;
                    near |= gap < distance.abs() * (1.0 - 1e-3) - 1e-7;
                }
                if near && settled && unmoved(f.point)? {
                    beside = true;
                } else if near {
                    crossed.get_or_insert(f.point);
                }
            }
        }
        let sticks_out = beside && (before - after - slab_volume).abs() > before.abs() * 1e-6;
        let thin = !manifold || solids < 1 || !after.is_finite() || after <= before.abs() * 1e-6;
        if crossed.is_some() || sticks_out || thin {
            s.shapes.remove(&h.0);
            let at = crossed
                .map(|p| format!("({:.3}, {:.3}, {:.3}) mm の近くで", p[0], p[1], p[2]))
                .unwrap_or_default();
            return Err(KernelError::Failed(format!(
                "面を動かすと{at}壁の厚みが無くなります(向かい合う面を越えないよう、動かす量を小さくしてください)"
            )));
        }
        // 板の元の位置の面が残った所(まわりと面一でない所)は、オフセットでできた面と名付ける
        let base = format!("{tag}:offset:base:");
        if s.get(h)?.names.iter().any(|n| n.starts_with(&base)) {
            let sh = s.shapes.remove(&h.0).expect("今あった");
            let names: Vec<String> = sh
                .names
                .iter()
                .map(|n| {
                    if n.starts_with(&base) {
                        format!("{tag}:offset")
                    } else {
                        n.clone()
                    }
                })
                .collect();
            let pts = points(&sh.brep.faces(0).map_err(failed("面の列挙"))?);
            return s.put(sh.brep, dedupe_names(names, &pts));
        }
        Ok(h)
    }

    fn rename_faces(
        &self,
        shape: ShapeHandle,
        renames: &[(String, String)],
    ) -> Result<ShapeHandle, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            let h = k.rename_faces(inner, renames)?;
            return Ok(self.adopt_imported(h));
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let (brep, mut names) = {
            let src = s.get(shape)?;
            (
                src.brep.copy().map_err(failed("形状の複製"))?,
                src.names.clone(),
            )
        };
        for (from, to) in renames {
            let n = names
                .iter_mut()
                .find(|n| *n == from)
                .ok_or_else(|| KernelError::Failed(format!("面 {from} がありません")))?;
            *n = to.clone();
        }
        s.put(brep, names)
    }

    fn remove_blend_faces(
        &self,
        shape: ShapeHandle,
        faces: &[String],
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        if self.imported(shape).is_some() {
            return Err(KernelError::Failed(
                "網のボディの丸めは消せません(三角形の網で、面と辺の形を持たないため)".into(),
            ));
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let brep = {
            let src = s.get(shape)?;
            let at = faces
                .iter()
                .map(|n| {
                    src.names
                        .iter()
                        .position(|m| m == n)
                        .ok_or_else(|| KernelError::Failed(format!("消す面 {n} がありません")))
                })
                .collect::<Result<Vec<_>, _>>()?;
            src.brep
                .delete_fillet_faces(&at)
                .map_err(failed("丸めの面の削除"))?
        };
        let (manifold, solids, _) = brep.check().map_err(failed("立体の検査"))?;
        if !manifold || solids != 1 {
            return Err(KernelError::Failed(
                "丸めの面を消した後の形が閉じた 1 つの立体になりません".into(),
            ));
        }
        let f = brep
            .faces(ffi::FACE_INNER_POINT)
            .map_err(failed("面の列挙"))?;
        let names: Vec<String> = f
            .iter()
            .map(|x| {
                (x.tag >= 0)
                    .then(|| s.tag_names.get(x.tag as usize).cloned())
                    .flatten()
                    .unwrap_or_else(|| format!("{tag}:healed"))
            })
            .collect();
        let names = dedupe_names(names, &points(&f));
        s.put(brep, names)
    }

    fn face_names(&self, shape: ShapeHandle) -> Result<Vec<String>, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.face_names(inner);
        }
        Ok(self.lock().get(shape)?.names.clone())
    }

    /// 面の上の積分で、面の一覧([`Kernel::faces`]。多くの面を速く求める)より細かく求める。
    /// 読み込んだ網のボディは読んだカーネルに聞く(網なら断られる)。
    fn face_area(&self, shape: ShapeHandle, face: &str) -> Result<f64, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.face_area(inner, face);
        }
        let _g = ffi::lock()?;
        let s = self.lock();
        let sh = s.get(shape)?;
        let i = sh
            .names
            .iter()
            .position(|n| n == face)
            .ok_or_else(|| KernelError::Failed(format!("面 {face} がありません")))?;
        sh.brep.face_area(i).map_err(failed("面の面積"))
    }

    fn faces(&self, shape: ShapeHandle) -> Result<Vec<FaceInfo>, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.faces(inner);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        if let Some(f) = s.faces.get(&shape.0) {
            return Ok(f.clone());
        }
        let sh = s.get(shape)?;
        let faces = sh.brep.faces(ffi::FACE_AREA).map_err(failed("面の列挙"))?;
        let out: Vec<FaceInfo> = faces
            .iter()
            .zip(&sh.names)
            .map(|(f, n)| FaceInfo {
                name: n.clone(),
                planar: (f.planar != 0).then_some(PlanarFace {
                    point: f.plane_point,
                    normal: f.normal,
                }),
                area: f.area,
            })
            .collect();
        s.faces.insert(shape.0, out.clone());
        Ok(out)
    }

    fn edges(&self, shape: ShapeHandle) -> Result<Vec<EdgeInfo>, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.edges(inner);
        }
        if let Some(v) = self.cached_edges(shape, |l| &l.edges) {
            return Ok(v);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let edges = s.straight_edges(shape)?;
        let sh = s.get(shape)?;
        // 両側の平面の法線から、角か継ぎ目かを求める
        let planes = sh.brep.faces(0).map_err(failed("面の列挙"))?;
        let seam = |f0: u32, f1: u32| match (planes.get(f0 as usize), planes.get(f1 as usize)) {
            (Some(a), Some(b)) if a.planar != 0 && b.planar != 0 => {
                Seam::from_normals(a.normal, b.normal)
            }
            _ => Seam::Unknown,
        };
        let mut out: Vec<EdgeInfo> = edges
            .iter()
            .filter_map(|e| {
                let mut faces = [
                    sh.names.get(e.f0 as usize)?.clone(),
                    sh.names.get(e.f1 as usize)?.clone(),
                ];
                let (mut a, mut b) = (e.a, e.b);
                if faces[0] > faces[1] {
                    faces.swap(0, 1);
                    std::mem::swap(&mut a, &mut b);
                }
                Some(EdgeInfo {
                    curve: Vec::new(),
                    faces,
                    a,
                    b,
                    convex: e.convex != 0,
                    seam: seam(e.f0, e.f1),
                    arc: None,
                })
            })
            .collect();
        out.sort_by(|x, y| x.faces.cmp(&y.faces));
        s.edges.lists.entry(shape.0).or_default().edges = Some(out.clone());
        Ok(out)
    }

    fn arc_edges(&self, shape: ShapeHandle) -> Result<Vec<EdgeInfo>, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.arc_edges(inner);
        }
        if let Some(v) = self.cached_edges(shape, |l| &l.arc_edges) {
            return Ok(v);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let edges = s.arc_edges(shape)?;
        let sh = s.get(shape)?;
        let mut out: Vec<EdgeInfo> = edges
            .iter()
            .filter_map(|e| {
                Some(EdgeInfo {
                    curve: Vec::new(),
                    faces: [
                        sh.names.get(e.f0 as usize)?.clone(),
                        sh.names.get(e.f1 as usize)?.clone(),
                    ],
                    a: e.a,
                    b: e.b,
                    convex: e.convex != 0,
                    // 平面とそれに垂直な円筒の境目は、いつも直角の角
                    seam: Seam::Corner,
                    arc: Some(kmb_core::ArcEdge {
                        center: e.center,
                        axis: e.axis,
                        radius: e.radius,
                        sweep: e.sweep,
                        inside: e.inside != 0,
                    }),
                })
            })
            .collect();
        out.sort_by(|x, y| x.faces.cmp(&y.faces));
        s.edges.lists.entry(shape.0).or_default().arc_edges = Some(out.clone());
        Ok(out)
    }

    fn curve_edges(&self, shape: ShapeHandle) -> Result<Vec<EdgeInfo>, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.curve_edges(inner);
        }
        if let Some(v) = self.cached_edges(shape, |l| &l.curve_edges) {
            return Ok(v);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        if !s.get(shape)?.rims.is_empty() {
            return surface::sheet_edges(s.get(shape)?);
        }
        // まっすぐな辺と円の辺は、画面が先に聞いた時の控えを使う(円の辺を 2 度数えない)
        let straight = s.straight_edges(shape)?;
        let arcs = s.arc_edges(shape)?;
        let sh = s.get(shape)?;
        let all = sh.brep.all_edges().map_err(failed("辺の列挙"))?;
        let same_faces = |f: [usize; 2], g0: u32, g1: u32| {
            let g = [g0 as usize, g1 as usize];
            f == g || f == [g[1], g[0]]
        };
        let ends =
            |a: P3, b: P3, p: P3, q: P3| (near(a, p) && near(b, q)) || (near(a, q) && near(b, p));
        let mut out: Vec<EdgeInfo> = all
            .into_iter()
            .filter(|e| e.points.len() >= 2)
            .filter(|e| {
                let (p, q) = (e.points[0], e.points[e.points.len() - 1]);
                !straight
                    .iter()
                    .any(|s| same_faces(e.faces, s.f0, s.f1) && ends(s.a, s.b, p, q))
                    && !arcs
                        .iter()
                        .any(|a| same_faces(e.faces, a.f0, a.f1) && ends(a.a, a.b, p, q))
            })
            .filter_map(|e| {
                let mut faces = [
                    sh.names.get(e.faces[0])?.clone(),
                    sh.names.get(e.faces[1])?.clone(),
                ];
                let mut curve = e.points;
                if faces[0] > faces[1] {
                    faces.swap(0, 1);
                    curve.reverse();
                }
                Some(EdgeInfo {
                    faces,
                    a: curve[0],
                    b: *curve.last()?,
                    convex: e.convex,
                    seam: match e.smooth {
                        Some(true) => Seam::Smooth,
                        Some(false) => Seam::Corner,
                        None => Seam::Unknown,
                    },
                    arc: None,
                    curve,
                })
            })
            .collect();
        out.sort_by(|x, y| x.faces.cmp(&y.faces));
        s.edges.lists.entry(shape.0).or_default().curve_edges = Some(out.clone());
        Ok(out)
    }

    fn blend_edges(
        &self,
        shape: ShapeHandle,
        blends: &[EdgeBlend],
        tag: &str,
    ) -> Result<ShapeHandle, KernelError> {
        self.require_solid(shape, "辺の丸め")?;
        if self.imported(shape).is_some() {
            return Err(KernelError::Failed(
                "網のボディは辺の丸めに使えません(三角形の網で、面と辺の形を持たないため)".into(),
            ));
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let (mut brep, jb, blended, radii) = {
            let src = s.get(shape)?;
            let index = |n: &str| {
                src.names
                    .iter()
                    .position(|m| m == n)
                    .ok_or_else(|| KernelError::Failed(format!("面 {n} がありません")))
            };
            let all = src.brep.all_edges().map_err(failed("辺の列挙"))?;
            let mut jb = Vec::with_capacity(blends.len());
            let mut radii: Vec<f64> = Vec::new();
            let mut blended = Vec::with_capacity(blends.len());
            for b in blends {
                let (f0, f1) = (index(&b.faces[0])?, index(&b.faces[1])?);
                let (law, start, first, count, size) = match &b.law {
                    k::BlendLaw::Constant => (0, [0.0; 3], 0, 0, b.size),
                    k::BlendLaw::Chord => (1, [0.0; 3], 0, 0, b.size),
                    k::BlendLaw::Variable { start, radii: r } => {
                        let first = radii.len() / 2;
                        radii.extend(r.iter().flat_map(|&(at, v)| [at, v]));
                        let max = r.iter().map(|x| x.1).fold(0.0, f64::max);
                        (2, *start, first as u32, r.len() as u32, max)
                    }
                };
                jb.push(ffi::JcBlend {
                    f0: f0 as u32,
                    f1: f1 as u32,
                    point: b.point,
                    size: b.size,
                    flat: i32::from(b.flat),
                    law,
                    g2: i32::from(b.g2 && !b.flat),
                    weight: b.weight,
                    start,
                    first,
                    count,
                });
                // 名前付けに使う、辺の折れ線(同じ面の組の辺のうち、点に一番近いもの)
                let line = all
                    .iter()
                    .filter(|e| e.faces == [f0, f1] || e.faces == [f1, f0])
                    .min_by(|x, y| {
                        polyline_distance(&x.points, b.point)
                            .0
                            .total_cmp(&polyline_distance(&y.points, b.point).0)
                    })
                    .map(|e| e.points.clone())
                    .unwrap_or_else(|| vec![b.point]);
                blended.push((&b.faces, line, size));
            }
            (
                src.brep.copy().map_err(failed("形状の複製"))?,
                jb,
                blended,
                radii,
            )
        };
        // 途中で変わる半径は、SMLib が閉じた 1 つの立体のまま反対側の小片だけを返すことがある
        // (60×40×8 の板の辺を半径 1 mm・途中 0.5 mm で丸めると、体積 27 mm³ の棒になった)。
        // 体積の変わり方で確かめる
        let variable = blends
            .iter()
            .any(|b| matches!(b.law, k::BlendLaw::Variable { .. }));
        let before = if variable {
            let v = match s.volumes.get(&shape.0) {
                Some(&v) => v,
                None => s
                    .get(shape)?
                    .brep
                    .volume(VOLUME_ACCURACY)
                    .map_err(failed("体積の計算"))?,
            };
            Some(v)
        } else {
            None
        };
        brep.blend_edges(&jb, &radii)
            .map_err(failed("フィレット"))?;
        let (manifold, solids, _) = brep.check().map_err(failed("立体の検査"))?;
        if !manifold || solids != 1 {
            return Err(KernelError::Failed(
                "フィレット: 丸めた後の形が閉じた 1 つの立体になりません".into(),
            ));
        }
        if let Some(before) = before {
            // 丸めで変わる体積は、辺ごとに 半径² × 辺の長さ より小さい(凸の辺で削るのは約 0.21 倍)。
            // 面取りは、両面の法線の間の角 φ が大きいほど接する円が小さく、断面積は 半径² の
            // sin φ・tan²(φ/2) / 2 倍になる(φ = 165° で約 7.5 倍)
            let room: f64 = blended
                .iter()
                .zip(blends)
                .map(|((_, line, size), b)| {
                    let len: f64 = line
                        .windows(2)
                        .map(|w| {
                            let d = k::sub(w[1], w[0]);
                            k::dot(d, d).sqrt()
                        })
                        .sum();
                    let most = if b.flat { 8.0 } else { 1.0 };
                    most * size * size * len.max(*size)
                })
                .sum();
            let after = brep.volume(VOLUME_ACCURACY).map_err(failed("体積の計算"))?;
            if (after - before).abs() > room + 1e-6 * before.abs().max(1.0) {
                return Err(KernelError::Failed(format!(
                    "フィレット: 途中で変わる半径の丸めが形を壊しました(体積が {before:.1} から {after:.1} mm³ に)。半径か途中の半径を変えてください"
                )));
            }
        }
        let faces = brep
            .faces(ffi::FACE_INNER_POINT)
            .map_err(failed("面の列挙"))?;
        let names = blend_names(&s, &faces, &blended, tag);
        s.put(brep, names)
    }

    fn mass(&self, shape: ShapeHandle) -> Result<MassProps, KernelError> {
        self.require_solid(shape, "体積")?;
        if let Some((k, inner)) = self.imported(shape) {
            return k.mass(inner);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        if let Some(&m) = s.masses.get(&shape.0) {
            return Ok(m);
        }
        let m = s
            .get(shape)?
            .brep
            .mass(VOLUME_ACCURACY)
            .map_err(failed("体積の計算"))?;
        s.volumes.insert(shape.0, m.volume);
        let props = MassProps {
            volume: m.volume,
            area: m.area,
            min: m.min,
            max: m.max,
            centroid: (m.has_centroid != 0).then_some(m.centroid),
            inertia: (m.has_centroid != 0).then(|| {
                let about = k::inertia_from_integrals(m.moments, m.products);
                k::inertia_at_centroid(about, m.volume, m.centroid, m.inertia_origin)
            }),
        };
        s.masses.insert(shape.0, props);
        Ok(props)
    }

    fn volume(&self, shape: ShapeHandle) -> Result<f64, KernelError> {
        self.require_solid(shape, "体積")?;
        if let Some((k, inner)) = self.imported(shape) {
            return k.volume(inner);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        if let Some(&v) = s.volumes.get(&shape.0) {
            return Ok(v);
        }
        let v = s
            .get(shape)?
            .brep
            .volume(VOLUME_ACCURACY)
            .map_err(failed("体積の計算"))?;
        s.volumes.insert(shape.0, v);
        Ok(v)
    }

    fn bounds(&self, shape: ShapeHandle) -> Result<(P3, P3), KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.bounds(inner);
        }
        let _g = ffi::lock()?;
        let s = self.lock();
        s.get(shape)?.brep.bounds().map_err(failed("外形の箱"))
    }

    fn mesh(&self, shape: ShapeHandle, tolerance: f64) -> Result<Mesh, KernelError> {
        if let Some((k, inner)) = self.imported(shape) {
            return k.mesh(inner, tolerance);
        }
        let _g = ffi::lock()?;
        let mut s = self.lock();
        let key = (shape.0, tolerance.to_bits());
        if let Some(m) = s.meshes.get(&key) {
            return Ok(m.clone());
        }
        let sh = s.get(shape)?;
        let m = sh
            .brep
            .mesh(tolerance, MESH_ANGLE_DEG)
            .map_err(failed("テッセレーション"))?;
        let three = |v: &[f32]| -> Vec<[f32; 3]> { v.as_chunks::<3>().0.to_vec() };
        let mut edges = Vec::with_capacity(m.edge_counts.len());
        let pts = three(&m.edge_points);
        let mut i = 0usize;
        for &c in &m.edge_counts {
            let c = c as usize;
            if c >= 2 && i + c <= pts.len() {
                edges.push(pts[i..i + c].to_vec());
            }
            i += c;
        }
        let nfaces = sh.names.len() as u32;
        if m.failed_faces > 0 {
            log::warn!(
                "形 {} の {} 面を網にできず、表示から抜きました(ほかの面は表示します)",
                shape.0,
                m.failed_faces
            );
        }
        let mesh = Mesh {
            positions: three(&m.positions),
            normals: three(&m.normals),
            triangles: m.triangles.as_chunks::<3>().0.to_vec(),
            triangle_faces: m
                .tri_face
                .iter()
                .map(|&f| if f < nfaces { f } else { 0 })
                .collect(),
            face_names: sh.names.clone(),
            edges,
        };
        s.meshes.insert(key, mesh.clone());
        Ok(mesh)
    }

    fn export_step(&self, shapes: &[ShapeHandle]) -> Result<String, KernelError> {
        let names: Vec<String> = (1..=shapes.len()).map(|i| format!("body{i}")).collect();
        self.export_step_named(shapes, &names, "kieMonoBench")
    }

    fn export_step_named(
        &self,
        shapes: &[ShapeHandle],
        names: &[String],
        product: &str,
    ) -> Result<String, KernelError> {
        let imported: Vec<_> = shapes.iter().map(|h| self.imported(*h)).collect();
        if imported.iter().all(Option::is_some) && !shapes.is_empty() {
            let (k, _) = imported[0].expect("すべて読み込んだ形");
            let inner: Vec<ShapeHandle> = imported.iter().map(|x| x.expect("同上").1).collect();
            return k.export_step_named(&inner, names, product);
        }
        if imported.iter().any(Option::is_some) {
            return Err(KernelError::Failed(
                "網のボディは STEP に書き出せません(三角形の網で、面と辺の形を持たないため)".into(),
            ));
        }
        let _g = ffi::lock()?;
        let s = self.lock();
        let breps = shapes
            .iter()
            .map(|h| s.get(*h).map(|x| &x.brep))
            .collect::<Result<Vec<_>, _>>()?;
        let fallback: Vec<String>;
        let names = if names.len() == breps.len() {
            names
        } else {
            fallback = (1..=breps.len()).map(|i| format!("body{i}")).collect();
            &fallback
        };
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        ffi::export_step(&breps, &names, product).map_err(failed("STEP の書き出し"))
    }

    fn import_iges(&self, text: &str) -> Result<(ShapeHandle, Vec<String>), KernelError> {
        iges_in::import(self, text).map_err(failed("IGES の読み込み"))
    }

    fn import_step(&self, step: &str) -> Result<ShapeHandle, KernelError> {
        // 参照が輪になった STEP は、自前の読み手も網の読み手もたどり続けて落ちるので、先に断る
        if let Some(why) = kmb_format::step::reference_loop(step) {
            return Err(KernelError::Failed(why));
        }
        let why = match self.import_step_solid(step) {
            Ok(h) => return Ok(h),
            Err(e) => e,
        };
        let Some(k) = self.step_import.as_deref() else {
            return Err(KernelError::Failed(format!(
                "STEP を立体に組めません: {why}"
            )));
        };
        log::info!("STEP を SMLib の立体に組めないので網で読みます: {why}");
        // 網でも読めない時は、両方の理由を返す(網の読み手の理由だけでは、立体に組めなかった
        // 本当の理由が見えない)
        let h = k.import_step(step).map_err(|e| {
            KernelError::Failed(format!(
                "STEP を立体に組めません: {why}。網でも読めません: {e}"
            ))
        })?;
        Ok(self.adopt_imported(h))
    }

    fn fresh(&self) -> Option<Box<dyn Kernel>> {
        let mut k = SmlibKernel::new();
        k.step_import = self.step_import.as_ref().and_then(|s| s.fresh());
        Some(Box::new(k))
    }

    fn closest_point(
        &self,
        shape: ShapeHandle,
        part: &k::ShapePart,
        p: P3,
    ) -> Result<k::ClosestPoint, KernelError> {
        self.closest_on(shape, part, p)
    }

    fn edge_length(&self, shape: ShapeHandle, at: P3) -> Result<f64, KernelError> {
        self.edge_length_at(shape, at)
    }

    fn classify_point(
        &self,
        shape: ShapeHandle,
        p: P3,
        tolerance: f64,
    ) -> Result<k::PointSide, KernelError> {
        self.classify_at(shape, p, tolerance)
    }

    fn edge_jets(
        &self,
        shape: ShapeHandle,
        faces: &[String; 2],
        count: usize,
    ) -> Result<Vec<k::CurveJet>, KernelError> {
        self.edge_jets_of(shape, faces, count)
    }

    fn face_jets(
        &self,
        shape: ShapeHandle,
        face: &str,
        points: &[P3],
    ) -> Result<Vec<k::SurfaceJet>, KernelError> {
        self.face_jets_of(shape, face, points)
    }

    fn retain(&self, live: &HashSet<ShapeHandle>) {
        let live = &self
            .instances
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(live);
        {
            let mut imported = self.imported.lock().unwrap_or_else(|e| e.into_inner());
            imported.retain(|id, _| live.contains(&ShapeHandle(*id)));
            if let Some(k) = &self.step_import {
                k.retain(&imported.values().copied().collect());
            }
        }
        // 待たない糸でほかの計算が錠を持っていれば、捨てるのは次の時に回す
        let Ok(_g) = ffi::lock() else {
            return;
        };
        let mut s = self.lock();
        s.shapes.retain(|id, _| live.contains(&ShapeHandle(*id)));
        s.meshes
            .retain(|(id, _), _| live.contains(&ShapeHandle(*id)));
        s.volumes.retain(|id, _| live.contains(&ShapeHandle(*id)));
        s.masses.retain(|id, _| live.contains(&ShapeHandle(*id)));
        s.edges
            .near
            .retain(|(id, _), _| live.contains(&ShapeHandle(*id)));
    }
}

#[cfg(test)]
mod after_failure_tests;
#[cfg(test)]
mod revolve_tests;
#[cfg(test)]
mod extrude_fallback_tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> ProfileLoop {
        let p = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        ProfileLoop {
            edges: (0..4)
                .map(|i| ProfileEdge {
                    curve: None,
                    name: format!("e{}", i + 1),
                    segment: Segment::Line {
                        a: p[i],
                        b: p[(i + 1) % 4],
                    },
                    reversed: false,
                })
                .collect(),
        }
    }

    /// 確かめること: まとめた押し出しが閉じた立体にならない環境で使う「領域ごとに押し出して足す」が、
    /// 辺で接する 2 つの長方形から閉じた 1 つの立体を作り、体積が面積 × 高さになること。
    #[test]
    fn regions_touching_on_an_edge_extrude_one_by_one_into_one_solid() {
        let profile = Profile {
            plane: k::Plane::XY,
            regions: vec![
                k::Region {
                    outer: rect(0.0, 0.0, 10.0, 10.0),
                    holes: vec![],
                },
                k::Region {
                    outer: rect(10.0, 2.0, 20.0, 8.0),
                    holes: vec![],
                },
            ],
        };
        let _g = ffi::lock().unwrap();
        let b = extrude_regions_one_by_one(&profile, 0.0, 5.0, false).unwrap();
        let (manifold, solids, voids) = b.check().unwrap();
        assert!(
            manifold && solids == 1 && voids == 0,
            "{manifold} {solids} {voids}"
        );
        let v = b.mass(VOLUME_ACCURACY).unwrap().volume;
        assert!((v - 800.0).abs() < 1e-6 * 800.0, "{v}");
    }

    /// 確かめること: 板の 4 つの丸い穴が輪になって触れ合っても、どの穴も埋まらない。穴に挟まれた所は
    /// 残り、体積は板から円 4 つを引いた値になる。
    #[test]
    fn four_holes_touching_in_a_ring_are_all_cut() {
        let hole = |i: usize, c: [f64; 2]| ProfileLoop {
            edges: vec![ProfileEdge {
                curve: None,
                name: format!("e{}", 11 + i),
                segment: Segment::Circle {
                    center: c,
                    radius: 5.0,
                },
                reversed: true,
            }],
        };
        let at = [[-5.0, -5.0], [5.0, -5.0], [5.0, 5.0], [-5.0, 5.0]];
        let region = k::Region {
            outer: rect(-20.0, -20.0, 20.0, 20.0),
            holes: at
                .into_iter()
                .enumerate()
                .map(|(i, c)| hole(i, c))
                .collect(),
        };
        assert!(holes_touch(&region));
        let profile = Profile {
            plane: k::Plane::XY,
            regions: vec![region],
        };
        let kernel = SmlibKernel::new();
        let h = kernel.extrude(&profile, 0.0, 5.0, "a").unwrap();
        let v = kernel.volume(h).unwrap();
        let want = (1600.0 - 100.0 * std::f64::consts::PI) * 5.0;
        assert!((v - want).abs() < 1e-6 * want, "{v} ≠ {want}");
    }
}

#[cfg(test)]
mod shell_wall_tests {
    use super::*;
    use kmb_contract::kernel::rect_loop;

    fn block(k: &SmlibKernel, x: f64, y: f64, z: f64, size: [f64; 3], tag: &str) -> ShapeHandle {
        let profile = Profile {
            plane: k::Plane::XY.offset(z),
            regions: vec![k::Region {
                outer: rect_loop(x, y, size[0], size[1], 1),
                holes: vec![],
            }],
        };
        k.extrude(&profile, 0.0, size[2], tag).unwrap()
    }

    /// 側面に幅 3 の台が付いた箱を、厚さ 2 のシェルにする時の内側の面の点。SMLib がまれに返す、台の
    /// 内側が裏返った形(500 回に 1 回ほど。体積は 4 mm³ 違うだけで、閉じた立体でもある)を断り、
    /// 箱の内側だけの形は通す。
    #[test]
    fn a_shell_with_a_flipped_boss_inside_is_refused() {
        let k = SmlibKernel::new();
        let body = block(&k, 0.0, 0.0, 0.0, [20.0, 20.0, 10.0], "b");
        let boss = block(&k, 20.0, 8.5, 3.0, [4.0, 3.0, 5.0], "c");
        let shape = k.boolean(BooleanOp::Union, body, boss).unwrap();
        let open = ["b:start".to_string()];
        let _g = ffi::lock().unwrap();
        let s = k.lock();
        let src = s.get(shape).unwrap();
        // 箱の内側の 5 面。x = 18 の面の点は台の根元の前に置く
        let room = [
            [10.0, 2.0, 4.0],
            [18.0, 10.0, 5.5],
            [10.0, 18.0, 4.0],
            [2.0, 10.0, 4.0],
            [10.0, 10.0, 8.0],
        ];
        check_wall(src, &open, &room, 2.0).unwrap();
        // 台の側面 y = 8.5 と 11.5 を 2 ずつ動かすと、入れ替わって互いの側から 1 しか離れない
        for flipped in [[20.0, 10.5, 5.5], [20.0, 9.5, 5.5]] {
            let points = [&room[..], &[flipped]].concat();
            assert!(check_wall(src, &open, &points, 2.0).is_err());
        }
        // 開ける面からの距離は見ない。開けなければ、下の面にも壁がいる
        let rim = [[2.0, 10.0, 0.5]];
        check_wall(src, &open, &rim, 2.0).unwrap();
        assert!(check_wall(src, &[], &rim, 2.0).is_err());
    }
}
