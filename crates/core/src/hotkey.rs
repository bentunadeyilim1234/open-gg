//! Global hotkey bindings: actions, Win32 modifier bits and virtual-key names.
use crate::Channel;
use serde::{Deserialize, Serialize};

pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action { MicMute, Effects, NextPreset(Channel), MicMonitor, Bypass, ShowWindow, SwitchMode }

impl Action {
    pub const ALL: [Action; 11] = [
        Action::MicMute, Action::Effects, Action::NextPreset(Channel::Game), Action::NextPreset(Channel::Chat), Action::NextPreset(Channel::Media),
        Action::NextPreset(Channel::Aux), Action::NextPreset(Channel::Mic), Action::MicMonitor, Action::Bypass, Action::ShowWindow, Action::SwitchMode,
    ];
}

/// Built-in activation sounds; `AppSettings::sound_on/sound_off` index this.
pub const SOUNDS: [&str; 5] = ["Chime", "Blip", "Pop", "Bell", "Click"];

/// A key combination for an action (`vk` 0 = unbound).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding { pub action: Action, pub mods: u32, pub vk: u32 }

pub fn default_bindings() -> Vec<Binding> {
    // F-keys: AltGr is Ctrl+Alt, so Ctrl+Alt+letter would swallow characters such as € (AltGr+E).
    let ca = MOD_CONTROL | MOD_ALT;
    vec![
        Binding { action: Action::MicMute, mods: ca, vk: 0x78 }, // F9
        Binding { action: Action::Effects, mods: ca, vk: 0x79 }, // F10
        Binding { action: Action::NextPreset(Channel::Game), mods: ca, vk: 0x7A }, // F11
    ]
}

/// "Ctrl+Alt+M"-style label; empty when unbound.
pub fn label(mods: u32, vk: u32) -> String {
    if vk == 0 { return String::new(); }
    let mut s = String::new();
    for (bit, name) in [(MOD_CONTROL, "Ctrl+"), (MOD_ALT, "Alt+"), (MOD_SHIFT, "Shift+"), (MOD_WIN, "Win+")] { if mods & bit != 0 { s += name; } }
    s + &vk_name(vk)
}

pub fn vk_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x20 => "Space".into(), 0x0D => "Enter".into(), 0x09 => "Tab".into(), 0x2D => "Insert".into(), 0x2E => "Delete".into(),
        0x24 => "Home".into(), 0x23 => "End".into(), 0x21 => "PageUp".into(), 0x22 => "PageDown".into(),
        0x25 => "Left".into(), 0x26 => "Up".into(), 0x27 => "Right".into(), 0x28 => "Down".into(), 0x13 => "Pause".into(),
        0xBA => ";".into(), 0xBB => "=".into(), 0xBC => ",".into(), 0xBD => "-".into(), 0xBE => ".".into(), 0xBF => "/".into(), 0xC0 => "`".into(),
        0xDB => "[".into(), 0xDC => "\\".into(), 0xDD => "]".into(), 0xDE => "'".into(),
        _ => format!("0x{vk:02X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels() {
        assert_eq!(label(MOD_CONTROL | MOD_ALT, b'M' as u32), "Ctrl+Alt+M");
        assert_eq!(label(MOD_SHIFT, 0x75), "Shift+F6");
        assert_eq!(label(MOD_CONTROL, 0), "");
        assert_eq!(default_bindings().len(), 3);
    }
}
