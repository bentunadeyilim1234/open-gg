//! Settings: language, theme gallery, startup and window, hotkeys and sounds, alerts, virtual driver.
use crate::theme::{self, bold, pal, semi, Palette};
use crate::widgets::*;
use crate::{setup, App};
use egui::{vec2, CornerRadius, Frame, RichText, Stroke, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{AppSettings, Backend};

fn row(app: &mut App, ui: &mut Ui, label: &str, hint: &str, get: fn(&mut AppSettings) -> &mut bool) {
    let mut v = *get(&mut app.snap.settings.clone());
    ui.horizontal(|ui| {
        if switch(ui, &mut v).changed() { app.set_settings(|s| *get(s) = v); }
        ui.vertical(|ui| {
            ui.label(RichText::new(label).font(semi(13.5)));
            if !hint.is_empty() { ui.label(RichText::new(hint).small().color(pal().dim)); }
        });
    });
    ui.add_space(6.0);
}

/// A clickable theme preview: background, panel and accent swatches.
pub fn theme_card(ui: &mut Ui, name: &str, p: Palette, selected: bool) -> bool {
    let r = Frame::new().fill(p.bg).corner_radius(CornerRadius::same(10)).inner_margin(10)
        .stroke(Stroke::new(2.0, if selected { pal().accent } else { pal().line }))
        .show(ui, |ui| ui.vertical(|ui| {
            ui.set_width(150.0);
            let (rect, _) = ui.allocate_exact_size(vec2(150.0, 46.0), egui::Sense::hover());
            let pt = ui.painter();
            pt.rect_filled(egui::Rect::from_min_size(rect.min, vec2(36.0, 46.0)), CornerRadius::same(4), p.sidebar);
            pt.rect_filled(egui::Rect::from_min_size(rect.min + vec2(42.0, 0.0), vec2(108.0, 46.0)), CornerRadius::same(4), p.panel);
            for (i, c) in p.channels.iter().enumerate() {
                pt.rect_filled(egui::Rect::from_min_size(rect.min + vec2(50.0 + i as f32 * 19.0, 30.0), vec2(14.0, 8.0)), CornerRadius::same(2), *c);
            }
            pt.rect_filled(egui::Rect::from_min_size(rect.min + vec2(50.0, 8.0), vec2(60.0, 8.0)), CornerRadius::same(2), p.accent);
            ui.label(RichText::new(name).font(semi(13.0)).color(p.text));
        })).response;
    r.interact(egui::Sense::click()).clicked()
}

pub fn theme_gallery(app: &mut App, ui: &mut Ui) {
    let cur = app.snap.settings.theme.clone();
    let mut all: Vec<(String, String, Palette)> = theme::BUILTIN.iter().map(|(id, name, p)| (id.to_string(), name.to_string(), *p)).collect();
    all.extend(theme::custom_themes().into_iter().map(|stem| { let id = format!("custom:{stem}"); let p = theme::resolve(&id); (id, stem, p) }));
    // Frames do not wrap in horizontal_wrapped, so rows are cut by hand (card = 174 px + 12 px gap).
    let per_row = (((ui.available_width() + 12.0) / 186.0) as usize).max(1);
    for row in all.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (id, name, p) in row {
                if theme_card(ui, name, *p, cur == *id) && cur != *id {
                    app.set_settings(|s| s.theme = id.clone());
                    if id.starts_with("custom:") { app.applied_theme_reset(); }
                }
            }
        });
    }
    ui.horizontal(|ui| {
        if ui.button(t("Open themes folder")).on_hover_text(t("Add a .json file there; see example.json")).clicked() {
            theme::ensure_example();
            let _ = std::process::Command::new("explorer").arg(theme::themes_dir()).spawn();
        }
        if ui.button(t("Reload themes")).clicked() { app.applied_theme_reset(); }
    });
}

pub fn language_picker(app: &mut App, ui: &mut Ui) {
    let cur = app.snap.settings.language.clone();
    ui.horizontal(|ui| {
        for (id, label) in [("system", t("System")), ("tr", "Türkçe".into()), ("en", "English".into())] {
            if ui.selectable_label(cur == id, label).clicked() && cur != id { app.set_settings(|s| s.language = id.into()); }
        }
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(t("Settings")).font(bold(22.0)));
    ui.add_space(10.0);
    card(ui, |ui| {
        header(ui, &t("Language"), None);
        language_picker(app, ui);
        ui.add_space(10.0);
        header(ui, &t("Theme"), None);
        theme_gallery(app, ui);
    });
    ui.add_space(12.0);
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, |ui| {
            header(ui, &t("Startup and window"), None);
            row(app, ui, &t("Start with Windows"), &t("Starts hidden in the tray."), |s| &mut s.autostart);
            row(app, ui, &t("Keep the window ready"), &t("Closing hides it, so the tray opens it instantly. Off: closing frees its memory."), |s| &mut s.keep_window_warm);
            row(app, ui, &t("Windows title bar"), &t("Uses Windows' own title bar instead of the built-in one."), |s| &mut s.native_titlebar);
            row(app, ui, &t("Low battery alert"), &t("A notification at 15%."), |s| &mut s.low_battery_alert);
        });
        let ui = &mut cols[1];
        card(ui, |ui| {
            header(ui, &t("Hotkeys"), None);
            row(app, ui, &t("Global hotkeys"), "", |s| &mut s.hotkeys);
            crate::hotkeys::show(app, ui);
        });
    });
    ui.add_space(12.0);
    card(ui, |ui| {
        header(ui, &t("Virtual audio driver"), None);
        let d = app.snap.driver.clone();
        ui.horizontal(|ui| {
            match d.backend {
                Backend::SonarVad => chip(ui, &t("SteelSeries Sonar driver"), pal().ok),
                Backend::VbCable => chip(ui, &t("VB-Audio Virtual Cable (single EQ)"), pal().warn),
                Backend::Missing => chip(ui, &t("Missing"), pal().danger),
            };
            if d.local_copy { chip(ui, &t("Local copy kept"), pal().dim); }
            if d.gg_driver { chip(ui, &t("GG installed"), pal().dim); }
        });
        ui.add_space(6.0);
        setup::backend_switch(app, ui);
        if ui.button(t("Driver setup…")).clicked() { app.setup = Some(setup::Wizard::only(setup::Step::Driver)); }
    });
}
