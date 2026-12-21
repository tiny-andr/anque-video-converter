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

/// Named families registered with egui. Latin text uses Segoe UI / Bahnschrift
/// / Cascadia Mono (all shipped with Windows); CJK falls through to Microsoft
/// YaHei or Yu Gothic depending on the interface language.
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

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, family("mono"))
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
    let mut latin_sb = Vec::new();
    if add_face(&mut defs, "segoe_sb", "seguisb.ttf", 0, FontTweak::default()) {
        latin_sb.push("segoe_sb".to_string());
    }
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
    if add_face(
        &mut defs,
        "bahn_semibold",
        "bahnschrift.ttf",
        0,
        with_coords(&[(b"wght", 540.0), (b"wdth", 100.0)]),
    ) {
        latin_sb.push("bahn_semibold".to_string());
    }
    // Keep a Latin regular ahead of the semibold list so symbol fallbacks work.
    latin_sb.extend(latin.iter().cloned());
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
        (TextStyle::Small, font(11.5)),
        (TextStyle::Body, font(13.5)),
        (TextStyle::Button, font(13.0)),
        (TextStyle::Heading, font_semibold(18.0)),
        (TextStyle::Monospace, font_mono(12.0)),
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