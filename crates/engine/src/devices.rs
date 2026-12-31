//! Endpoint lookup. Sonar VAD endpoints are found by friendly name; they are never offered as
//! output or microphone, which would feed our own output back into the mix.
use ogg_core::ipc::DeviceInfo;
use ogg_core::Channel;
use wasapi::{Device, DeviceEnumerator, Direction};

pub fn is_sonar(name: &str) -> bool { name.contains("SteelSeries Sonar") }
/// Sonar VAD or VB-Audio cable: never offered as headset or mic.
fn is_virtual(name: &str) -> bool { is_sonar(name) || name.contains("VB-Audio") }

/// VB-Audio cables used when the Sonar VAD is missing: Game on the main cable, the mic on cable B
/// (the free VB-Cable has one cable; Chat/Media/Aux need the Sonar VAD).
fn vb_endpoint(ch: Channel, capture: bool) -> Option<&'static str> {
    match (ch, capture) { (Channel::Game, false) => Some("CABLE Input"), (Channel::Mic, false) => Some("CABLE-B Input"), (Channel::Mic, true) => Some("CABLE-B Output"), _ => None }
}

/// Backend the user picked in Settings (`BackendPref` as u8); the controller keeps it current.
static PREF: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn set_pref(p: BackendPref) { PREF.store(p as u8, std::sync::atomic::Ordering::Relaxed); }

/// Whether the Sonar VAD carries the audio: when installed, unless VB-Cable is picked and present.
fn use_sonar<'a>(names: impl Iterator<Item = &'a str> + Clone) -> bool {
    let sonar = names.clone().any(|n| n.contains(Channel::Game.vad_endpoint()) || n.contains(Channel::Mic.vad_endpoint()));
    let vb = names.into_iter().any(|n| n.contains("CABLE Input"));
    sonar && !(vb && PREF.load(std::sync::atomic::Ordering::Relaxed) == BackendPref::VbCable as u8)
}

/// The virtual endpoint name of `ch` among `names`: Sonar's or VB-Cable's, see `use_sonar`.
fn endpoint<'a>(names: impl Iterator<Item = &'a str> + Clone, ch: Channel, capture: bool) -> Option<&'a str> {
    let want = if use_sonar(names.clone()) { Some(ch.vad_endpoint()) } else { vb_endpoint(ch, capture) };
    want.and_then(|w| names.into_iter().find(|n| n.contains(w)))
}

use ogg_core::ipc::{Backend, BackendPref};
/// The active backend, and whether each one is installed.
pub fn backend(en: &DeviceEnumerator) -> (Backend, bool, bool) {
    let names: Vec<_> = each(en, Direction::Render).into_iter().map(|(_, n)| n).collect();
    let it = names.iter().map(String::as_str);
    let (sonar, vb) = (it.clone().any(|n| n.contains(Channel::Game.vad_endpoint())), it.clone().any(|n| n.contains("CABLE Input")));
    let active = if use_sonar(it) { Backend::SonarVad } else if vb { Backend::VbCable } else { Backend::Missing };
    (active, sonar, vb)
}

fn each(en: &DeviceEnumerator, dir: Direction) -> Vec<(Device, String)> {
    let Ok(col) = en.get_device_collection(dir) else { return Vec::new() };
    (0..col.get_nbr_devices().unwrap_or(0))
        .filter_map(|i| { let d = col.get_device_at_index(i).ok()?; let n = d.get_friendlyname().ok()?; Some((d, n)) })
        .collect()
}

pub fn vad_render(en: &DeviceEnumerator, ch: Channel) -> Option<Device> {
    let all = each(en, Direction::Render);
    let name = endpoint(all.iter().map(|(_, n)| n.as_str()), ch, false)?.to_string();
    all.into_iter().find(|(_, n)| *n == name).map(|(d, _)| d)
}

pub fn vad_present(en: &DeviceEnumerator) -> bool { vad_render(en, Channel::Game).is_some() }

/// Real (non-Sonar) render and capture endpoints.
pub fn list(en: &DeviceEnumerator) -> Vec<DeviceInfo> {
    let mut v = Vec::new();
    for (dir, capture) in [(Direction::Render, false), (Direction::Capture, true)] {
        for (d, name) in each(en, dir) {
            if is_virtual(&name) { continue; }
            if let Ok(id) = d.get_id() { v.push(DeviceInfo { id, name, capture }); }
        }
    }
    v
}

/// The Windows default device, which may be a virtual one.
pub fn windows_default(en: &DeviceEnumerator, capture: bool) -> Option<String> {
    en.get_default_device(if capture { Direction::Capture } else { Direction::Render }).ok()?.get_id().ok()
}

/// Saved choice if still present, else a SteelSeries headset, else `default` (the Windows default from before
/// OpenGG replaced it), else any device.
pub fn pick(all: &[DeviceInfo], capture: bool, saved: Option<&str>, default: Option<&str>) -> Option<String> {
    let all = || all.iter().filter(|d| d.capture == capture);
    let by_id = |id: Option<&str>| id.and_then(|id| all().find(|d| d.id == id));
    by_id(saved).or_else(|| all().find(|d| d.name.contains("Arctis") || d.name.contains("SteelSeries")))
        .or_else(|| by_id(default)).or_else(|| all().next()).map(|d| d.id.clone())
}

/// Id of the capture side of the Sonar microphone cable (what apps should record from).
pub fn vad_capture_mic(en: &DeviceEnumerator) -> Option<String> {
    let renders: Vec<_> = each(en, Direction::Render).into_iter().map(|(_, n)| n).collect();
    let want = if use_sonar(renders.iter().map(String::as_str)) { Channel::Mic.vad_endpoint() } else { vb_endpoint(Channel::Mic, true)? };
    each(en, Direction::Capture).into_iter().find(|(_, n)| n.contains(want)).and_then(|(d, _)| d.get_id().ok())
}

/// Apps currently holding an audio session, and which virtual channel they play on (None = elsewhere).
pub fn sessions(en: &DeviceEnumerator, procs: &std::collections::HashMap<u32, String>) -> Vec<ogg_core::ipc::AppSession> {
    let me = std::process::id();
    // Windows keeps an app's old, inactive session on the device it left, so an app can be listed on
    // several devices. Prefer its saved route, then the device with an active stream.
    let mut out: Vec<(ogg_core::ipc::AppSession, bool)> = Vec::new();
    let all = each(en, Direction::Render);
    let names: Vec<String> = all.iter().map(|(_, n)| n.clone()).collect();
    let mut ids: Vec<(String, Option<Channel>)> = Vec::new();
    for (d, name) in all {
        let ch = Channel::RENDER.into_iter().find(|c| endpoint(names.iter().map(|s| s.as_str()), *c, false) == Some(name.as_str()));
        if let Ok(id) = d.get_id() { ids.push((id, ch)); }
        let Ok(e) = d.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else { continue };
        for i in 0..e.get_count().unwrap_or(0) {
            let Ok(s) = e.get_session(i) else { continue };
            let Ok(pid) = s.get_process_id() else { continue };
            if pid == 0 || pid == me { continue; }
            let Some(exe) = procs.get(&pid) else { continue };
            let active = matches!(s.get_state(), Ok(wasapi::SessionState::Active));
            match out.iter_mut().find(|(a, _)| a.pid == pid) {
                Some((a, was_active)) => { if (active && !*was_active) || a.channel.is_none() { a.channel = ch; *was_active |= active; } }
                None => out.push((ogg_core::ipc::AppSession { pid, name: exe.trim_end_matches(".exe").to_string(), channel: ch }, active)),
            }
        }
    }
    let routed = crate::sys::routed_outputs(&out.iter().map(|(a, _)| a.pid).collect::<Vec<_>>());
    let mut out: Vec<_> = out.into_iter().map(|(mut a, _)| {
        if let Some((_, ch)) = routed.get(&a.pid).and_then(|r| ids.iter().find(|(id, _)| id.eq_ignore_ascii_case(r))) { a.channel = *ch; }
        a
    }).collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Detaches Sonar's APO from the virtual render endpoints, remembering each original CLSID in `backup`.
/// Without this the APO keeps sending those endpoints to the headset with GG's last EQ, next to ours.
pub fn detach_sonar_apo(en: &DeviceEnumerator, backup: &mut std::collections::BTreeMap<String, String>) -> usize {
    let mut n = 0;
    for ch in Channel::RENDER {
        let Some(id) = vad_render(en, ch).and_then(|d| d.get_id().ok()) else { continue };
        let Some(clsid) = crate::sys::endpoint_effect(&id).filter(|c| crate::sys::is_sonar_apo(c)) else { continue };
        if crate::sys::set_endpoint_effect(&id, crate::sys::NULL_CLSID).is_ok() {
            crate::sys::bounce_endpoint(&id); // the running pipeline keeps the APO until rebuilt
            backup.entry(id).or_insert(clsid);
            n += 1;
        }
    }
    n
}

/// Puts back what `detach_sonar_apo` removed; entries that fail stay in `backup` for a later try.
pub fn restore_sonar_apo(backup: &mut std::collections::BTreeMap<String, String>) {
    backup.retain(|id, clsid| {
        let failed = crate::sys::set_endpoint_effect(id, clsid).is_err();
        if !failed { crate::sys::bounce_endpoint(id); }
        failed
    });
}

/// Sets `dirty` whenever Windows adds, removes, enables or disables an audio endpoint or changes a default,
/// so device lookups (several ms each) only run when something changed.
pub struct Watch { en: windows::Win32::Media::Audio::IMMDeviceEnumerator, client: windows::Win32::Media::Audio::IMMNotificationClient }

#[windows::core::implement(windows::Win32::Media::Audio::IMMNotificationClient)]
struct DeviceEvents(std::sync::Arc<std::sync::atomic::AtomicBool>);

#[allow(non_snake_case)]
impl windows::Win32::Media::Audio::IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _: &windows::core::PCWSTR, _: windows::Win32::Media::Audio::DEVICE_STATE) -> windows::core::Result<()> { self.mark() }
    fn OnDeviceAdded(&self, _: &windows::core::PCWSTR) -> windows::core::Result<()> { self.mark() }
    fn OnDeviceRemoved(&self, _: &windows::core::PCWSTR) -> windows::core::Result<()> { self.mark() }
    fn OnDefaultDeviceChanged(&self, _: windows::Win32::Media::Audio::EDataFlow, _: windows::Win32::Media::Audio::ERole, _: &windows::core::PCWSTR) -> windows::core::Result<()> { self.mark() }
    // Volume and format changes fire this constantly; a renamed endpoint is caught by the periodic re-check.
    fn OnPropertyValueChanged(&self, _: &windows::core::PCWSTR, _: &windows::Win32::Foundation::PROPERTYKEY) -> windows::core::Result<()> { Ok(()) }
}
impl DeviceEvents_Impl {
    fn mark(&self) -> windows::core::Result<()> { self.0.store(true, std::sync::atomic::Ordering::Relaxed); Ok(()) }
}

impl Watch {
    pub fn new(dirty: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Option<Self> {
        use windows::Win32::Media::Audio::{IMMDeviceEnumerator, IMMNotificationClient, MMDeviceEnumerator};
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
        // SAFETY: COM is initialized (MTA) on this thread; the client stays registered until `drop`.
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let client: IMMNotificationClient = DeviceEvents(dirty).into();
            en.RegisterEndpointNotificationCallback(&client).ok()?;
            Some(Self { en, client })
        }
    }
}
// SAFETY: both objects live in the multithreaded apartment (created after CoInitializeEx(MTA)), where the
// device enumerator is free-threaded; the controller holding them is only used behind a Mutex.
unsafe impl Send for Watch {}
impl Drop for Watch {
    // SAFETY: unregisters the client registered in `new`.
    fn drop(&mut self) { unsafe { let _ = self.en.UnregisterEndpointNotificationCallback(&self.client); } }
}

/// Some app other than OpenGG has an active recording stream on the capture endpoint `id`.
pub fn recording(en: &DeviceEnumerator, id: &str) -> bool {
    let me = std::process::id();
    let Ok(e) = en.get_device(id).and_then(|d| d.get_iaudiosessionmanager()).and_then(|m| m.get_audiosessionenumerator()) else { return true };
    (0..e.get_count().unwrap_or(0)).filter_map(|i| e.get_session(i).ok())
        .any(|s| s.get_process_id().is_ok_and(|p| p != me) && matches!(s.get_state(), Ok(wasapi::SessionState::Active)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dev(id: &str, name: &str, capture: bool) -> DeviceInfo { DeviceInfo { id: id.into(), name: name.into(), capture } }

    #[test]
    fn picks_the_default_from_before_opengg_not_the_first_device() {
        let mut all = vec![dev("hdmi", "Monitor", false), dev("spk", "Speakers", false), dev("cam", "Webcam", true), dev("mic", "Mic", true)];
        assert_eq!(pick(&all, false, None, Some("spk")).as_deref(), Some("spk"));
        assert_eq!(pick(&all, true, None, Some("mic")).as_deref(), Some("mic"));
        assert_eq!(pick(&all, false, Some("hdmi"), Some("spk")).as_deref(), Some("hdmi"));
        assert_eq!(pick(&all, false, Some("gone"), Some("gone")).as_deref(), Some("hdmi"));
        all.push(dev("arctis", "Arctis Nova 5", false));
        assert_eq!(pick(&all, false, None, Some("spk")).as_deref(), Some("arctis"));
        assert_eq!(pick(&[], false, None, None), None);
    }
}
