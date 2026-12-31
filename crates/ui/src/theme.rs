//! Runtime palettes: Dark (Sonar-like), Light, Catppuccin Mocha / Latte, and custom JSON themes from
//! `%APPDATA%\open-gg\themes\<name>.json`: `{"base": "dark", "colors": {"accent": "#ff8800", ...}}`
//! (any `Palette` field name, plus `game`, `chat`, `media`, `aux`, `mic`).
use egui::{Color32, CornerRadius, Stroke, Visuals};
use ogg_core::Channel;
use std::cell::Cell;
use std::path::PathBuf;

/// The logo's middle orange (assets/logo.svg), used for the "GG" wordmark in every theme.
pub const BRAND: Color32 = Color32::from_rgb(255, 138, 30);

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32, pub sidebar: Color32, pub panel: Color32, pub panel2: Color32, pub well: Color32, pub line: Color32,
    pub text: Color32, pub dim: Color32, pub accent: Color32, pub warn: Color32, pub danger: Color32, pub ok: Color32,
    pub channels: [Color32; 5],
    pub bands: [Color32; 10],
}

const fn rgb(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

const SONAR_BANDS: [Color32; 10] = [rgb(0x9b5cff), rgb(0xffa53a), rgb(0x5a67f5), rgb(0xb6f03a), rgb(0xff4f9a), rgb(0x1fd1b0), rgb(0x3ae0f0), rgb(0x2ea7ff), rgb(0xff5555), rgb(0xff7a45)];

pub const DARK: Palette = Palette {
    dark: true,
    bg: rgb(0x1c2026), sidebar: rgb(0x16191e), panel: rgb(0x262b33), panel2: rgb(0x2e343d), well: rgb(0x20242b), line: rgb(0x383f4a),
    text: rgb(0xd5dbe3), dim: rgb(0x8a94a3), accent: rgb(0x5a67f5), warn: rgb(0xf5b03a), danger: rgb(0xff5c5c), ok: rgb(0x1fd1b0),
    channels: [rgb(0x1fd1b0), rgb(0x2ea7ff), rgb(0xff4f9a), rgb(0x9b5cff), rgb(0xffa53a)],
    bands: SONAR_BANDS,
};
pub const LIGHT: Palette = Palette {
    dark: false,
    bg: rgb(0xe8efed), sidebar: rgb(0xe8efed), panel: rgb(0xffffff), panel2: rgb(0xf1f5f4), well: rgb(0xcfdbd7), line: rgb(0xcfdbd7),
    text: rgb(0x14211e), dim: rgb(0x4d5e59), accent: rgb(0x0b5d52), warn: rgb(0x7a4a00), danger: rgb(0xb3261e), ok: rgb(0x0d6b3e),
    channels: [rgb(0x0b7a68), rgb(0x1765b0), rgb(0xb32a6b), rgb(0x6b3fc4), rgb(0xa65300)],
    bands: [rgb(0x6b3fc4), rgb(0xa65300), rgb(0x1765b0), rgb(0x3d7a00), rgb(0xb32a6b), rgb(0x0b7a68), rgb(0x00738a), rgb(0x8a5a00), rgb(0xb3261e), rgb(0xa23b00)],
};
pub const MOCHA: Palette = Palette {
    dark: true,
    bg: rgb(0x1e1e2e), sidebar: rgb(0x181825), panel: rgb(0x26263a), panel2: rgb(0x313244), well: rgb(0x11111b), line: rgb(0x45475a),
    text: rgb(0xcdd6f4), dim: rgb(0xa6adc8), accent: rgb(0xcba6f7), warn: rgb(0xf9e2af), danger: rgb(0xf38ba8), ok: rgb(0xa6e3a1),
    channels: [rgb(0x94e2d5), rgb(0x89b4fa), rgb(0xf5c2e7), rgb(0xb4befe), rgb(0xfab387)],
    bands: [rgb(0xcba6f7), rgb(0xfab387), rgb(0x89b4fa), rgb(0xa6e3a1), rgb(0xf5c2e7), rgb(0x94e2d5), rgb(0x89dceb), rgb(0x74c7ec), rgb(0xf38ba8), rgb(0xeba0ac)],
};
pub const LATTE: Palette = Palette {
    dark: false,
    bg: rgb(0xeff1f5), sidebar: rgb(0xe6e9ef), panel: rgb(0xf7f8fb), panel2: rgb(0xdce0e8), well: rgb(0xccd0da), line: rgb(0xbcc0cc),
    text: rgb(0x4c4f69), dim: rgb(0x6c6f85), accent: rgb(0x8839ef), warn: rgb(0xdf8e1d), danger: rgb(0xd20f39), ok: rgb(0x40a02b),
    channels: [rgb(0x179299), rgb(0x1e66f5), rgb(0xea76cb), rgb(0x7287fd), rgb(0xfe640b)],
    bands: [rgb(0x8839ef), rgb(0xfe640b), rgb(0x1e66f5), rgb(0x40a02b), rgb(0xea76cb), rgb(0x179299), rgb(0x04a5e5), rgb(0x209fb5), rgb(0xd20f39), rgb(0xe64553)],
};

/// (setting id, display name) of the built-in themes.
pub const BUILTIN: [(&str, &str, Palette); 4] = [("dark", "Dark", DARK), ("light", "Light", LIGHT), ("mocha", "Catppuccin Mocha", MOCHA), ("latte", "Catppuccin Latte", LATTE)];

thread_local! { static CUR: Cell<Palette> = const { Cell::new(DARK) }; }

/// The palette in use (UI thread).
pub fn pal() -> Palette { CUR.with(|c| c.get()) }

pub fn themes_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_else(|| ".".into())).join(r"open-gg\themes")
}

/// Names of custom themes (file stems) in the themes folder.
pub fn custom_themes() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(themes_dir()) else { return Vec::new() };
    let mut v: Vec<String> = rd.filter_map(|e| { let p = e.ok()?.path(); if p.extension()? != "json" { return None; } Some(p.file_stem()?.to_string_lossy().into_owned()) }).collect();
    v.sort();
    v
}

fn hex(s: &str) -> Option<Color32> {
    let s = s.trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).ok()?;
    match s.len() { 6 => Some(rgb(v)), 8 => Some(Color32::from_rgba_unmultiplied((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8)), _ => None }
}

/// Parses a custom theme; unknown keys and bad colors are ignored so a typo never breaks the window.
pub fn parse_custom(json: &str) -> Palette {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let base = v.get("base").and_then(|b| b.as_str()).unwrap_or("dark");
    let mut p = BUILTIN.iter().find(|(id, ..)| *id == base).map_or(DARK, |b| b.2);
    if let Some(c) = v.get("colors").and_then(|c| c.as_object()) {
        for (k, val) in c {
            let Some(col) = val.as_str().and_then(hex) else { continue };
            let slot = match k.as_str() {
                "bg" => &mut p.bg, "sidebar" => &mut p.sidebar, "panel" => &mut p.panel, "panel2" => &mut p.panel2, "well" => &mut p.well,
                "line" => &mut p.line, "text" => &mut p.text, "dim" => &mut p.dim, "accent" => &mut p.accent, "warn" => &mut p.warn,
                "danger" => &mut p.danger, "ok" => &mut p.ok,
                "game" => &mut p.channels[0], "chat" => &mut p.channels[1], "media" => &mut p.channels[2], "aux" => &mut p.channels[3], "mic" => &mut p.channels[4],
                _ => continue,
            };
            *slot = col;
        }
    }
    p
}

/// The palette for a settings value ("dark", "light", "mocha", "latte", "custom:<stem>").
pub fn resolve(setting: &str) -> Palette {
    if let Some(stem) = setting.strip_prefix("custom:") {
        return std::fs::read_to_string(themes_dir().join(format!("{stem}.json"))).map_or(DARK, |s| parse_custom(&s));
    }
    BUILTIN.iter().find(|(id, ..)| *id == setting).map_or(DARK, |b| b.2)
}

/// Writes an example theme the first time the folder is opened, so users have something to copy.
pub fn ensure_example() {
    let d = themes_dir();
    let f = d.join("example.json");
    if f.exists() { return; }
    let _ = std::fs::create_dir_all(&d);
    let _ = std::fs::write(f, "{\n  \"base\": \"dark\",\n  \"colors\": {\n    \"accent\": \"#ff8a3d\",\n    \"bg\": \"#15171c\",\n    \"panel\": \"#20242c\",\n    \"game\": \"#3ddc97\"\n  }\n}\n");
}

/// Text color on an accent fill: dark on pastel accents (Catppuccin), white otherwise.
pub fn on_accent(p: Palette) -> Color32 { on_fill(p.accent) }

/// Readable text or icon color on a solid `fill`.
pub fn on_fill(fill: Color32) -> Color32 {
    let [r, g, b, _] = fill.to_array();
    if 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 140.0 { rgb(0x14211e) } else { Color32::WHITE }
}

pub fn channel(c: Channel) -> Color32 {
    let p = pal();
    p.channels[match c { Channel::Game => 0, Channel::Chat => 1, Channel::Media => 2, Channel::Aux => 3, Channel::Mic => 4 }]
}

pub fn fonts(ctx: &egui::Context) {
    let mut setup = fastframe_fonts::FontSetup::default()
        .weights(&[fastframe_fonts::Weight::Regular, fastframe_fonts::Weight::SemiBold, fastframe_fonts::Weight::Bold])
        .monospace(fastframe_fonts::Monospace::System)
        .system_fallbacks(false); // Segoe UI covers Turkish; skipping fallbacks saves memory
    // Only the symbol font, for ★ ☆ ⋯ ⚡ ⚠ ✕ ● ▪.
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
    if let Ok(bytes) = std::fs::read(PathBuf::from(&windir).join(r"Fonts\seguisym.ttf")) {
        setup = setup.companion("symbols", std::sync::Arc::new(egui::FontData::from_owned(bytes)));
    }
    let mut fonts = setup.definitions();
    // Windows 11 would hand us the variable face, which carries little hinting; the static files are hinted for
    // screens and read sharp at 100%.
    for (key, file) in [(fastframe_fonts::INTER_REGULAR, "segoeui.ttf"), (fastframe_fonts::Weight::SemiBold.name(), "seguisb.ttf"), (fastframe_fonts::Weight::Bold.name(), "segoeuib.ttf")] {
        if !fonts.font_data.contains_key(key) { continue; }
        if let Ok(bytes) = std::fs::read(PathBuf::from(&windir).join("Fonts").join(file)) {
            fonts.font_data.insert(key.to_owned(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        }
    }
    text_rendering().apply_to(&mut fonts);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        s.interaction.selectable_labels = false; // text must not swallow clicks meant for what is under it
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(16.0, 7.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.combo_width = 180.0;
        for (style, size) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Small, 13.0)] {
            s.text_styles.insert(style, egui::FontId::proportional(size));
        }
    });
}

/// A light tint of `c` over a card: selected rows, secondary buttons.
pub fn soft(c: Color32) -> Color32 { pal().panel.lerp_to_gamma(c, 0.17) }

/// Glyphs on whole pixels with stronger hinting: the platform default (sub-pixel positions, slight hinting)
/// reads as blurry on Windows screens, where native text is drawn sharp.
fn text_rendering() -> fastframe_text::TextRendering {
    let mut r = fastframe_text::detect();
    r.subpixel_positioning = false;
    r.hinting = fastframe_text::Hinting::Full;
    r
}

pub fn apply(ctx: &egui::Context, p: Palette) {
    CUR.with(|c| c.set(p));
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.extreme_bg_color = p.well;
    v.faint_bg_color = p.panel2;
    // No override_text_color: it would also paint selected labels, unreadable on pastel accents.
    v.override_text_color = None;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, on_accent(p));
    for (w, fill) in [(&mut v.widgets.inactive, p.panel2), (&mut v.widgets.hovered, p.panel2.lerp_to_gamma(p.line, 0.6)), (&mut v.widgets.active, p.accent), (&mut v.widgets.open, p.line)] {
        w.bg_fill = fill; w.weak_bg_fill = fill;
        w.corner_radius = CornerRadius::same(16);
        w.bg_stroke = Stroke::new(1.0, p.line);
    }
    v.widgets.inactive.fg_stroke.color = p.text;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    v.widgets.noninteractive.fg_stroke.color = p.text;
    v.widgets.hovered.fg_stroke.color = p.text;
    v.widgets.open.fg_stroke.color = p.text;
    v.widgets.active.fg_stroke.color = on_accent(p);
    v.window_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, p.line);
    v.menu_corner_radius = CornerRadius::same(8);
    text_rendering().apply_to_visuals(&mut v);
    let theme = if p.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_visuals_of(theme, v);
    ctx.set_theme(theme);
}

pub fn bold(size: f32) -> egui::FontId { fastframe_fonts::Weight::Bold.font_id(size) }
pub fn semi(size: f32) -> egui::FontId { fastframe_fonts::Weight::SemiBold.font_id(size) }

#[cfg(test)]
mod tests {
    #[test]
    fn custom_theme_overrides_and_ignores_garbage() {
        let p = super::parse_custom(r##"{"base":"latte","colors":{"accent":"#102030","game":"#ABCDEF","bogus":"#000000","text":"nope"}}"##);
        assert_eq!(p.accent, egui::Color32::from_rgb(0x10, 0x20, 0x30));
        assert_eq!(p.channels[0], egui::Color32::from_rgb(0xab, 0xcd, 0xef));
        assert_eq!(p.text, super::LATTE.text);
        assert!(!p.dark);
        assert!(super::parse_custom("not json") == super::DARK);
    }
}
