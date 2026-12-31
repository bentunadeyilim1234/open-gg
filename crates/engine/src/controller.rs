//! Owns state and the audio/mic workers; answers UI requests.
use crate::audio::{self, MixParams, Shared};
use crate::state::State;
use crate::{devices, mic, sys};
use ogg_core::i18n::t;
use ogg_core::ipc::*;
use ogg_core::{Channel, Preset};
use ogg_dsp::chain::ChainParams;
use ogg_dsp::mic::{DeepFilter, Denoiser, MicParams, Rnnoise};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use wasapi::DeviceEnumerator;

/// How long a worker that failed waits before the same setup is tried again; one that had run longer than this
/// (the device changed its format, say) restarts at once. Each try opens the devices, and
/// audio effects some drivers load per stream (Realtek's) keep memory in audiodg every time.
const RETRY: Duration = Duration::from_secs(15);

struct Worker { since: Instant, stop: Arc<AtomicBool>, handle: JoinHandle<Result<(), String>> }
impl Worker {
    fn spawn(name: &str, f: impl FnOnce(Arc<AtomicBool>) -> Result<(), String> + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        Self { since: Instant::now(), stop, handle: std::thread::Builder::new().name(name.into()).spawn(move || f(s)).unwrap() }
    }
    fn finish(self) -> Result<(), String> { self.stop.store(true, Ordering::Relaxed); self.handle.join().unwrap_or(Err("worker panicked".into())) }
}

#[derive(Clone, PartialEq)]
struct RenderKey { output: String, channels: Vec<Channel>, backend: Backend }
#[derive(Clone, PartialEq)]
struct MicKey { mic: String, backend: Backend }

pub struct Controller {
    pub st: State,
    pub shared: Arc<Shared>,
    mic_params: Arc<Mutex<(u64, MicParams)>>,
    render: Option<(RenderKey, Worker)>,
    mic: Option<(MicKey, Worker)>,
    /// The last worker that stopped with an error, so the same setup is not retried on every tick.
    render_failed: Option<(RenderKey, Instant, String)>,
    mic_failed: Option<(MicKey, Instant, String)>,
    devices: Vec<DeviceInfo>,
    apps: Vec<AppSession>,
    pub headset: Arc<Mutex<Option<Headset>>>,
    pub hid_rev: Arc<AtomicU64>,
    seen_hid_rev: u64,
    hid_tx: mpsc::Sender<HeadsetCmd>,
    warnings: Vec<String>,
    driver: DriverStatus,
    /// SteelSeriesSonar.exe is running: stay idle so audio is not processed twice.
    sonar: bool,
    errors: Vec<String>,
    pub quit: bool,
    apo_checked: bool,
    revision: u64,
    params_rev: u64,
    save_due: bool,
    ticks: u64,
    defaults_set: Option<(Mode, Backend)>,
    /// Whether the Chat/Media/Aux endpoints were last shown or hidden (None: not decided, or GG was in charge).
    extras_shown: Option<bool>,
    seen_xruns: u32,
    /// A/B: effects off for comparison; not saved.
    pub bypass: bool,
    /// Settings changes the main thread applies (autostart, hotkeys, tray).
    pub settings_rev: u64,
    /// AI denoiser kind last handed to each worker (None = nothing sent since it started).
    ai_sent: [Option<Option<DenoiserKind>>; 2],
    /// Bound actions whose keys Windows refused (taken by another app).
    hotkey_failed: Vec<ogg_core::hotkey::Action>,
    pub update: Option<ogg_core::ipc::UpdateInfo>,
    pub update_state: UpdateState,
    /// To the update thread: `false` check now, `true` install the found release.
    pub update_tx: Option<mpsc::Sender<bool>>,
    /// Quit was for an update: start the new engine after shutting down.
    pub restart: bool,
    /// Set by Windows device notifications; device lookups run only then (and every 30 s as a safety net).
    dev_dirty: Arc<AtomicBool>,
    _watch: Option<devices::Watch>,
    dev: Option<DevCache>,
    /// Last time the window asked for a snapshot / for meters.
    watched: Instant,
    metered: Instant,
}

/// Device lookups, kept until a device event or a changed setting makes them stale.
struct DevCache {
    inputs: (Option<String>, Option<String>, BackendPref, bool),
    backend: Backend,
    out: Option<String>,
    mic: Option<String>,
    vad: bool,
    mic_capture: Option<String>,
}

/// The model behind Sonar's "ClearCast AI" switch.
/// Built on the worker thread, never the audio loop; `None` when the preset has AI noise cancelling off,
/// so the DeepFilterNet model is only in memory while it is used.
fn ai_denoiser(kind: Option<DenoiserKind>) -> Option<Box<dyn Denoiser>> {
    Some(match kind? {
        DenoiserKind::Rnnoise => Box::new(Rnnoise::new()),
        DenoiserKind::DeepFilter => Box::new(DeepFilter::new()),
    })
}

impl Controller {
    pub fn new(st: State, hid_tx: mpsc::Sender<HeadsetCmd>) -> Self {
        let mut c = Self {
            st, shared: Arc::new(Shared::new()), mic_params: Arc::new(Mutex::new((0, MicParams::default()))),
            render: None, mic: None, render_failed: None, mic_failed: None, devices: Vec::new(), apps: Vec::new(),
            headset: Arc::new(Mutex::new(None)), hid_rev: Arc::new(AtomicU64::new(0)), seen_hid_rev: 0, hid_tx,
            warnings: Vec::new(), driver: DriverStatus::default(), sonar: false, errors: Vec::new(), quit: false, apo_checked: false, revision: 1, params_rev: 0, save_due: false, ticks: 0, defaults_set: None, extras_shown: None, seen_xruns: 0, bypass: false, settings_rev: 0, ai_sent: [None, None], hotkey_failed: Vec::new(), update: None, update_state: UpdateState::NotChecked, update_tx: None, restart: false,
            dev_dirty: Arc::new(AtomicBool::new(true)), _watch: None, dev: None, watched: Instant::now(), metered: Instant::now() - Duration::from_secs(60),
        };
        c._watch = devices::Watch::new(c.dev_dirty.clone());
        c.push_params();
        c
    }

    fn changed(&mut self) { self.revision += 1; self.save_due = true; }

    /// Recomputes DSP settings from state and hands them to the audio threads.
    fn push_params(&mut self) {
        let st = &self.st;
        let on = st.enabled && !self.bypass;
        self.shared.monitor_on.store(st.settings.mic_monitor, Ordering::Relaxed);
        let mut p = MixParams::default();
        for ch in Channel::RENDER {
            let i = audio::index(ch);
            if on { if let Some(pr) = st.selected(ch) {
                p.chains[i] = ChainParams::from_preset(&pr.data);
                // Sonar's Chat presets are voice presets (noise reduction for incoming voices).
                if ch == Channel::Chat { p.chat_voice = Some(MicParams::from_preset(&pr.data)).filter(|m| m.is_voice()); }
            } }
            let cs = &st.channels[&ch];
            let mix = match ch { Channel::Game => (1.0 - st.chatmix).min(1.0), Channel::Chat => (1.0 + st.chatmix).min(1.0), _ => 1.0 };
            p.gains[i] = if cs.muted { 0.0 } else { cs.volume * cs.volume * mix }; // squared: closer to perceived loudness
        }
        p.master = if st.master.muted { 0.0 } else { st.master.volume * st.master.volume };
        let mut m = if on { st.selected(Channel::Mic).map(|p| MicParams::from_preset(&p.data)).unwrap_or_default() } else { MicParams::default() };
        let mc = &st.channels[&Channel::Mic];
        m.eq.gain_db += if mc.muted { -120.0 } else { 40.0 * mc.volume.max(1e-3).log10() };
        self.params_rev += 1;
        *self.shared.params.lock().unwrap() = (self.params_rev, p);
        *self.mic_params.lock().unwrap() = (self.params_rev, m);
    }

    /// The AI denoiser `ch` needs: its preset has ClearCast AI on (Chat only while its device is in use).
    fn ai_for(&self, ch: Channel) -> Option<DenoiserKind> {
        if ch == Channel::Chat && !self.st.active_render().contains(&Channel::Chat) { return None; }
        let p = self.st.selected(ch).filter(|_| self.st.enabled)?;
        MicParams::from_preset(&p.data).ai_nc.map(|_| self.st.denoiser)
    }

    /// Builds a changed AI denoiser on a helper thread and drops it into the worker's slot (no restart, no gap).
    fn sync_ai(&mut self) {
        for (i, ch) in [Channel::Chat, Channel::Mic].into_iter().enumerate() {
            let running = if i == 0 { self.render.is_some() } else { self.mic.is_some() };
            let want = self.ai_for(ch);
            if !running || self.ai_sent[i] == Some(want) { continue; }
            self.ai_sent[i] = Some(want);
            let shared = self.shared.clone();
            // shortcut: two quick changes can finish out of order (a slow DeepFilter load landing last); the next real change fixes it.
            std::thread::spawn(move || {
                let d = ai_denoiser(want);
                *(if i == 0 { &shared.chat_ai } else { &shared.mic_ai }).lock().unwrap() = Some(d);
            });
        }
    }

    /// Called twice a second from the main loop: restarts failed workers, refreshes devices and apps.
    pub fn tick(&mut self) {
        self.ticks += 1;
        let en = DeviceEnumerator::new().ok();
        let watching = self.watched.elapsed() < Duration::from_secs(3);
        if let Some(en) = &en { self.devices_sync(en); }
        // The app list is only shown in the window; without it, only look for SteelSeries Sonar (every 6 s).
        if self.ticks % if watching { 6 } else { 12 } == 1 { self.refresh(en.as_ref(), watching); }
        self.sync_hid();

        self.errors.clear();
        let dev = self.dev.as_ref().map(|d| (d.backend, d.out.clone(), d.mic.clone(), d.vad, d.mic_capture.clone()));
        if let (Some(en), Some((backend, out, micd, present, mic_capture))) = (&en, dev) {
            if self.sonar { (self.defaults_set, self.extras_shown) = (None, None); } // GG changes both; redo them when it quits
            // Game and Microphone are always shown, also with VB-Cable: otherwise the Sonar driver counts as installed
            // but can never be picked. The others only while they are read.
            let extras = backend == Backend::SonarVad && self.st.mode == Mode::Multi;
            if !self.sonar && (self.extras_shown != Some(extras) || self.ticks % 6 == 1 && !self.driver.sonar_present) {
                self.extras_shown = Some(extras);
                if sys::show_sonar_endpoints(|n| extras || ![Channel::Chat, Channel::Media, Channel::Aux].iter().any(|c| n.contains(c.vad_endpoint()))) > 0 {
                    self.dev_dirty.store(true, Ordering::Relaxed);
                    self.apo_checked = false; // endpoints that were hidden still have Sonar's effects
                    return; // the workers start on the next tick, with the new endpoints
                }
            }
            let vad = present && !self.sonar;
            let listening = self.st.settings.mic_monitor || self.metered.elapsed() < Duration::from_millis(1500)
                || mic_capture.as_deref().is_none_or(|id| devices::recording(en, id));
            self.shared.mic_wanted.store(listening, Ordering::Relaxed);
            if vad && !self.apo_checked {
                self.apo_checked = true;
                if devices::detach_sonar_apo(en, &mut self.st.apo_backup) > 0 { self.st.save(); }
            }
            if self.sonar && !self.st.apo_backup.is_empty() { self.restore_apo(); } // GG is back: give it its effects
            let rkey = out.filter(|_| vad).map(|output| RenderKey { output, channels: self.st.active_render().to_vec(), backend });
            let mkey = micd.filter(|_| vad).map(|mic| MicKey { mic, backend });
            self.sync_render(rkey);
            self.sync_mic(mkey);
            self.sync_ai();
            if vad && self.defaults_set != Some((self.st.mode, backend)) { self.set_windows_defaults(en, backend); }
        }
        let xruns = self.shared.xruns.load(Ordering::Relaxed);
        if xruns != self.seen_xruns { self.seen_xruns = xruns; self.revision += 1; }
        if self.save_due && self.ticks % 4 == 0 { self.st.save(); self.save_due = false; }
    }

    /// A new headset reading becomes a new snapshot revision (checked on every snapshot request, so a
    /// confirmed setting shows without waiting for the next tick).
    fn sync_hid(&mut self) {
        let hr = self.hid_rev.load(Ordering::Relaxed);
        if hr != self.seen_hid_rev { self.seen_hid_rev = hr; self.revision += 1; }
    }

    fn sync_render(&mut self, key: Option<RenderKey>) {
        if let Some((k, w)) = self.render.take() {
            if Some(&k) == key.as_ref() && !w.handle.is_finished() { self.render = Some((k, w)); return; }
            let ran = w.since.elapsed();
            if let Err(e) = w.finish() { if ran < RETRY { self.render_failed = Some((k, Instant::now(), format!("{}: {e}", t("Audio output")))); } }
        }
        self.ai_sent[0] = None; // a new worker starts without AI; sync_ai sends it
        if let Some((k, at, e)) = &self.render_failed {
            if Some(k) == key.as_ref() && at.elapsed() < RETRY { self.errors.push(e.clone()); return; }
        }
        self.render_failed = None;
        if let Some(k) = key {
            let (shared, kk) = (self.shared.clone(), k.clone());
            self.render = Some((k, Worker::spawn("ogg-render", move |stop| audio::run(shared, kk.output, kk.channels, stop))));
        }
    }

    fn sync_mic(&mut self, key: Option<MicKey>) {
        if let Some((k, w)) = self.mic.take() {
            if Some(&k) == key.as_ref() && !w.handle.is_finished() { self.mic = Some((k, w)); return; }
            let ran = w.since.elapsed();
            if let Err(e) = w.finish() { if ran < RETRY { self.mic_failed = Some((k, Instant::now(), format!("{}: {e}", t("Microphone")))); } }
        }
        self.ai_sent[1] = None;
        if let Some((k, at, e)) = &self.mic_failed {
            if Some(k) == key.as_ref() && at.elapsed() < RETRY { self.errors.push(e.clone()); return; }
        }
        self.mic_failed = None;
        if let Some(k) = key {
            let (shared, params, mic) = (self.shared.clone(), self.mic_params.clone(), k.mic.clone());
            self.mic = Some((k, Worker::spawn("ogg-mic", move |stop| mic::run(shared, params, mic, Box::new(Rnnoise::new()), stop))));
        }
    }

    /// Points Windows (and so every app that follows the default) at the virtual devices.
    fn set_windows_defaults(&mut self, en: &DeviceEnumerator, backend: Backend) {
        let id = |ch: Channel| devices::vad_render(en, ch).and_then(|d| d.get_id().ok());
        let mut ok = true;
        if let Some(g) = id(Channel::Game) { ok &= sys::set_default_device(&g, &sys::MEDIA_ROLES).is_ok(); }
        let comms = if self.st.mode == Mode::Multi { id(Channel::Chat) } else { id(Channel::Game) };
        if let Some(c) = comms { ok &= sys::set_default_device(&c, &sys::COMMS_ROLE).is_ok(); }
        if let Some(m) = devices::vad_capture_mic(en) { ok &= sys::set_default_device(&m, &sys::ALL_ROLES).is_ok(); }
        if ok { self.defaults_set = Some((self.st.mode, backend)); }
    }

    fn restore_apo(&mut self) {
        devices::restore_sonar_apo(&mut self.st.apo_backup);
        self.apo_checked = false;
        self.st.save();
    }

    /// On quit: hand Windows back the real headset so audio keeps working without us.
    pub fn shutdown(&mut self) {
        self.sync_render(None);
        self.sync_mic(None);
        if !self.st.apo_backup.is_empty() { self.restore_apo(); }
        // Only undo what we changed; with Sonar in charge the defaults are its business.
        if let (Some(_), Ok(en)) = (self.defaults_set, DeviceEnumerator::new()) {
            let all = devices::list(&en);
            for id in [devices::pick(&all, false, self.st.output_device.as_deref(), self.st.default_output.as_deref()),
                       devices::pick(&all, true, self.st.mic_device.as_deref(), self.st.default_mic.as_deref())].into_iter().flatten() {
                let _ = sys::set_default_device(&id, &sys::ALL_ROLES); // best effort: nothing else to do if Windows refuses
            }
            sys::show_sonar_endpoints(|_| false); // apps routed to a channel go back to the headset
        }
        self.st.save();
    }

    /// Re-reads devices after a Windows device event, a changed device setting, or every 30 s.
    fn devices_sync(&mut self, en: &DeviceEnumerator) {
        let st = &mut self.st;
        let inputs = (st.output_device.clone(), st.mic_device.clone(), st.settings.backend, self.sonar);
        let stale = self.dev_dirty.swap(false, Ordering::Relaxed) || self.ticks % 60 == 1 || self.dev.as_ref().is_none_or(|d| d.inputs != inputs);
        if !stale { return; }
        devices::set_pref(st.settings.backend);
        let (backend, sonar_present, vb_present) = devices::backend(en);
        let devices = devices::list(en);
        // Remembered only until we replace the Windows defaults: after that they name our virtual devices.
        if self.defaults_set.is_none() {
            for (capture, slot) in [(false, &mut st.default_output), (true, &mut st.default_mic)] {
                let def = devices::windows_default(en, capture).filter(|id| devices.iter().any(|d| d.id == *id));
                if def.is_some() && def != *slot { *slot = def; self.save_due = true; }
            }
        }
        let d = DevCache {
            backend, out: devices::pick(&devices, false, st.output_device.as_deref(), st.default_output.as_deref()),
            mic: devices::pick(&devices, true, st.mic_device.as_deref(), st.default_mic.as_deref()),
            vad: devices::vad_present(en), mic_capture: devices::vad_capture_mic(en), inputs,
        };
        let driver = DriverStatus { backend, sonar_present, vb_present, gg_driver: crate::vad::gg_dir().is_some(), local_copy: crate::vad::has_local_copy() };
        if driver != self.driver { self.driver = driver; self.revision += 1; }
        if devices != self.devices { self.devices = devices; self.revision += 1; }
        self.dev = Some(d);
    }

    fn refresh(&mut self, en: Option<&DeviceEnumerator>, apps: bool) {
        let Some(en) = en else { return };
        let procs = sys::processes();
        let apps = if apps { devices::sessions(en, &procs) } else { self.apps.clone() };
        self.sonar = procs.values().any(|n| n.eq_ignore_ascii_case("SteelSeriesSonar.exe"));
        let mut w = Vec::new();
        if !self.dev.as_ref().is_some_and(|d| d.vad) { w.push(t("SteelSeries Sonar virtual audio driver not found.").into_owned()); }
        if self.sonar { w.push(t("SteelSeries Sonar is running, OpenGG is waiting. Turn Sonar off in GG (or quit GG).").into_owned()); }
        w.extend(self.errors.iter().cloned());
        if apps != self.apps || w != self.warnings {
            (self.apps, self.warnings) = (apps, w);
            self.revision += 1;
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let st = &self.st;
        Snapshot {
            mode: st.mode, enabled: st.enabled, master: st.master.clone(), channels: st.channels.clone(), chatmix: st.chatmix,
            output_device: st.output_device.clone(), mic_device: st.mic_device.clone(), denoiser: st.denoiser,
            devices: self.devices.clone(), presets: st.summaries(), apps: self.apps.clone(),
            headset: self.headset.lock().unwrap().clone().map(|h| Headset { mic_led: st.mic_led, inactive_minutes: st.inactive_minutes, ..h }), warnings: self.warnings.clone(), revision: self.revision,
            settings: st.settings.clone(), bypass: self.bypass, hotkey_failed: self.hotkey_failed.clone(), update: self.update.clone(), update_state: self.update_state.clone(), driver: self.driver.clone(), audio_gaps: self.seen_xruns,
        }
    }

    pub fn handle(&mut self, r: Request) -> Reply {
        use Request::*;
        let reply = match r {
            Snapshot { since } => {
                // The window just (re)appeared: give it a fresh app list instead of one from before it was closed.
                if self.watched.elapsed() > Duration::from_secs(3) { self.watched = Instant::now(); self.refresh(DeviceEnumerator::new().ok().as_ref(), true); }
                self.watched = Instant::now();
                self.sync_hid();
                return Reply::Snapshot((since != self.revision).then(|| Box::new(self.snapshot())));
            }
            Meters => { self.metered = Instant::now(); self.shared.mic_wanted.store(true, Ordering::Relaxed); return Reply::Meters(self.shared.take_meters()) }
            GetPreset(id) => return Reply::Preset(self.st.preset(&id).cloned()),
            SetPresetData { id, data } => match self.st.preset_mut(&id) { Some(p) => { p.data = data; Reply::Ok } None => Reply::Err(t("No such preset").into()) },
            SelectPreset { channel, id } => {
                if self.st.preset(&id).is_none() { return Reply::Err(t("No such preset").into()); }
                self.st.channels.get_mut(&channel).unwrap().preset_id = Some(id); Reply::Ok
            }
            SavePresetAs { channel, name, data } => {
                let p = Preset { id: ogg_core::new_id(), name, channel, favorite: false, data };
                self.st.channels.get_mut(&channel).unwrap().preset_id = Some(p.id.clone());
                self.st.presets.push(p); Reply::Ok
            }
            RenamePreset { id, name } => { if let Some(p) = self.st.preset_mut(&id) { p.name = name; } Reply::Ok }
            DeletePreset(id) => { self.st.delete_preset(&id); Reply::Ok }
            SetFavorite { id, favorite } => {
                let n = self.st.presets.iter().filter(|p| p.favorite).count();
                match self.st.preset_mut(&id) {
                    Some(p) if favorite && !p.favorite && n >= 9 * 5 => Reply::Err(t("Favorites are full").into()),
                    Some(p) => { p.favorite = favorite; Reply::Ok }
                    None => Reply::Err(t("No such preset").into()),
                }
            }
            ImportSonar => match self.st.import_sonar() { Ok(skipped) => Reply::Imported { skipped }, Err(e) => Reply::Err(e) },
            SonarPreset(id) => return match crate::state::read_sonar() {
                Ok(imp) => Reply::Preset(imp.presets.into_iter().find(|p| p.id == id)),
                Err(e) => Reply::Err(e),
            },
            ImportFile { path, channel } => match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| Preset::from_json(&s, channel).map_err(|e| e.to_string())) {
                Ok(p) => { self.st.channels.get_mut(&p.channel).unwrap().preset_id = Some(p.id.clone()); self.st.presets.push(p); Reply::Ok }
                Err(e) => Reply::Err(e),
            },
            ExportFile { id, path } => match self.st.preset(&id) {
                Some(p) => match std::fs::write(&path, p.to_sonar_json()) { Ok(()) => return Reply::Ok, Err(e) => return Reply::Err(e.to_string()) },
                None => Reply::Err(t("No such preset").into()),
            },
            SetVolume { channel, volume } => { self.cs(channel).volume = volume.clamp(0.0, 1.0); Reply::Ok }
            SetMute { channel, muted } => { self.cs(channel).muted = muted; Reply::Ok }
            SetChatmix(v) => { self.st.chatmix = v.clamp(-1.0, 1.0); Reply::Ok }
            SetMode(m) => { self.st.mode = m; Reply::Ok }
            SetEnabled(e) => { self.st.enabled = e; Reply::Ok }
            SetOutput(id) => { self.st.output_device = Some(id); Reply::Ok }
            SetMic(id) => { self.st.mic_device = Some(id); Reply::Ok }
            SetDenoiser(k) => { self.st.denoiser = k; Reply::Ok }
            Headset(cmd) => {
                match cmd { HeadsetCmd::MicLed(v) => self.st.mic_led = Some(v), HeadsetCmd::InactiveMinutes(m) => self.st.inactive_minutes = Some(m), _ => {} }
                let _ = self.hid_tx.send(cmd);
                self.changed();
                return Reply::Ok;
            }
            Quit => { self.quit = true; Reply::Ok }
            CheckUpdates => {
                if !matches!(self.update_state, UpdateState::Checking | UpdateState::Installing | UpdateState::Restarting) {
                    if let Some(tx) = &self.update_tx { let _ = tx.send(false); }
                    self.set_update_state(UpdateState::Checking);
                }
                return Reply::Ok;
            }
            InstallUpdate => {
                if self.update.as_ref().and_then(|u| u.asset_url.as_ref()).is_none() { return Reply::Err(t("This release has no download for Windows").into()); }
                if let Some(tx) = &self.update_tx { let _ = tx.send(true); }
                self.set_update_state(UpdateState::Installing);
                return Reply::Ok;
            }
            SetSettings(s) => { self.st.settings = s; self.settings_rev += 1; Reply::Ok }
            InstallVad => { self.ticks = 0; return Reply::Ok; } // main.rs ran the installer, off the controller lock
            KeepVadCopy => { self.ticks = 0; return match crate::vad::keep_local_copy() { Ok(()) => Reply::Ok, Err(e) => Reply::Err(e) }; }
            PreviewSound { sound, on, volume } => { crate::sounds::play(sound, on, volume); return Reply::Ok; }
            Bypass(b) => { self.bypass = b; self.revision += 1; self.push_params(); return Reply::Ok; }
            RouteApp { pid, channel } => {
                let en = match DeviceEnumerator::new() { Ok(e) => e, Err(e) => return Reply::Err(e.to_string()) };
                let id = channel.and_then(|c| devices::vad_render(&en, c)).and_then(|d| d.get_id().ok());
                if channel.is_some() && id.is_none() { return Reply::Err(t("No virtual device for this channel").into()); }
                return match sys::route_process(pid, id.as_deref(), false) {
                    Ok(()) => { self.refresh(Some(&en), true); Reply::Ok }
                    Err(e) => Reply::Err(e.to_string()),
                };
            }
        };
        if matches!(reply, Reply::Ok | Reply::Imported { .. }) { self.changed(); self.push_params(); }
        reply
    }

    pub fn set_hotkey_failed(&mut self, f: Vec<ogg_core::hotkey::Action>) {
        if f != self.hotkey_failed { self.hotkey_failed = f; self.revision += 1; }
    }

    pub fn set_update(&mut self, u: Option<ogg_core::ipc::UpdateInfo>) {
        if u != self.update { self.update = u; self.revision += 1; }
    }

    /// The window asked for a snapshot in the last 3 s (it is open).
    pub fn window_open(&self) -> bool { self.watched.elapsed() < Duration::from_secs(3) }

    pub fn set_update_state(&mut self, s: UpdateState) {
        if s != self.update_state { self.update_state = s; self.revision += 1; }
    }

    /// Selects the favorite after the current one on `ch` (wraps). Returns its name.
    pub fn next_favorite(&mut self, ch: Channel) -> Option<String> {
        let favs: Vec<_> = self.st.presets.iter().filter(|p| p.channel == ch && p.favorite).map(|p| (p.id.clone(), p.name.clone())).collect();
        let cur = self.st.channels[&ch].preset_id.clone();
        let i = favs.iter().position(|(id, _)| Some(id) == cur.as_ref()).map_or(0, |i| (i + 1) % favs.len().max(1));
        let (id, name) = favs.get(i)?.clone();
        self.handle(Request::SelectPreset { channel: ch, id });
        Some(name)
    }

    fn cs(&mut self, ch: Option<Channel>) -> &mut ChannelState {
        match ch { Some(c) => self.st.channels.get_mut(&c).unwrap(), None => &mut self.st.master }
    }
}
