//! Headset page: battery and status hero card, headset settings, audio devices.
use crate::theme::{bold, pal, semi};
use crate::widgets::*;
use crate::App;
use egui::{vec2, RichText, Slider, Ui};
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
    ui.label(RichText::new(t("Headset")).font(bold(22.0)));
    ui.add_space(10.0);
    match app.snap.headset.clone() {
        None => { card(ui, |ui| { ui.label(RichText::new(t("No supported SteelSeries headset found.")).color(pal().dim)); }); }
        Some(h) => {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    let s = h.status;
                    battery_ring(ui, s.filter(|s| s.connected).map(|s| s.battery), s.is_some_and(|s| s.charging), 96.0);
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new(&h.product).font(bold(20.0)));
                        ui.horizontal(|ui| {
                            match s {
                                Some(s) if s.connected => {
                                    chip(ui, &t("Connected"), pal().ok);
                                    if s.charging { chip(ui, &t("Charging"), pal().warn); }
                                    if s.battery <= 15 && !s.charging { chip(ui, &t("Battery low"), pal().danger); }
                                }
                                _ => { chip(ui, &t("Off or out of range"), pal().dim); }
                            }
                        });
                    });
                });
            });
            if let Some(st) = h.settings {
                ui.add_space(12.0);
                card(ui, |ui| {
                    header(ui, &t("Headset settings"), Some(&t("Changes show at once; the spinner turns off when the headset confirms.")));
                    egui::Grid::new("hs").num_columns(3).spacing(vec2(24.0, 14.0)).show(ui, |ui| {
                        let mut v = pending(app, "sidetone", st.sidetone as i32);
                        ui.label(RichText::new(t("Sidetone")).font(semi(13.5)));
                        if ui.add(Slider::new(&mut v, 0..=10)).changed() { set(app, "sidetone", v, HeadsetCmd::Sidetone(v as u8)); }
                        spinner(app, ui, "sidetone");
                        ui.end_row();
                        let mut v = pending(app, "mic", st.mic_volume as i32);
                        ui.label(RichText::new(t("Microphone level")).font(semi(13.5)));
                        if ui.add(Slider::new(&mut v, 0..=15)).changed() { set(app, "mic", v, HeadsetCmd::MicVolume(v as u8)); }
                        spinner(app, ui, "mic");
                        ui.end_row();
                        let mut l = pending(app, "limiter", st.volume_limiter as i32) != 0;
                        ui.label(RichText::new(t("Volume limiter")).font(semi(13.5)));
                        if switch(ui, &mut l).changed() { set(app, "limiter", l as i32, HeadsetCmd::VolumeLimiter(l)); }
                        spinner(app, ui, "limiter");
                        ui.end_row();
                        let cur = pending(app, "led", h.mic_led.map_or(-1, |v| v as i32));
                        ui.label(RichText::new(t("Mute light")).font(semi(13.5))).on_hover_text(t("The light on the microphone that shows while it is muted."));
                        ui.horizontal(|ui| {
                            for (v, l) in [(0, t("Off")), (1, t("Low")), (4, t("Medium")), (10, t("High"))] {
                                if ui.selectable_label(cur == v, l).clicked() { set(app, "led", v, HeadsetCmd::MicLed(v as u8)); }
                            }
                        });
                        spinner(app, ui, "led");
                        ui.end_row();
                        let cur = pending(app, "idle", h.inactive_minutes.map_or(-1, |v| v as i32));
                        ui.label(RichText::new(t("Turn off when idle")).font(semi(13.5)));
                        ui.horizontal(|ui| {
                            for (m, l) in [(0, t("Never")), (10, "10 min".into()), (30, "30 min".into()), (60, "60 min".into())] {
                                if ui.selectable_label(cur == m, l).clicked() { set(app, "idle", m, HeadsetCmd::InactiveMinutes(m as u8)); }
                            }
                        });
                        spinner(app, ui, "idle");
                        ui.end_row();
                    });
                });
            }
        }
    }
    ui.add_space(12.0);
    card(ui, |ui| {
        header(ui, &t("Audio devices"), Some(&t("Where OpenGG plays the mix and which microphone it cleans up.")));
        audio_devices(app, ui);
        if app.snap.audio_gaps > 0 {
            ui.add_space(8.0);
            ui.label(RichText::new(t("Audio gaps since OpenGG started: %{n}").replace("%{n}", &app.snap.audio_gaps.to_string())).small().color(pal().dim));
        }
    });
}
