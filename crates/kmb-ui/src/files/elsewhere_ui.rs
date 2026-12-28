//! 開いている文書のファイルが、ほかで(CLI・AI・別の画面)書き換えられた時の知らせ。
//!
//! - 保存の前([`Workspace::save_checked`])と、書いたファイルに置き換える直前と、窓へ戻った時・タブを替えた時に確かめる。確かめ方は
//!   CLI・MCP と同じ `kmb_session::Headless::changed_elsewhere`(中身が変わった時だけ)。
//! - 変わっていれば 3D のビューの上に「読み直す/このまま保存」の札を出す。黙って上書きしない。
//!   札は画面を止めない(ほかの操作はそのままでき、保存し直すとまた札が出る)。

use crate::Workspace;
use crate::theme;

impl Workspace {
    /// 今のタブの文書のファイルが、ほかで書き換えられたかを確かめ、札の出し入れを決める。
    pub(crate) fn check_elsewhere(&mut self) {
        // 裏で保存を書いている間は、自分の書き込みをほかの書き換えと見違えるので確かめない
        if self.cur.saving.is_some() {
            return;
        }
        let changed = self.cur.work.changed_elsewhere();
        if changed && !self.cur.elsewhere {
            log::info!(
                "ほかで書き換えられた: {}",
                self.cur
                    .work
                    .path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            );
        }
        self.cur.elsewhere = changed;
    }

    /// 保存を断って、読み直すか上書きするかの札を出す。
    pub(crate) fn ask_elsewhere(&mut self, path: &std::path::Path) {
        self.cur.elsewhere = true;
        self.win.fail(format!(
            "{} はほかで書き換えられています。保存すると、その変更が消えます。\
             読み直すか、このまま保存するかを選んでください",
            path.display()
        ));
    }

    /// 毎フレーム: 窓が前に戻った時に確かめる。
    pub(crate) fn elsewhere_tick(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.win.was_focused {
            self.check_elsewhere();
        }
        self.win.was_focused = focused;
    }

    /// ファイルを読み直す(この画面の保存していない変更は捨てる。開くのをやめれば前の文書に戻る)。
    pub(crate) fn reload_from_disk(&mut self) {
        self.cur.elsewhere = false;
        let Some(path) = self.cur.work.path().map(std::path::Path::to_path_buf) else {
            return;
        };
        log::info!("読み直す: {}", path.display());
        if let Some(opened) = self.prepare_path(&path) {
            self.load_prepared(&path, opened);
        }
    }

    /// ほかの変更を消して、この画面の文書で上書きする。
    pub(crate) fn save_over_elsewhere(&mut self) {
        self.save_checked("", true);
    }

    /// 3D のビューの上の真ん中に出す札(ほかで書き換えられた。読み直す/このまま保存)。
    pub(crate) fn elsewhere_banner(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        if !self.cur.elsewhere {
            return;
        }
        let l = self.win.look;
        // 選択表示の札と重ねない
        let below = if self.cur.isolated.is_empty() {
            8.0
        } else {
            40.0
        };
        let (mut reload, mut over, mut later) = (false, false, false);
        egui::Area::new(egui::Id::new("elsewhere_banner"))
            .fixed_pos(egui::pos2(rect.center().x - 210.0, rect.top() + below))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(theme::mix(l.pal.panel, l.pal.warn, 0.12))
                    .stroke(egui::Stroke::new(1.0, l.pal.warn))
                    .corner_radius(theme::corner(6.0))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("このファイルはほかで書き換えられました")
                                    .color(l.pal.ink),
                            );
                            reload = ui
                                .button("読み直す")
                                .on_hover_text(
                                    "ほかで書いた中身を開き直す(ここで保存していない変更は消える)",
                                )
                                .clicked();
                            over = ui
                                .button("このまま保存")
                                .on_hover_text("ここの文書で上書きする(ほかで書いた変更は消える)")
                                .clicked();
                            later = ui
                                .button("あとで")
                                .on_hover_text("札を閉じる(保存する時にまた確かめる)")
                                .clicked();
                        });
                    });
            });
        if reload {
            self.reload_from_disk();
        } else if over {
            self.save_over_elsewhere();
        } else if later {
            self.cur.elsewhere = false;
        }
    }
}
