//! First-run setup: language, virtual driver, devices, mode, noise processing, look and startup, tour.
use crate::settings::{language_picker, theme_gallery};
use crate::theme::{bold, channel, pal, semi};
use crate::widgets::*;
use crate::App;
use egui::{vec2, Align, CornerRadius, Frame, Layout, RichText, Stroke, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{Backend, BackendPref, DenoiserKind, Mode, Reply, Request};
use ogg_core::{Channel, Toggle};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Step { #[default] Welcome, Driver, Devices, Mode, Noise, Look, Tour }
const STEPS: [Step; 7] = [Step::Welcome, Step::Driver, Step::Devices, Step::Mode, Step::Noise, Step::Look, Step::Tour];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Noise { Off, Light, Best, Studio }

#[derive(Default)]
pub struct Wizard { step: Step, noise: Option<Noise>, guide: bool, vb_guide: bool, only: bool }

impl Wizard {
    /// Just this one step (opened from Settings); "Done" closes it.
    pub fn only(step: Step) -> Self { Self { step, only: true, ..Default::default() } }
}

fn choice(ui: &mut Ui, selected: bool, title: &str, body: &str, width: f32) -> bool {
    let r = Frame::new().fill(if selected { pal().accent.gamma_multiply(0.18) } else { pal().panel }).corner_radius(CornerRadius::same(12)).inner_margin(16)
        .stroke(Stroke::new(2.0, if selected { pal().accent } else { pal().panel }))
        .show(ui, |ui| {
            // Callers lay cards out in a row; the card itself stacks and wraps its text.
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.label(RichText::new(title).font(semi(15.0)));
                ui.add(egui::Label::new(RichText::new(body).color(pal().dim)).wrap());
            });
        }).response;
    r.interact(egui::Sense::click()).clicked()
}

/// Card width so `n` cards fill one row (12 px gaps, 16 px padding, 2 px stroke).
fn cols(ui: &Ui, n: f32) -> f32 { (ui.available_width() - 12.0 * (n - 1.0)) / n - 36.0 }

fn welcome(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(t("Welcome to OpenGG")).font(bold(28.0)));
    ui.label(RichText::new(t("An open source, lightweight replacement for SteelSeries Sonar: virtual channels, equalizer, ChatMix, mic noise cancelling and your Arctis battery and settings.")).color(pal().dim));
    ui.add_space(18.0);
    header(ui, &t("Language"), None);
    language_picker(app, ui);
}

/// Which installed cable carries the audio; shown only when both are installed.
pub fn backend_switch(app: &mut App, ui: &mut Ui) {
    let d = &app.snap.driver;
    if !(d.sonar_present && d.vb_present) { return; }
    let cur = d.backend;
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Use")).color(pal().dim));
        for (b, pref, label) in [(Backend::SonarVad, BackendPref::SonarVad, t("SteelSeries Sonar driver")), (Backend::VbCable, BackendPref::VbCable, t("VB-Audio Virtual Cable"))] {
            if ui.selectable_label(cur == b, label).clicked() && cur != b { app.set_settings(|s| s.backend = pref); }
        }
    });
}

fn driver(app: &mut App, ui: &mut Ui, w: &mut Wizard) {
    ui.label(RichText::new(t("Virtual audio driver")).font(bold(24.0)));
    ui.label(RichText::new(t("OpenGG plays apps through virtual devices and mixes them into your headset. Pick one driver, or install both and switch any time in Settings.")).color(pal().dim));
    ui.add_space(12.0);
    let d = app.snap.driver.clone();
    let yes_no = |b: bool| if b { pal().ok } else { pal().dim };
    card(ui, |ui| {
        egui::Grid::new("drivers").num_columns(3).spacing(vec2(24.0, 8.0)).striped(true).show(ui, |ui| {
            ui.label("");
            ui.label(RichText::new(t("SteelSeries Sonar driver")).font(semi(14.0)));
            ui.label(RichText::new(t("VB-Audio Virtual Cable")).font(semi(14.0)));
            ui.end_row();
            let rows = [
                (t("Channels"), t("Game, Chat, Media, Aux + Microphone"), t("One (Game); a second cable adds the microphone")),
                (t("ChatMix and app routing"), t("Yes"), t("No")),
                (t("Per-channel EQ"), t("Five presets at once"), t("One EQ for all sound")),
                (t("Mic noise cancelling"), t("Yes"), t("Needs the A+B cable pack")),
                (t("Install"), t("Comes with SteelSeries GG once; OpenGG keeps a copy"), t("Own installer, then restart Windows")),
                (t("License"), t("SteelSeries driver, free with GG"), t("Free (A+B cables: donationware)")),
                (t("Memory"), t("Kernel driver, no app running"), t("Kernel driver, no app running")),
            ];
            for (what, a, b) in rows {
                ui.label(RichText::new(what).color(pal().dim));
                ui.add(egui::Label::new(a).wrap());
                ui.add(egui::Label::new(b).wrap());
                ui.end_row();
            }
            ui.label(RichText::new(t("Status")).color(pal().dim));
            for (present, active) in [(d.sonar_present, d.backend == Backend::SonarVad), (d.vb_present, d.backend == Backend::VbCable)] {
                let text = if active { t("In use") } else if present { t("Installed") } else { t("Not installed") };
                chip(ui, &text, yes_no(present));
            }
            ui.end_row();
        });
        ui.add_space(8.0);
        backend_switch(app, ui);
        if d.backend == Backend::Missing { chip(ui, &t("No virtual audio driver found"), pal().danger); }
    });
    ui.add_space(12.0);
    let cw = cols(ui, 2.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        card_w(ui, cw, |ui| {
            header(ui, &t("SteelSeries Sonar driver"), Some(&t("Only the audio driver: no GG, no Sonar effects.")));
            if d.sonar_present {
                ui.label(RichText::new(t("Installed")).color(pal().ok));
                if d.gg_driver && !d.local_copy {
                    ui.add(egui::Label::new(t("Keep a copy of the driver so you can uninstall SteelSeries GG later and still reinstall it.")).wrap());
                    if ui.button(t("Keep a local copy")).clicked() && app.send(Request::KeepVadCopy) { app.toast(t("Driver copy saved")); }
                }
            } else if d.gg_driver || d.local_copy {
                ui.add(egui::Label::new(RichText::new(t("Windows will ask for administrator rights.")).color(pal().dim)).wrap());
                ui.horizontal(|ui| {
                    if ui.add_enabled(app.installing.is_none(), egui::Button::new(RichText::new(t("Install driver")).font(semi(14.0)))).clicked() { app.install_driver(); }
                    if app.installing.is_some() { ui.add(egui::Spinner::new()); }
                });
            } else {
                if ui.selectable_label(w.guide, t("Show the steps")).clicked() { w.guide = !w.guide; }
                if w.guide {
                    for (i, s) in [
                        t("Install SteelSeries GG from steelseries.com and start it once (the Sonar driver is installed with it)."),
                        t("Come back here and press \"Keep a local copy\"."),
                        t("Quit GG. You can now uninstall it from Windows Settings > Apps."),
                        t("If the uninstaller removed the driver, press \"Install driver\" here: OpenGG installs it from its copy."),
                    ].iter().enumerate() { ui.add(egui::Label::new(format!("{}. {s}", i + 1)).wrap()); }
                }
            }
        });
        card_w(ui, cw, |ui| {
            header(ui, &t("VB-Audio Virtual Cable"), Some(&t("Free and small. A second cable (A+B, donationware) enables the microphone.")));
            if d.vb_present { ui.label(RichText::new(t("Installed")).color(pal().ok)); return; }
            if ui.selectable_label(w.vb_guide, t("Show the steps")).clicked() { w.vb_guide = !w.vb_guide; }
            if w.vb_guide {
                for (i, s) in [
                    t("Download VB-CABLE from vb-audio.com and run its installer as administrator."),
                    t("Restart Windows when it asks."),
                    t("OpenGG finds \"CABLE Input\" by itself and makes it your default output."),
                ].iter().enumerate() { ui.add(egui::Label::new(format!("{}. {s}", i + 1)).wrap()); }
            }
            ui.hyperlink_to("vb-audio.com/Cable", "https://vb-audio.com/Cable/");
        });
    });
}

fn devices(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(t("Your headset and microphone")).font(bold(24.0)));
    ui.add_space(12.0);
    card(ui, |ui| {
        crate::device::audio_devices(app, ui);
        ui.add_space(10.0);
        ui.label(RichText::new(t("Headset output level")).small().color(pal().dim));
        level_meter(ui, app.meters[0], None, pal().accent);
        ui.add_space(6.0);
        ui.label(RichText::new(t("Microphone level — say something")).small().color(pal().dim));
        level_meter(ui, app.meters[5], None, channel(Channel::Mic));
    });
}

fn mode(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(t("How should OpenGG work?")).font(bold(24.0)));
    ui.add_space(12.0);
    let m = app.snap.mode;
    let multi_ok = app.snap.driver.backend == Backend::SonarVad;
    let cw = cols(ui, 2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if choice(ui, m == Mode::Single, &t("Single EQ"), &t("One equalizer for all sound. Least CPU and memory."), cw) && m != Mode::Single { app.send(Request::SetMode(Mode::Single)); }
        ui.add_enabled_ui(multi_ok, |ui| {
            if choice(ui, m == Mode::Multi, &t("Game / Chat / Media / Aux"), &t("Like Sonar: a preset per channel, ChatMix, route apps by dragging."), cw) && m != Mode::Multi { app.send(Request::SetMode(Mode::Multi)); }
        });
    });
    if !multi_ok { ui.label(RichText::new(t("Separate channels need the SteelSeries Sonar driver.")).small().color(pal().dim)); }
}

/// Applies a noise choice to the selected Mic preset and the AI model.
fn apply_noise(app: &mut App, n: Noise) {
    let Some(id) = app.snap.channels.get(&Channel::Mic).and_then(|c| c.preset_id.clone()) else { return };
    let Some(Reply::Preset(Some(mut p))) = app.call(Request::GetPreset(id.clone())) else { return };
    let on = |v: bool, value: f64| Some(Toggle { enabled: v, value });
    p.data.noise_canceling_state = on(n != Noise::Off, 1.0);
    p.data.open_gg_studio_voice = on(n == Noise::Studio, 0.6);
    app.call(Request::SetPresetData { id, data: p.data });
    if n != Noise::Off { app.send(Request::SetDenoiser(if n == Noise::Light { DenoiserKind::Rnnoise } else { DenoiserKind::DeepFilter })); }
    app.preset = None;
    app.sync_preset();
}

fn noise(app: &mut App, ui: &mut Ui, w: &mut Wizard) {
    ui.label(RichText::new(t("Microphone noise cancelling")).font(bold(24.0)));
    ui.label(RichText::new(t("Like NVIDIA Broadcast, on the CPU, with almost no memory. You can change it any time on the Microphone page.")).color(pal().dim));
    ui.add_space(12.0);
    let opts = [
        (Noise::Off, t("Off"), t("Your microphone as it is.")),
        (Noise::Light, "RNNoise".into(), t("Light: ~0.1 MB, ~1% CPU. Removes steady noise.")),
        (Noise::Best, "DeepFilterNet3".into(), t("Best: +11 MB, ~2% CPU, 30 ms. Removes keyboards, fans, voices in the room.")),
        (Noise::Studio, t("Studio voice"), t("DeepFilterNet3 plus broadcast tone: de-esser, compressor, presence.")),
    ];
    let cw = cols(ui, 2.0);
    for row in opts.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (n, title, body) in row {
                if choice(ui, w.noise == Some(*n), title, body, cw) { w.noise = Some(*n); apply_noise(app, *n); }
            }
        });
    }
    ui.add_space(12.0);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let mut on = app.snap.settings.mic_monitor;
            if switch(ui, &mut on).changed() { app.set_settings(|s| s.mic_monitor = on); }
            ui.label(RichText::new(t("Hear yourself while you choose (mic monitor)")).font(semi(13.5)));
        });
        level_meter(ui, app.meters[5], None, channel(Channel::Mic));
    });
}

fn look(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(t("Look and startup")).font(bold(24.0)));
    ui.add_space(12.0);
    card(ui, |ui| { header(ui, &t("Theme"), None); theme_gallery(app, ui); });
    ui.add_space(12.0);
    card(ui, |ui| {
        for (label, get) in [(t("Start with Windows"), (|s| &mut s.autostart) as fn(&mut ogg_core::ipc::AppSettings) -> &mut bool),
                             (t("Keep the window ready for instant opening"), |s| &mut s.keep_window_warm)] {
            let mut v = *get(&mut app.snap.settings.clone());
            ui.horizontal(|ui| {
                if switch(ui, &mut v).changed() { app.set_settings(|s| *get(s) = v); }
                ui.label(RichText::new(label).font(semi(13.5)));
            });
        }
    });
}

fn tour(ui: &mut Ui) {
    ui.label(RichText::new(t("You're ready")).font(bold(24.0)));
    ui.add_space(12.0);
    let cards = [
        (t("Mixer"), t("Volumes and meters per channel. Drag app chips between columns to route them.")),
        (t("Presets"), t("All your Sonar presets are imported. Star favorites to switch from the tray or with Ctrl+Alt+F11.")),
        (t("Equalizer"), t("Drag dots on the curve, or type exact values in the band table. Hold A/B to compare.")),
        (t("Microphone"), t("ClearCast AI, noise gate with a live meter, studio voice and mic monitor.")),
        (t("Hotkeys"), t("Ctrl+Alt+F9 mute mic · Ctrl+Alt+F10 effects · Ctrl+Alt+F11 next preset.")),
        (t("Headset"), t("Battery, sidetone, mic level, light and auto-off. Low battery alert at 15%.")),
    ];
    let cw = cols(ui, 3.0);
    for row in cards.chunks(3) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (title, body) in row { choice(ui, false, title, body, cw); }
        });
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(mut w) = app.setup.take() else { return };
    let mut done = false;
    let i = STEPS.iter().position(|s| *s == w.step).unwrap_or(0);
    ui.add_space(28.0);
    // Progress dots.
    if !w.only { ui.horizontal(|ui| {
        ui.add_space((ui.available_width() - STEPS.len() as f32 * 22.0) / 2.0);
        for (k, _) in STEPS.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 10.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), if k == i { 5.0 } else { 3.5 }, if k <= i { pal().accent } else { pal().line });
        }
    }); }
    ui.add_space(16.0);
    let width = 820.0f32.min(ui.available_width() - 40.0);
    // A centered column; a horizontal layout here would squeeze the scroll area to one row.
    let rect = egui::Rect::from_min_size(egui::pos2(ui.max_rect().center().x - width / 2.0, ui.cursor().top()), vec2(width, ui.available_height()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.vertical(|ui| {
            egui::ScrollArea::vertical().max_height(ui.available_height() - 70.0).auto_shrink([false, true]).show(ui, |ui| match w.step {
                Step::Welcome => welcome(app, ui),
                Step::Driver => driver(app, ui, &mut w),
                Step::Devices => devices(app, ui),
                Step::Mode => mode(app, ui),
                Step::Noise => noise(app, ui, &mut w),
                Step::Look => look(app, ui),
                Step::Tour => tour(ui),
            });
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if !w.only && i > 0 && ui.button(t("Back")).clicked() { w.step = STEPS[i - 1]; }
                if !w.only && ui.button(RichText::new(t("Skip setup")).color(pal().dim)).clicked() { done = true; }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let last = w.only || i + 1 == STEPS.len();
                    let b = egui::Button::new(RichText::new(if w.only { t("Done") } else if last { t("Finish") } else { t("Next") }).font(semi(14.0)).color(crate::theme::on_accent(pal()))).fill(pal().accent).min_size(vec2(120.0, 34.0));
                    if ui.add(b).clicked() { if last { done = true; } else { w.step = STEPS[i + 1]; } }
                });
            });
        });
    });
    if !done { app.setup = Some(w); } else if !w.only { app.set_settings(|s| s.setup_done = true); }
}
