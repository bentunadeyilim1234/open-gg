//! Settings → Hotkeys: one row per action with a key-capture button, plus activation sounds.
use crate::theme::{bold, pal, semi};
use crate::widgets::*;
use crate::App;
use egui::{Key, RichText, Ui};
use ogg_core::hotkey::{self, Action, Binding, MOD_ALT, MOD_CONTROL, MOD_SHIFT, SOUNDS};
use ogg_core::i18n::t;
use ogg_core::ipc::Request;

fn action_label(a: Action) -> String {
    match a {
        Action::MicMute => t("Mute or unmute the microphone").into(),
        Action::Effects => t("Effects on or off").into(),
        Action::NextPreset(ch) => t("Next favorite preset: %{channel}").replace("%{channel}", &crate::mixer::channel_name(ch)),
        Action::MicMonitor => t("Mic monitoring on or off").into(),
        Action::Bypass => t("Compare: bypass all effects").into(),
        Action::ShowWindow => t("Open OpenGG").into(),
        Action::SwitchMode => t("Switch Single / Multi mode").into(),
    }
}

/// Win32 virtual-key code for an egui key; None for keys a global hotkey should not use.
pub fn vk(key: Key) -> Option<u32> {
    let name = key.name();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() { return Some(name.as_bytes()[0].to_ascii_uppercase() as u32); }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) { return Some(0x6F + n); }
    Some(match key {
        Key::Space => 0x20, Key::Insert => 0x2D, Key::Delete => 0x2E, Key::Home => 0x24, Key::End => 0x23,
        Key::PageUp => 0x21, Key::PageDown => 0x22, Key::ArrowLeft => 0x25, Key::ArrowUp => 0x26, Key::ArrowRight => 0x27, Key::ArrowDown => 0x28,
        Key::Minus => 0xBD, Key::Equals | Key::Plus => 0xBB, Key::Comma => 0xBC, Key::Period => 0xBE, Key::Slash => 0xBF,
        Key::Semicolon => 0xBA, Key::OpenBracket => 0xDB, Key::CloseBracket => 0xDD, Key::Backslash => 0xDC, Key::Quote => 0xDE, Key::Backtick => 0xC0,
        _ => return None,
    })
}

fn set_binding(app: &mut App, a: Action, mods: u32, vk: u32) {
    app.set_settings(|s| {
        s.bindings.retain(|b| b.action != a);
        if vk != 0 { s.bindings.push(Binding { action: a, mods, vk }); }
    });
}

/// While a row is listening: Esc cancels, Backspace clears, anything else with a modifier binds.
fn capture(app: &mut App, ui: &mut Ui, a: Action) {
    let ev = ui.input(|i| i.events.iter().find_map(|e| match e {
        egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
        _ => None,
    }));
    let Some((key, m)) = ev else { return };
    match key {
        Key::Escape => app.capturing = None,
        Key::Backspace => { set_binding(app, a, 0, 0); app.capturing = None; }
        _ => if let Some(code) = vk(key) {
            let mods = if m.ctrl { MOD_CONTROL } else { 0 } | if m.alt { MOD_ALT } else { 0 } | if m.shift { MOD_SHIFT } else { 0 };
            // A bare letter as a global hotkey would swallow it everywhere; F-keys are fine alone.
            if mods == 0 && !(0x70..=0x87).contains(&code) { app.toast(t("Add Ctrl, Alt or Shift to the key")); return; }
            set_binding(app, a, mods, code);
            app.capturing = None;
        },
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    if let Some(a) = app.capturing { capture(app, ui, a); }
    let binds = app.snap.settings.bindings.clone();
    let mut on = app.snap.settings.hotkeys;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Global hotkeys")).font(bold(15.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if switch(ui, &mut on).changed() { app.set_settings(|s| s.hotkeys = on); }
            });
        });
        ui.add(egui::Label::new(RichText::new(t("Click, then press the new keys. Esc cancels, Backspace clears.")).small().color(pal().dim)).wrap());
        for a in Action::ALL {
            let b = binds.iter().find(|b| b.action == a && b.vk != 0);
            let dup = b.is_some_and(|b| binds.iter().filter(|o| o.vk == b.vk && o.mods == b.mods).count() > 1);
            let failed = on && b.is_some() && app.snap.hotkey_failed.contains(&a);
            ui.separator();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(action_label(a));
                    if dup { ui.label(RichText::new(t("Same keys as another action")).small().color(pal().warn)); }
                    if failed { ui.label(RichText::new(t("Another app already uses these keys")).small().color(pal().danger)); }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let listening = app.capturing == Some(a);
                    let text = if listening { t("Press a key…").into() } else { b.map_or_else(|| t("Not set").into(), |b| hotkey::label(b.mods, b.vk)) };
                    let mut btn = egui::Button::new(RichText::new(text).font(semi(13.0))).selected(listening).min_size(egui::vec2(130.0, 30.0));
                    if failed { btn = btn.stroke(egui::Stroke::new(1.5, pal().danger)); }
                    if ui.add_enabled(on, btn).clicked() { app.capturing = if listening { None } else { Some(a) }; }
                });
            });
        }
    });
    ui.add_space(12.0);
    let s = app.snap.settings.clone();
    let mut snd = s.sounds;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            if switch(ui, &mut snd).changed() { app.set_settings(|x| x.sounds = snd); }
            ui.label(RichText::new(t("Activation sounds")).font(bold(15.0)));
        });
        if !s.sounds { return; }
        let names: Vec<_> = SOUNDS.iter().map(|n| t(n)).collect();
        for (label, on_ev, cur) in [(t("Turned on"), true, s.sound_on), (t("Turned off"), false, s.sound_off)] {
            ui.horizontal(|ui| {
                ui.add_sized(egui::vec2(90.0, 30.0), egui::Label::new(RichText::new(label).color(pal().dim)));
                if let Some(i) = segmented(ui, &names, Some(cur as usize)) {
                    app.set_settings(|x| if on_ev { x.sound_on = i as u8 } else { x.sound_off = i as u8 });
                    app.send(Request::PreviewSound { sound: i as u8, on: on_ev, volume: s.sound_volume });
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add_sized(egui::vec2(90.0, 30.0), egui::Label::new(RichText::new(t("Volume")).color(pal().dim)));
            if let Some(i) = segmented(ui, &[t("Quiet"), t("Normal"), t("Loud")], Some(s.sound_volume as usize)) {
                app.set_settings(|x| x.sound_volume = i as u8);
                app.send(Request::PreviewSound { sound: s.sound_on, on: true, volume: i as u8 });
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use egui::Key;
    #[test]
    fn maps_keys_to_virtual_key_codes() {
        assert_eq!(super::vk(Key::M), Some(b'M' as u32));
        assert_eq!(super::vk(Key::Num7), Some(b'7' as u32));
        assert_eq!(super::vk(Key::F6), Some(0x75));
        assert_eq!(super::vk(Key::ArrowUp), Some(0x26));
        assert_eq!(super::vk(Key::Escape), None);
    }
}
