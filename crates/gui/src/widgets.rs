//! Small hand-drawn components shared by the screens.

use eframe::egui::{
    Align2, Color32, CornerRadius, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, vec2,
};

use crate::theme::Theme;

/// A flat button with an ink outline. `primary` fills it.
pub fn button(ui: &mut Ui, theme: &Theme, text: &str, primary: bool) -> Response {
    let colors = theme.colors;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), theme.label(15.0), colors.ink);
    let size = galley.size() + vec2(24.0, 12.0) * theme.scale;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let (fill, ink) = if response.hovered() || response.is_pointer_button_down_on() {
        (colors.marker, colors.ink)
    } else if primary {
        (colors.ink, colors.sheet)
    } else {
        (colors.sheet, colors.ink)
    };
    ui.painter().rect(
        rect,
        CornerRadius::ZERO,
        fill,
        Stroke::new(1.5, colors.ink),
        StrokeKind::Inside,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.0),
            CornerRadius::ZERO,
            Stroke::new(2.5, colors.accent),
            StrokeKind::Middle,
        );
    }
    let corner = rect.center() - galley.size() / 2.0;
    ui.painter()
        .galley_with_override_text_color(corner, galley, ink);
    response
}

/// Text with a halo of the paper colour, so it stays readable over lines.
pub fn halo_text(
    ui: &Ui,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: eframe::egui::FontId,
    (ink, paper): (Color32, Color32),
) -> Rect {
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let rect = align.anchor_size(pos, galley.size());
    ui.painter()
        .rect_filled(rect.expand2(vec2(3.0, 0.0)), CornerRadius::same(3), paper);
    ui.painter().galley(rect.min, galley, ink);
    rect
}
