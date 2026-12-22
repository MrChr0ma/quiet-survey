//! The choice of a module, after a machine was rooted.

use eframe::egui::{
    Align, CornerRadius, Key, Layout, Margin, Modifiers, Rect, RichText, Role, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::play::Play;
use crate::theme::{MARGIN, Theme};

/// Draws the cards. Returns the number of the chosen one.
pub fn choose(ui: &mut Ui, theme: &Theme, play: &mut Play) -> Option<usize> {
    let colors = theme.colors;
    let offer = play.game.module_offer().to_vec();
    let mut chosen = keys(ui, play, offer.len());

    let sheet = ui.max_rect().shrink(MARGIN);
    ui.painter().rect(
        sheet,
        CornerRadius::ZERO,
        colors.sheet,
        Stroke::new(1.5, colors.ink),
        StrokeKind::Inside,
    );
    // A block of a readable width, in the middle of the sheet.
    let width = (sheet.width() - 80.0).min(1120.0 * theme.scale);
    let card_height = 230.0 * theme.scale;
    let header = 110.0 * theme.scale;
    let block = vec2(width, header + card_height + 44.0 * theme.scale);
    let area = Rect::from_center_size(sheet.center(), block);
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ui.label(RichText::new("Take one module").font(theme.strong(38.0)));
        let text = format!(
            "You own this machine. {:.0}% detection, {} minutes left.",
            play.game.detection(),
            play.game.minutes_left()
        );
        ui.label(
            RichText::new(text)
                .font(theme.label(18.0))
                .color(colors.output),
        );
    });
    let gap = 22.0;
    let count = offer.len().max(1) as f32;
    let card_width = (area.width() - gap * (count - 1.0)) / count;
    for (index, module) in offer.iter().enumerate() {
        let left = area.left() + index as f32 * (card_width + gap);
        let rect = Rect::from_min_size(
            pos2(left, area.top() + header),
            vec2(card_width, card_height),
        );
        let id = ui.scope_id().with(("module", index));
        let response = ui.interact(rect, id, Sense::click());
        let name = format!("{}, card {}", module.name(), index + 1);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        if response.hovered() && ui.input(|input| input.pointer.is_moving()) {
            play.module_card = index;
        }
        if response.clicked() {
            chosen = Some(index);
        }
        let selected = play.module_card == index;
        let (fill, line) = if selected {
            (colors.marker, 3.0)
        } else {
            (colors.sheet, 1.5)
        };
        let outline = Stroke::new(line, colors.ink);
        ui.painter()
            .rect(rect, CornerRadius::ZERO, fill, outline, StrokeKind::Inside);
        let inside = rect - Margin::same(20);
        let layout = Layout::top_down(Align::LEFT);
        let mut content = ui.new_child(UiBuilder::new().max_rect(inside).layout(layout));
        // Selectable text would catch the clicks meant for the card.
        content.style_mut().interaction.selectable_labels = false;
        content.label(
            RichText::new((index + 1).to_string())
                .font(theme.mono())
                .color(colors.ink),
        );
        content.add_space(6.0);
        content.label(RichText::new(module.name()).font(theme.strong(26.0)));
        content.add_space(8.0);
        content.label(RichText::new(module.effect()).font(theme.label(18.0)));
        content.add_space(8.0);
        content.label(
            RichText::new(module.play_style())
                .font(theme.label(16.0))
                .color(colors.output),
        );
    }
    let help = pos2(area.left(), area.bottom() - 26.0 * theme.scale);
    ui.painter().text(
        help,
        eframe::egui::Align2::LEFT_TOP,
        "Arrows and Enter, 1 to 3, or a click.",
        theme.label(16.0),
        colors.mute,
    );
    chosen
}

fn keys(ui: &Ui, play: &mut Play, count: usize) -> Option<usize> {
    let pressed = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let last = count.saturating_sub(1);
    if pressed(Key::ArrowRight) || pressed(Key::ArrowDown) || pressed(Key::Tab) {
        play.module_card = (play.module_card + 1).min(last);
    }
    if pressed(Key::ArrowLeft) || pressed(Key::ArrowUp) {
        play.module_card = play.module_card.saturating_sub(1);
    }
    let numbers = [Key::Num1, Key::Num2, Key::Num3];
    if let Some(card) = numbers.into_iter().position(pressed) {
        return (card < count).then_some(card);
    }
    pressed(Key::Enter).then_some(play.module_card)
}
