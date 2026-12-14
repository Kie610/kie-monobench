//! 描かずに回す段(最小化・覆われた間)でも、日本語などの変換中の語を切らない。
//!
//! eframe は窓が見えない間 `App::ui` を呼ばず `App::logic` だけを回し、その段の出力を窓へ渡す。
//! 出力の入力方式の欄は毎回空から始まり、欄を描かない段では空のまま渡るので、窓は入力方式を
//! 切り、変換中の語は確定しないまま消える(eframe 0.36)。描いた段の入力方式を覚えておき、
//! 描かない段にはそれを渡し直して、窓の入力方式を前の段のままにする。

use eframe::egui;

/// 最後に描いた段の入力方式。
#[derive(Default)]
pub(crate) struct ImeHold {
    last: Option<egui::output::IMEOutput>,
}

impl ImeHold {
    /// `App::logic` の頭で呼ぶ。描かない段では、ここで渡した値が窓へ届く。
    pub(crate) fn logic(&self, ctx: &egui::Context) {
        if let Some(ime) = self.last {
            ctx.output_mut(|o| o.ime = Some(ime));
        }
    }

    /// `App::ui` の頭で呼ぶ。描く段では、欄が改めて決める(フォーカスが無ければ空)。
    pub(crate) fn ui_start(&self, ctx: &egui::Context) {
        ctx.output_mut(|o| o.ime = None);
    }

    /// `App::ui` の終わりで呼ぶ。
    pub(crate) fn ui_end(&mut self, ctx: &egui::Context) {
        // 打ち切りの合図は 1 回だけ届ける(描かない段で繰り返すと、変換を毎回打ち切る)
        self.last = ctx.output(|o| o.ime).map(|ime| egui::output::IMEOutput {
            should_interrupt_composition: false,
            ..ime
        });
    }
}

#[cfg(test)]
mod tests {
    use super::ImeHold;
    use eframe::egui;
    use egui::{Event, ImeEvent, RawInput};

    fn input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            events,
            ..Default::default()
        }
    }

    /// アプリと同じ順(logic → ui)で 1 段描く。`focus` が偽なら欄からフォーカスを外す。
    fn draw(
        ctx: &egui::Context,
        hold: &mut ImeHold,
        text: &mut String,
        focus: bool,
        events: Vec<Event>,
    ) -> Option<egui::output::IMEOutput> {
        let mut out = ctx.run_ui(input(events), |ui| {
            hold.logic(ui.ctx());
            hold.ui_start(ui.ctx());
            let r = egui::TextEdit::singleline(text)
                .id(egui::Id::new("名前の欄"))
                .show(ui)
                .response;
            if focus {
                r.request_focus();
            } else {
                r.surrender_focus();
            }
            hold.ui_end(ui.ctx());
        });
        out.textures_delta.clear();
        out.platform_output.ime
    }

    fn preedit(s: &str) -> Event {
        Event::Ime(ImeEvent::Preedit {
            text: s.into(),
            active_range_chars: None,
        })
    }

    #[test]
    fn the_word_being_converted_survives_frames_that_draw_nothing() {
        let ctx = egui::Context::default();
        let mut hold = ImeHold::default();
        let mut text = String::new();
        draw(&ctx, &mut hold, &mut text, true, vec![]);
        let out = draw(&ctx, &mut hold, &mut text, true, vec![preedit("にほんご")]);
        assert!(out.is_some(), "欄が入力方式を求める");
        assert_eq!(text, "にほんご");

        // 窓が見えない間の段(描かない)。数段続いても、入力方式を切らない
        for _ in 0..3 {
            let out = ctx.run_logic(&input(vec![]), |ctx| hold.logic(ctx));
            assert!(
                out.platform_output.ime.is_some(),
                "描かない段で入力方式が切れると、窓は変換中の語を捨てる"
            );
            assert!(
                !out.platform_output
                    .ime
                    .unwrap()
                    .should_interrupt_composition,
                "描かない段で変換を打ち切らせない"
            );
        }

        // 見えるようになったら、変換中の語のまま続けて確定できる
        let out = draw(&ctx, &mut hold, &mut text, true, vec![]);
        assert!(out.is_some());
        assert_eq!(text, "にほんご");
        draw(
            &ctx,
            &mut hold,
            &mut text,
            true,
            vec![Event::Ime(ImeEvent::Commit("日本語".into()))],
        );
        assert_eq!(text, "日本語");
    }

    #[test]
    fn a_field_left_before_the_hidden_frames_does_not_keep_the_input_method_on() {
        let ctx = egui::Context::default();
        let mut hold = ImeHold::default();
        let mut text = String::new();
        draw(&ctx, &mut hold, &mut text, true, vec![]);
        // フォーカスを外した段は欄がまだ入力方式を求めるので、次の段で離れる
        draw(&ctx, &mut hold, &mut text, false, vec![]);
        assert!(draw(&ctx, &mut hold, &mut text, false, vec![]).is_none());
        let out = ctx.run_logic(&input(vec![]), |ctx| hold.logic(ctx));
        assert!(
            out.platform_output.ime.is_none(),
            "欄を離れた後は入力方式を求めない"
        );
        // 描く段では、前の段で覚えた値を持ち越さない
        assert!(draw(&ctx, &mut hold, &mut text, false, vec![]).is_none());
    }
}
