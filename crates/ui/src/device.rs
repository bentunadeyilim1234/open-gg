//! Headset page: battery and status hero card, headset settings, audio devices.
use crate::theme::{bold, pal, semi};
use crate::widgets::*;
use crate::App;
use egui::{vec2, RichText, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{HeadsetCmd, Request};

fn device_picker(app: &mut App, ui: &mut Ui, capture: bool) {
    let cur = if capture { app.snap.mic_device.clone() } else { app.snap.output_device.clone() };
    let devs: Vec<_> = app.snap.devices.iter().filter(|d| d.capture == capture).cloned().collect();
    egui::ComboBox::from_id_salt(("devsel", capture)).width(420.0).selected_text(app.device_name(&cur)).show_ui(ui, |ui| {
        for d in devs {
            if ui.selectable_label(cur.as_ref() == Some(&d.id), &d.name).clicked() {
                app.send(if capture { Request::SetMic(d.id) } else { Request::SetOutput(d.id) });
            }
        }
    });
}

/// The value to show for a headset setting: the one just sent until the headset reports it, else `real`.
/// Clears the pending value once confirmed; after 3 s without confirmation it reverts and says so.
fn pending(app: &mut App, key: &'static str, real: i32) -> i32 {
    let Some(&(v, at)) = app.hs_pending.get(key) else { return real };
    if v == real { app.hs_pending.remove(key); return real; }
    if at.elapsed() > std::time::Duration::from_secs(3) { app.hs_pending.remove(key); app.toast(t("The headset did not apply the change")); return real; }
    v
}

fn set(app: &mut App, key: &'static str, v: i32, cmd: HeadsetCmd) {
    app.hs_pending.insert(key, (v, std::time::Instant::now()));
    app.send(Request::Headset(cmd));
}

fn spinner(app: &App, ui: &mut Ui, key: &str) {
    if app.hs_pending.contains_key(key) { ui.add(egui::Spinner::new().size(14.0)); ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)); } else { ui.label(""); }
}

pub fn audio_devices(app: &mut App, ui: &mut Ui) {
    egui::Grid::new("dev").num_columns(2).spacing(vec2(20.0, 12.0)).show(ui, |ui| {
        ui.label(RichText::new(t("Output (headset)")).font(semi(13.5)));
        device_picker(app, ui, false);
        ui.end_row();
        ui.label(RichText::new(t("Microphone")).font(semi(13.5)));
        device_picker(app, ui, true);
        ui.end_row();
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    crate::page_header(app, ui, &t("Headset"), &t("Changes show at once; the spinner turns off when the headset confirms."), |_, _| {});
    match app.snap.headset.clone() {
        None => { card(ui, |ui| { ui.label(RichText::new(t("No supported SteelSeries headset found.")).color(pal().dim)); }); }
        Some(h) => {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                card_w(ui, 210.0, |ui| ui.vertical_centered(|ui| {
                    ui.set_min_height(300.0);
                    ui.add_space(14.0);
                    let s = h.status;
                    battery_ring(ui, s.filter(|s| s.connected).map(|s| s.battery), s.is_some_and(|s| s.charging), 150.0);
                    ui.add_space(8.0);
                    ui.label(RichText::new(h.product.replace("SteelSeries ", "")).font(bold(17.0)));
                    match s {
                        Some(s) if s.connected => {
                            chip(ui, &t("Connected"), pal().ok);
                            if s.charging { chip(ui, &t("Charging"), pal().warn); }
                            if s.battery <= 15 && !s.charging { chip(ui, &t("Battery low"), pal().danger); }
                        }
                        _ => { chip(ui, &t("Off or out of range"), pal().dim); }
                    }
                }));
                if let Some(st) = h.settings { headset_settings(app, ui, &h, st); }
            });
        }
    }
    ui.add_space(12.0);
    card(ui, |ui| {
        audio_devices(app, ui);
        ui.label(RichText::new(t("Where OpenGG plays the mix and which microphone it cleans up.")).small().color(pal().dim));
        if app.snap.audio_gaps > 0 {
            ui.label(RichText::new(t("Audio gaps since OpenGG started: %{n}").replace("%{n}", &app.snap.audio_gaps.to_string())).small().color(pal().dim));
        }
    });
}

fn minutes(n: u8) -> std::borrow::Cow<'static, str> { t("%{n} min").replace("%{n}", &n.to_string()).into() }

/// Name and hint on the left, control and confirmation spinner on the right.
fn setting(app: &mut App, ui: &mut Ui, key: &str, label: &str, hint: &str, control: impl FnOnce(&mut App, &mut Ui)) {
    ui.separator();
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.vertical(|ui| {
            ui.set_width(170.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(label).font(semi(13.5)));
            if !hint.is_empty() { ui.add(egui::Label::new(RichText::new(hint).small().color(pal().dim)).wrap()); }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            control(app, ui);
            spinner(app, ui, key);
        });
    });
}

fn headset_settings(app: &mut App, ui: &mut Ui, h: &ogg_core::ipc::Headset, st: ogg_core::ipc::HeadsetSettings) {
    card(ui, |ui| {
        header(ui, &t("Headset settings"), None);
        let level = |app: &mut App, ui: &mut Ui, key: &'static str, real: u8, max: u8, label: &str, cmd: fn(u8) -> HeadsetCmd| {
            let mut v = pending(app, key, real as i32) as f64;
            // Right-to-left layout: the value first, then the slider.
            ui.add_sized(vec2(48.0, 28.0), egui::Label::new(RichText::new(format!("{v:.0} / {max}")).font(bold(13.0))));
            let w = (ui.available_width() - 24.0).max(80.0);
            if slider(ui, &mut v, 0.0..=max as f64, 1.0, w, pal().accent, label).changed() { set(app, key, v as i32, cmd(v as u8)); }
        };
        setting(app, ui, "sidetone", &t("Sidetone"), &t("How much of your own voice you hear"), |app, ui| level(app, ui, "sidetone", st.sidetone, 10, &t("Sidetone"), HeadsetCmd::Sidetone));
        setting(app, ui, "mic", &t("Microphone level"), "", |app, ui| level(app, ui, "mic", st.mic_volume, 15, &t("Microphone level"), HeadsetCmd::MicVolume));
        setting(app, ui, "limiter", &t("Volume limiter"), "", |app, ui| {
            let mut l = pending(app, "limiter", st.volume_limiter as i32) != 0;
            if switch(ui, &mut l).changed() { set(app, "limiter", l as i32, HeadsetCmd::VolumeLimiter(l)); }
        });
        let led = h.mic_led.map_or(-1, |v| v as i32);
        setting(app, ui, "led", &t("Mute light"), &t("The light on the microphone that shows while it is muted."), |app, ui| {
            let values = [0, 1, 4, 10];
            let cur = pending(app, "led", led);
            if let Some(i) = segmented(ui, &[t("Off"), t("Low"), t("Medium"), t("High")], values.iter().position(|v| *v == cur)) { set(app, "led", values[i], HeadsetCmd::MicLed(values[i] as u8)); }
        });
        let idle = h.inactive_minutes.map_or(-1, |v| v as i32);
        setting(app, ui, "idle", &t("Turn off when idle"), "", |app, ui| {
            let values = [0, 10, 30, 60];
            let cur = pending(app, "idle", idle);
            if let Some(i) = segmented(ui, &[t("Never"), minutes(10), minutes(30), minutes(60)], values.iter().position(|v| *v == cur)) { set(app, "idle", values[i], HeadsetCmd::InactiveMinutes(values[i] as u8)); }
        });
    });
}
