//! The band at the top: company, detection and time, drawn as graduated rulers.

use eframe::egui::{Align2, CornerRadius, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::play::Play;
use crate::theme::Theme;

struct Gauge<'a> {
    name: &'a str,
    value: String,
    /// From 0 to 1.
    filled: f32,
    /// The part of the bar that the last command added or removed.
    last_change: f32,
    marks: Vec<f32>,
    color: eframe::egui::Color32,
}

pub fn show(ui: &mut Ui, theme: &Theme, play: &Play, area: Rect, side: f32) {
    let colors = theme.colors;
    let game = &play.game;
    let limits = &game.balance().limits;
    let left = area.left() + 6.0;
    let title = ui.painter().text(
        pos2(left, area.center().y - 1.0),
        Align2::LEFT_BOTTOM,
        game.company(),
        theme.strong(20.0),
        colors.frame_ink,
    );
    ui.painter().text(
        pos2(left, area.center().y + 2.0),
        Align2::LEFT_TOP,
        format!("Seed {}", game.seed()),
        theme.label(14.0),
        colors.frame_mute,
    );

    // The gauges start above the shell, unless the company name is very long.
    let start = (area.left() + side).max(title.right() + 24.0);
    let width = (area.right() - start - 28.0) / 2.0;
    let minutes = limits.minutes as f32;
    let gauges = [
        Gauge {
            name: "Detection",
            value: format!("{:.0}%", game.detection()),
            filled: game.detection() / limits.detection,
            last_change: play.last_cost.1 / limits.detection,
            marks: vec![
                limits.alert_at / limits.detection,
                limits.hunt_at / limits.detection,
            ],
            color: colors.detection_bar,
        },
        Gauge {
            name: "Time left",
            value: format!("{} min", game.minutes_left()),
            filled: game.minutes_left() as f32 / minutes,
            last_change: play.last_cost.0 as f32 / minutes,
            marks: Vec::new(),
            color: colors.time_bar,
        },
    ];
    for (index, gauge) in gauges.iter().enumerate() {
        let x = start + index as f32 * (width + 28.0);
        let rect = Rect::from_min_size(pos2(x, area.top()), vec2(width, area.height()));
        draw(ui, theme, gauge, rect);
    }
}

fn draw(ui: &mut Ui, theme: &Theme, gauge: &Gauge, rect: Rect) {
    let colors = theme.colors;
    let response = ui.interact(rect, ui.scope_id().with(gauge.name), Sense::hover());
    response.widget_info(|| {
        let text = format!("{}: {}", gauge.name, gauge.value);
        WidgetInfo::labeled(Role::ProgressIndicator, true, text)
    });
    let name = ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        gauge.name,
        theme.label(15.0),
        colors.frame_ink,
    );
    let number = ui.painter().text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        &gauge.value,
        theme.strong(25.0),
        colors.frame_ink,
    );
    // Room for the widest value, so the ruler does not move when digits change.
    let reserved = number.width().max(76.0 * theme.scale);
    let bar = Rect::from_min_max(
        pos2(name.right() + 12.0, rect.center().y - 15.0),
        pos2(rect.right() - reserved - 12.0, rect.center().y + 15.0),
    );
    if bar.width() < 20.0 {
        return;
    }
    let shown = ui.ctx().animate_value_with_time(
        ui.scope_id().with((gauge.name, "bar")),
        gauge.filled.clamp(0.0, 1.0),
        theme.seconds(0.5),
    );
    let strip = |from: f32, to: f32| {
        Rect::from_min_max(
            pos2(bar.left() + bar.width() * from, bar.top()),
            pos2(bar.left() + bar.width() * to, bar.top() + 14.0),
        )
    };
    let painter = ui.painter();
    painter.rect_filled(strip(0.0, shown), CornerRadius::ZERO, gauge.color);
    // What the last command cost is hatched in ink.
    if gauge.last_change > 0.0 {
        let change = if gauge.name == "Detection" {
            strip((shown - gauge.last_change).max(0.0), shown)
        } else {
            strip(shown, (shown + gauge.last_change).min(1.0))
        };
        let mut x = change.left();
        while x < change.right() {
            painter.line_segment(
                [
                    pos2(x, change.bottom()),
                    pos2((x + 5.0).min(change.right()), change.top()),
                ],
                Stroke::new(1.2, colors.frame_ink),
            );
            x += 5.0;
        }
    }
    let thin = Stroke::new(1.0, colors.frame_ink);
    for i in 0..=50 {
        let x = bar.left() + bar.width() * i as f32 / 50.0;
        let height = if i % 5 == 0 { 11.0 } else { 6.0 };
        painter.line_segment(
            [pos2(x, bar.bottom() - height), pos2(x, bar.bottom())],
            thin,
        );
    }
    let thick = Stroke::new(2.0, colors.frame_ink);
    painter.line_segment([bar.left_bottom(), bar.right_bottom()], thick);
    for mark in &gauge.marks {
        let x = bar.left() + bar.width() * mark;
        painter.line_segment([pos2(x, bar.top() - 4.0), pos2(x, bar.bottom())], thick);
    }
}
