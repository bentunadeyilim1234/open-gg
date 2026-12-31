//! open-gg engine: headless audio + device service with a tray icon. The window is a separate
//! process (`open-gg.exe`) started on demand, so its memory is gone when it closes.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio;
mod controller;
mod devices;
mod hid;
mod hotkeys;
mod mic;
mod pipe;
mod sounds;
mod state;
mod sys;
mod update;
mod vad;

use fastframe_tray::{Config, Event, MenuItem, Tray};
use ogg_core::i18n::t;
use ogg_core::hotkey::Action;
use ogg_core::ipc::{AppSettings, Mode, Reply, Request};
use ogg_core::Channel;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// The UI's single-instance slot; the window answers "show" by coming to the front.
pub const UI_SLOT: &str = "OpenGG.ui";
const FAVS: [&str; 10] = ["fav0", "fav1", "fav2", "fav3", "fav4", "fav5", "fav6", "fav7", "fav8", "fav9"];

fn icon(size: usize) -> Vec<u8> { ogg_core::logo::rgba(size) }

enum Wake { Tray, Key(Action) }

fn channel_name(c: Channel) -> std::borrow::Cow<'static, str> {
    t(match c { Channel::Game => "Game", Channel::Chat => "Chat", Channel::Media => "Media", Channel::Aux => "Aux", Channel::Mic => "Microphone" })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--install-vad") {
        std::process::exit(args.get(i + 1).map_or(87, |inf| vad::install_elevated(std::path::Path::new(inf))) as i32);
    }
    // After an update the old engine may still be shutting down: wait for it to free the pipe.
    let tries = if std::env::args().any(|a| a == "--updated") { 100 } else { 1 };
    let Some(first_pipe) = (0..tries).find_map(|i| { if i > 0 { std::thread::sleep(Duration::from_millis(100)); } pipe::claim() }) else { return }; // another engine is running
    sys::com_init();
    join_app_job();
    restart_after_crash();
    let st = state::State::load();
    ogg_core::i18n::set_language(&st.settings.language);
    let (hid_tx, hid_rx) = mpsc::channel();
    let ctl = Arc::new(Mutex::new(controller::Controller::new(st, hid_tx)));
    {
        let c = ctl.lock().unwrap();
        let (info, rev) = (c.headset.clone(), c.hid_rev.clone());
        std::thread::Builder::new().name("ogg-hid".into()).spawn(move || hid::run(info, rev, hid_rx)).unwrap();
    }
    let c2 = ctl.clone();
    std::thread::Builder::new().name("ogg-ipc".into()).spawn(move || {
        sys::com_init();
        pipe::serve(first_pipe, move |r| {
            // The UAC prompt can stay open for minutes: hotkeys and tray must keep working meanwhile.
            if let Request::InstallVad = r { if let Err(e) = vad::install() { return Reply::Err(e); } }
            c2.lock().unwrap().handle(r)
        })
    }).unwrap();

    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    if let Some(d) = &exe_dir { update::cleanup(d); }
    // Taken now: once an update renames the running exe, current_exe() may name the .old file.
    let engine_exe = exe_dir.as_ref().map(|d| d.join("open-gg-engine.exe"));
    let c3 = ctl.clone();
    let (upd_tx, upd_rx) = mpsc::channel::<bool>();
    ctl.lock().unwrap().update_tx = Some(upd_tx);
    std::thread::Builder::new().name("ogg-update".into()).spawn(move || {
        use ogg_core::ipc::UpdateState;
        let mut last: Option<Instant> = None;
        let mut wait = Duration::ZERO; // the daily check runs at startup
        loop {
            // A request from the window (check now / install), or the daily check. Network work stays off the controller lock.
            let install = match upd_rx.recv_timeout(std::mem::replace(&mut wait, Duration::from_secs(600))) {
                Ok(i) => Some(i),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            if install == Some(true) {
                let url = c3.lock().unwrap().update.as_ref().and_then(|u| u.asset_url.clone());
                let r = match (url, &exe_dir) { (Some(u), Some(d)) => update::install(&u, d), _ => Err("no download".into()) };
                let mut c = c3.lock().unwrap();
                match r {
                    Ok(()) => { c.set_update_state(UpdateState::Restarting); c.restart = true; c.quit = true; }
                    Err(e) => c.set_update_state(UpdateState::Failed(e)),
                }
                continue;
            }
            let due = c3.lock().unwrap().st.settings.check_updates && last.is_none_or(|l| l.elapsed() > Duration::from_secs(24 * 3600));
            if install.is_none() && !due { continue; }
            c3.lock().unwrap().set_update_state(UpdateState::Checking);
            let r = update::check(env!("CARGO_PKG_VERSION"));
            if r.is_ok() { last = Some(Instant::now()); } // offline at startup: tried again in 10 minutes
            let mut c = c3.lock().unwrap();
            match r {
                Ok(u) => { c.set_update(u); c.set_update_state(UpdateState::Checked); }
                Err(e) => c.set_update_state(UpdateState::Failed(e)),
            }
        }
    }).unwrap();
    let (wake_tx, wake_rx) = mpsc::channel();
    let tw = Mutex::new(wake_tx.clone());
    let pw = wake_tx.clone();
    let power = fastframe_power::Power::spawn(move || { let _ = pw.send(Wake::Tray); });
    let mut ending = None;
    let mut tray = Tray::spawn(Config {
        id: "open-gg", title: "OpenGG".into(), icon, template_icon: None, themed_icon: false,
        menu: [
            vec![MenuItem::action("show", t("Open OpenGG")), MenuItem::action("toggle", t("Turn effects off")), MenuItem::action("micmute", t("Mute microphone")), MenuItem::Separator],
            FAVS.iter().map(|id| MenuItem::action(id, "").visible(false)).collect(),
            vec![MenuItem::Separator, MenuItem::action("quit", t("Quit"))],
        ].concat(),
    }, move || { let _ = tw.lock().unwrap().send(Wake::Tray); });
    let keys = hotkeys::Hotkeys::spawn(move |k| { let _ = wake_tx.send(Wake::Key(k)); });

    let mut ui: Option<std::process::Child> = None;
    let mut last_tip = String::new();
    let mut fav_ids: Vec<String> = Vec::new();
    let mut last_menu: Option<(bool, bool, Vec<String>)> = None;
    let mut applied: Option<AppSettings> = None;
    let mut settings_rev = u64::MAX;
    let mut battery_warned = false;
    let mut notifier: Option<fastframe_notifications::Client> = None;
    let mut last_tick = Instant::now() - Duration::from_secs(1);
    if std::env::args().all(|a| a != "--hidden") { open_ui(&mut ui); }
    'main: loop {
        let wake = wake_rx.recv_timeout(Duration::from_millis(500)).ok();
        for ev in power.events() {
            match ev {
                // Signing out or shutting down: Windows waits for the answer given after `shutdown` below.
                fastframe_power::Event::EndingSession(ack) => { ending = Some(ack); break 'main; }
                fastframe_power::Event::Suspending(ack) => ack.done(),
                _ => {}
            }
        }
        if let Some(Wake::Key(a)) = wake {
            let mut c = ctl.lock().unwrap();
            let on = run_action(&mut c, a, &mut ui);
            feedback(&c.st.settings, on);
        }
        if let Some(tr) = &mut tray {
            for ev in tr.events() {
                match ev {
                    Event::Show | Event::Toggle | Event::Menu("show") => open_ui(&mut ui),
                    Event::Menu("toggle") => { let mut c = ctl.lock().unwrap(); let on = run_action(&mut c, Action::Effects, &mut ui); feedback(&c.st.settings, on); }
                    Event::Menu("micmute") => { let mut c = ctl.lock().unwrap(); let on = run_action(&mut c, Action::MicMute, &mut ui); feedback(&c.st.settings, on); }
                    Event::Menu("quit") => break 'main,
                    Event::Menu(id) => if let Some(i) = FAVS.iter().position(|f| *f == id) {
                        let mut c = ctl.lock().unwrap();
                        if let Some(p) = fav_ids.get(i).and_then(|pid| c.st.preset(pid)).map(|p| (p.channel, p.id.clone())) {
                            c.handle(Request::SelectPreset { channel: p.0, id: p.1 });
                        }
                    },
                    _ => {}
                }
            }
        }
        if last_tick.elapsed() < Duration::from_millis(450) && wake.is_some() { continue; }
        last_tick = Instant::now();

        let mut c = ctl.lock().unwrap();
        c.tick();
        if c.quit { break 'main; }
        let snap = c.snapshot();
        // Settings the engine itself applies.
        if c.settings_rev != settings_rev {
            settings_rev = c.settings_rev;
            let s = &snap.settings;
            if applied.as_ref().is_none_or(|a| a.autostart != s.autostart) {
                let on = s.autostart;
                std::thread::spawn(move || {
                    let a = fastframe_autostart::Autostart::new("OpenGG", "OpenGG").hidden_argument("--hidden");
                    let _ = a.set(on.then_some(fastframe_autostart::Start::Hidden));
                });
            }
            if applied.as_ref().is_none_or(|a| (a.hotkeys, &a.bindings) != (s.hotkeys, &s.bindings)) {
                c.set_hotkey_failed(keys.set(if s.hotkeys { &s.bindings } else { &[] }));
            }
            if applied.as_ref().is_none_or(|a| a.language != s.language) { ogg_core::i18n::set_language(&s.language); last_tip.clear(); last_menu = None; }
            applied = Some(s.clone());
        }
        drop(c);

        let Some(tr) = &mut tray else { continue };
        // Favorites, grouped by channel.
        let favs: Vec<_> = Channel::ALL.iter().flat_map(|ch| snap.presets.iter().filter(move |p| p.favorite && p.channel == *ch)).take(FAVS.len()).collect();
        let ids: Vec<String> = favs.iter().map(|p| p.id.clone()).collect();
        let selected = |p: &&ogg_core::ipc::PresetSummary| snap.channels.get(&p.channel).and_then(|c| c.preset_id.as_ref()) == Some(&p.id);
        let labels: Vec<String> = favs.iter().map(|p| format!("{}{}: {}", if selected(p) { "● " } else { "" }, channel_name(p.channel), p.name)).collect();
        let menu = (snap.enabled, snap.channels[&Channel::Mic].muted, labels);
        if last_menu.as_ref() != Some(&menu) {
            let (enabled, muted, labels) = &menu;
            tr.set_label("toggle", if *enabled { t("Turn effects off") } else { t("Turn effects on") });
            tr.set_label("micmute", if *muted { t("Unmute microphone") } else { t("Mute microphone") });
            for (i, id) in FAVS.iter().enumerate() {
                tr.set_visible(id, i < labels.len());
                if let Some(l) = labels.get(i) { tr.set_label(id, l.clone()); }
            }
            fav_ids = ids;
            last_menu = Some(menu);
        }

        let status = snap.headset.as_ref().and_then(|h| h.status.clone());
        let tip = match &status {
            Some(s) if s.connected => format!("OpenGG\n{}{}", t("Headset: %{battery}%").replace("%{battery}", &s.battery.to_string()),
                if s.charging { format!(" ({})", t("charging")) } else { String::new() }),
            Some(_) => format!("OpenGG\n{}", t("Headset not connected")),
            None => "OpenGG".into(),
        };
        if tip != last_tip { tr.set_tooltip(&tip); last_tip = tip; }

        // Low battery: once per discharge, re-armed when charging or above 20%.
        if let Some(s) = status.filter(|s| s.connected) {
            if s.charging || s.battery > 20 { battery_warned = false; }
            else if s.battery <= 15 && !battery_warned && snap.settings.low_battery_alert {
                battery_warned = true;
                if notifier.is_none() { notifier = fastframe_notifications::Client::new(fastframe_notifications::App::new("OpenGG", "OpenGG").logo(include_bytes!("../../../assets/logo.png"), [22, 25, 30])).ok(); }
                if let Some(n) = &notifier { let _ = n.show(fastframe_notifications::Notification::new(t("Headset battery low"))
                    .body(t("%{battery}% left. Plug in the headset to charge it.").replace("%{battery}", &s.battery.to_string()))); }
            }
        }
    }
    keys.set(&[]);
    let (restart, window) = { let c = ctl.lock().unwrap(); (c.restart, c.window_open()) };
    if restart { let _ = fastframe_instance::Slot::new(UI_SLOT).send("quit"); } // a window this engine did not start
    if let Some(mut c) = ui { let _ = c.kill(); }
    ctl.lock().unwrap().shutdown();
    if let Some(ack) = ending { ack.done(); }
    if restart {
        // The exe was replaced on disk; start the new one (it reopens the window if one was open).
        let mut cmd = std::process::Command::new(engine_exe.unwrap_or_default());
        cmd.arg("--updated");
        if !window { cmd.arg("--hidden"); }
        let _ = cmd.spawn();
    }
}

/// A crash leaves Windows playing into our virtual devices, which is silence: Windows starts the engine again.
fn restart_after_crash() {
    use windows::Win32::System::Recovery::{RegisterApplicationRestart, RESTART_NO_REBOOT};
    // SAFETY: plain call with a static string.
    unsafe { let _ = RegisterApplicationRestart(windows::core::w!("--hidden"), RESTART_NO_REBOOT); }
}

/// Runs a hotkey or tray action. Returns the new on/off state when it toggled something.
fn run_action(c: &mut controller::Controller, a: Action, ui: &mut Option<std::process::Child>) -> Option<bool> {
    match a {
        Action::MicMute => { let m = !c.st.channels[&Channel::Mic].muted; c.handle(Request::SetMute { channel: Some(Channel::Mic), muted: m }); Some(!m) }
        Action::Effects => { let e = !c.st.enabled; c.handle(Request::SetEnabled(e)); Some(e) }
        Action::NextPreset(ch) => c.next_favorite(ch).map(|_| true),
        Action::MicMonitor => { let mut s = c.st.settings.clone(); s.mic_monitor = !s.mic_monitor; let on = s.mic_monitor; c.handle(Request::SetSettings(s)); Some(on) }
        Action::Bypass => { let b = !c.bypass; c.handle(Request::Bypass(b)); Some(!b) }
        Action::ShowWindow => { open_ui(ui); None }
        Action::SwitchMode => { let m = if c.st.mode == Mode::Single { Mode::Multi } else { Mode::Single }; c.handle(Request::SetMode(m)); Some(m == Mode::Multi) }
    }
}

/// The activation sound for a toggled state, if sounds are on.
fn feedback(s: &AppSettings, on: Option<bool>) {
    if let Some(on) = on.filter(|_| s.sounds) { sounds::play(if on { s.sound_on } else { s.sound_off }, on, s.sound_volume); }
}

/// Puts this process in a job unless it is already in one. Children (the engine, the window) inherit it,
/// so Task Manager lists OpenGG as one app whichever process starts first. The job has no limits.
fn join_app_job() {
    use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob};
    use windows::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: plain calls on our own process; the job handle stays open for the process lifetime on purpose.
    unsafe {
        let mut inside = windows::core::BOOL(0);
        if IsProcessInJob(GetCurrentProcess(), None, &mut inside).is_ok() && inside.as_bool() { return; }
        if let Ok(j) = CreateJobObjectW(None, None) { let _ = AssignProcessToJobObject(j, GetCurrentProcess()); }
    }
}

/// Brings the running window to the front, or starts it.
fn open_ui(ui: &mut Option<std::process::Child>) {
    if fastframe_instance::Slot::new(UI_SLOT).send("show").is_ok() { return; }
    if ui.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) { return; } // still starting
    let exe = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("open-gg.exe")));
    *ui = exe.and_then(|e| std::process::Command::new(e).spawn().ok());
}
