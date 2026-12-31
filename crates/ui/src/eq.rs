//! Channel page: presets, A/B, Sonar voice controls (Mic, Chat), parametric EQ with band table, quick settings.
use crate::mixer::channel_name;
use crate::theme::{bold, channel, pal, semi};
use crate::widgets::*;
use crate::App;
use egui::{vec2, Align, CornerRadius, Frame, Layout, RichText, Slider, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{DenoiserKind, Mode, Reply, Request};
use ogg_core::{Channel, FilterType, PresetData, SmartVolume, Toggle};

fn preset_bar(app: &mut App, ui: &mut Ui, c: Channel) {
    let cur = app.snap.channels.get(&c).and_then(|s| s.preset_id.clone());
    let list: Vec<_> = app.snap.presets.iter().filter(|p| p.channel == c).cloned().collect();
    let cur_name = list.iter().find(|p| Some(&p.id) == cur.as_ref()).map(|p| p.name.clone()).unwrap_or_else(|| t("Choose a preset").into_owned());
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("presets", c as u8)).width(280.0).height(420.0)
            .selected_text(RichText::new(&cur_name).font(semi(15.0))).show_ui(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut app.search).hint_text(t("Search…")).desired_width(260.0));
                let q = app.search.to_lowercase();
                for p in list.iter().filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q)) {
                    let label = format!("{}{}", if p.favorite { "★ " } else { "" }, p.name);
                    if ui.selectable_label(Some(&p.id) == cur.as_ref(), label).clicked() { app.send(Request::SelectPreset { channel: c, id: p.id.clone() }); }
                }
            });
        if let Some(id) = cur.clone() {
            let fav = list.iter().any(|p| p.id == id && p.favorite);
            if ui.button(RichText::new(if fav { "★" } else { "☆" }).color(if fav { pal().warn } else { pal().dim })).on_hover_text(t("Favorite (tray menu, Ctrl+Alt+F11)")).clicked() {
                app.send(Request::SetFavorite { id: id.clone(), favorite: !fav });
            }
            if ui.button(t("Save as")).clicked() { app.naming = Some((true, format!("{cur_name} ({})", t("copy")))); }
            ui.menu_button("⋯", |ui| {
                if ui.button(t("Rename")).clicked() { app.naming = Some((false, cur_name.clone())); ui.close(); }
                if ui.button(t("Export to file…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Preset", &["json"]).set_file_name(format!("{cur_name}.json")).save_file() {
                        if app.send(Request::ExportFile { id: id.clone(), path: path.display().to_string() }) { app.toast(t("Exported")); }
                    }
                    ui.close();
                }
                if ui.button(t("Import from file…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Preset", &["json"]).pick_file() {
                        app.send(Request::ImportFile { path: path.display().to_string(), channel: c });
                    }
                    ui.close();
                }
                if ui.button(t("Restore from SteelSeries GG")).on_hover_text(t("Bring back this preset as GG saved it")).clicked() {
                    match app.call(Request::SonarPreset(id.clone())) {
                        Some(Reply::Preset(Some(gg))) => app.edit_whole(t("Restored from SteelSeries GG"), |d| *d = gg.data),
                        Some(Reply::Err(e)) => app.toast(e),
                        _ => app.toast(t("This preset is not in SteelSeries GG")),
                    }
                    ui.close();
                }
                if ui.button(t("Import Sonar presets")).clicked() {
                    if let Some(Reply::Imported { skipped }) = app.call(Request::ImportSonar) {
                        app.poll(true);
                        app.toast(if skipped == 0 { t("Sonar presets imported").into_owned() } else { t("Sonar presets imported, %{n} could not be read").replace("%{n}", &skipped.to_string()) });
                    }
                    ui.close();
                }
                ui.separator();
                if ui.button(RichText::new(t("Delete")).color(pal().danger)).clicked() { app.send(Request::DeletePreset(id.clone())); ui.close(); }
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // A/B: hold to hear the channel without effects. Only the button's own press and release count: the hotkey sets bypass too.
            let b = egui::Button::new(RichText::new(t("Hold for A/B")).font(semi(13.0))).selected(app.snap.bypass).min_size(vec2(110.0, 30.0));
            let r = ui.add(b).on_hover_text(t("Hold to hear without effects, release to hear them again"));
            let down = r.is_pointer_button_down_on();
            if down != app.ab_held { app.ab_held = down; app.snap.bypass = down; app.call(Request::Bypass(down)); }
        });
    });
    // Favorites as one-click cards.
    let favs: Vec<_> = list.iter().filter(|p| p.favorite).take(9).cloned().collect();
    if !favs.is_empty() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for p in favs {
                let sel = Some(&p.id) == cur.as_ref();
                let b = egui::Button::new(RichText::new(&p.name).small()).selected(sel).corner_radius(CornerRadius::same(12));
                if ui.add(b).clicked() { app.send(Request::SelectPreset { channel: c, id: p.id.clone() }); }
            }
        });
    }
}

fn toggle_slider(app: &mut App, ui: &mut Ui, label: &str, hint: &str, get: fn(&mut PresetData) -> &mut Option<Toggle>, range: std::ops::RangeInclusive<f64>, suffix: &str, default: f64) {
    let Some(p) = &app.preset else { return };
    let mut tg = get(&mut p.data.clone()).unwrap_or(Toggle { enabled: false, value: default });
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= switch(ui, &mut tg.enabled).changed();
        ui.vertical(|ui| {
            ui.label(RichText::new(label).font(semi(13.5)));
            if !hint.is_empty() { ui.label(RichText::new(hint).small().color(pal().dim)); }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let pct = suffix.is_empty();
            let mut v = if pct { tg.value * 100.0 } else { tg.value };
            let (lo, hi) = (*range.start(), *range.end());
            let r = if pct { lo * 100.0..=hi * 100.0 } else { range.clone() };
            if ui.add_enabled(tg.enabled, Slider::new(&mut v, r).suffix(if pct { " %" } else { suffix }).fixed_decimals(0)).changed() {
                tg.value = if pct { v / 100.0 } else { v };
                changed = true;
            }
        });
    });
    ui.add_space(4.0);
    if changed { app.edit(|d| *get(d) = Some(tg)); }
}

/// Sonar's voice controls (Mic: your voice; Chat: other people's voices).
fn voice_section(app: &mut App, ui: &mut Ui, c: Channel) {
    card(ui, |ui| {
        header(ui, &if c == Channel::Mic { t("Your voice") } else { t("Incoming voices") },
            Some(&if c == Channel::Mic { t("Processed before apps hear your microphone.") } else { t("Cleans up what your teammates send you.") }));
        if c == Channel::Mic {
            let gate = app.preset.as_ref().and_then(|p| p.data.noise_gate_state).filter(|g| g.enabled).map(|g| g.value as f32);
            ui.label(RichText::new(t("Output level")).small().color(pal().dim));
            level_meter(ui, app.meters[5], gate, channel(Channel::Mic));
            ui.add_space(8.0);
        }
        toggle_slider(app, ui, "ClearCast AI", &t("AI noise cancelling: keyboard, fans, people in the room."), |d| &mut d.noise_canceling_state, 0.0..=1.0, "", 1.0);
        toggle_slider(app, ui, &t("Noise reduction"), &t("Lighter, steady background noise."), |d| &mut d.noise_reduction_state, 0.0..=1.0, "", 1.0);
        toggle_slider(app, ui, &t("Noise gate"), &t("Silence below this level."), |d| &mut d.noise_gate_state, -80.0..=0.0, " dB", -45.0);
        toggle_slider(app, ui, &t("Automatic noise gate"), "", |d| &mut d.automatic_noise_gate_state, 0.0..=1.0, "", 1.0);
        toggle_slider(app, ui, &t("Impact noise reduction"), &t("Clicks, taps and bumps."), |d| &mut d.impact_noise_reduction_state, 0.0..=1.0, "", 0.5);
        toggle_slider(app, ui, &t("Volume stabilizer"), &t("Evens out loud and quiet speech."), |d| &mut d.volume_stabilizer_state, 0.0..=1.0, "", 0.5);
        toggle_slider(app, ui, &t("Studio voice"), &t("Broadcast-style tone: de-esser, compressor, presence. No extra memory."), |d| &mut d.open_gg_studio_voice, 0.0..=1.0, "", 0.6);
        if c == Channel::Chat {
            ui.add_enabled_ui(false, |ui| { ui.label(t("Echo cancellation (AEC) — coming later")); });
        }
    });
    ui.add_space(12.0);
    card(ui, |ui| {
        header(ui, &t("AI model"), Some(&t("Used by ClearCast AI. Loaded only while it is switched on.")));
        let mut k = app.snap.denoiser;
        ui.horizontal(|ui| {
            for (kind, name, cost) in [(DenoiserKind::Rnnoise, "RNNoise", t("Light · ~0.1 MB · ~1% CPU")), (DenoiserKind::DeepFilter, "DeepFilterNet3", t("Best quality · +11 MB · ~2% CPU · +30 ms"))] {
                let sel = k == kind;
                let r = Frame::new().fill(if sel { pal().accent.gamma_multiply(0.2) } else { pal().panel2 }).corner_radius(CornerRadius::same(10)).inner_margin(12)
                    .stroke(egui::Stroke::new(1.5, if sel { pal().accent } else { pal().panel2 }))
                    .show(ui, |ui| ui.vertical(|ui| { ui.set_width(250.0); ui.label(RichText::new(name).font(semi(14.0))); ui.label(RichText::new(cost).small().color(pal().dim)); })).response;
                if r.interact(egui::Sense::click()).clicked() { k = kind; }
            }
        });
        if k != app.snap.denoiser { app.send(Request::SetDenoiser(k)); }
        if c == Channel::Mic {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let mut on = app.snap.settings.mic_monitor;
                if switch(ui, &mut on).changed() { app.set_settings(|s| s.mic_monitor = on); }
                ui.label(RichText::new(t("Hear yourself (mic monitor)")).font(semi(13.5)));
            });
        }
    });
    ui.add_space(12.0);
}

fn type_name(k: FilterType) -> std::borrow::Cow<'static, str> {
    t(match k {
        FilterType::PeakingEq => "Peak", FilterType::LowShelving => "Low shelf", FilterType::HighShelving => "High shelf",
        FilterType::LowPass => "Low pass", FilterType::HighPass => "High pass", FilterType::NotchFilter => "Notch",
        FilterType::BandPassPeak0Db => "Band pass", FilterType::BandPassPeakQ => "Band pass (Q)",
    })
}

fn eq_section(app: &mut App, ui: &mut Ui, c: Channel) {
    let Some(p) = &mut app.preset else { return };
    let mut data = p.data.clone();
    let (mut changed, mut flatten) = (false, false);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let mut on = data.parametric_eq.as_ref().is_none_or(|e| e.enabled);
            if switch(ui, &mut on).changed() { if let Some(e) = &mut data.parametric_eq { e.enabled = on; changed = true; } }
            ui.label(RichText::new(t("Parametric equalizer")).font(bold(14.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t("Flatten")).on_hover_text(t("Set every band to 0 dB")).clicked() {
                    flatten = true;
                }
            });
        });
        ui.add_space(6.0);
        let w = ui.available_width();
        regions(ui, w);
        let active = data.enabled() && data.parametric_eq.as_ref().is_none_or(|e| e.enabled) && !app.snap.bypass;
        changed |= eq_graph(ui, &mut data, &mut app.band, vec2(w, 300.0), active);
        ui.label(RichText::new(t("Drag a dot: frequency and gain · wheel: Q · right-click: band on/off")).small().color(pal().dim));
        ui.add_space(8.0);

        // Band table.
        if let Some(eq) = &mut data.parametric_eq {
            egui::Grid::new("bands").num_columns(6).spacing(vec2(14.0, 6.0)).striped(true).show(ui, |ui| {
                for h in ["", "Type", "Frequency", "Gain", "Q", "On"] { ui.label(RichText::new(t(h)).small().color(pal().dim)); }
                ui.end_row();
                for (i, mut f) in eq.ordered() {
                    let mut ch = false;
                    let sel = app.band == i;
                    if ui.selectable_label(sel, RichText::new(format!("● {i}")).color(if sel { crate::theme::on_accent(pal()) } else { pal().bands[(i - 1) % 10] })).clicked() { app.band = i; }
                    egui::ComboBox::from_id_salt(("ftype", i)).width(130.0).selected_text(type_name(f.kind)).show_ui(ui, |ui| {
                        for k in [FilterType::PeakingEq, FilterType::LowShelving, FilterType::HighShelving, FilterType::LowPass, FilterType::HighPass, FilterType::NotchFilter, FilterType::BandPassPeak0Db, FilterType::BandPassPeakQ] {
                            ch |= ui.selectable_value(&mut f.kind, k, type_name(k)).changed();
                        }
                    });
                    let speed = f.frequency * 0.005;
                    ch |= ui.add(egui::DragValue::new(&mut f.frequency).range(20.0..=20000.0).speed(speed).suffix(" Hz").max_decimals(0)).changed();
                    ch |= ui.add_enabled(has_gain(f.kind), egui::DragValue::new(&mut f.gain).range(-12.0..=12.0).speed(0.1).suffix(" dB").fixed_decimals(1)).changed();
                    ch |= ui.add(egui::DragValue::new(&mut f.q_factor).range(0.1..=20.0).speed(0.01).fixed_decimals(2)).changed();
                    ch |= ui.checkbox(&mut f.enabled, "").changed();
                    ui.end_row();
                    if ch { eq.set(i, f); changed = true; app.band = i; }
                }
            });
        }
    });
    if changed { app.edit(|d| *d = data); }
    if flatten {
        app.edit_whole(t("EQ flattened"), |d| if let Some(e) = &mut d.parametric_eq { for (i, mut f) in e.ordered() { f.gain = 0.0; e.set(i, f); } });
    }

    if matches!(c, Channel::Mic | Channel::Chat) { return; }
    ui.add_space(12.0);
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, |ui| {
            header(ui, &t("Quick settings"), None);
            toggle_slider(app, ui, &t("Bass boost"), "", |d| &mut d.bass_boost_state, 0.0..=12.0, " dB", 3.0);
            toggle_slider(app, ui, &t("Voice clarity"), "", |d| &mut d.voice_clarity_state, 0.0..=12.0, " dB", 3.0);
            toggle_slider(app, ui, &t("Treble boost"), "", |d| &mut d.treble_boost_state, 0.0..=12.0, " dB", 3.0);
            if let Some(p) = &app.preset {
                let mut g = p.data.general_gain.unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("Overall gain")).font(semi(13.5)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Slider::new(&mut g, -12.0..=12.0).suffix(" dB").fixed_decimals(1)).changed() { app.edit(|d| d.general_gain = Some(g)); }
                    });
                });
            }
        });
        let ui = &mut cols[1];
        card(ui, |ui| {
            header(ui, &t("Loudness and space"), None);
            if let Some(p) = &app.preset {
                let mut sv = p.data.smart_volume.clone().unwrap_or(SmartVolume { enabled: false, volume_level: 0.5, loudness: "balanced".into() });
                let mut ch = false;
                ui.horizontal(|ui| {
                    ch |= switch(ui, &mut sv.enabled).changed();
                    ui.label(RichText::new(t("Smart volume")).font(semi(13.5)));
                });
                ui.horizontal(|ui| {
                    ui.add_space(48.0);
                    for (k, l) in [("quiet", t("Quiet")), ("balanced", t("Balanced")), ("loud", t("Loud"))] {
                        ch |= ui.add_enabled(sv.enabled, egui::Button::selectable(sv.loudness == k, l)).clicked() && { sv.loudness = k.into(); true };
                    }
                });
                if ch { app.edit(|d| d.smart_volume = Some(sv)); }
            }
            if c == Channel::Game {
                if let Some(p) = &app.preset {
                    let mut s = p.data.virtual_surround_state.unwrap_or(false);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if switch(ui, &mut s).changed() { app.edit(|d| d.virtual_surround_state = Some(s)); }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(t("Virtual surround 7.1")).font(semi(13.5)));
                            ui.label(RichText::new(t("When the game outputs 7.1")).small().color(pal().dim));
                        });
                    });
                }
            }
        });
    });
}

pub fn show(app: &mut App, ui: &mut Ui, c: Channel) {
    ui.horizontal(|ui| {
        let title = if c == Channel::Game && app.snap.mode == Mode::Single { t("Equalizer") } else { channel_name(c) };
        ui.label(RichText::new(title).font(bold(22.0)).color(channel(c)));
    });
    ui.add_space(10.0);
    card(ui, |ui| preset_bar(app, ui, c));
    ui.add_space(12.0);
    if app.preset.is_none() { ui.label(RichText::new(t("No preset for this channel.")).color(pal().dim)); return; }
    if matches!(c, Channel::Mic | Channel::Chat) { voice_section(app, ui, c); }
    eq_section(app, ui, c);
}
