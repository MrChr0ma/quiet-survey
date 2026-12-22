//! The notebook: everything found so far, ready to be inserted in the shell.

use eframe::egui::{
    CornerRadius, Rect, RichText, Role, ScrollArea, Sense, Stroke, Ui, WidgetInfo, vec2,
};
use engine::{JournalEntry, Section};

use crate::play::{Focus, Play};
use crate::theme::Theme;

const SECTIONS: [(Section, &str); 4] = [
    (Section::Hosts, "Hosts"),
    (Section::Credentials, "Credentials"),
    (Section::Keys, "Keys"),
    (Section::Ports, "Ports"),
];

/// Draws the list. Returns the value to insert when an entry is clicked.
pub fn show(ui: &mut Ui, theme: &Theme, play: &Play) -> Option<String> {
    let entries = play.game.journal();
    let mut chosen = None;
    // Outside the scroll area, so that it never leaves the screen.
    ui.label(
        RichText::new("Goal")
            .font(theme.strong(17.0))
            .color(theme.colors.ink),
    );
    for line in play.game.goal() {
        ui.label(
            RichText::new(line)
                .font(theme.label(15.0))
                .color(theme.colors.output),
        );
    }
    ui.add_space(14.0);
    ScrollArea::vertical()
        .id_salt("notebook")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (section, title) in SECTIONS {
                ui.label(
                    RichText::new(title)
                        .font(theme.strong(17.0))
                        .color(theme.colors.ink),
                );
                ui.add_space(4.0);
                let mut empty = true;
                for (index, entry) in entries.iter().enumerate() {
                    if entry.section != section {
                        continue;
                    }
                    empty = false;
                    let selected = play.focus == Focus::Notebook && play.selected == index;
                    if row(ui, theme, entry, selected) {
                        chosen = Some(entry.value.clone());
                    }
                }
                if empty {
                    ui.label(
                        RichText::new("Nothing yet.")
                            .font(theme.label(14.0))
                            .color(theme.colors.mute),
                    );
                }
                ui.add_space(14.0);
            }
            if !play.game.modules().is_empty() {
                ui.label(
                    RichText::new("Modules")
                        .font(theme.strong(17.0))
                        .color(theme.colors.ink),
                );
            }
            for module in play.game.modules() {
                ui.add_space(4.0);
                ui.label(RichText::new(module.name()).font(theme.strong(15.0)));
                ui.label(
                    RichText::new(module.effect())
                        .font(theme.label(14.0))
                        .color(theme.colors.mute),
                );
            }
        });
    chosen
}

fn row(ui: &mut Ui, theme: &Theme, entry: &JournalEntry, selected: bool) -> bool {
    let colors = theme.colors;
    let width = ui.available_width() - 4.0;
    let value = ui
        .painter()
        .layout(entry.value.clone(), theme.mono(), colors.ink, width - 8.0);
    let note = ui.painter().layout(
        entry.note.clone(),
        theme.label(14.0),
        colors.mute,
        width - 8.0,
    );
    let height = value.size().y + note.size().y + 11.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| {
        let text = format!("Insert {}", entry.value);
        WidgetInfo::labeled(Role::Button, true, text)
    });
    let marked = selected || response.hovered();
    if marked {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, colors.marker);
    }
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, colors.line));
    let note_ink = if marked { colors.ink } else { colors.mute };
    let at = rect.min + vec2(4.0, 5.0);
    let below = at + vec2(0.0, value.size().y);
    ui.painter().galley(at, value, colors.ink);
    ui.painter()
        .galley_with_override_text_color(below, note, note_ink);
    if selected {
        ui.scroll_to_rect(Rect::from_min_max(rect.min, rect.max), None);
    }
    response.clicked()
}
