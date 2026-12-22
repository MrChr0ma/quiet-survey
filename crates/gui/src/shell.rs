//! The terminal panel.

use eframe::egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    Align, Color32, EventFilter, Frame, Id, Key, Label, Layout, RichText, ScrollArea, TextEdit, Ui,
    style::ScrollAnimation, vec2,
};
use engine::LineKind;

use crate::play::{Entry, Focus, Play};
use crate::theme::Theme;
use crate::widgets;

pub fn input_id() -> Id {
    Id::unique("shell input")
}

/// Draws the shell. Returns true when the player asks for the report.
pub fn show(ui: &mut Ui, theme: &Theme, play: &mut Play) -> bool {
    let mut open_report = false;
    ScrollArea::vertical()
        .id_salt(("shell", play.run))
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // Room for the scroll bar, next to the costs.
            ui.set_max_width(ui.available_width() - 10.0);
            // Page keys read back what went by. Typing returns to the bottom.
            let page = 0.8 * ui.clip_rect().height();
            if ui.input(|input| input.key_pressed(Key::PageUp)) {
                ui.scroll_with_delta(vec2(0.0, page));
            }
            if ui.input(|input| input.key_pressed(Key::PageDown)) {
                ui.scroll_with_delta(vec2(0.0, -page));
            }
            for entry in &play.entries {
                match entry {
                    Entry::Command { prompt, text, cost } => command(ui, theme, prompt, text, cost),
                    Entry::Line(line) => {
                        let colors = theme.colors;
                        let (ink, back) = match line.kind {
                            LineKind::Output => (colors.output, Color32::TRANSPARENT),
                            LineKind::Error => (colors.error, Color32::TRANSPARENT),
                            LineKind::Found => (colors.ink, colors.marker.gamma_multiply(0.55)),
                            LineKind::Notice => (colors.accent, Color32::TRANSPARENT),
                        };
                        let mut format = TextFormat::simple(theme.mono(), ink);
                        format.background = back;
                        let mut job = LayoutJob::default();
                        job.append(&line.text, 0.0, format);
                        ui.add(Label::new(job).wrap().selectable(true));
                    }
                }
            }
            ui.add_space(5.0);
            if play.is_over() {
                ui.add_space(8.0);
                let button = widgets::button(ui, theme, "Open the report (Enter)", true);
                open_report = button.clicked();
                if play.scroll_down {
                    button.scroll_to_me(Some(Align::BOTTOM));
                }
            } else {
                input_line(ui, theme, play);
            }
            play.scroll_down = false;
            ui.add_space(6.0);
        });
    open_report
}

fn command(ui: &mut Ui, theme: &Theme, prompt: &str, text: &str, cost: &str) {
    let colors = theme.colors;
    ui.add_space(5.0);
    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
        ui.label(RichText::new(cost).font(theme.mono()).color(colors.mute));
        ui.with_layout(Layout::left_to_right(Align::TOP), |ui| {
            let mut job = LayoutJob::default();
            let prompt = format!("{prompt} ");
            job.append(
                &prompt,
                0.0,
                TextFormat::simple(theme.mono(), colors.accent),
            );
            job.append(
                text,
                0.0,
                TextFormat::simple(theme.mono_strong(), colors.ink),
            );
            ui.add(Label::new(job).wrap().selectable(true));
        });
    });
}

fn input_line(ui: &mut Ui, theme: &Theme, play: &mut Play) {
    let colors = theme.colors;
    let prompt = play.game.prompt();
    if play.move_cursor {
        let mut state = TextEditState::load(ui.ctx(), input_id()).unwrap_or_default();
        let range = CCursorRange::one(CCursor::new(play.cursor));
        state.cursor.set_char_range(Some(range));
        state.store(ui.ctx(), input_id());
        play.move_cursor = false;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme.scale * 8.0;
        let label = ui.label(
            RichText::new(&prompt.text)
                .font(theme.mono())
                .color(colors.accent),
        );
        // A text field of one line that wraps instead of scrolling sideways, so
        // a long URL stays readable. A password needs the single-line kind.
        let edit = if prompt.secret {
            TextEdit::singleline(&mut play.input).password(true)
        } else {
            TextEdit::multiline(&mut play.input).desired_rows(1)
        };
        let output = edit
            .id(input_id())
            .font(theme.mono_strong())
            .text_color(colors.ink)
            .frame(Frame::NONE)
            .desired_width(ui.available_width())
            .return_key(None)
            // Keys the field must not give to egui's own focus navigation.
            .event_filter(EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            })
            .show(ui);
        // Screen readers announce the prompt as the name of the field.
        (*output.response).clone().labelled_by(label.id);
        if let Some(range) = output.cursor_range {
            play.cursor = range.primary.index.0;
        }
        // Pasted text can hold line breaks: keep a single command.
        if play.input.contains(['\n', '\r', '\t']) {
            play.input = play.input.replace(['\n', '\r', '\t'], " ");
        }
        if play.focus == Focus::Shell && !output.response.has_focus() {
            output.response.request_focus();
        }
        // In a browser, eframe learns about its new focus at the next frame only,
        // and ignores the keys until then.
        if output.response.gained_focus() {
            ui.request_repaint();
        }
        if play.scroll_down {
            // At once, and before this frame is shown: a field out of view, even
            // for a moment, makes a browser drop the next key.
            let now = ScrollAnimation::none();
            output
                .response
                .scroll_to_me_animation(Some(Align::BOTTOM), now);
            ui.request_discard("the shell scrolled");
        }
    });
}
