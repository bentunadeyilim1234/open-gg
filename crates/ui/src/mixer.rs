//! Mixer: one column per channel (fader + meter, mute, preset, apps), ChatMix.
use crate::theme::{bold, channel, pal, semi};
use crate::widgets::*;
use crate::{App, Tab};
use egui::{vec2, Align, CornerRadius, Frame, Layout, RichText, Slider, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{Mode, Request};
use ogg_core::Channel;
use std::borrow::Cow;

pub fn channel_name(c: Channel) -> Cow<'static, str> {
    t(match c { Channel::Game => "Game", Channel::Chat => "Chat", Channel::Media => "Media", Channel::Aux => "Aux", Channel::Mic => "Microphone" })
}

fn meter_index(c: Channel) -> usize { match c { Channel::Game => 1, Channel::Chat => 2, Channel::Media => 3, Channel::Aux => 4, Channel::Mic => 5 } }

const COL_W: f32 = 168.0;
/// Memory slots: 0 = tallest column last frame, 1 = tallest so far this frame.
fn col_h(slot: u8) -> egui::Id { egui::Id::unique(("mixer_col_h", slot)) }

/// One mixer column. `ch` None = master.
fn column(app: &mut App, ui: &mut Ui, ch: Option<Channel>) {
    let color = ch.map(channel).unwrap_or(pal().accent);
    let st = match ch { Some(c) => app.snap.channels.get(&c).cloned().unwrap_or_default(), None => app.snap.master.clone() };
    let title = match ch {
        None => t("Master").into_owned(),
        Some(Channel::Game) if app.snap.mode == Mode::Single => t("Equalizer").into_owned(),
        Some(c) => channel_name(c).into_owned(),
    };
    let meter = app.meters[ch.map(meter_index).unwrap_or(0)];
    let ctx = ui.ctx().clone();
    Frame::new().fill(pal().panel).corner_radius(CornerRadius::same(12)).inner_margin(egui::Margin { left: 12, right: 12, top: 0, bottom: 14 }).show(ui, |ui| ui.vertical(|ui| {
        ui.set_width(COL_W);
        let top = ui.max_rect();
        ui.painter().rect_filled(egui::Rect::from_min_size(top.min - vec2(12.0, 0.0), vec2(COL_W + 24.0, 4.0)), CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }, color);
        ui.add_space(14.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title.to_uppercase()).font(bold(14.0)).color(color));
            let sub = match ch { None => app.device_name(&app.snap.output_device), Some(Channel::Mic) => app.device_name(&app.snap.mic_device), Some(c) => c.vad_endpoint().to_string() };
            ui.add(egui::Label::new(RichText::new(sub).small().color(pal().dim)).truncate()).on_hover_text(t("Change it on the Headset page"));
            // Every column reserves the badge row so all faders start and end at the same height.
            // allocate_ui shrinks to its contents, so take a fixed rect and draw the chip inside it.
            let (row, _) = ui.allocate_exact_size(vec2(COL_W, 24.0), egui::Sense::hover());
            // new_child draws inside the reserved row without moving this column's cursor.
            if ch == Some(Channel::Game) || ch.is_none() {
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(Layout::top_down(Align::Center)));
                chip(&mut c, &if ch.is_none() { t("Headset") } else { t("Windows default") }, pal().dim);
            }
            ui.add_space(6.0);
            let mut v = st.volume;
            if fader(ui, &mut v, meter, color, 250.0).changed() {
                match ch { Some(c) => app.snap.channels.entry(c).or_default().volume = v, None => app.snap.master.volume = v }
                app.call(Request::SetVolume { channel: ch, volume: v });
            }
            ui.add_space(6.0);
            // Level and mute side by side, one fixed-height row.
            ui.allocate_ui_with_layout(vec2(COL_W, 30.0), egui::Layout::left_to_right(Align::Center), |ui| {
                ui.add_space((COL_W - 92.0) / 2.0);
                ui.add_sized(vec2(44.0, 30.0), egui::Label::new(RichText::new(format!("{:.0}%", v * 100.0)).font(semi(13.0)).color(pal().dim)));
                let mut m = st.muted;
                if speaker(ui, &mut m).changed() { app.send(Request::SetMute { channel: ch, muted: m }); }
            });
            ui.add_space(8.0);
            match ch {
                Some(c) => {
                    let preset = st.preset_id.as_ref().and_then(|id| app.snap.presets.iter().find(|p| &p.id == id)).map(|p| p.name.clone()).unwrap_or("—".into());
                    let b = egui::Button::new(RichText::new(preset).font(semi(14.0))).corner_radius(CornerRadius::same(17)).min_size(vec2(COL_W, 34.0)).truncate();
                    if ui.add(b).on_hover_text(t("Edit preset")).clicked() { app.open(Tab::Ch(c)); }
                }
                None => { ui.add_space(34.0); }
            }
        });
        // Apps: drag a chip onto another column to route it (multi mode only).
        if app.snap.mode == Mode::Multi && ch != Some(Channel::Mic) {
            ui.add_space(8.0);
            ui.separator();
            let (_, dropped) = ui.dnd_drop_zone::<u32, ()>(Frame::new().inner_margin(2), |ui| {
                ui.set_min_size(vec2(COL_W - 4.0, 44.0));
                let apps: Vec<_> = app.snap.apps.iter().filter(|a| a.channel == ch && (ch.is_some() || a.channel.is_none())).cloned().collect();
                if apps.is_empty() { ui.label(RichText::new(t("Drop apps here")).small().color(pal().dim.gamma_multiply(0.7))); }
                for a in apps {
                    let tex = app.icon(&ctx, a.pid);
                    ui.dnd_drag_source(egui::Id::unique(("app", a.pid)), a.pid, |ui| {
                        Frame::new().fill(pal().panel2).corner_radius(CornerRadius::same(12)).inner_margin(vec2(6.0, 3.0)).show(ui, |ui| {
                            ui.set_width(COL_W - 16.0);
                            ui.horizontal(|ui| {
                                match &tex { Some(tx) => { ui.add(egui::Image::new(tx).fit_to_exact_size(vec2(18.0, 18.0))); } None => { ui.label("▪"); } }
                                ui.add(egui::Label::new(RichText::new(&a.name).small()).truncate());
                            });
                        });
                    }).response.on_hover_text(t("Drag to another channel"));
                }
            });
            if let Some(pid) = dropped { app.send(Request::RouteApp { pid: *pid, channel: ch }); }
        }
        // Equal column heights: pad to the tallest column of the previous frame.
        let used = ui.min_rect().height();
        let (prev, cur) = ui.ctx().data(|d| (d.get_temp::<f32>(col_h(0)).unwrap_or(0.0), d.get_temp::<f32>(col_h(1)).unwrap_or(0.0)));
        if used < prev { ui.add_space(prev - used); }
        ui.ctx().data_mut(|d| d.insert_temp(col_h(1), cur.max(used)));
    }));
}

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Mixer")).font(bold(22.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut m = app.snap.mode;
            ui.selectable_value(&mut m, Mode::Multi, t("Game / Chat / Media / Aux")).on_hover_text(t("Sonar-style separate virtual devices and ChatMix"));
            ui.selectable_value(&mut m, Mode::Single, t("Single EQ")).on_hover_text(t("One virtual device, least CPU and memory"));
            if m != app.snap.mode { app.send(Request::SetMode(m)); }
        });
    });
    ui.add_space(12.0);
    ui.ctx().data_mut(|d| d.insert_temp(col_h(1), 0.0f32));
    egui::ScrollArea::horizontal().id_salt("mixcols").show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            column(app, ui, None);
            ui.add_space(8.0);
            for &c in app.render_channels() { column(app, ui, Some(c)); }
            ui.add_space(8.0);
            column(app, ui, Some(Channel::Mic));
        });
    });
    ui.ctx().data_mut(|d| { let cur = d.get_temp::<f32>(col_h(1)).unwrap_or(0.0); d.insert_temp(col_h(0), cur) });
    if app.snap.mode == Mode::Multi {
        ui.add_space(14.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("CHATMIX").font(bold(13.0)));
                ui.add_space(12.0);
                ui.label(RichText::new(channel_name(Channel::Game)).font(semi(13.0)).color(channel(Channel::Game)));
                let mut v = app.snap.chatmix;
                ui.spacing_mut().slider_width = (ui.available_width() - 90.0).max(120.0);
                let r = ui.add(Slider::new(&mut v, -1.0..=1.0).show_value(false)).on_hover_text(t("Double-click: center"));
                if r.double_clicked() { v = 0.0; }
                if r.changed() || r.double_clicked() { app.snap.chatmix = v; app.call(Request::SetChatmix(v)); }
                ui.label(RichText::new(channel_name(Channel::Chat)).font(semi(13.0)).color(channel(Channel::Chat)));
            });
            ui.label(RichText::new(t("Drag apps between columns to route them. Master = apps on the Windows default device.")).small().color(pal().dim));
        });
    }
}
