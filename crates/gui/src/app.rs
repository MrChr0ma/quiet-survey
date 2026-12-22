//! Chooses the screen, handles shortcuts and lays out the panels.

use eframe::egui::{
    self, Context, CornerRadius, Event, Key, Modifiers, Rect, RichText, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};
use engine::{Alert, Seed};

use crate::play::{Focus, Play};
use crate::screens::{self, ReportAction, TitleAction};
use crate::theme::{self, MARGIN, Palette, TOP_HEIGHT, Theme};
use crate::widgets::button;
use crate::{gauges, map, modules, notebook, shell};

enum Screen {
    Title,
    Playing(Box<Play>),
    Report(Box<Play>),
}

/// What a frame decided. Applied after drawing, because the screen is borrowed
/// while it is being drawn.
enum Change {
    Start(Seed),
    OpenReport,
    ToTitle,
}

pub struct App {
    screen: Screen,
    text_scale: f32,
    motion: bool,
    seed_text: String,
    seed_error: bool,
    runs: u32,
}

/// `RandomState` gets fresh random keys from the system, which spares a crate.
#[cfg(not(target_arch = "wasm32"))]
fn random_seed() -> Seed {
    use std::hash::{BuildHasher, Hasher, RandomState};
    Seed(RandomState::new().build_hasher().finish() as u32)
}

/// In a browser, those keys are always the same: JavaScript gives the number.
#[cfg(target_arch = "wasm32")]
fn random_seed() -> Seed {
    Seed((js_sys::Math::random() * f64::from(u32::MAX)) as u32)
}

impl App {
    pub fn new(ctx: &Context) -> App {
        theme::install_fonts(ctx);
        // The game has its own text size setting.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        ctx.set_theme(egui::Theme::Light);
        App {
            screen: Screen::Title,
            text_scale: 1.0,
            motion: true,
            seed_text: String::new(),
            seed_error: false,
            runs: 0,
        }
    }

    fn change_text_size(&mut self, step: f32) {
        self.text_scale = (self.text_scale + step).clamp(0.9, 1.5);
    }

    fn start(&mut self, seed: Seed) {
        self.runs += 1;
        self.screen = Screen::Playing(Box::new(Play::new(seed, self.runs)));
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Start(seed) => self.start(seed),
            Change::ToTitle => self.screen = Screen::Title,
            Change::OpenReport => {
                let screen = std::mem::replace(&mut self.screen, Screen::Title);
                self.screen = match screen {
                    Screen::Playing(play) | Screen::Report(play) => Screen::Report(play),
                    Screen::Title => Screen::Title,
                };
            }
        }
    }

    fn common_shortcuts(&mut self, ctx: &Context) {
        let mut step = 0.0;
        ctx.input_mut(|input| {
            let plus = input.consume_key(Modifiers::COMMAND, Key::Plus)
                || input.consume_key(Modifiers::COMMAND, Key::Equals);
            if plus {
                step = 0.1;
            }
            if input.consume_key(Modifiers::COMMAND, Key::Minus) {
                step = -0.1;
            }
            if input.consume_key(Modifiers::NONE, Key::F4) {
                self.motion = !self.motion;
            }
        });
        if step != 0.0 {
            self.change_text_size(step);
        }
    }

    fn theme(&self, ctx: &Context) -> Theme {
        let alert = match &self.screen {
            Screen::Title | Screen::Report(_) => Alert::Calm,
            Screen::Playing(play) => play.game.alert(),
        };
        let mood = match alert {
            Alert::Calm => 0.0,
            Alert::Alert => 1.0,
            Alert::Hunt => 2.0,
        };
        let seconds = if self.motion { 0.8 } else { 0.0 };
        let mood = ctx.animate_value_with_time(egui::Id::unique("mood"), mood, seconds);
        Theme {
            colors: Palette::for_mood(mood),
            scale: self.text_scale,
            motion: self.motion,
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.common_shortcuts(&ctx);
        let theme = self.theme(&ctx);
        theme::apply(&ctx, &theme);
        let full = ui.max_rect();
        ui.painter()
            .rect_filled(full, CornerRadius::ZERO, theme.colors.frame);

        let mut text_step = 0.0;
        let mut toggle_motion = false;
        let change = match &mut self.screen {
            Screen::Title => {
                match screens::title(ui, &theme, &mut self.seed_text, &mut self.seed_error) {
                    Some(TitleAction::NewRun) => Some(Change::Start(random_seed())),
                    Some(TitleAction::PlaySeed(seed)) => Some(Change::Start(seed)),
                    Some(TitleAction::TextSize(step)) => {
                        text_step = step;
                        None
                    }
                    Some(TitleAction::ToggleMotion) => {
                        toggle_motion = true;
                        None
                    }
                    None => None,
                }
            }
            Screen::Playing(play) if !play.is_over() && !play.game.module_offer().is_empty() => {
                if let Some(card) = modules::choose(ui, &theme, play) {
                    play.take_module(card);
                    ctx.request_repaint();
                }
                None
            }
            Screen::Playing(play) => {
                let mut change = shortcuts(&ctx, play);
                let settings = playing(ui, &theme, play, &mut change);
                text_step = settings.0;
                toggle_motion = settings.1;
                change
            }
            Screen::Report(play) => match screens::report(ui, &theme, play) {
                Some(ReportAction::NewRun) => Some(Change::Start(random_seed())),
                Some(ReportAction::Replay) => Some(Change::Start(play.game.seed())),
                Some(ReportAction::Title) => Some(Change::ToTitle),
                None => None,
            },
        };
        if text_step != 0.0 {
            self.change_text_size(text_step);
        }
        if toggle_motion {
            self.motion = !self.motion;
        }
        if let Some(change) = change {
            self.apply(change);
            ctx.request_repaint();
        }
    }
}

/// Reads the keys of the game screen before the text field sees them.
fn shortcuts(ctx: &Context, play: &mut Play) -> Option<Change> {
    let key = |modifiers, key| ctx.input_mut(|input| input.consume_key(modifiers, key));
    let none = Modifiers::NONE;
    if key(none, Key::F10) {
        if play.confirm_leave {
            return Some(Change::ToTitle);
        }
        play.confirm_leave = true;
    }
    if play.is_over() {
        return key(none, Key::Enter).then_some(Change::OpenReport);
    }
    if key(none, Key::F2) {
        play.focus_on(Focus::Map);
    }
    if key(none, Key::F3) {
        play.focus_on(Focus::Notebook);
    }
    if key(none, Key::Escape) {
        play.focus = Focus::Shell;
        play.confirm_leave = false;
    }
    // Typing always goes back to the shell, without losing the first letter.
    let typed: String = ctx.input(|input| {
        let texts = input.events.iter().filter_map(|event| match event {
            Event::Text(text) => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    });
    if play.focus != Focus::Shell && !typed.is_empty() {
        play.write(&typed);
        ctx.input_mut(|input| input.events.retain(|e| !matches!(e, Event::Text(_))));
    }
    if play.focus != Focus::Shell {
        if key(none, Key::ArrowDown) || key(none, Key::ArrowRight) || key(none, Key::Tab) {
            play.move_selection(true);
        }
        if key(none, Key::ArrowUp) || key(none, Key::ArrowLeft) || key(Modifiers::SHIFT, Key::Tab) {
            play.move_selection(false);
        }
        if key(none, Key::Enter) {
            play.insert_selected();
        }
        return None;
    }
    // A slow frame can bring a whole line and its Enter at once.
    let has_command_key = ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Tab));
    if !typed.is_empty() && has_command_key {
        let mut events = ctx.input_mut(|input| std::mem::take(&mut input.events));
        events.retain(|event| !play.replay(event));
        ctx.input_mut(|input| input.events = events);
        return None;
    }
    if key(none, Key::Enter) {
        play.submit();
    }
    if key(none, Key::Tab) || key(Modifiers::SHIFT, Key::Tab) {
        play.complete();
    }
    if key(none, Key::ArrowUp) {
        play.older();
    }
    if key(none, Key::ArrowDown) {
        play.newer();
    }
    if key(Modifiers::COMMAND, Key::L) {
        play.entries.clear();
    }
    // Ctrl+C arrives as a "copy" event, or as a key in a browser that has nothing to
    // copy. It interrupts only when no text is selected.
    let copy = ctx.input(|input| input.events.iter().any(|e| matches!(e, Event::Copy)));
    let copy = copy || ctx.input(|i| i.modifiers.command && i.key_pressed(Key::C));
    if copy && !has_selection(ctx) {
        play.interrupt();
    }
    None
}

fn has_selection(ctx: &Context) -> bool {
    let in_labels = ctx.plugin::<egui::text_selection::LabelSelectionState>();
    let in_labels = in_labels.lock().has_selection();
    let in_field = egui::text_edit::TextEditState::load(ctx, shell::input_id())
        .and_then(|state| state.cursor.char_range())
        .is_some_and(|range| !range.is_empty());
    in_labels || in_field
}

/// Lays out the game screen. Returns a text size step and whether to toggle motion.
fn playing(
    ui: &mut Ui,
    theme: &Theme,
    play: &mut Play,
    change: &mut Option<Change>,
) -> (f32, bool) {
    let colors = theme.colors;
    let full = ui.max_rect().shrink2(vec2(MARGIN, 0.0));
    // Side panels grow a little with the text, never enough to squeeze the shell.
    let grow = theme.scale.clamp(1.0, 1.25);
    let map_width = (264.0 * grow).min(full.width() * 0.26);
    let book_width = (244.0 * grow).min(full.width() * 0.25);
    let top = Rect::from_min_size(full.min, vec2(full.width(), TOP_HEIGHT));
    let sheet = Rect::from_min_max(
        pos2(full.left(), top.bottom()),
        pos2(full.right(), full.bottom() - MARGIN),
    );
    gauges::show(ui, theme, play, top, map_width);

    let line = Stroke::new(1.5, colors.ink);
    ui.painter().rect(
        sheet,
        CornerRadius::ZERO,
        colors.sheet,
        line,
        StrokeKind::Inside,
    );
    let map_right = sheet.left() + map_width;
    let book_left = sheet.right() - book_width;
    for x in [map_right, book_left] {
        ui.painter().vline(x, sheet.y_range(), line);
    }

    let map_area = Rect::from_min_max(sheet.min, pos2(map_right, sheet.bottom())).shrink(1.5);
    if let Some(value) = map::show(ui, theme, play, map_area) {
        play.insert(&value);
    }

    let mut settings = (0.0, false);
    let book = Rect::from_min_max(pos2(book_left, sheet.top()), sheet.max).shrink(14.0);
    let footer_height = 118.0 * theme.scale;
    let list = Rect::from_min_max(book.min, pos2(book.right(), book.bottom() - footer_height));
    ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
        if let Some(value) = notebook::show(ui, theme, play) {
            play.insert(&value);
        }
    });
    let footer = Rect::from_min_max(pos2(book.left(), list.bottom() + 8.0), book.max);
    ui.scope_builder(UiBuilder::new().max_rect(footer), |ui| {
        settings = controls(ui, theme, play, change);
    });

    let center = Rect::from_min_max(
        pos2(map_right, sheet.top()),
        pos2(book_left, sheet.bottom()),
    );
    let center = center.shrink2(vec2(18.0, 12.0));
    ui.scope_builder(UiBuilder::new().max_rect(center), |ui| {
        ui.set_clip_rect(center.expand2(vec2(6.0, 4.0)));
        if shell::show(ui, theme, play) {
            *change = Some(Change::OpenReport);
        }
    });
    settings
}

fn controls(
    ui: &mut Ui,
    theme: &Theme,
    play: &mut Play,
    change: &mut Option<Change>,
) -> (f32, bool) {
    let mut settings = (0.0, false);
    let colors = theme.colors;
    let area = ui.max_rect();
    ui.painter().hline(
        area.x_range(),
        area.top() - 4.0,
        Stroke::new(1.5, colors.ink),
    );
    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
    ui.label(
        RichText::new("F2 map, F3 notebook, F4 motion")
            .font(theme.label(14.0))
            .color(colors.mute),
    );
    ui.horizontal(|ui| {
        if button(ui, theme, "A-", false).clicked() {
            settings.0 = -0.1;
        }
        if button(ui, theme, "A+", false).clicked() {
            settings.0 = 0.1;
        }
        let motion = if theme.motion {
            "Motion on"
        } else {
            "Motion off"
        };
        if button(ui, theme, motion, false).clicked() {
            settings.1 = true;
        }
    });
    let leave = if play.confirm_leave {
        "Leave for good? (F10)"
    } else {
        "Leave run (F10)"
    };
    if button(ui, theme, leave, play.confirm_leave).clicked() {
        if play.confirm_leave {
            *change = Some(Change::ToTitle);
        }
        play.confirm_leave = true;
    }
    settings
}
