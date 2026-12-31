//! Mixer: ChatMix on top, then a card per channel (volume, meter, mute, preset, apps).
use crate::theme::{bold, channel, pal, semi, soft};
use crate::widgets::*;
use crate::{App, Tab};
use egui::{vec2, Align, Color32, CornerRadius, Frame, Layout, RichText, Stroke, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{Mode, Request};
use ogg_core::Channel;
use std::borrow::Cow;

pub fn channel_name(c: Channel) -> Cow<'static, str> {
    t(match c { Channel::Game => "Game", Channel::Chat => "Chat", Channel::Media => "Media", Channel::Aux => "Aux", Channel::Mic => "Microphone" })
}

pub fn channel_icon(c: Channel) -> Icon {
    match c { Channel::Game => Icon::Game, Channel::Chat => Icon::Chat, Channel::Media => Icon::Music, Channel::Aux => Icon::Aux, Channel::Mic => Icon::Mic }
}

fn meter_index(c: Channel) -> usize { match c { Channel::Game => 1, Channel::Chat => 2, Channel::Media => 3, Channel::Aux => 4, Channel::Mic => 5 } }

const GAP: f32 = 12.0;
const CARD_H: f32 = 224.0;

/// One channel card. `ch` None = master.
fn channel_card(app: &mut App, ui: &mut Ui, ch: Option<Channel>, width: f32) {
    let color = ch.map(channel).unwrap_or(pal().text);
    let st = match ch { Some(c) => app.snap.channels.get(&c).cloned().unwrap_or_default(), None => app.snap.master.clone() };
    let title = match ch {
        None => t("Master"),
        Some(Channel::Game) if app.snap.mode == Mode::Single => t("Equalizer"),
        Some(c) => channel_name(c),
    };
    let sub = match ch { None => app.device_name(&app.snap.output_device), Some(Channel::Mic) => app.device_name(&app.snap.mic_device), Some(c) => c.vad_endpoint().to_string() };
    let meter = app.meters[ch.map(meter_index).unwrap_or(0)];
    let ctx = ui.ctx().clone();
    card_w(ui, width, |ui| {
        ui.set_min_height(CARD_H);
        ui.horizontal(|ui| {
            tile(ui, ch.map(channel_icon).unwrap_or(Icon::Headphones), color, 44.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut m = st.muted;
                if mute_button(ui, &mut m, ch == Some(Channel::Mic), width < 200.0).changed() { app.send(Request::SetMute { channel: ch, muted: m }); }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        let room = ui.available_width() > 190.0;
                        ui.add(egui::Label::new(RichText::new(title.as_ref()).font(bold(17.0))).truncate());
                        if ch == Some(Channel::Game) && room { ui.label(RichText::new(t("Windows default")).font(semi(11.5)).color(pal().dim)); }
                    });
                    ui.add(egui::Label::new(RichText::new(sub).small().color(pal().dim)).truncate()).on_hover_text(t("Change it on the Headset page"));
                });
            });
        });
        ui.add_space(6.0);
        let mut v = st.volume as f64;
        ui.horizontal(|ui| {
            let w = ui.available_width() - 60.0;
            if slider(ui, &mut v, 0.0..=1.0, 0.0, w, if st.muted { pal().dim } else { color }, &title).changed() {
                let v = v as f32;
                match ch { Some(c) => app.snap.channels.entry(c).or_default().volume = v, None => app.snap.master.volume = v }
                app.call(Request::SetVolume { channel: ch, volume: v });
            }
            ui.label(RichText::new(t("%{n}%").replace("%{n}", &format!("{:.0}", v * 100.0))).font(bold(16.0)));
        });
        // Meter under the slider, the same length as its track.
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 60.0, 5.0), egui::Sense::hover());
        let r = r.shrink2(vec2(9.0, 0.0));
        ui.painter().rect_filled(r, CornerRadius::same(2), pal().well);
        let level = if st.muted { 0.0 } else { meter.clamp(0.0, 1.0).sqrt() };
        if level > 0.001 { ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2(r.width() * level, r.height())), CornerRadius::same(2), color); }
        ui.add_space(8.0);
        match ch {
            None => { ui.label(RichText::new(t("The volume of everything you hear")).small().color(pal().dim)); }
            Some(c) => { preset_row(app, ui, c, st.preset_id.as_deref()); }
        }
        if ch == Some(Channel::Mic) {
            ui.horizontal(|ui| {
                let mut on = app.snap.settings.mic_monitor;
                if switch(ui, &mut on).changed() { app.set_settings(|s| s.mic_monitor = on); }
                ui.label(RichText::new(t("Hear yourself")).font(semi(13.5)));
            });
        }
        // Apps: drag a chip onto another card to route it (multi mode only).
        if app.snap.mode == Mode::Multi && ch != Some(Channel::Mic) {
            ui.add_space(4.0);
            let zone = ui.vertical(|ui| {
                ui.set_min_size(vec2(ui.available_width(), 32.0));
                let apps: Vec<_> = app.snap.apps.iter().filter(|a| a.channel == ch).cloned().collect();
                ui.horizontal_wrapped(|ui| {
                    if apps.is_empty() { ui.label(RichText::new(t("Drop apps here")).small().color(pal().dim)); }
                    for a in apps {
                        let tex = app.icon(&ctx, a.pid);
                        ui.dnd_drag_source(egui::Id::unique(("app", a.pid)), a.pid, |ui| {
                            Frame::new().fill(pal().panel2).stroke(Stroke::new(1.0, pal().line)).corner_radius(CornerRadius::same(15)).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    match &tex {
                                        Some(tx) => { ui.add(egui::Image::new(tx).fit_to_exact_size(vec2(18.0, 18.0))); }
                                        None => {
                                            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                                            ui.painter().circle_filled(r.center(), 9.0, color);
                                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, a.name.chars().next().map_or_else(String::new, |c| c.to_uppercase().to_string()), bold(10.0), crate::theme::on_fill(color));
                                        }
                                    }
                                    ui.label(RichText::new(&a.name).font(semi(13.0)));
                                });
                            });
                        }).response.on_hover_text(t("Drag to another channel"));
                    }
                });
            }).response;
            // Outlined only while an app is dragged over it.
            if zone.dnd_hover_payload::<u32>().is_some() { ui.painter().rect_stroke(zone.rect.expand(3.0), CornerRadius::same(16), Stroke::new(1.5, color), egui::StrokeKind::Outside); }
            let dropped = zone.dnd_release_payload::<u32>();
            if let Some(pid) = dropped { app.send(Request::RouteApp { pid: *pid, channel: ch }); }
        }
    });
}

/// The channel's preset picker and a shortcut to its page.
fn preset_row(app: &mut App, ui: &mut Ui, c: Channel, current: Option<&str>) {
    let list: Vec<_> = app.snap.presets.iter().filter(|p| p.channel == c).map(|p| (p.id.clone(), p.name.clone())).collect();
    let name = list.iter().find(|p| Some(p.0.as_str()) == current).map_or("—", |p| p.1.as_str()).to_string();
    ui.horizontal(|ui| {
        let edit = t("Edit");
        let edit_w = ui.painter().layout_no_wrap(edit.to_string(), semi(14.0), Color32::WHITE).size().x + 32.0;
        egui::ComboBox::from_id_salt(("mix_preset", c as u8)).width(ui.available_width() - edit_w - GAP).truncate().selected_text(name).show_ui(ui, |ui| {
            for (id, n) in &list {
                if ui.selectable_label(Some(id.as_str()) == current, n).clicked() { app.send(Request::SelectPreset { channel: c, id: id.clone() }); }
            }
        });
        if ui.add(egui::Button::new(RichText::new(edit).font(semi(14.0)).color(pal().accent)).fill(soft(pal().accent)).stroke(Stroke::NONE)).on_hover_text(t("Edit preset")).clicked() { app.open(Tab::Ch(c)); }
    });
}

fn chatmix(app: &mut App, ui: &mut Ui) {
    let on = crate::theme::on_accent(pal());
    Frame::new().fill(pal().accent).corner_radius(CornerRadius::same(18)).inner_margin(CARD_PAD).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(150.0);
                ui.label(RichText::new("ChatMix").font(bold(18.0)).color(on));
                ui.label(RichText::new(t("Balance between game and chat")).small().color(on));
            });
            let side = |ui: &mut Ui, c: Channel| ui.vertical(|ui| {
                ui.set_width(52.0);
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                    paint_icon(ui.painter(), r.center(), 20.0, channel_icon(c), on);
                    ui.label(RichText::new(channel_name(c)).font(semi(13.0)).color(on));
                });
            });
            side(ui, Channel::Game);
            let mut v = app.snap.chatmix as f64;
            let mut changed = false;
            let width = ui.available_width() - 52.0 - 110.0;
            Frame::new().fill(pal().panel).corner_radius(CornerRadius::same(22)).inner_margin(egui::Margin::symmetric(8, 8)).show(ui, |ui| {
                let r = slider(ui, &mut v, -1.0..=1.0, 0.0, width - 24.0, pal().accent, "ChatMix").on_hover_text(t("Double-click: center"));
                if r.double_clicked() { v = 0.0; }
                changed = r.changed() || r.double_clicked();
            });
            side(ui, Channel::Chat);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t("Center")).clicked() { v = 0.0; changed = true; }
            });
            if changed { app.snap.chatmix = v as f32; app.call(Request::SetChatmix(v as f32)); }
        });
    });
    ui.add_space(GAP);
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let multi = app.snap.mode == Mode::Multi;
    let hint = if multi { t("Drag apps between cards to route them. Master = apps on the Windows default device.") } else { t("One virtual device, least CPU and memory") };
    crate::page_header(app, ui, &t("Mixer"), &hint, |app, ui| {
        if let Some(i) = segmented(ui, &[t("Single EQ"), t("Game / Chat / Media / Aux")], Some(multi as usize)) {
            app.send(Request::SetMode(if i == 0 { Mode::Single } else { Mode::Multi }));
        }
    });
    if multi { chatmix(app, ui); }
    let mut cards = vec![None];
    cards.extend(app.render_channels().iter().map(|c| Some(*c)));
    cards.push(Some(Channel::Mic));
    let width = (ui.available_width() - 2.0 * GAP) / 3.0 - 2.0 * CARD_PAD;
    for row in cards.chunks(3) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for &ch in row { channel_card(app, ui, ch, width); }
        });
        ui.add_space(GAP);
    }
}
