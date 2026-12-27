//! 閉じる前の確かめの札: AI が作業中の時と、計算や書き出しの途中の時に、閉じるかを聞く。
//!
//! 札は 3D のビュー(開始画面ではその頁)の上に出し、画面は止めない。聞く順は、計算や書き出しの
//! 途中 → AI の作業中 → 未保存([`Workspace::confirm_discard`])。走っている仕事は、未保存の
//! 確かめまで済んで閉じると決まるまで止めない(どこでやめても仕事は続く)。

use crate::Workspace;
use crate::doc_state::DocState;

/// 閉じようとしている物。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// タブ(通し番号)
    Tab(u64),
    Window,
}

/// 聞いている理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// 計算や書き出しの途中
    Task,
    /// AI が作業中
    Ai,
}

/// 札で聞いている間だけ持つ、閉じようとしている物と理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CloseAsk {
    target: Target,
    reason: Reason,
}

impl DocState {
    /// 閉じると失う仕事が走っているか(終わった仕事と、中止を頼んだ仕事は数えない)。
    fn has_unfinished_task(&self) -> bool {
        self.task.as_ref().is_some_and(|t| !t.ended())
            && !self.task_ctl.as_ref().is_some_and(|c| c.cancelled())
    }
}

impl Workspace {
    /// タブ `i` の文書の状態(今のタブは作業場の `cur`、ほかはしまってある物)。
    fn tab_state(&self, i: usize) -> &DocState {
        self.win.doc_tabs[i].parked.as_deref().unwrap_or(&self.cur)
    }

    /// 閉じると計算や書き出しの途中の仕事を失うタブの名前(並べた順)。
    fn unfinished_tabs(&self, target: Target) -> Vec<String> {
        self.tab_titles()
            .into_iter()
            .enumerate()
            .filter(|(i, _)| match target {
                Target::Tab(uid) => self.win.doc_tabs[*i].uid == uid,
                Target::Window => true,
            })
            .filter(|(i, _)| self.tab_state(*i).has_unfinished_task())
            .map(|(_, (name, _))| name)
            .collect()
    }

    /// 閉じるかを札で聞いているか。
    pub fn asking_to_close(&self) -> bool {
        self.win.close_ask.is_some()
    }

    /// タブ `i` を閉じる前に札で聞くことがあれば、札を出して真を返す。`task_ok` なら、計算や
    /// 書き出しの途中でも閉じてよいと答えてある。AI の頼みは前のタブの文書に当たるので、どのタブを
    /// 閉じても前のタブが替わり、途中の作業が別の文書へ流れるため、閉じるタブによらず聞く。
    pub(crate) fn ask_before_closing_tab(&mut self, i: usize, task_ok: bool) -> bool {
        let target = Target::Tab(self.win.doc_tabs[i].uid);
        let reason = if !task_ok && self.tab_state(i).has_unfinished_task() {
            Reason::Task
        } else if self.ai_working() {
            Reason::Ai
        } else {
            return false;
        };
        log::info!("タブを閉じる前に聞く: {} 番目、{reason:?}", i + 1);
        self.win.close_ask = Some(CloseAsk { target, reason });
        true
    }

    /// 札への答え。`close` なら途中の仕事をやめて閉じる(未保存の確かめはいつもどおり。そこで
    /// やめたら仕事は続く)。`close` でなければ何もしない。タブを閉じたら真。窓は、次のコマで
    /// アプリがもう一度 [`Self::confirm_close`] を呼んで閉じる。
    pub fn answer_close(&mut self, close: bool) -> bool {
        let Some(ask) = self.win.close_ask.take() else {
            return false;
        };
        if !close {
            self.win.message = Some(self.win.t(match ask.target {
                Target::Tab(_) => "frame-ai-close-kept",
                Target::Window => "frame-close-window-kept",
            }));
            return false;
        }
        let uid = match ask.target {
            Target::Tab(uid) => uid,
            Target::Window => {
                self.win.close_tasks_ok = true;
                if let Some(c) = &self.win.repaint {
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                return false;
            }
        };
        let Some(i) = self.win.doc_tabs.iter().position(|t| t.uid == uid) else {
            return false;
        };
        if ask.reason == Reason::Ai {
            self.stop_ai_work(&self.win.t("frame-ai-close-stopped"));
        }
        self.close_tab_after_asking(i, true)
    }

    /// 窓を閉じてよいか。計算や書き出しの途中のタブがあれば札で聞いて偽を返す(答えは
    /// [`Self::answer_close`])。次に、未保存のタブを順に開いて 1 つずつ聞く。閉じると決まったら、
    /// 走っている仕事に中止を頼む。
    pub fn confirm_close(&mut self) -> bool {
        let task_ok = std::mem::take(&mut self.win.close_tasks_ok);
        if !task_ok && !self.unfinished_tabs(Target::Window).is_empty() {
            log::info!("計算や書き出しの途中なので、窓を閉じる前に聞く");
            self.win.close_ask = Some(CloseAsk {
                target: Target::Window,
                reason: Reason::Task,
            });
            return false;
        }
        for i in 0..self.win.doc_tabs.len() {
            if self.tab_state(i).modified {
                self.switch_tab(i);
                if !self.confirm_discard() {
                    return false;
                }
            }
        }
        for d in self
            .win
            .doc_tabs
            .iter_mut()
            .filter_map(|t| t.parked.as_mut())
        {
            d.stop();
        }
        self.cur.stop();
        true
    }

    /// 札の文。聞くことがもう無ければ(タブが無くなった・仕事が終わった)`None`。
    fn close_ask_text(&self, ask: CloseAsk) -> Option<String> {
        if ask.reason == Reason::Ai {
            let i = self
                .win
                .doc_tabs
                .iter()
                .position(|t| ask.target == Target::Tab(t.uid))?;
            let name = self.tab_titles().swap_remove(i).0;
            return Some(
                self.win
                    .t_with("frame-ai-close-ask", &[("name", name.into())]),
            );
        }
        let names = self.unfinished_tabs(ask.target);
        if names.is_empty() {
            return None;
        }
        let id = match ask.target {
            Target::Tab(_) => "frame-close-task-ask-tab",
            Target::Window => "frame-close-task-ask-window",
        };
        Some(
            self.win
                .t_with(id, &[("names", self.quoted_names(&names).into())]),
        )
    }

    /// 文書の名前を、今の言語のかぎで囲んで並べる。
    fn quoted_names(&self, names: &[String]) -> String {
        names
            .iter()
            .map(|n| {
                self.win
                    .t_with("frame-close-task-name", &[("name", n.as_str().into())])
            })
            .collect::<Vec<_>>()
            .join(&self.win.t("frame-close-task-join"))
    }

    /// 聞いている間に仕事が終わった: 札を消し、閉じずに残す。今のタブの仕事の結果は知らせに
    /// 出ているので、後ろのタブの仕事だけを知らせる。
    fn drop_close_ask(&mut self) {
        self.win.close_ask = None;
        let ended: Vec<String> = self
            .tab_titles()
            .into_iter()
            .zip(&self.win.doc_tabs)
            .filter(|(_, t)| {
                t.parked
                    .as_ref()
                    .is_some_and(|d| d.task.as_ref().is_some_and(|t| t.ended()))
            })
            .map(|((name, _), _)| name)
            .collect();
        if !ended.is_empty() {
            self.win.message = Some(self.win.t_with(
                "frame-close-task-ended",
                &[("names", self.quoted_names(&ended).into())],
            ));
        }
    }

    /// 閉じるかを聞く札を `rect` の上の中ほどに出す。
    pub(crate) fn close_banner(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        let Some(ask) = self.win.close_ask else {
            return;
        };
        let Some(text) = self.close_ask_text(ask) else {
            self.drop_close_ask();
            return;
        };
        let l = self.win.look;
        // 計算や書き出しの途中の札の答えは、窓の帯の「閉じる」とも仕事の「中止」とも紛れない名前にする
        let (yes, no) = match ask.reason {
            Reason::Task => ("frame-close-task-yes", "frame-close-task-no"),
            Reason::Ai => ("frame-ai-close-yes", "frame-ai-close-no"),
        };
        let (yes, no) = (self.win.t(yes), self.win.t(no));
        let (mut close, mut keep) = (false, false);
        // ほかで書き換えられた札と重ねない
        let below = if self.cur.elsewhere && !self.home.start {
            44.0
        } else {
            8.0
        };
        egui::Area::new(egui::Id::new("close_banner"))
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(egui::pos2(rect.center().x, rect.top() + below))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(crate::theme::mix(l.pal.panel, l.pal.warn, 0.12))
                    .stroke(egui::Stroke::new(1.0, l.pal.warn))
                    .corner_radius(crate::theme::corner(6.0))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        // 名前が多い・長い時は、ビューの幅で折り返す
                        ui.set_max_width((rect.width() - 40.0).max(200.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(text).color(l.pal.ink));
                            close = ui.button(yes).clicked();
                            keep = ui.button(no).clicked();
                        });
                    });
            });
        if close {
            self.answer_close(true);
        } else if keep {
            self.answer_close(false);
        }
    }
}
