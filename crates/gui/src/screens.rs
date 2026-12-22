//! Title and end-of-run screens.

use eframe::egui::{
    Align, Align2, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Pos2, Rect, RichText,
    ScrollArea, Shape, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2,
};
use engine::{Outcome, Report, Seed};

use crate::play::Play;
use crate::theme::{MARGIN, Theme};
use crate::widgets::button;

pub enum TitleAction {
    NewRun,
    PlaySeed(Seed),
    TextSize(f32),
    ToggleMotion,
}

pub enum ReportAction {
    NewRun,
    Replay,
    Title,
}

fn sheet(ui: &Ui, theme: &Theme) -> Rect {
    let rect = ui.max_rect().shrink(MARGIN);
    ui.painter().rect(
        rect,
        CornerRadius::ZERO,
        theme.colors.sheet,
        Stroke::new(1.5, theme.colors.ink),
        StrokeKind::Inside,
    );
    rect
}

pub fn title(
    ui: &mut Ui,
    theme: &Theme,
    seed_text: &mut String,
    seed_error: &mut bool,
) -> Option<TitleAction> {
    let colors = theme.colors;
    let area = sheet(ui, theme);
    let split = area.left() + (area.width() * 0.46).max(430.0);
    draw_survey(
        ui,
        theme,
        Rect::from_min_max(pos2(split, area.top()), area.max),
    );
    ui.painter()
        .vline(split, area.y_range(), Stroke::new(1.5, colors.ink));

    let mut action = None;
    let left = Rect::from_min_max(area.min, pos2(split, area.bottom())).shrink2(vec2(44.0, 24.0));
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space((left.height() * 0.16).min(110.0));
            ui.label(RichText::new("Quiet Survey").font(theme.strong(58.0)));
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Map a company network from the outside in. Read one file on its last server, before the day team arrives and before anyone notices.",
                )
                .font(theme.label(18.0))
                .color(colors.output),
            );
            ui.add_space(30.0);
            if button(ui, theme, "New run", true).clicked() {
                action = Some(TitleAction::NewRun);
            }
            ui.add_space(24.0);
            let label = ui.label(RichText::new("Or replay a seed").font(theme.label(15.0)));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let field = Frame::new()
                    .stroke(Stroke::new(1.5, colors.ink))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::singleline(seed_text)
                                .font(theme.mono())
                                .frame(Frame::NONE)
                                .char_limit(12)
                                .hint_text(RichText::new("7F3A-19C2").font(theme.mono()))
                                .desired_width(110.0 * theme.scale),
                        )
                        .labelled_by(label.id)
                    })
                    .inner;
                if field.changed() {
                    *seed_error = false;
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if button(ui, theme, "Play this seed", false).clicked() || enter {
                    match Seed::parse(seed_text) {
                        Some(seed) => action = Some(TitleAction::PlaySeed(seed)),
                        None => *seed_error = true,
                    }
                }
            });
            if *seed_error {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("A seed has up to 8 characters, from 0 to 9 and A to F.")
                        .font(theme.label(15.0))
                        .color(colors.error),
                );
            }
            ui.add_space(36.0);
            ui.horizontal(|ui| {
                if button(ui, theme, "Smaller text", false).clicked() {
                    action = Some(TitleAction::TextSize(-0.1));
                }
                if button(ui, theme, "Larger text", false).clicked() {
                    action = Some(TitleAction::TextSize(0.1));
                }
                let motion = if theme.motion { "Motion: on" } else { "Motion: off" };
                if button(ui, theme, motion, false).clicked() {
                    action = Some(TitleAction::ToggleMotion);
                }
            });
        });
    });
    action
}

/// The large drawing of the title screen: a triangulated survey of a network.
fn draw_survey(ui: &Ui, theme: &Theme, area: Rect) {
    let colors = theme.colors;
    let painter = ui.painter_at(area.shrink(1.5));
    let place = |x: f32, y: f32| area.min + vec2(area.width() * x, area.height() * y);
    let thin = Stroke::new(1.0, colors.line.gamma_multiply(0.6));
    for (x, y, rings) in [(0.62, 0.34, 11), (0.24, 0.82, 9)] {
        let center = place(x, y);
        for ring in 1..rings {
            let size = ring as f32 * 26.0;
            let points: Vec<Pos2> = (0..90)
                .map(|i| {
                    let turn = i as f32 / 90.0 * std::f32::consts::TAU;
                    let wobble =
                        1.0 + 0.09 * (turn * 3.0 + y * 7.0).sin() + 0.05 * (turn * 5.0).cos();
                    center + vec2(turn.cos() * 1.25, turn.sin()) * size * wobble
                })
                .collect();
            painter.add(Shape::closed_line(points, thin));
        }
    }
    let stations = [
        place(0.16, 0.16),
        place(0.44, 0.27),
        place(0.27, 0.53),
        place(0.66, 0.50),
        place(0.50, 0.77),
        place(0.84, 0.80),
    ];
    let legs = [
        (0, 1),
        (0, 2),
        (1, 2),
        (1, 3),
        (2, 3),
        (2, 4),
        (3, 4),
        (3, 5),
        (4, 5),
    ];
    for (a, b) in legs {
        let stroke = Stroke::new(1.5, colors.ink);
        painter.line_segment([stations[a], stations[b]], stroke);
    }
    // The way in, from the first station to the last.
    for pair in [0, 1, 3, 5].windows(2) {
        let stroke = Stroke::new(5.0, colors.accent);
        painter.line_segment([stations[pair[0]], stations[pair[1]]], stroke);
    }
    for (index, station) in stations.iter().enumerate() {
        let last = index == stations.len() - 1;
        let fill = if last { colors.marker } else { colors.sheet };
        let radius = if last { 20.0 } else { 13.0 };
        painter.circle(*station, radius, fill, Stroke::new(2.5, colors.ink));
        painter.circle_filled(*station, 4.0, colors.ink);
    }
    for (index, text, drop) in [(0, "relay", -40.0), (5, "/root/flag.txt", 28.0)] {
        let at = stations[index] + vec2(0.0, drop);
        let galley = painter.layout_no_wrap(text.to_string(), theme.mono(), colors.ink);
        let rect = Align2::CENTER_TOP.anchor_size(at, galley.size());
        painter.rect_filled(rect.expand(3.0), CornerRadius::ZERO, colors.sheet);
        painter.galley(rect.min, galley, colors.ink);
    }
}

pub fn report(ui: &mut Ui, theme: &Theme, play: &Play) -> Option<ReportAction> {
    let colors = theme.colors;
    let report = play.game.report();
    let area = sheet(ui, theme);
    let mut action = None;
    let inner = area.shrink2(vec2(30.0, 22.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        let headline = match report.outcome {
            Outcome::Won => "Flag recovered",
            Outcome::Detected => "The SOC cut your access",
            Outcome::OutOfTime => "The day team is in",
            Outcome::Playing => "Run left early",
        };
        ui.label(RichText::new(headline).font(theme.strong(38.0)));
        ui.label(
            RichText::new(format!(
                "{}, seed {}. {} minutes used, {:.0}% detection.",
                play.game.company(),
                play.game.seed(),
                report.minutes_used,
                report.detection
            ))
            .font(theme.label(17.0))
            .color(colors.mute),
        );
        ui.add_space(12.0);
        let buttons_height = 48.0 * theme.scale;
        let columns_height = (ui.available_height() - buttons_height).max(80.0);
        ui.allocate_ui(vec2(ui.available_width(), columns_height), |ui| {
            ui.spacing_mut().item_spacing.x = 30.0;
            ui.columns(3, |columns| {
                let [path, mistakes, truth] = columns else {
                    return;
                };
                column(path, theme, "The path you took", |ui| {
                    path_column(ui, theme, &report)
                });
                column(mistakes, theme, "What cost you most", |ui| {
                    mistakes_column(ui, theme, &report);
                });
                column(truth, theme, "What there was to find", |ui| {
                    for line in &report.what_was_there {
                        paragraph(ui, theme, line, colors.output);
                        ui.add_space(8.0);
                    }
                });
            });
        });
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if button(ui, theme, "New run (Enter)", true).clicked() {
                    action = Some(ReportAction::NewRun);
                }
                if button(ui, theme, "Replay this seed (R)", false).clicked() {
                    action = Some(ReportAction::Replay);
                }
                if button(ui, theme, "Title screen (Esc)", false).clicked() {
                    action = Some(ReportAction::Title);
                }
                ui.label(
                    RichText::new("Arrows to scroll")
                        .font(theme.label(15.0))
                        .color(colors.mute),
                );
            });
        });
    });
    ui.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Enter) {
            action = Some(ReportAction::NewRun);
        } else if input.consume_key(Modifiers::NONE, Key::R) {
            action = Some(ReportAction::Replay);
        } else if input.consume_key(Modifiers::NONE, Key::Escape) {
            action = Some(ReportAction::Title);
        }
    });
    action
}

fn column(ui: &mut Ui, theme: &Theme, title: &str, content: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(title).font(theme.strong(19.0)));
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.cursor().top(),
        Stroke::new(1.5, theme.colors.ink),
    );
    ui.add_space(8.0);
    ScrollArea::vertical()
        .id_salt(title)
        .auto_shrink(false)
        .show(ui, |ui| {
            let down = ui.input(|input| {
                let pressed = |key| i8::from(input.key_pressed(key));
                pressed(Key::ArrowDown) - pressed(Key::ArrowUp)
                    + 4 * (pressed(Key::PageDown) - pressed(Key::PageUp))
            });
            if down != 0 {
                ui.scroll_with_delta(vec2(0.0, -60.0 * f32::from(down)));
            }
            // Columns justify their text by default, which stretches words apart.
            ui.with_layout(Layout::top_down(Align::LEFT), content);
        });
}

fn paragraph(ui: &mut Ui, theme: &Theme, text: &str, color: eframe::egui::Color32) {
    ui.label(RichText::new(text).font(theme.label(16.0)).color(color));
}

fn path_column(ui: &mut Ui, theme: &Theme, report: &Report) {
    let colors = theme.colors;
    if report.path.is_empty() {
        paragraph(
            ui,
            theme,
            "You did not get inside this time.",
            colors.output,
        );
    }
    for step in &report.path {
        let Some(milestone) = &step.milestone else {
            continue;
        };
        let title = format!("{} min: {milestone}", step.at_minute);
        ui.label(RichText::new(title).font(theme.strong(16.0)));
        ui.label(
            RichText::new(&step.command)
                .font(theme.mono())
                .color(colors.output),
        );
        ui.add_space(8.0);
    }
}

fn mistakes_column(ui: &mut Ui, theme: &Theme, report: &Report) {
    let colors = theme.colors;
    if report.mistakes.is_empty() {
        paragraph(ui, theme, "Nothing stood out. Clean work.", colors.output);
    }
    for mistake in &report.mistakes {
        let title = format!("+{:.0}%, {} min", mistake.detection, mistake.minutes);
        ui.label(RichText::new(title).font(theme.strong(16.0)));
        ui.label(
            RichText::new(&mistake.command)
                .font(theme.mono())
                .color(colors.output),
        );
        paragraph(ui, theme, &mistake.advice, colors.mute);
        ui.add_space(8.0);
    }
}
