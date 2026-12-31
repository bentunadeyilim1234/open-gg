//! Engine <-> UI protocol: one JSON object per line over the `\.\pipe\open-gg` named pipe.
use crate::{Channel, Preset, PresetData};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PIPE: &str = r"\\.\pipe\open-gg";
pub use ogg_hid_types::{Settings as HeadsetSettings, Status as HeadsetStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Mode {
    /// One EQ on the Game virtual device, which becomes the Windows default output.
    #[default]
    Single,
    /// Sonar-style Game / Chat / Media / Aux virtual devices, each with its own preset.
    Multi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DenoiserKind { #[default] Rnnoise, DeepFilter }

/// App preferences shared by engine and window (one source of truth, kept in the engine's state).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// "system", "tr" or "en".
    pub language: String,
    /// "dark", "light", "mocha", "latte" or "custom:<file stem>".
    pub theme: String,
    pub autostart: bool,
    /// Closing the window hides it, so the tray opens it instantly (costs the window's memory).
    pub keep_window_warm: bool,
    /// Windows' own title bar instead of the one drawn in the window.
    pub native_titlebar: bool,
    /// Global hotkeys on/off (all bindings).
    pub hotkeys: bool,
    pub bindings: Vec<crate::hotkey::Binding>,
    /// Short sounds when a hotkey or the tray changes something.
    pub sounds: bool,
    /// Index into the built-in sounds for "turned on" / "turned off" events.
    pub sound_on: u8,
    pub sound_off: u8,
    /// 0 quiet, 1 medium, 2 loud.
    pub sound_volume: u8,
    /// Which virtual cable to use when both are installed.
    pub backend: BackendPref,
    pub check_updates: bool,
    /// A version the user chose to skip ("Later").
    pub skipped_version: String,
    pub low_battery_alert: bool,
    /// Hear your processed mic in the headset.
    pub mic_monitor: bool,
    pub setup_done: bool,
}
impl Default for AppSettings {
    fn default() -> Self {
        Self { language: "system".into(), theme: "light".into(), autostart: false, keep_window_warm: true, native_titlebar: false, hotkeys: true, low_battery_alert: true, mic_monitor: false, setup_done: false,
               bindings: crate::hotkey::default_bindings(), sounds: true, sound_on: 0, sound_off: 1, sound_volume: 1, backend: BackendPref::Auto,
               check_updates: true, skipped_version: String::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BackendPref { #[default] Auto, SonarVad, VbCable }

/// Which virtual cable carries the audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Backend { SonarVad, VbCable, #[default] Missing }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DriverStatus {
    pub backend: Backend,
    /// GG's Sonar driver files are on disk (GG installed).
    pub gg_driver: bool,
    /// OpenGG's own copy of those files (%LOCALAPPDATA%\OpenGG\vad).
    pub local_copy: bool,
    /// Installed virtual cables, so Settings can offer a switch when both are.
    #[serde(default)]
    pub sonar_present: bool,
    #[serde(default)]
    pub vb_present: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelState { pub volume: f32, pub muted: bool, pub preset_id: Option<String> }
impl Default for ChannelState { fn default() -> Self { Self { volume: 1.0, muted: false, preset_id: None } } }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo { pub id: String, pub name: String, pub capture: bool }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetSummary { pub id: String, pub name: String, pub channel: Channel, pub favorite: bool }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSession { pub pid: u32, pub name: String, pub channel: Option<Channel> }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Headset {
    pub product: String, pub status: Option<HeadsetStatus>, pub settings: Option<HeadsetSettings>,
    /// Last values OpenGG wrote; the headset cannot report these two.
    #[serde(default)] pub mic_led: Option<u8>,
    #[serde(default)] pub inactive_minutes: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UpdateInfo {
    pub version: String,
    /// Release notes (GitHub markdown).
    pub notes: String,
    /// Release page.
    pub url: String,
    /// The .zip asset, when the release has one.
    pub asset_url: Option<String>,
}

/// Where the update check or install stands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum UpdateState {
    #[default]
    NotChecked,
    Checking,
    /// Checked; `Snapshot::update` says whether a newer release exists.
    Checked,
    Failed(String),
    Installing,
    /// Files replaced; the engine restarts into the new version (the window closes and reopens).
    Restarting,
}

/// Everything the UI shows, except preset bodies and meters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub mode: Mode,
    pub enabled: bool,
    pub master: ChannelState,
    pub channels: BTreeMap<Channel, ChannelState>,
    /// -1 all game, 0 both full, 1 all chat.
    pub chatmix: f32,
    pub output_device: Option<String>,
    pub mic_device: Option<String>,
    pub denoiser: DenoiserKind,
    pub devices: Vec<DeviceInfo>,
    pub presets: Vec<PresetSummary>,
    pub apps: Vec<AppSession>,
    pub headset: Option<Headset>,
    /// Problems the user must act on (Sonar still running, device missing...).
    pub warnings: Vec<String>,
    pub settings: AppSettings,
    pub driver: DriverStatus,
    /// A/B: effects bypassed for comparison (not saved).
    pub bypass: bool,
    /// Hotkey actions whose keys could not be registered (used by another app).
    #[serde(default)]
    pub hotkey_failed: Vec<crate::hotkey::Action>,
    /// A newer GitHub release, when the update check found one.
    #[serde(default)]
    pub update: Option<UpdateInfo>,
    #[serde(default)]
    pub update_state: UpdateState,
    /// Dropouts OpenGG heard itself make since it started.
    #[serde(default)]
    pub audio_gaps: u32,
    /// Bumped on every change, so the UI can skip identical snapshots.
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum HeadsetCmd { Sidetone(u8), MicVolume(u8), MicLed(u8), VolumeLimiter(bool), InactiveMinutes(u8) }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    Snapshot { since: u64 },
    Meters,
    GetPreset(String),
    /// Live edit of a preset body; applied to audio at once and saved.
    SetPresetData { id: String, data: PresetData },
    SelectPreset { channel: Channel, id: String },
    SavePresetAs { channel: Channel, name: String, data: PresetData },
    RenamePreset { id: String, name: String },
    DeletePreset(String),
    SetFavorite { id: String, favorite: bool },
    ImportSonar,
    /// The preset with this id as SteelSeries GG has it now (read-only); `Reply::Preset(None)` if GG has no such preset.
    SonarPreset(String),
    /// Plays an activation sound now (Settings preview).
    PreviewSound { sound: u8, on: bool, volume: u8 },
    ImportFile { path: String, channel: Channel },
    ExportFile { id: String, path: String },
    /// `None` = master.
    SetVolume { channel: Option<Channel>, volume: f32 },
    SetMute { channel: Option<Channel>, muted: bool },
    SetChatmix(f32),
    SetMode(Mode),
    SetEnabled(bool),
    SetOutput(String),
    SetMic(String),
    SetDenoiser(DenoiserKind),
    Headset(HeadsetCmd),
    RouteApp { pid: u32, channel: Option<Channel> },
    SetSettings(AppSettings),
    /// Install the Sonar VAD (UAC prompt) from the local copy or GG's folder. Blocks until done.
    InstallVad,
    /// Copy GG's VAD driver files so GG can be uninstalled.
    KeepVadCopy,
    /// A/B comparison: bypass every effect while true (not saved).
    Bypass(bool),
    /// Ask GitHub for the latest release now (the answer arrives in later snapshots).
    CheckUpdates,
    /// Download the newer release, replace the program files and restart into it.
    InstallUpdate,
    /// Stop the engine; Windows defaults go back to the real headset.
    Quit,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Reply {
    Snapshot(Option<Box<Snapshot>>),
    /// Peak levels 0..1: master, game, chat, media, aux, mic.
    Meters([f32; 6]),
    Preset(Option<Preset>),
    /// Sonar presets imported, except `skipped` that could not be read.
    Imported { skipped: usize },
    Ok,
    Err(String),
}
