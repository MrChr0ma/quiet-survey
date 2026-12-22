//! Colours and fonts of the "field survey" look.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Stroke, Visuals,
};

/// Room kept around the sheet of paper.
pub const MARGIN: f32 = 14.0;
pub const TOP_HEIGHT: f32 = 74.0;

#[derive(Clone, Copy)]
pub struct Palette {
    /// Around the sheet.
    pub frame: Color32,
    pub frame_ink: Color32,
    pub frame_mute: Color32,
    pub sheet: Color32,
    pub ink: Color32,
    pub mute: Color32,
    pub line: Color32,
    pub output: Color32,
    pub error: Color32,
    pub accent: Color32,
    /// Highlighter: hover, selection, and lines worth noting.
    pub marker: Color32,
    pub detection_bar: Color32,
    pub time_bar: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const CALM: Palette = Palette {
    frame: rgb(0xDBE3E3),
    frame_ink: rgb(0x152C44),
    frame_mute: rgb(0x4C6170),
    sheet: rgb(0xF3F6F4),
    ink: rgb(0x152C44),
    mute: rgb(0x566B7A),
    line: rgb(0x9FB0B6),
    output: rgb(0x33495C),
    error: rgb(0xA8321A),
    accent: rgb(0x1F57A8),
    marker: rgb(0xF2B632),
    detection_bar: rgb(0xCF3F20),
    time_bar: rgb(0x1F57A8),
};

const ALERT: Palette = Palette {
    frame: rgb(0xECD9A6),
    frame_mute: rgb(0x635530),
    sheet: rgb(0xFBF3DC),
    mute: rgb(0x6B5C33),
    line: rgb(0xBDA873),
    output: rgb(0x4A4634),
    ..CALM
};

const HUNT: Palette = Palette {
    frame: rgb(0xB93A20),
    frame_ink: Color32::WHITE,
    frame_mute: rgb(0xFFE3DA),
    sheet: rgb(0xFBE9E0),
    mute: rgb(0x7C4433),
    line: rgb(0xC9917F),
    output: rgb(0x4F342C),
    detection_bar: rgb(0xF2B632),
    time_bar: Color32::WHITE,
    ..CALM
};

impl Palette {
    /// `mood` goes from 0 (calm) to 1 (alert) and 2 (hunt). Values in between
    /// blend two palettes, which makes the change visible but smooth.
    pub fn for_mood(mood: f32) -> Palette {
        if mood <= 1.0 {
            CALM.blend(&ALERT, mood)
        } else {
            ALERT.blend(&HUNT, mood - 1.0)
        }
    }

    fn blend(&self, other: &Palette, t: f32) -> Palette {
        let mix = |a: Color32, b: Color32| a.lerp_to_gamma(b, t.clamp(0.0, 1.0));
        Palette {
            frame: mix(self.frame, other.frame),
            frame_ink: mix(self.frame_ink, other.frame_ink),
            frame_mute: mix(self.frame_mute, other.frame_mute),
            sheet: mix(self.sheet, other.sheet),
            ink: mix(self.ink, other.ink),
            mute: mix(self.mute, other.mute),
            line: mix(self.line, other.line),
            output: mix(self.output, other.output),
            error: mix(self.error, other.error),
            accent: mix(self.accent, other.accent),
            marker: mix(self.marker, other.marker),
            detection_bar: mix(self.detection_bar, other.detection_bar),
            time_bar: mix(self.time_bar, other.time_bar),
        }
    }
}

/// Everything a drawing function needs to know about the look.
#[derive(Clone, Copy)]
pub struct Theme {
    pub colors: Palette,
    /// Text size chosen by the player. 1.0 is the default.
    pub scale: f32,
    pub motion: bool,
}

impl Theme {
    pub fn label(&self, size: f32) -> FontId {
        FontId::new(size * self.scale, FontFamily::Proportional)
    }

    pub fn strong(&self, size: f32) -> FontId {
        FontId::new(size * self.scale, FontFamily::Name("strong".into()))
    }

    pub fn mono(&self) -> FontId {
        FontId::new(14.0 * self.scale, FontFamily::Monospace)
    }

    pub fn mono_strong(&self) -> FontId {
        FontId::new(14.0 * self.scale, FontFamily::Name("mono-strong".into()))
    }

    /// Duration of an animation: nothing when the player turned motion off.
    pub fn seconds(&self, wanted: f32) -> f32 {
        if self.motion { wanted } else { 0.0 }
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mono: &[u8] = include_bytes!("../assets/fonts/SplineSansMono-Variable.ttf");
    // The mono font is a variable one: a single file holds every weight.
    let weight = |value: f32| FontTweak {
        coords: egui::epaint::text::VariationCoords::new([(b"wght", value)]),
        ..Default::default()
    };
    let files = [
        (
            "barlow",
            FontData::from_static(include_bytes!(
                "../assets/fonts/BarlowSemiCondensed-Medium.ttf"
            )),
            FontFamily::Proportional,
        ),
        (
            "barlow-bold",
            FontData::from_static(include_bytes!(
                "../assets/fonts/BarlowSemiCondensed-Bold.ttf"
            )),
            FontFamily::Name("strong".into()),
        ),
        (
            "spline",
            FontData::from_static(mono).tweak(weight(400.0)),
            FontFamily::Monospace,
        ),
        (
            "spline-bold",
            FontData::from_static(mono).tweak(weight(600.0)),
            FontFamily::Name("mono-strong".into()),
        ),
    ];
    // The fonts of egui stay behind ours, for characters ours do not have.
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (name, data, family) in files {
        fonts.font_data.insert(name.to_string(), Arc::new(data));
        let list = fonts.families.entry(family).or_insert(fallback.clone());
        list.insert(0, name.to_string());
    }
    ctx.set_fonts(fonts);
}

/// Passes our colours to the few egui parts we keep: text fields, selection and
/// scroll bars.
pub fn apply(ctx: &egui::Context, theme: &Theme) {
    let colors = theme.colors;
    let mut visuals = Visuals::light();
    visuals.override_text_color = Some(colors.ink);
    visuals.panel_fill = colors.frame;
    visuals.extreme_bg_color = colors.sheet;
    visuals.selection.bg_fill = colors.marker.gamma_multiply(0.6);
    visuals.selection.stroke = Stroke::new(1.0, colors.ink);
    visuals.text_cursor.stroke = Stroke::new(2.5, colors.accent);
    // A blinking cursor would redraw the window for nothing.
    visuals.text_cursor.blink = false;
    for state in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        state.bg_fill = colors.line;
        state.fg_stroke = Stroke::new(1.0, colors.mute);
    }
    if ctx.global_style().visuals != visuals {
        ctx.global_style_mut(|style| style.visuals = visuals);
    }
}
