//! Equalizer page (preset list, curve, quick settings; incoming-voice controls for Chat) and the Microphone page
//! (four ready levels, output meter, fine tuning).
use crate::mixer::{channel_icon, channel_name};
use crate::setup::{apply_noise, noise_options, Noise};
use crate::theme::{bold, channel, on_fill, pal, semi, soft};
use crate::widgets::*;
use crate::{App, Tab};
use egui::{vec2, Align, CornerRadius, Frame, Layout, RichText, Stroke, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{DenoiserKind, PresetSummary, Reply, Request};
use ogg_core::{Channel, FilterType, PresetData, SmartVolume, Toggle};

const GAP: f32 = 12.0;
const LIST_W: f32 = 222.0;

/// Preset actions behind the "⋯" button.
fn preset_menu(app: &mut App, ui: &mut Ui, c: Channel, id: &str, name: &str) {
    let resp = icon_button(ui, Icon::Dots, &t("More"));
    egui::Popup::menu(&resp).show(|ui| {
        if ui.button(t("Rename")).clicked() { app.naming = Some((false, name.to_string())); }
        if ui.button(t("Export to file…")).clicked() {
            if let Some(path) = rfd::FileDialog::new().add_filter("Preset", &["json"]).set_file_name(format!("{name}.json")).save_file() {
                if app.send(Request::ExportFile { id: id.into(), path: path.display().to_string() }) { app.toast(t("Exported")); }
            }
        }
        if ui.button(t("Import from file…")).clicked() {
            if let Some(path) = rfd::FileDialog::new().add_filter("Preset", &["json"]).pick_file() {
                app.send(Request::ImportFile { path: path.display().to_string(), channel: c });
            }
        }
        if ui.button(t("Restore from SteelSeries GG")).on_hover_text(t("Bring back this preset as GG saved it")).clicked() {
            match app.call(Request::SonarPreset(id.into())) {
                Some(Reply::Preset(Some(gg))) => app.edit_whole(t("Restored from SteelSeries GG"), |d| *d = gg.data),
                Some(Reply::Err(e)) => app.toast(e),
                _ => app.toast(t("This preset is not in SteelSeries GG")),
            }
        }
        if ui.button(t("Import Sonar presets")).clicked() {
            if let Some(Reply::Imported { skipped }) = app.call(Request::ImportSonar) {
                app.poll(true);
                app.toast(if skipped == 0 { t("Sonar presets imported").into_owned() } else { t("Sonar presets imported, %{n} could not be read").replace("%{n}", &skipped.to_string()) });
            }
        }
        ui.separator();
        if ui.button(RichText::new(t("Delete")).color(pal().danger)).clicked() { app.send(Request::DeletePreset(id.into())); }
    });
}

fn presets(app: &App, c: Channel) -> (Vec<PresetSummary>, Option<String>) {
    (app.snap.presets.iter().filter(|p| p.channel == c).cloned().collect(), app.snap.channels.get(&c).and_then(|s| s.preset_id.clone()))
}

/// Star button; returns true when clicked.
fn star(ui: &mut Ui, on: bool) -> bool {
    let b = egui::Button::new(RichText::new(if on { "★" } else { "☆" }).size(16.0).color(if on { pal().warn } else { pal().dim })).frame(false).min_size(vec2(32.0, 32.0));
    ui.add(b).on_hover_text(t("Favorite (tray menu, Ctrl+Alt+F11)")).clicked()
}

/// "Save as" and "⋯" for the selected preset.
fn preset_actions(app: &mut App, ui: &mut Ui, c: Channel, id: &str, name: &str) {
    if ui.add(egui::Button::new(t("Save as")).min_size(vec2(0.0, 34.0))).clicked() { app.naming = Some((true, format!("{name} ({})", t("copy")))); }
    preset_menu(app, ui, c, id, name);
}

/// The preset column of the equalizer page: search, favorites, the rest.
fn preset_list(app: &mut App, ui: &mut Ui, c: Channel) {
    let (list, cur) = presets(app, c);
    card_w(ui, LIST_W, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.search).hint_text(t("Search…")).desired_width(f32::INFINITY).margin(vec2(12.0, 9.0)));
        let q = app.search.to_lowercase();
        let found: Vec<_> = list.iter().filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q)).collect();
        egui::ScrollArea::vertical().id_salt(("presets", c as u8)).max_height(430.0).auto_shrink([false, false]).show(ui, |ui| {
            for (title, fav) in [(t("Favorites"), true), (t("All presets"), false)] {
                let group: Vec<_> = found.iter().filter(|p| p.favorite == fav).collect();
                if group.is_empty() { continue; }
                ui.add_space(4.0);
                ui.label(RichText::new(title).font(semi(12.5)).color(pal().dim));
                for p in group {
                    let sel = Some(&p.id) == cur.as_ref();
                    let frame = Frame::new().fill(if sel { soft(pal().accent) } else { pal().panel })
                        .stroke(Stroke::new(1.5, if sel { pal().accent } else { pal().panel })).corner_radius(CornerRadius::same(14)).inner_margin(egui::Margin::symmetric(8, 3));
                    frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), Layout::right_to_left(Align::Center), |ui| {
                            if star(ui, p.favorite) { app.send(Request::SetFavorite { id: p.id.clone(), favorite: !p.favorite }); }
                            if sel { let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover()); paint_icon(ui.painter(), r.center(), 16.0, Icon::Check, pal().accent); }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                let name = egui::Button::new(RichText::new(&p.name).font(semi(13.5))).frame(false).truncate();
                                if ui.add(name).clicked() && !sel { app.send(Request::SelectPreset { channel: c, id: p.id.clone() }); }
                            });
                        });
                    });
                }
            }
        });
        if let Some(p) = list.iter().find(|p| Some(&p.id) == cur.as_ref()).cloned() {
            ui.add_space(6.0);
            ui.horizontal(|ui| preset_actions(app, ui, c, &p.id, &p.name));
        }
    });
}

/// The preset row of the microphone page.
fn preset_row(app: &mut App, ui: &mut Ui, c: Channel) {
    let (list, cur) = presets(app, c);
    let sel = list.iter().find(|p| Some(&p.id) == cur.as_ref()).cloned();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Preset").color(pal().dim));
        let name = sel.as_ref().map_or_else(|| t("Choose a preset").into_owned(), |p| p.name.clone());
        egui::ComboBox::from_id_salt(("presets", c as u8)).width(240.0).height(420.0).selected_text(RichText::new(name).font(semi(14.0))).show_ui(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut app.search).hint_text(t("Search…")).desired_width(220.0));
            let q = app.search.to_lowercase();
            for p in list.iter().filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q)) {
                let label = format!("{}{}", if p.favorite { "★ " } else { "" }, p.name);
                if ui.selectable_label(Some(&p.id) == cur.as_ref(), label).clicked() { app.send(Request::SelectPreset { channel: c, id: p.id.clone() }); }
            }
        });
        if let Some(p) = sel {
            if star(ui, p.favorite) { app.send(Request::SetFavorite { id: p.id.clone(), favorite: !p.favorite }); }
            preset_actions(app, ui, c, &p.id, &p.name);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ab_button(app, ui));
    });
}

/// A/B: hold to hear the channel without effects. Only the button's own press and release count: the hotkey sets bypass too.
fn ab_button(app: &mut App, ui: &mut Ui) {
    let b = egui::Button::new(RichText::new(t("Hold for A/B")).font(semi(13.5))).selected(app.snap.bypass).stroke(Stroke::new(1.5, pal().accent)).min_size(vec2(150.0, 38.0));
    let r = ui.add(b).on_hover_text(t("Hold to hear without effects, release to hear them again"));
    let down = r.is_pointer_button_down_on();
    if down != app.ab_held { app.ab_held = down; app.snap.bypass = down; app.call(Request::Bypass(down)); }
}

/// Switch, name and hint, slider, value: one preset effect.
#[allow(clippy::too_many_arguments)]
fn toggle_slider(app: &mut App, ui: &mut Ui, label: &str, hint: &str, get: fn(&mut PresetData) -> &mut Option<Toggle>, range: std::ops::RangeInclusive<f64>, suffix: &str, default: f64) {
    let Some(p) = &app.preset else { return };
    let mut tg = get(&mut p.data.clone()).unwrap_or(Toggle { enabled: false, value: default });
    let mut changed = false;
    let pct = suffix.is_empty();
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        let width = ui.available_width();
        changed |= switch(ui, &mut tg.enabled).changed();
        let label_w = (width * 0.42).min(230.0);
        ui.allocate_ui_with_layout(vec2(label_w, 36.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(label_w);
            ui.spacing_mut().item_spacing.y = 0.0;
            if hint.is_empty() { ui.add_space(8.0); }
            ui.add(egui::Label::new(RichText::new(label).font(semi(13.5))).truncate());
            if !hint.is_empty() { ui.add(egui::Label::new(RichText::new(hint).small().color(pal().dim)).truncate()); }
        });
        let w = (ui.available_width() - 56.0).max(60.0);
        ui.add_enabled_ui(tg.enabled, |ui| {
            changed |= slider(ui, &mut tg.value, range.clone(), if pct { 0.01 } else { 1.0 }, w, pal().accent, label).changed();
        });
        let value = if pct { t("%{n}%").replace("%{n}", &format!("{:.0}", tg.value * 100.0)) } else { format!("{:.0}{suffix}", tg.value) };
        ui.label(RichText::new(value).font(bold(13.0)).color(if tg.enabled { pal().text } else { pal().dim }));
    });
    if changed { app.edit(|d| *get(d) = Some(tg)); }
}

fn voice_toggle(app: &mut App, ui: &mut Ui, i: usize) {
    match i {
        0 => toggle_slider(app, ui, "ClearCast AI", &t("Keyboard, fans, people in the room"), |d| &mut d.noise_canceling_state, 0.0..=1.0, "", 1.0),
        1 => toggle_slider(app, ui, &t("Noise reduction"), &t("Lighter, steady background noise."), |d| &mut d.noise_reduction_state, 0.0..=1.0, "", 1.0),
        2 => toggle_slider(app, ui, &t("Noise gate"), &t("Silence below this level."), |d| &mut d.noise_gate_state, -80.0..=0.0, " dB", -45.0),
        3 => toggle_slider(app, ui, &t("Automatic noise gate"), "", |d| &mut d.automatic_noise_gate_state, 0.0..=1.0, "", 1.0),
        4 => toggle_slider(app, ui, &t("Impact noise reduction"), &t("Clicks, taps and bumps."), |d| &mut d.impact_noise_reduction_state, 0.0..=1.0, "", 0.5),
        5 => toggle_slider(app, ui, &t("Volume stabilizer"), &t("Evens out loud and quiet speech."), |d| &mut d.volume_stabilizer_state, 0.0..=1.0, "", 0.5),
        _ => toggle_slider(app, ui, &t("Studio voice"), &t("De-esser, compressor, presence"), |d| &mut d.open_gg_studio_voice, 0.0..=1.0, "", 0.6),
    }
}

/// Chat: what is done to other people's voices, and which AI model does it.
fn incoming_voices(app: &mut App, ui: &mut Ui) {
    card(ui, |ui| {
        header(ui, &t("Incoming voices"), Some(&t("Cleans up what your teammates send you.")));
        for i in 0..7 { voice_toggle(app, ui, i); }
        ui.add_enabled_ui(false, |ui| { ui.label(t("Echo cancellation (AEC) — coming later")); });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("AI model")).font(semi(13.5))).on_hover_text(t("Used by ClearCast AI. Loaded only while it is switched on."));
            let cur = (app.snap.denoiser == DenoiserKind::DeepFilter) as usize;
            if let Some(i) = segmented(ui, &["RNNoise".into(), "DeepFilterNet3".into()], Some(cur)) {
                app.send(Request::SetDenoiser(if i == 0 { DenoiserKind::Rnnoise } else { DenoiserKind::DeepFilter }));
            }
        });
    });
    ui.add_space(GAP);
}

/// The ready level the preset and AI model amount to, if any.
fn noise_level(d: &PresetData, model: DenoiserKind) -> Option<Noise> {
    let on = |t: Option<Toggle>| t.is_some_and(|t| t.enabled);
    match (on(d.noise_canceling_state), on(d.open_gg_studio_voice), model) {
        (false, false, _) => Some(Noise::Off),
        (true, false, DenoiserKind::Rnnoise) => Some(Noise::Light),
        (true, false, DenoiserKind::DeepFilter) => Some(Noise::Best),
        (true, true, DenoiserKind::DeepFilter) => Some(Noise::Studio),
        _ => None,
    }
}

/// A big either-or card with a radio mark; returns true when clicked.
pub fn choice(ui: &mut Ui, selected: bool, title: &str, body: &str, width: f32, height: f32) -> bool {
    let frame = Frame::new().fill(if selected { soft(pal().accent) } else { pal().panel }).stroke(Stroke::new(2.0, if selected { pal().accent } else { pal().panel })).corner_radius(CornerRadius::same(18)).inner_margin(16);
    let r = frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.set_min_height(height);
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(semi(15.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                    if selected { ui.painter().circle_filled(r.center(), 10.0, pal().accent); paint_icon(ui.painter(), r.center(), 13.0, Icon::Check, on_fill(pal().accent)); }
                    else { ui.painter().circle_stroke(r.center(), 9.0, Stroke::new(1.5, pal().dim)); }
                });
            });
            ui.add(egui::Label::new(RichText::new(body).small().color(pal().dim)).wrap());
        });
    }).response;
    let r = r.interact(egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, title));
    if r.has_focus() { ui.painter().rect_stroke(r.rect.expand(2.0), CornerRadius::same(20), Stroke::new(1.5, pal().text), egui::StrokeKind::Outside); }
    r.clicked()
}

fn microphone(app: &mut App, ui: &mut Ui) {
    let Some(p) = &app.preset else { return };
    let level = noise_level(&p.data, app.snap.denoiser);
    let gate = p.data.noise_gate_state.filter(|g| g.enabled).map(|g| g.value as f32);
    let bands = p.data.parametric_eq.as_ref().filter(|e| e.enabled).map_or(0, |e| e.ordered().iter().filter(|(_, f)| f.enabled && f.gain != 0.0).count());
    let width = (ui.available_width() - 3.0 * GAP) / 4.0 - 36.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (n, title, body) in noise_options() {
            if choice(ui, level == Some(n), &title, &body, width, 74.0) { apply_noise(app, n); }
        }
    });
    ui.add_space(GAP);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(t("Output level")).font(bold(15.0)));
                if gate.is_some() { ui.label(RichText::new(t("The line is the noise gate's threshold.")).small().color(pal().dim)); }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut on = app.snap.settings.mic_monitor;
                ui.label(RichText::new(t("Hear yourself (mic monitor)")).font(semi(13.5)));
                if switch(ui, &mut on).changed() { app.set_settings(|s| s.mic_monitor = on); }
            });
        });
        level_meter(ui, app.meters[5], gate, channel(Channel::Mic));
    });
    ui.add_space(GAP);
    card(ui, |ui| {
        header(ui, &t("Fine tuning"), Some(&t("Processed before apps hear your microphone.")));
        ui.columns(2, |cols| {
            for i in 0..4 { voice_toggle(app, &mut cols[0], i); }
            for i in 4..7 { voice_toggle(app, &mut cols[1], i); }
            let ui = &mut cols[1];
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(t("Parametric equalizer")).font(semi(13.5)));
                    ui.label(RichText::new(t("%{n} bands active").replace("%{n}", &bands.to_string())).small().color(pal().dim));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(if app.mic_eq { t("Close") } else { t("Open") }).clicked() { app.mic_eq = !app.mic_eq; }
                });
            });
        });
    });
    ui.add_space(GAP);
    if app.mic_eq { eq_card(app, ui); }
}

fn type_name(k: FilterType) -> std::borrow::Cow<'static, str> {
    t(match k {
        FilterType::PeakingEq => "Peak", FilterType::LowShelving => "Low shelf", FilterType::HighShelving => "High shelf",
        FilterType::LowPass => "Low pass", FilterType::HighPass => "High pass", FilterType::NotchFilter => "Notch",
        FilterType::BandPassPeak0Db => "Band pass", FilterType::BandPassPeakQ => "Band pass (Q)",
    })
}

/// A small caption over a control.
fn column(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().color(pal().dim));
        ui.horizontal(add);
    });
}

/// Exact values of one band ("Detailed"), with arrows to step through them.
fn band_editor(app: &mut App, ui: &mut Ui, data: &mut PresetData) -> bool {
    let Some(eq) = &mut data.parametric_eq else { return false };
    let bands = eq.ordered();
    let Some(pos) = bands.iter().position(|(i, _)| *i == app.band).or((!bands.is_empty()).then_some(0)) else { return false };
    let (i, mut f) = bands[pos];
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        column(ui, &t("Band"), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if icon_button(ui, Icon::Left, &t("Previous band")).clicked() { app.band = bands[(pos + bands.len() - 1) % bands.len()].0; }
            ui.label(RichText::new(format!("{i} / {}", bands.len())).font(bold(14.0)).color(pal().bands[(i - 1) % 10]));
            if icon_button(ui, Icon::Right, &t("Next band")).clicked() { app.band = bands[(pos + 1) % bands.len()].0; }
        });
        column(ui, &t("Type"), |ui| {
            egui::ComboBox::from_id_salt("ftype").width(128.0).selected_text(type_name(f.kind)).show_ui(ui, |ui| {
                for k in [FilterType::PeakingEq, FilterType::LowShelving, FilterType::HighShelving, FilterType::LowPass, FilterType::HighPass, FilterType::NotchFilter, FilterType::BandPassPeak0Db, FilterType::BandPassPeakQ] {
                    changed |= ui.selectable_value(&mut f.kind, k, type_name(k)).changed();
                }
            });
        });
        column(ui, &t("Frequency"), |ui| {
            let speed = f.frequency * 0.005;
            changed |= ui.add_sized(vec2(88.0, 32.0), egui::DragValue::new(&mut f.frequency).range(20.0..=20000.0).speed(speed).suffix(" Hz").max_decimals(0)).changed();
        });
        column(ui, &t("Gain"), |ui| {
            ui.add_enabled_ui(has_gain(f.kind), |ui| { changed |= ui.add_sized(vec2(72.0, 32.0), egui::DragValue::new(&mut f.gain).range(-12.0..=12.0).speed(0.1).suffix(" dB").fixed_decimals(1)).changed(); });
        });
        column(ui, "Q", |ui| { changed |= ui.add_sized(vec2(56.0, 32.0), egui::DragValue::new(&mut f.q_factor).range(0.1..=20.0).speed(0.01).fixed_decimals(2)).changed(); });
        column(ui, &t("On"), |ui| { changed |= switch(ui, &mut f.enabled).changed(); });
    });
    if changed { eq.set(i, f); }
    changed
}

fn eq_card(app: &mut App, ui: &mut Ui) {
    let Some(p) = &app.preset else { return };
    let mut data = p.data.clone();
    let (mut changed, mut flatten) = (false, false);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let mut on = data.parametric_eq.as_ref().is_none_or(|e| e.enabled);
            if switch(ui, &mut on).changed() { if let Some(e) = &mut data.parametric_eq { e.enabled = on; changed = true; } }
            ui.label(RichText::new(t("Parametric equalizer")).font(bold(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(i) = segmented(ui, &[t("Simple"), t("Detailed")], Some(app.detail as usize)) { app.detail = i == 1; }
                if ui.button(t("Flatten")).on_hover_text(t("Set every band to 0 dB")).clicked() { flatten = true; }
            });
        });
        ui.add_space(6.0);
        let w = ui.available_width();
        regions(ui, w);
        let active = data.enabled() && data.parametric_eq.as_ref().is_none_or(|e| e.enabled) && !app.snap.bypass;
        changed |= eq_graph(ui, &mut data, &mut app.band, vec2(w, 250.0), active);
        ui.label(RichText::new(t("Drag a dot: frequency and gain · wheel: Q · right-click: band on/off")).small().color(pal().dim));
        if app.detail {
            ui.add_space(6.0);
            changed |= band_editor(app, ui, &mut data);
        }
    });
    if changed { app.edit(|d| *d = data); }
    if flatten {
        app.edit_whole(t("EQ flattened"), |d| if let Some(e) = &mut d.parametric_eq { for (i, mut f) in e.ordered() { f.gain = 0.0; e.set(i, f); } });
    }
    ui.add_space(GAP);
}

fn quick_settings(app: &mut App, ui: &mut Ui, c: Channel) {
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, |ui| {
            header(ui, &t("Quick settings"), None);
            toggle_slider(app, ui, &t("Bass boost"), "", |d| &mut d.bass_boost_state, 0.0..=12.0, " dB", 3.0);
            toggle_slider(app, ui, &t("Voice clarity"), "", |d| &mut d.voice_clarity_state, 0.0..=12.0, " dB", 3.0);
            toggle_slider(app, ui, &t("Treble boost"), "", |d| &mut d.treble_boost_state, 0.0..=12.0, " dB", 3.0);
            if let Some(p) = &app.preset {
                let mut g = p.data.general_gain.unwrap_or(0.0);
                ui.label(RichText::new(t("Overall gain")).font(semi(13.5)));
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 62.0).max(60.0);
                    if slider(ui, &mut g, -12.0..=12.0, 0.5, w, pal().accent, &t("Overall gain")).changed() { app.edit(|d| d.general_gain = Some(g)); }
                    ui.label(RichText::new(format!("{g:.1} dB")).font(bold(13.0)));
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
                ui.add_enabled_ui(sv.enabled, |ui| {
                    let cur = ["quiet", "balanced", "loud"].iter().position(|k| *k == sv.loudness);
                    if let Some(i) = segmented(ui, &[t("Quiet"), t("Balanced"), t("Loud")], cur) { sv.loudness = ["quiet", "balanced", "loud"][i].into(); ch = true; }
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
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(t("Virtual surround 7.1")).font(semi(13.5)));
                            ui.label(RichText::new(t("When the game outputs 7.1")).small().color(pal().dim));
                        });
                    });
                }
            }
        });
    });
}

/// The channels as pills: render channels of the current mode, then the microphone page.
fn channel_pills(app: &mut App, ui: &mut Ui, c: Channel) {
    let mut all: Vec<Channel> = app.render_channels().to_vec();
    all.push(Channel::Mic);
    ui.horizontal(|ui| {
        for k in all {
            let on = k == c;
            let (fill, ink) = if on { (pal().text, on_fill(pal().text)) } else { (pal().panel, pal().text) };
            let label = if k == Channel::Game && app.render_channels().len() == 1 { t("All sound") } else { channel_name(k) };
            let galley = ui.painter().layout_no_wrap(label.to_string(), semi(14.0), ink);
            let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 50.0, 38.0), egui::Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label.as_ref()));
            ui.painter().rect(r, CornerRadius::same(19), fill, Stroke::new(1.0, if on || resp.hovered() || resp.has_focus() { pal().dim } else { pal().line }), egui::StrokeKind::Inside);
            paint_icon(ui.painter(), egui::pos2(r.min.x + 22.0, r.center().y), 16.0, channel_icon(k), if on { ink } else { channel(k) });
            ui.painter().galley(egui::pos2(r.min.x + 36.0, r.center().y - galley.size().y / 2.0), galley, ink);
            if resp.clicked() { app.open(Tab::Ch(k)); }
        }
        if c != Channel::Mic { ui.with_layout(Layout::right_to_left(Align::Center), |ui| ab_button(app, ui)); }
    });
    ui.add_space(GAP);
}

pub fn show(app: &mut App, ui: &mut Ui, c: Channel) {
    let (title, hint) = if c == Channel::Mic {
        (t("Microphone"), t("Pick a level. Listen to yourself while you talk and decide."))
    } else {
        (t("Equalizer"), t("Pick a preset first, then fine-tune if you like."))
    };
    crate::page_header(app, ui, &title, &hint, |_, _| {});
    if c == Channel::Mic {
        preset_row(app, ui, c);
        ui.add_space(GAP);
    } else {
        channel_pills(app, ui, c);
    }
    if app.preset.is_none() { ui.label(RichText::new(t("No preset for this channel.")).color(pal().dim)); return; }
    if c == Channel::Mic { return microphone(app, ui); }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        preset_list(app, ui, c);
        ui.vertical(|ui| {
            if c == Channel::Chat { incoming_voices(app, ui); }
            eq_card(app, ui);
            if c != Channel::Chat { quick_settings(app, ui, c); }
        });
    });
}
