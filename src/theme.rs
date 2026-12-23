//! Visual world: a photographer's darkroom after hours.
//!
//! Lamp-black warm ground, safelight amber for everything that is live or
//! chosen, photographic-paper white for type, celadon for finished prints and
//! coral for a spoiled one. The light theme is the same room at daylight.

use eframe::egui::{
    self,
    epaint::text::{HintingTarget, SmoothHinting, VariationCoords},
    Color32, FontData, FontDefinitions, FontFamily, FontId, FontTweak, TextStyle,
};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    Dark,
    Light,
}

impl ThemeKind {
    pub fn key(self) -> &'static str {
        match self {
            ThemeKind::Dark => "dark",
            ThemeKind::Light => "light",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "dark" => Some(ThemeKind::Dark),
            "light" => Some(ThemeKind::Light),
            _ => None,
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            ThemeKind::Dark => ThemeKind::Light,
            ThemeKind::Light => ThemeKind::Dark,
        }
    }

    pub fn egui_theme(self) -> egui::Theme {
        match self {
            ThemeKind::Dark => egui::Theme::Dark,
            ThemeKind::Light => egui::Theme::Light,
        }
    }
}

/// User-selectable interface magnification. The three presets are anchored to
/// the standard layout; larger presets magnify the entire composition (type,
/// icons, controls, spacing and strokes) instead of inflating text inside
/// boxes sized for the old type. Scaling is relative to the native monitor
/// DPI, so Windows display scaling and this preference multiply as expected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiScale {
    #[default]
    Standard,
    Large,
    ExtraLarge,
}

impl UiScale {
    /// Ordered as presented in the settings segmented control.
    pub const ALL: [UiScale; 3] = [UiScale::Standard, UiScale::Large, UiScale::ExtraLarge];

    /// Stable value stored in the per-user settings file.
    pub fn key(self) -> &'static str {
        match self {
            UiScale::Standard => "standard",
            UiScale::Large => "large",
            UiScale::ExtraLarge => "extra_large",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "standard" => Some(UiScale::Standard),
            "large" => Some(UiScale::Large),
            "extra_large" => Some(UiScale::ExtraLarge),
            _ => None,
        }
    }

    /// Egui zoom relative to the standard layout. 125% and 150% are familiar
    /// display-scaling steps; Standard stays exactly 1.0 so existing users
    /// keep the pixel-for-pixel rendering they already have.
    pub fn factor(self) -> f32 {
        match self {
            UiScale::Standard => 1.0,
            UiScale::Large => 1.25,
            UiScale::ExtraLarge => 1.5,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            UiScale::Standard => "ui_scale_standard",
            UiScale::Large => "ui_scale_large",
            UiScale::ExtraLarge => "ui_scale_extra_large",
        }
    }
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub dark: bool,
    /// Window ground behind the queue.
    pub bg: Color32,
    /// Tinted top bar, lit like the wall under a safelight.
    pub bar: Color32,
    /// Output-settings sidebar: a second neutral layer, slightly lifted.
    pub panel: Color32,
    /// Queue surface / cards.
    pub surface: Color32,
    /// Recessed wells: inputs, progress tracks, log paper.
    pub well: Color32,
    /// Bottom transport bar, the darkest band in the room.
    pub footer: Color32,
    /// Neutral button and hover fills.
    pub raised: Color32,
    pub raised_hover: Color32,
    pub pressed: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub disabled: Color32,
    /// Safelight amber: primary action, selection, live state.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub on_accent: Color32,
    /// Amber used as text/icon colour on the ground.
    pub accent_text: Color32,
    pub accent_tint: Color32,
    pub accent_tint_hi: Color32,
    pub accent_border: Color32,
    /// Warm oxide label colour for the target-format card.
    pub label_bg_top: Color32,
    pub label_bg_bottom: Color32,
    pub label_border: Color32,
    pub label_text: Color32,
    pub label_dim: Color32,
    /// Finished print.
    pub success: Color32,
    pub success_tint: Color32,
    pub success_border: Color32,
    /// Spoiled print.
    pub danger: Color32,
    pub danger_tint: Color32,
    pub danger_border: Color32,
    pub scroll_thumb: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
    pub tooltip_bg: Color32,
}

pub fn palette(kind: ThemeKind) -> Palette {
    match kind {
        ThemeKind::Dark => Palette {
            dark: true,
            bg: rgb(0x14100E),
            bar: rgb(0x1E1512),
            panel: rgb(0x1B1613),
            surface: rgb(0x1C1714),
            well: rgb(0x110E0C),
            footer: rgb(0x100D0B),
            raised: rgb(0x261F1A),
            raised_hover: rgb(0x322821),
            pressed: rgb(0x1F1916),
            line: rgb(0x2E2620),
            line_strong: rgb(0x46392F),
            text: rgb(0xF4EBDC),
            muted: rgb(0xB6A897),
            faint: rgb(0x9F9284),
            disabled: rgb(0x928579),
            accent: rgb(0xFFAE5C),
            accent_hover: rgb(0xFFC07D),
            accent_pressed: rgb(0xEA9845),
            on_accent: rgb(0x221304),
            accent_text: rgb(0xFFBC73),
            accent_tint: rgb(0x35261A),
            accent_tint_hi: rgb(0x46311F),
            accent_border: rgb(0xA3692F),
            label_bg_top: rgb(0x3A1E14),
            label_bg_bottom: rgb(0x28150F),
            label_border: rgb(0x5A2D1D),
            label_text: rgb(0xFFC27E),
            label_dim: rgb(0xE6C3A0),
            success: rgb(0x93D9AB),
            success_tint: rgb(0x1A2B22),
            success_border: rgb(0x325A45),
            danger: rgb(0xFF8E7E),
            danger_tint: rgb(0x351B17),
            danger_border: rgb(0x7C3B31),
            scroll_thumb: rgb(0x3A3029),
            row_hover: rgb(0x211B17),
            row_selected: rgb(0x2A2019),
            tooltip_bg: rgb(0x2A221C),
        },
        ThemeKind::Light => Palette {
            dark: false,
            bg: rgb(0xEDEAE3),
            bar: rgb(0xF7F3EC),
            panel: rgb(0xF3EEE6),
            surface: rgb(0xFBF9F4),
            well: rgb(0xE9E3D9),
            footer: rgb(0xE4DED3),
            raised: rgb(0xFBF9F4),
            raised_hover: rgb(0xF1EADF),
            pressed: rgb(0xE5DDD0),
            line: rgb(0xDAD1C3),
            line_strong: rgb(0xBFB19F),
            text: rgb(0x241B15),
            muted: rgb(0x5D5146),
            faint: rgb(0x695B4F),
            disabled: rgb(0x716357),
            accent: rgb(0xEC9A44),
            accent_hover: rgb(0xF4A856),
            accent_pressed: rgb(0xD8873A),
            on_accent: rgb(0x241404),
            accent_text: rgb(0x914510),
            accent_tint: rgb(0xFBE7CE),
            accent_tint_hi: rgb(0xF7D9B4),
            accent_border: rgb(0xC97E35),
            label_bg_top: rgb(0x8A3A24),
            label_bg_bottom: rgb(0x6A2A1A),
            label_border: rgb(0x9C4A30),
            label_text: rgb(0xFFF0DC),
            label_dim: rgb(0xF2CDB0),
            success: rgb(0x1E7650),
            success_tint: rgb(0xDDF0E3),
            success_border: rgb(0x93C9A9),
            danger: rgb(0xAB2A20),
            danger_tint: rgb(0xF9E1DB),
            danger_border: rgb(0xDDA096),
            scroll_thumb: rgb(0xC9BDAD),
            row_hover: rgb(0xF4EEE4),
            row_selected: rgb(0xFCEEDC),
            tooltip_bg: rgb(0x2B2019),
        },
    }
}

// ------------------------------------------------------------------ typography

/// The interface type scale, in logical points. Every painted string picks a
/// step from this ladder instead of inventing its own fractional size. The
/// steps are whole numbers so text stays on whole pixels at 100% scale.
///
/// Hierarchy comes from a small set of sizes and two weights: regular for
/// almost everything, semibold only for page/section titles, item names and
/// live status headlines. Badges, chips, units, secondary actions and small
/// section labels stay regular and are distinguished by colour, fill or size.
pub mod scale {
    /// Badges, chips, units, tertiary one-line annotations.
    pub const MICRO: f32 = 11.0;
    /// Captions, helper text, metadata lines, compact status labels.
    pub const CAPTION: f32 = 12.0;
    /// Compact controls: segmented options, tool buttons, menu descriptions.
    pub const COMPACT: f32 = 13.0;
    /// Body text, list names, dialog copy and dialog actions.
    pub const BODY: f32 = 14.0;
    /// Page/section titles, the main transport action, large timecodes.
    pub const HEADING: f32 = 16.0;
    /// Dialog titles and the full empty-state title.
    pub const TITLE: f32 = 18.0;
    /// Brand wordmark and the full-window drop prompt.
    pub const DISPLAY: f32 = 21.0;
    /// The selecting template card and the large live readouts.
    pub const READOUT: f32 = 26.0;

    /// Explicit leading for soft-wrapped paragraphs. egui otherwise derives
    /// row height from font metrics; pinning it keeps wrapped text airy and
    /// vertically rhythmic. Values are chosen to sit on whole logical pixels.
    pub const LINE_CAPTION: f32 = 18.0;
    pub const LINE_BODY: f32 = 22.0;
    /// Logs and raw technical detail stay compact, but no longer cramped.
    pub const LINE_CODE: f32 = 18.0;
}

/// Named families registered with egui. Latin text uses Segoe UI / Cascadia
/// Mono (shipped with Windows); CJK falls through to Microsoft YaHei or Yu
/// Gothic depending on the interface language.
///
/// Each family has one job:
/// - `FontFamily::Proportional`: regular UI and body text.
/// - `semibold`: true UI emphasis for titles, names and key statuses only.
/// - `display`: Bahnschrift, reserved for the wordmark, the selecting template
///   card, the drop prompt and other large static display copy. Never for
///   small labels, badges or live-updating numbers.
/// - `readout`: Segoe UI Bold, whose default figures are tabular. Used for
///   numbers that change while the user watches so their width never jitters.
/// - `mono`: Cascadia Mono, reserved for logs, raw tool output, timecodes and
///   other literal machine text.
pub fn family(name: &str) -> FontFamily {
    FontFamily::Name(Arc::from(name))
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, family("semibold"))
}

pub fn font_display(size: f32) -> FontId {
    FontId::new(size, family("display"))
}

/// Tabular figures by default (Segoe UI Bold). Use only for numeric readouts
/// that change in place: progress percentages, countdowns and elapsed time.
pub fn font_readout(size: f32) -> FontId {
    FontId::new(size, family("readout"))
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, family("mono"))
}

/// Lay out soft-wrapped text with an explicit line height from [`scale`].
/// Both height measurement and painting must call this for the same string so
/// dynamic panels reserve exactly the rows they draw.
pub fn layout_wrapped(
    painter: &egui::Painter,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    wrap_width: f32,
    line_height: f32,
) -> Arc<egui::Galley> {
    let mut format = egui::text::TextFormat::simple(font, color);
    format.line_height = Some(line_height);
    let mut job = egui::text::LayoutJob::simple_format(text.into(), format);
    job.wrap.max_width = wrap_width;
    painter.layout_job(job)
}

fn fonts_dir() -> std::path::PathBuf {
    std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

fn read_font(file: &str) -> Option<Vec<u8>> {
    let path = fonts_dir().join(file);
    std::fs::read(path).ok()
}

/// Hinting for the interface faces, matching FreeType's standard "smooth"
/// target. egui 0.38's stock target keeps the ClearType-era symmetric rendering
/// bit and skips horizontal grid-fitting. Microsoft's UI fonts (Segoe UI,
/// YaHei) respond by widening horizontal stems, which an analytic greyscale
/// rasteriser shows as lumpy, fuzzy strokes. Turning symmetric rendering off
/// and letting the hinter fit both axes gives stems an even weight at 100% DPI,
/// without the blur of switching hinting off altogether.
fn interface_tweak(mut tweak: FontTweak) -> FontTweak {
    tweak.hinting = Some(true);
    tweak.hinting_target = HintingTarget::Smooth(SmoothHinting {
        light: false,
        symmetric_rendering: false,
        preserve_linear_metrics: false,
    });
    tweak
}

fn add_face(defs: &mut FontDefinitions, name: &str, file: &str, index: u32, tweak: FontTweak) -> bool {
    match read_font(file) {
        Some(bytes) => {
            let mut data = FontData::from_owned(bytes);
            data.index = index;
            data.tweak = interface_tweak(tweak);
            defs.font_data.insert(name.to_string(), Arc::new(data));
            true
        }
        None => false,
    }
}

fn with_coords(coords: &[(&[u8; 4], f32)]) -> FontTweak {
    let mut tweak = FontTweak::default();
    tweak.coords = VariationCoords::new(coords.iter().map(|(tag, v)| (*tag, *v)));
    tweak
}

/// Install the interface fonts for a given UI language. CJK fallbacks are put
/// in the language's own reading order so kanji take Japanese shapes in the
/// Japanese UI and simplified shapes in the Chinese one.
pub fn install_fonts(ctx: &egui::Context, lang: crate::i18n::Lang) {
    use crate::i18n::Lang;
    let mut defs = FontDefinitions::default();
    defs.font_data.clear();
    defs.families.clear();

    let mut latin = Vec::new();
    if add_face(&mut defs, "segoe", "segoeui.ttf", 0, FontTweak::default()) {
        latin.push("segoe".to_string());
    }
    // Emphasis is Segoe UI Semibold across the whole Latin interface. Earlier
    // versions led this list with Bahnschrift at weight 540, which made Latin
    // labels look lighter than the YaHei Bold used for their Chinese peers in
    // the very same string. Bahnschrift now has a single display-only role.
    let mut latin_sb = Vec::new();
    if add_face(&mut defs, "segoe_sb", "seguisb.ttf", 0, FontTweak::default()) {
        latin_sb.push("segoe_sb".to_string());
    }
    // Keep Latin regular behind semibold so symbols and rare glyphs fall back.
    latin_sb.extend(latin.iter().cloned());
    // Segoe UI Bold is the readout face: its default digits are tabular,
    // unlike Segoe UI Semibold and Bahnschrift, which default to proportional
    // figures. epaint does not expose an OpenType feature switch, so the face
    // itself has to guarantee stable widths for live numbers.
    let mut latin_readout = Vec::new();
    if add_face(&mut defs, "segoe_bold", "segoeuib.ttf", 0, FontTweak::default()) {
        latin_readout.push("segoe_bold".to_string());
    }
    latin_readout.extend(latin.iter().cloned());
    let mut display = Vec::new();
    if add_face(
        &mut defs,
        "bahn_display",
        "bahnschrift.ttf",
        0,
        with_coords(&[(b"wght", 620.0), (b"wdth", 100.0)]),
    ) {
        display.push("bahn_display".to_string());
    }
    let mut mono = Vec::new();
    if add_face(&mut defs, "cascadia", "CascadiaMono.ttf", 0, FontTweak::default()) {
        mono.push("cascadia".to_string());
    }
    if mono.is_empty() && add_face(&mut defs, "consola", "consola.ttf", 0, FontTweak::default()) {
        mono.push("consola".to_string());
    }
    // Windows' color emoji face, used only as a last-resort fallback for the
    // thumbs-up recommendation mark. epaint 0.38 rasterizes its COLR glyph in
    // colour, which the custom interface faces above cannot do themselves.
    let mut emoji = Vec::new();
    if add_face(&mut defs, "segoe_emoji", "seguiemj.ttf", 0, FontTweak::default()) {
        emoji.push("segoe_emoji".to_string());
    }

    // CJK faces: (name, regular file, bold file). msyh.ttc face 0 is Microsoft
    // YaHei; YuGoth*.ttc face 0 is Yu Gothic.
    let zh = ("cjk_zh", "msyh.ttc", "msyhbd.ttc");
    let ja = ("cjk_ja", "YuGothM.ttc", "YuGothB.ttc");
    let order: [(&str, &str, &str); 2] = match lang {
        Lang::Ja => [ja, zh],
        _ => [zh, ja],
    };
    let mut cjk_regular = Vec::new();
    let mut cjk_bold = Vec::new();
    for (name, regular, bold) in order {
        let reg_name = format!("{name}_r");
        if add_face(&mut defs, &reg_name, regular, 0, FontTweak::default()) {
            cjk_regular.push(reg_name);
        }
        let bold_name = format!("{name}_b");
        if add_face(&mut defs, &bold_name, bold, 0, FontTweak::default()) {
            cjk_bold.push(bold_name);
        }
    }

    let families: &[(&str, Vec<String>)] = &[
        ("proportional", {
            let mut v = latin.clone();
            v.extend(cjk_regular.iter().cloned());
            v.extend(emoji.iter().cloned());
            v
        }),
        ("semibold", {
            let mut v = latin_sb.clone();
            v.extend(cjk_bold.iter().cloned());
            v.extend(cjk_regular.iter().cloned());
            v.extend(emoji.iter().cloned());
            v
        }),
        ("display", {
            let mut v = display.clone();
            v.extend(cjk_bold.iter().cloned());
            v.extend(cjk_regular.iter().cloned());
            v.extend(emoji.iter().cloned());
            v
        }),
        ("readout", {
            let mut v = latin_readout.clone();
            v.extend(cjk_regular.iter().cloned());
            v.extend(emoji.iter().cloned());
            v
        }),
        ("mono", {
            let mut v = mono.clone();
            v.extend(cjk_regular.iter().cloned());
            v.extend(emoji.iter().cloned());
            v
        }),
    ];
    for (name, list) in families {
        if list.is_empty() {
            continue;
        }
        defs.families.insert(family(name), list.clone());
        if *name == "proportional" {
            defs.families.insert(FontFamily::Proportional, list.clone());
        }
        if *name == "mono" {
            defs.families.insert(FontFamily::Monospace, list.clone());
        }
    }
    if !defs.families.contains_key(&FontFamily::Proportional) {
        defs.families.insert(FontFamily::Proportional, vec![]);
    }
    if !defs.families.contains_key(&FontFamily::Monospace) {
        defs.families.insert(FontFamily::Monospace, vec![]);
    }
    ctx.set_fonts(defs);
}

/// Global egui style so stock widgets (text edits, tooltips, menus, modal)
/// inherit the darkroom palette. Custom-painted widgets read `Palette`
/// directly.
pub fn install_style(ctx: &egui::Context, kind: ThemeKind) {
    let p = palette(kind);
    ctx.set_theme(kind.egui_theme());
    let mut style = (*ctx.global_style()).clone();
    style.text_styles = BTreeMap::from([
        (TextStyle::Small, font(scale::MICRO)),
        (TextStyle::Body, font(scale::BODY)),
        (TextStyle::Button, font(scale::BODY)),
        (TextStyle::Heading, font_semibold(scale::TITLE)),
        (TextStyle::Monospace, font_mono(scale::CAPTION)),
    ]);
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size = egui::vec2(32.0, 28.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;

    let v = &mut style.visuals;
    v.dark_mode = p.dark;
    v.override_text_color = None;
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = egui::Stroke::new(1.0, p.line_strong);
    v.window_corner_radius = egui::CornerRadius::same(12);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    v.menu_corner_radius = egui::CornerRadius::same(8);
    v.extreme_bg_color = p.well;
    v.faint_bg_color = p.raised;
    v.selection.bg_fill = p.accent_tint_hi;
    v.selection.stroke = egui::Stroke::new(1.0, p.accent_text);
    v.hyperlink_color = p.accent_text;
    v.weak_text_color = Some(p.muted);
    v.warn_fg_color = p.accent_text;
    v.error_fg_color = p.danger;
    v.text_cursor = egui::style::TextCursorStyle {
        stroke: egui::Stroke::new(2.0, p.accent),
        preview: false,
        blink: true,
        on_duration: 0.5,
        off_duration: 0.5,
    };
    let r = egui::CornerRadius::same(6);
    v.widgets.noninteractive.bg_fill = p.surface;
    v.widgets.noninteractive.weak_bg_fill = p.surface;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, p.line);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, p.text);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.inactive.bg_fill = p.raised;
    v.widgets.inactive.weak_bg_fill = p.raised;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, p.line);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, p.text);
    v.widgets.inactive.corner_radius = r;
    v.widgets.hovered.bg_fill = p.raised_hover;
    v.widgets.hovered.weak_bg_fill = p.raised_hover;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, p.line_strong);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, p.text);
    v.widgets.hovered.corner_radius = r;
    v.widgets.active.bg_fill = p.pressed;
    v.widgets.active.weak_bg_fill = p.pressed;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0, p.accent_border);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, p.text);
    v.widgets.active.corner_radius = r;
    v.widgets.open.bg_fill = p.raised_hover;
    v.widgets.open.weak_bg_fill = p.raised_hover;
    v.widgets.open.bg_stroke = egui::Stroke::new(1.0, p.line_strong);
    v.widgets.open.fg_stroke = egui::Stroke::new(1.0, p.text);
    v.widgets.open.corner_radius = r;
    style.interaction.tooltip_delay = 0.35;
    let visuals = v.clone();
    ctx.set_global_style(style);
    ctx.set_visuals_of(kind.egui_theme(), visuals);
}
#[cfg(test)]
mod typography_tests {
    use super::*;

    #[test]
    fn interface_scale_is_three_anchored_presets_with_a_stable_round_trip() {
        assert_eq!(UiScale::default(), UiScale::Standard);
        assert_eq!(UiScale::ALL.map(|s| s.key()), ["standard", "large", "extra_large"]);
        assert_eq!(UiScale::ALL.map(|s| s.factor()), [1.0, 1.25, 1.5]);
        for scale in UiScale::ALL {
            assert_eq!(UiScale::from_key(scale.key()), Some(scale));
            assert_ne!(crate::i18n::tr(crate::i18n::Lang::Zh, scale.label_key()), "?");
        }
        for junk in ["", "Large", "125", "max", "huge"] {
            assert_eq!(UiScale::from_key(junk), None, "{junk:?} is not an offered preset");
        }
    }

    #[test]
    fn type_scale_is_a_short_whole_pixel_ladder() {
        let steps = [
            scale::MICRO,
            scale::CAPTION,
            scale::COMPACT,
            scale::BODY,
            scale::HEADING,
            scale::TITLE,
            scale::DISPLAY,
            scale::READOUT,
        ];
        assert_eq!(steps, [11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 21.0, 26.0]);
        for step in steps {
            assert_eq!(step.fract(), 0.0, "type sizes stay whole at 100% scale");
        }
        for pair in steps.windows(2) {
            assert!(pair[1] > pair[0], "the ladder is strictly increasing: {pair:?}");
        }
    }

    #[test]
    fn wrapped_text_tokens_keep_generous_whole_pixel_leading() {
        assert_eq!(scale::LINE_CAPTION, 18.0);
        assert_eq!(scale::LINE_BODY, 22.0);
        assert_eq!(scale::LINE_CODE, 18.0);
        // Body copy sits around 1.5× size; compact code/log rows get the same
        // breathing room at their smaller size.
        assert!((scale::LINE_BODY / scale::BODY - 1.5).abs() < 150.0 / 1400.0);
        assert_eq!(scale::LINE_CAPTION / scale::CAPTION, 1.5);
        assert_eq!(scale::LINE_CODE / scale::CAPTION, 1.5);
    }

    #[test]
    fn interface_scale_labels_fit_three_equal_segments_in_every_locale() {
        // Settings track: 240 pt wide, 3 pt inset, three equal cells. Keep
        // clear inner padding so no translated option touches its neighbours.
        let cell_w = (240.0 - 6.0) / UiScale::ALL.len() as f32;
        for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Zh, crate::i18n::Lang::Ja] {
            let ctx = egui::Context::default();
            install_fonts(&ctx, lang);
            let label_w = ctx.fonts_mut(|fonts| {
                let label = fonts.layout_no_wrap(crate::i18n::tr(lang, "settings_ui_scale").to_string(), font(scale::BODY), Color32::WHITE);
                (label.size().x, UiScale::ALL.map(|s| fonts.layout_no_wrap(crate::i18n::tr(lang, s.label_key()).to_string(), font(scale::CAPTION), Color32::WHITE).size().x))
            });
            // Left label ends well before the segmented track begins.
            assert!(label_w.0 <= 430.0 - 16.0 - 240.0 - 16.0 - 12.0, "{lang:?} row label {:?}", label_w.0);
            for (i, width) in label_w.1.iter().enumerate() {
                assert!(*width + 12.0 <= cell_w, "{lang:?} {:?} text {width} does not fit {cell_w} pt cell with padding", UiScale::ALL[i]);
            }
        }
    }

    #[test]
    fn right_click_setting_copy_fits_beside_its_switch_in_every_locale() {
        // 430 pt row: 16 pt left inset, a 38 pt switch ending 16 pt from the
        // right edge, and a 12 pt optical gap before the switch.
        let max_text_w = 430.0 - 16.0 - 38.0 - 16.0 - 12.0;
        for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Zh, crate::i18n::Lang::Ja] {
            let ctx = egui::Context::default();
            install_fonts(&ctx, lang);
            let (title_w, desc_w) = ctx.fonts_mut(|fonts| {
                let title = fonts.layout_no_wrap(crate::i18n::tr(lang, "settings_context_menu").to_string(), font(scale::BODY), Color32::WHITE);
                let desc = fonts.layout_no_wrap(crate::i18n::tr(lang, "settings_context_menu_desc").to_string(), font(scale::CAPTION), Color32::WHITE);
                (title.size().x, desc.size().x)
            });
            assert!(title_w <= max_text_w, "{lang:?} right-click menu title {title_w} collides with switch (max {max_text_w})");
            assert!(desc_w <= max_text_w, "{lang:?} right-click menu description {desc_w} collides with switch (max {max_text_w})");
        }
    }

    #[test]
    fn live_readout_face_has_tabular_digits_by_default() {
        let ctx = egui::Context::default();
        install_fonts(&ctx, crate::i18n::Lang::Zh);
        let mut widths = Vec::new();
        let mut exercised = false;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("readout-metrics-test")));
            for ch in '0'..='9' {
                let galley = painter.layout_no_wrap(ch.to_string(), font_readout(scale::READOUT), Color32::WHITE);
                let advance: f32 = galley.rows.iter().flat_map(|row| row.glyphs.iter()).map(|glyph| glyph.advance_width).sum();
                assert!(advance > 0.0, "digit {ch} was shaped with a real glyph");
                widths.push(advance);
            }
            exercised = true;
        });
        // Headless pass: no painter backend consumes the font-atlas upload.
        output.textures_delta.clear();
        assert!(exercised, "egui pass ran");
        let first = widths[0];
        for (digit, width) in widths.iter().enumerate() {
            assert!(
                (width - first).abs() < 0.001,
                "digit {digit} advances {width}px while 0 advances {first}px; live readouts must not jitter"
            );
        }
    }
}
