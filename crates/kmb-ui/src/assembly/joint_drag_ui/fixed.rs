//! 固定のジョイントでつないだ部品を引いた時の帯: 動かない理由(どのジョイントが止めているか)と
//! 直し方を出し、ボタンでそのジョイントを直す窓を開いて種類の欄に移る。引いても部品は動かさず、
//! 範囲でも選ばない(押した物が動かない理由を知らせる操作なので、選びを変えない)。

use crate::Workspace;
use egui::Rect;
use kmb_core::{Drag, FeatureId};

/// 帯に出している説明。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FixedNote {
    /// 止めているジョイント
    pub(crate) feature: FeatureId,
    /// 直す窓で移る欄
    pub(crate) field: String,
    /// 理由と直し方の文
    pub(crate) text: String,
    /// 押したまま(離すまで範囲で選ばない)
    pub(crate) pressing: bool,
}

impl Workspace {
    /// 動かない物を引き始めた: 帯を出す(押している間は範囲で選ばない)。
    pub(crate) fn show_fixed_note(&mut self, drag: Drag) {
        log::info!("{}", drag.label);
        self.cur.fixed_note = Some(FixedNote {
            feature: drag.feature,
            field: drag.field,
            text: drag.label,
            pressing: true,
        });
    }

    /// 帯のボタン: 止めているジョイントを直す窓を開き、種類の欄に移る。
    pub fn open_fixed_joint(&mut self) {
        let Some(n) = self.cur.fixed_note.take() else {
            return;
        };
        self.open_edit(n.feature);
        if self.cur.editing == Some(n.feature) {
            self.cur.focus_field = Some((n.feature, n.field, Default::default()));
        }
    }

    /// 今出している帯の文(試験と e2e が読む)。
    pub fn fixed_note_text(&self) -> Option<&str> {
        self.cur.fixed_note.as_ref().map(|n| n.text.as_str())
    }

    /// ビューの上の帯。止めているジョイントが無くなったら消す。
    pub(crate) fn fixed_note_ui(&mut self, ui: &egui::Ui, rect: Rect) {
        let Some(n) = self.cur.fixed_note.clone() else {
            return;
        };
        if self.cur.work.doc().data().feature(n.feature).is_none() {
            self.cur.fixed_note = None;
            return;
        }
        let l = self.win.look;
        let mut open = false;
        let mut close = false;
        // 位置を残す帯と選択表示の帯の下に出す(重ならない)
        let top = rect.top()
            + 8.0
            + if self.cur.isolated.is_empty() {
                0.0
            } else {
                36.0
            }
            + if self.cur.moved.is_some() { 36.0 } else { 0.0 };
        egui::Area::new(egui::Id::new("fixed_joint_banner"))
            .fixed_pos(egui::pos2(rect.center().x - 260.0, top))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(l.pal.panel)
                    .stroke(egui::Stroke::new(1.0, l.pal.warn))
                    .corner_radius(crate::theme::corner(6.0))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&n.text).color(l.pal.ink));
                            if ui
                                .button("ジョイントを直す")
                                .on_hover_text("このジョイントを編集パネルで開き、種類の欄に移る")
                                .clicked()
                            {
                                open = true;
                            }
                            if ui.button("閉じる").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if open {
            self.open_fixed_joint();
        } else if close || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cur.fixed_note = None;
        }
    }
}
