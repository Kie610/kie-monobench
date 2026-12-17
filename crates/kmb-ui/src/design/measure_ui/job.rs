//! 文書を変えず、Headless の派生データの仕事でボディを測る。

use super::*;
use kmb_core::{
    DocumentData, FeatureId, JobControl, JobProgress, KernelError, Problem, ProblemKind,
    ShapeHandle,
};
use std::sync::{
    Arc,
    mpsc::{Receiver, channel},
};

/// 1 つ選んだ物について、カーネルに聞く形そのものの値。
#[derive(Clone, PartialEq)]
pub(super) struct BodyKey {
    generation: u64,
    feature: FeatureId,
    shape: ShapeHandle,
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
}

impl BodyKey {
    /// カーネルに聞く。カーネルの呼び出しの区切りで中止を調べる。
    pub(super) fn read(
        &self,
        kernel: &dyn kmb_core::Kernel,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<measure::Facts>, KernelError> {
        match &self.ask {
            Ask::Face { face, material } => Ok(measure::BodyFacts::of_cancellable(
                kernel,
                self.shape,
                material.clone(),
                cancelled,
            )?
            .map(|b| measure::Facts::Body(Box::new(b.with_face_area(kernel, self.shape, face))))),
            Ask::Edge { at } => Ok(measure::Facts::edge(kernel, self.shape, *at)),
        }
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
    /// 選んだ物(面 1 つか曲線の辺 1 つ)について、カーネルに聞く値。網が変わった後は聞かない。
    pub(super) fn measure_key(&self) -> Option<BodyKey> {
        let m = self.cur.measure.as_ref()?;
        let generation = self.cur.scene.generation();
        if m.generation != generation {
            return None;
        }
        let (feature, ask) = match m.picks.as_slice() {
            [Target::Face(p)] => (
                p.feature,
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
                    *feature,
                    Ask::Edge {
                        at: measure::edge_point(&self.cur.scene, *feature, *edge)?,
                    },
                )
            }
            _ => return None,
        };
        let shape = self.cur.scene.key().iter().find(|(f, _)| *f == feature)?.1;
        Some(BodyKey {
            generation,
            feature,
            shape,
            ask,
        })
    }

    pub(super) fn measure_body_request(&mut self, key: Option<BodyKey>) -> Option<measure::Facts> {
        if let Some(task) = &self.cur.measure_job
            && Some(&task.key) != key.as_ref()
        {
            task.control.cancel();
        }
        let m = self.cur.measure.as_mut()?;
        if m.body_key != key {
            m.body_key = key;
            m.body = None;
            m.body_done = false;
        }
        m.body.clone()
    }

    /// 測定中は操作の可否の判定でカーネルを待たず、モジュールの操作を一時的に無効にする。
    pub(crate) fn measure_frozen_actions(&self) -> Option<Vec<kmb_core::Action>> {
        let task = self
            .cur
            .measure_job
            .as_ref()
            .filter(|_| self.cur.work.is_recomputing())?;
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
            m.body_key = None;
            m.body = None;
            m.body_done = false;
        }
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
    pub(super) fn cancel_measure_read(&mut self) {
        if let Some(task) = &self.cur.measure_job {
            task.control.cancel();
        }
    }
    pub(super) fn measure_is_waiting(&self) -> bool {
        self.cur
            .measure
            .as_ref()
            .is_some_and(|m| m.body_key.is_some() && !m.body_done)
    }

    /// 派生データを受け取り、次の読み取りがあれば、文書の計算の空いた所で始める。
    pub(crate) fn measure_tick(&mut self, ctx: &egui::Context) {
        if self.win.background
            && self
                .cur
                .measure
                .as_ref()
                .is_some_and(|m| m.body_key.is_none())
            && self.measure_key().is_some()
        {
            self.measure_refresh();
        }
        if self.cur.measure.is_none() {
            self.cancel_measure_read();
        }
        if !self.cur.work.is_recomputing()
            && let Some(task) = self.cur.measure_job.take()
        {
            let current = self.cur.measure.as_ref().and_then(|m| m.body_key.as_ref());
            if !task.control.cancelled()
                && current == Some(&task.key)
                && task.source == *self.cur.work.doc().data()
            {
                let result = task.receiver.try_recv().unwrap_or(Err(ReadError::Panicked));
                let m = self.cur.measure.as_mut().expect("同じ要求がある");
                m.body_done = true;
                match result {
                    Ok(body) => m.body = body,
                    Err(e) => {
                        let message = match e {
                            ReadError::Kernel(e) => e.to_string(),
                            ReadError::Panicked => {
                                crate::window_state::Words::of(ctx).t("view-measure-job-failed")
                            }
                        };
                        self.win.fail(Problem::new(ProblemKind::Compute, message));
                    }
                }
                self.measure_refresh();
            }
        }
        if !self.win.background || self.cur.work.is_recomputing() || self.cur.measure_job.is_some()
        {
            if self.measure_is_waiting() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            return;
        }
        let Some(key) = self
            .cur
            .measure
            .as_ref()
            .filter(|m| !m.body_done)
            .and_then(|m| m.body_key.clone())
        else {
            return;
        };
        if key.generation != self.cur.scene.generation()
            || !self.cur.scene.key().contains(&(key.feature, key.shape))
        {
            return;
        }
        let control = Arc::new(JobControl::new());
        control.progress(JobProgress::default());
        let (tx, receiver) = channel();
        let c = control.clone();
        let requested = key.clone();
        let read = Box::new(
            move |kernel: &dyn kmb_core::Kernel, bodies: &[(FeatureId, ShapeHandle)]| {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !bodies.contains(&(requested.feature, requested.shape)) {
                        return Ok(None);
                    }
                    requested
                        .read(kernel, || c.cancelled())
                        .map_err(ReadError::Kernel)
                }))
                .unwrap_or(Err(ReadError::Panicked));
                let _ = tx.send(result);
            },
        );
        let after = self.scene_after(Some(read));
        let actions = self.win.extensions.actions(&self.context());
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
