//! 文書を変えず、Headless の派生データの仕事でボディを測る。

use super::*;
use kmb_core::{
    DocumentData, FeatureId, JobControl, JobProgress, KernelError, Mesh, Problem, ProblemKind,
    ShapeHandle,
};
use kmb_measure::Meshes;
use std::sync::{
    Arc,
    mpsc::{Receiver, channel},
};

/// 選んだ物について、カーネルに聞く形そのものの値。
#[derive(Clone, PartialEq)]
pub(super) struct BodyKey {
    generation: u64,
    /// 聞くボディ(2 つ選んだ時は両方。同じボディなら 1 つ)
    bodies: Vec<(FeatureId, ShapeHandle)>,
    ask: Ask,
}

#[derive(Clone, PartialEq)]
enum Ask {
    /// 面を 1 つ: そのボディの値と、面の面積
    Face {
        face: String,
        material: Option<(String, f64)>,
    },
    /// 曲線の辺を 1 つ: 点 `at`(網の稜線の真ん中)を通る辺の長さ
    Edge { at: [f64; 3] },
    /// 2 つ: 網で見つけた最短を形そのもので詰める
    Pair { picks: [Target; 2] },
}

/// 形そのものの値を 1 件聞く時の、聞く事と受け取った値。計測の窓と下の帯が 1 つずつ持つ。
#[derive(Default)]
pub(super) struct Reading {
    pub key: Option<BodyKey>,
    pub facts: Option<measure::Facts>,
    /// 聞き終えたか(答えが無かった時も)
    pub done: bool,
}

impl Reading {
    /// 聞く事を `key` にする。前と違えば、受け取った値を捨てる。
    fn ask(&mut self, key: Option<BodyKey>) {
        if self.key != key {
            *self = Self {
                key,
                ..Default::default()
            };
        }
    }

    pub fn waiting(&self) -> bool {
        self.key.is_some() && !self.done
    }
}

/// 2 つ選んだ時に仕事へ持ち込む、選んだ物の網の形と選んだボディの稜線の写し。仕事を始める時に写し、
/// 画面の場面を仕事へ持ち込まない(網の世代は鍵が決める)。
pub(super) struct Copied {
    geos: [measure::Geo; 2],
    /// 稜線だけの網(辺を指す点を取り出すのに使う。三角は写さない)
    edges: Vec<(FeatureId, Mesh)>,
}

impl BodyKey {
    /// 2 つ選んだ時の鍵か(裏の計算を使わない時、窓は [`measure::measure_exact`] に任せる)。
    pub(super) fn is_pair(&self) -> bool {
        matches!(self.ask, Ask::Pair { .. })
    }

    /// 仕事へ持ち込む写し(2 つ選んだ時だけ)。網から選んだ物が見つからなければ `None`。
    fn copy(&self, scene: &(impl Meshes + ?Sized)) -> Option<Copied> {
        let Ask::Pair { picks } = &self.ask else {
            return None;
        };
        let geos = [
            measure::resolve(scene, &picks[0])?,
            measure::resolve(scene, &picks[1])?,
        ];
        let edges = self
            .bodies
            .iter()
            .map(|(f, _)| {
                let edges = scene.mesh(*f)?.edges.clone();
                Some((
                    *f,
                    Mesh {
                        edges,
                        ..Default::default()
                    },
                ))
            })
            .collect::<Option<_>>()?;
        Some(Copied { geos, edges })
    }

    /// カーネルに聞く。カーネルの呼び出しの区切りで中止を調べる。2 つ選んだ時は `copied` の網で
    /// 最短を見つけ、形そのもので詰める(詰められなければ `None`。窓は網の値と注のまま)。
    fn read(
        &self,
        kernel: &dyn kmb_core::Kernel,
        copied: Option<&Copied>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<measure::Facts>, KernelError> {
        let shape = self.bodies[0].1;
        match &self.ask {
            Ask::Face { face, material } => Ok(measure::BodyFacts::of_cancellable(
                kernel,
                shape,
                material.clone(),
                cancelled,
            )?
            .map(|b| measure::Facts::Body(Box::new(b.with_face_area(kernel, shape, face))))),
            Ask::Edge { at } => Ok(measure::Facts::edge(kernel, shape, *at)),
            Ask::Pair { picks } => {
                let Some(Copied { geos, edges }) = copied else {
                    return Ok(None);
                };
                let exact = measure::Exact {
                    kernel,
                    bodies: &self.bodies,
                };
                Ok(measure::closest(&geos[0], &geos[1])
                    .and_then(|start| {
                        measure::refine(
                            &exact,
                            edges,
                            [&picks[0], &picks[1]],
                            [&geos[0], &geos[1]],
                            start,
                            &cancelled,
                        )
                    })
                    .map(|(d, p, q)| measure::Facts::Shortest(d, p, q)))
            }
        }
    }

    /// 裏の計算を使わない時に、その場で聞く。
    pub(super) fn read_now(
        &self,
        kernel: &dyn kmb_core::Kernel,
        scene: &(impl Meshes + ?Sized),
    ) -> Option<measure::Facts> {
        self.read(kernel, self.copy(scene).as_ref(), || false)
            .ok()
            .flatten()
    }
}
enum ReadError {
    Kernel(KernelError),
    Panicked,
}
/// 受け口は閉じた後も仕事の区切りまで残し、読み取りを文書の再計算と区別する。
pub(crate) struct BodyReadTask {
    key: BodyKey,
    source: DocumentData,
    control: Arc<JobControl>,
    receiver: Receiver<Result<Option<measure::Facts>, ReadError>>,
    read_only: bool,
    actions: Vec<kmb_core::Action>,
}
impl Drop for BodyReadTask {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

impl Workspace {
    /// 選んだ物(面 1 つか曲線の辺 1 つ、または 2 つ)について、カーネルに聞く値。網が変わった後は
    /// 聞かない。
    pub(super) fn measure_key(&self) -> Option<BodyKey> {
        let m = self.cur.measure.as_ref()?;
        if m.generation != self.cur.scene.generation() {
            return None;
        }
        let (features, ask) = match m.picks.as_slice() {
            [Target::Face(p)] => (
                vec![p.feature],
                Ask::Face {
                    face: p.face.clone(),
                    material: kmb_session::body_material(
                        self.cur.work.doc().data(),
                        &self.win.registry,
                        self.body_root(p.feature),
                    ),
                },
            ),
            // 直線と円の辺は網から形の値が出るので、曲線の辺だけ聞く
            [t @ Target::Edge { feature, edge }] => {
                let Some(measure::Kind::Curve { .. }) =
                    measure::resolve(&self.cur.scene, t).map(|g| g.kind)
                else {
                    return None;
                };
                (
                    vec![*feature],
                    Ask::Edge {
                        at: measure::edge_point(&self.cur.scene, *feature, *edge)?,
                    },
                )
            }
            [a, b] => return self.pair_key([a.clone(), b.clone()]),
            _ => return None,
        };
        self.body_key(features, ask)
    }

    /// 選んだ 2 つの最短を詰める時に聞く事。2 つとも動かない点(頂点・円の中心)なら網の値が形の値なので
    /// 聞かない。
    pub(super) fn pair_key(&self, picks: [Target; 2]) -> Option<BodyKey> {
        let [a, b] = &picks;
        if fixed(a) && fixed(b) {
            return None;
        }
        let mut features = vec![feature_of(a)];
        if feature_of(b) != features[0] {
            features.push(feature_of(b));
        }
        self.body_key(features, Ask::Pair { picks })
    }

    fn body_key(&self, features: Vec<FeatureId>, ask: Ask) -> Option<BodyKey> {
        let bodies = features
            .into_iter()
            .map(|feature| {
                self.cur
                    .scene
                    .key()
                    .iter()
                    .find(|(f, _)| *f == feature)
                    .copied()
            })
            .collect::<Option<Vec<_>>>()?;
        Some(BodyKey {
            generation: self.cur.scene.generation(),
            bodies,
            ask,
        })
    }

    pub(super) fn measure_body_request(&mut self, key: Option<BodyKey>) -> Option<measure::Facts> {
        let reading = &mut self.cur.measure.as_mut()?.reading;
        reading.ask(key);
        let facts = reading.facts.clone();
        self.drop_unwanted_read();
        facts
    }

    /// 走っている読み取りを、窓も帯も待っていなければやめさせる。
    pub(super) fn drop_unwanted_read(&self) {
        if let Some(task) = &self.cur.measure_job
            && !self.readings().any(|r| r.key.as_ref() == Some(&task.key))
        {
            task.control.cancel();
        }
    }

    /// 形そのものの値を待つ所(計測の窓、下の帯の順)。
    fn readings(&self) -> impl Iterator<Item = &Reading> {
        let window = self.cur.measure.as_ref().map(|m| &m.reading);
        window
            .into_iter()
            .chain(self.cur.picked_pair.as_ref().map(PickedPair::reading))
    }

    fn readings_mut(&mut self) -> impl Iterator<Item = &mut Reading> {
        let window = self.cur.measure.as_mut().map(|m| &mut m.reading);
        window
            .into_iter()
            .chain(self.cur.picked_pair.as_mut().map(PickedPair::reading_mut))
    }

    /// 体積などの測定中は操作の可否の判定でカーネルを待たず、モジュールの操作を一時的に無効にする。
    /// 2 つの最短は 1 回の問い合わせが短く、操作の判定を待たせないので無効にしない(2 つ選んで
    /// すぐ操作を始められる)。
    pub(crate) fn measure_frozen_actions(&self) -> Option<Vec<kmb_core::Action>> {
        let task = self
            .cur
            .measure_job
            .as_ref()
            .filter(|t| !t.key.is_pair() && self.cur.work.is_recomputing())?;
        let reason = self.win.t("view-measure-job-running");
        Some(
            task.actions
                .iter()
                .cloned()
                .map(|mut a| {
                    a.disabled = Some(reason.clone());
                    a
                })
                .collect(),
        )
    }

    /// 文書の変更で始める計算には、読み取り専用の扱いを持ち越さない。
    pub(crate) fn measure_document_changed(&mut self) {
        if let Some(m) = &mut self.cur.measure {
            m.reading = Reading::default();
        }
        self.cur.picked_pair = None;
        if let Some(task) = &mut self.cur.measure_job {
            task.read_only = false;
            task.control.cancel();
        }
    }
    pub(crate) fn only_measure_read_is_running(&self) -> bool {
        self.cur
            .measure_job
            .as_ref()
            .is_some_and(|task| task.read_only && task.source == *self.cur.work.doc().data())
    }
    pub(crate) fn measure_is_waiting(&self) -> bool {
        self.cur
            .measure
            .as_ref()
            .is_some_and(|m| m.reading.waiting())
    }

    /// 派生データを受け取り、次の読み取りがあれば、文書の計算の空いた所で始める。
    pub(crate) fn measure_tick(&mut self, ctx: &egui::Context) {
        if self.win.background
            && self
                .cur
                .measure
                .as_ref()
                .is_some_and(|m| m.reading.key.is_none())
            && self.measure_key().is_some()
        {
            self.measure_refresh();
        }
        self.drop_unwanted_read();
        if !self.cur.work.is_recomputing()
            && let Some(task) = self.cur.measure_job.take()
            && !task.control.cancelled()
            && task.source == *self.cur.work.doc().data()
        {
            let result = task.receiver.try_recv().unwrap_or(Err(ReadError::Panicked));
            let window = self
                .cur
                .measure
                .as_ref()
                .is_some_and(|m| m.reading.key.as_ref() == Some(&task.key));
            let facts = match result {
                Ok(facts) => facts,
                Err(e) => {
                    let message = match e {
                        ReadError::Kernel(e) => e.to_string(),
                        ReadError::Panicked => {
                            crate::window_state::Words::of(ctx).t("view-measure-job-failed")
                        }
                    };
                    // 帯だけが待っていたなら「約」のまま残す(選んだだけで誤りの知らせを出さない)
                    if window {
                        self.win.fail(Problem::new(ProblemKind::Compute, message));
                    } else {
                        log::warn!("下の帯の最小距離を詰められない: {message}");
                    }
                    None
                }
            };
            for r in self
                .readings_mut()
                .filter(|r| r.key.as_ref() == Some(&task.key))
            {
                r.done = true;
                r.facts = facts.clone();
            }
            if window {
                self.measure_refresh();
            }
        }
        let next = self
            .readings()
            .find(|r| r.waiting())
            .and_then(|r| r.key.clone());
        if !self.win.background || self.cur.work.is_recomputing() || self.cur.measure_job.is_some()
        {
            if next.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            return;
        }
        let Some(key) = next else {
            return;
        };
        if key.generation != self.cur.scene.generation()
            || !key.bodies.iter().all(|b| self.cur.scene.key().contains(b))
        {
            return;
        }
        let copied = key.copy(&self.cur.scene);
        let control = Arc::new(JobControl::new());
        control.progress(JobProgress::default());
        let (tx, receiver) = channel();
        let c = control.clone();
        let requested = key.clone();
        let read = Box::new(
            move |kernel: &dyn kmb_core::Kernel, bodies: &[(FeatureId, ShapeHandle)]| {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !requested.bodies.iter().all(|b| bodies.contains(b)) {
                        return Ok(None);
                    }
                    requested
                        .read(kernel, copied.as_ref(), || c.cancelled())
                        .map_err(ReadError::Kernel)
                }))
                .unwrap_or(Err(ReadError::Panicked));
                let _ = tx.send(result);
            },
        );
        let after = self.scene_after(Some(read));
        // 操作を無効にする読み取りの間だけ、始める前に調べた操作を出す(`measure_frozen_actions`)
        let actions = if key.is_pair() {
            Vec::new()
        } else {
            self.win.extensions.actions(&self.context())
        };
        let task = BodyReadTask {
            key,
            source: self.cur.work.doc().data().clone(),
            control,
            receiver,
            read_only: true,
            actions,
        };
        let wake = self
            .win
            .repaint
            .clone()
            .map(|ctx| Box::new(move || ctx.request_repaint()) as Box<dyn FnOnce() + Send>);
        self.cur.measure_job = Some(task);
        self.cur.work.start_recompute(after, wake);
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

fn fixed(t: &Target) -> bool {
    matches!(t, Target::Vertex { .. } | Target::Center { .. })
}

fn feature_of(t: &Target) -> FeatureId {
    match t {
        Target::Vertex { feature, .. }
        | Target::Center { feature, .. }
        | Target::Edge { feature, .. } => *feature,
        Target::Face(p) => p.feature,
    }
}
