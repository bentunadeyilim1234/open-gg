//! About page (version, links, legal, updates) and the "new version" pill and dialog.
use crate::theme::{bold, pal, semi};
use crate::widgets::*;
use crate::{setup, App};
use egui::{CornerRadius, RichText, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{Request, UpdateInfo, UpdateState};

pub const REPO: &str = "https://github.com/bentunadeyilim1234/open-gg";

/// The newer release, unless the user chose "Later" for that version.
pub fn pending(app: &App) -> Option<UpdateInfo> {
    app.snap.update.clone().filter(|u| u.version != app.snap.settings.skipped_version)
}

/// The pill at the top of the content area; opens the update dialog.
pub fn pill(app: &mut App, ui: &mut Ui) {
    let Some(u) = pending(app) else { return };
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        let text = RichText::new(format!("⬆  {}", t("New version %{version} available").replace("%{version}", &format!("v{}", u.version))))
            .font(semi(13.0)).color(crate::theme::on_accent(pal()));
        if ui.add(egui::Button::new(text).fill(pal().accent).corner_radius(CornerRadius::same(14))).clicked() { app.update_open = true; }
    });
    ui.add_space(6.0);
}

/// GitHub release notes, simply: headings bold, bullets as dots, emphasis markers dropped.
fn notes(ui: &mut Ui, md: &str) {
    for line in md.lines() {
        let l = line.trim_end().replace("**", "").replace('`', "");
        let h = l.trim_start_matches('#');
        if h.len() < l.len() { ui.add_space(4.0); ui.label(RichText::new(h.trim()).font(bold(14.0))); }
        else if let Some(b) = l.trim_start().strip_prefix("- ").or_else(|| l.trim_start().strip_prefix("* ")) { ui.add(egui::Label::new(format!("•  {b}")).wrap()); }
        else if l.trim().is_empty() { ui.add_space(4.0); }
        else { ui.add(egui::Label::new(l).wrap()); }
    }
}

pub fn dialog(app: &mut App, ctx: &egui::Context) {
    if !app.update_open { return; }
    let Some(u) = pending(app) else { app.update_open = false; return };
    egui::Modal::new(egui::Id::unique("update")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new(t("OpenGG %{version} is available").replace("%{version}", &format!("v{}", u.version))).font(bold(18.0)));
        ui.label(RichText::new(t("You have %{version}.").replace("%{version}", &format!("v{}", env!("CARGO_PKG_VERSION")))).color(pal().dim));
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| notes(ui, &u.notes));
        ui.add_space(10.0);
        let busy = matches!(app.snap.update_state, UpdateState::Installing | UpdateState::Restarting);
        if busy { ui.horizontal(|ui| { ui.add(egui::Spinner::new()); ui.label(t("Downloading and installing… OpenGG restarts by itself.")); }); ui.add_space(6.0); }
        if let UpdateState::Failed(e) = &app.snap.update_state { ui.add(egui::Label::new(RichText::new(format!("{}: {e}", t("Update failed"))).color(pal().danger)).wrap()); ui.add_space(6.0); }
        ui.horizontal(|ui| {
            if let Some(a) = &u.asset_url {
                let b = egui::Button::new(RichText::new(t("Update and restart")).font(semi(14.0)).color(crate::theme::on_accent(pal()))).fill(pal().accent);
                if ui.add_enabled(!busy, b).clicked() { app.send(Request::InstallUpdate); }
                if ui.button(t("Download")).on_hover_text(t("Opens the zip in the browser, to install by hand.")).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(a)); }
            }
            if ui.button(t("Release page")).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(&u.url)); }
            if ui.button(t("Later")).on_hover_text(t("Hides this version; the next one shows again.")).clicked() {
                app.update_open = false;
                app.set_settings(|s| s.skipped_version = u.version.clone());
            }
            if ui.button(t("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) { app.update_open = false; }
        });
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        logo(ui, 40.0);
        ui.add_space(4.0);
        ui.label(RichText::new("Open").font(bold(28.0)));
        ui.add_space(-8.0);
        ui.label(RichText::new("GG").font(bold(28.0)).color(crate::theme::BRAND));
        ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).color(pal().dim));
    });
    ui.label(RichText::new(t("Open source Sonar replacement")).color(pal().dim));
    ui.add_space(12.0);
    card(ui, |ui| {
        header(ui, &t("Updates"), None);
        ui.horizontal(|ui| {
            let mut on = app.snap.settings.check_updates;
            if switch(ui, &mut on).changed() { app.set_settings(|s| s.check_updates = on); }
            ui.label(RichText::new(t("Check for updates daily")).font(semi(13.5)));
        });
        ui.label(RichText::new(t("Asks GitHub for the latest release; nothing else is sent.")).small().color(pal().dim));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let checking = app.snap.update_state == UpdateState::Checking;
            if ui.add_enabled(!checking && app.snap.update_state != UpdateState::Installing, egui::Button::new(t("Check now"))).clicked() { app.send(Request::CheckUpdates); }
            match (&app.snap.update_state, app.snap.update.clone()) {
                (UpdateState::Checking, _) => { ui.add(egui::Spinner::new()); ui.label(t("Checking…")); }
                (UpdateState::Installing | UpdateState::Restarting, _) => { ui.add(egui::Spinner::new()); ui.label(t("Installing the update…")); }
                (_, Some(u)) => { if ui.button(t("New version %{version} available").replace("%{version}", &format!("v{}", u.version))).clicked() {
                    app.set_settings(|s| s.skipped_version.clear());
                    app.update_open = true;
                } }
                (UpdateState::Failed(e), None) => { ui.add(egui::Label::new(RichText::new(format!("{}: {e}", t("Could not check"))).color(pal().danger)).wrap()); }
                (UpdateState::Checked, None) => { ui.label(RichText::new(t("You're up to date")).color(pal().ok)); }
                (UpdateState::NotChecked, None) => {}
            }
        });
    });
    ui.add_space(12.0);
    card(ui, |ui| {
        header(ui, &t("Links"), None);
        ui.hyperlink_to(t("Source code on GitHub"), REPO);
        ui.hyperlink_to(t("Report a problem"), format!("{REPO}/issues"));
        ui.hyperlink_to(t("All releases"), format!("{REPO}/releases"));
    });
    ui.add_space(12.0);
    card(ui, |ui| {
        header(ui, &t("Legal"), None);
        ui.label(RichText::new(t("MIT License · © 2026 OpenGG contributors")).font(semi(13.5)));
        for s in [
            t("OpenGG is not affiliated with or endorsed by SteelSeries. SteelSeries, Arctis, Sonar and GG are trademarks of their owners."),
            t("Privacy: no telemetry, no account. The only network request is the optional update check to GitHub."),
            t("Provided \"as is\", without warranty of any kind."),
        ] { ui.add(egui::Label::new(RichText::new(s).color(pal().dim)).wrap()); }
        ui.add_space(8.0);
        ui.label(RichText::new(t("Built with")).font(semi(13.0)));
        ui.add(egui::Label::new(RichText::new("egui / eframe (MIT/Apache-2.0) · DeepFilterNet (MIT/Apache-2.0) · nnnoiseless / RNNoise (BSD-3-Clause) · tract (MIT/Apache-2.0) · hidapi (MIT) · wasapi-rs (MIT) · windows-rs (MIT/Apache-2.0) · serde (MIT/Apache-2.0) · SQLite (public domain) · fastframe (MIT, fonts OFL-1.1)").small().color(pal().dim)).wrap());
        ui.label(RichText::new(t("All components and their license texts are listed in THIRD-PARTY-NOTICES.txt next to the program.")).small().color(pal().dim));
    });
    ui.add_space(12.0);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button(t("Run setup again")).clicked() { app.setup = Some(setup::Wizard::default()); }
            if ui.button(t("Open data folder")).clicked() {
                let d = std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("open-gg");
                let _ = std::process::Command::new("explorer").arg(d).spawn();
            }
            if ui.button(RichText::new(t("Quit OpenGG")).color(pal().danger)).on_hover_text(t("Stops audio processing; Windows goes back to the headset.")).clicked() {
                app.send(Request::Quit);
                std::process::exit(0);
            }
        });
    });
}
