//! OpenGG window. A thin client: all state lives in the engine. One window per user (a second launch
//! focuses it); with "keep window warm" closing only hides it so the tray opens it instantly.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod about;
mod client;
mod device;
mod eq;
mod hotkeys;
mod icons;
mod mixer;
mod settings;
mod setup;
mod theme;
mod widgets;

use client::Client;
use widgets::Icon;
use egui::{vec2, Align, Color32, CornerRadius, Frame, Layout, RichText, Ui};
use ogg_core::i18n::t;
use ogg_core::ipc::{AppSettings, Mode, Reply, Request, Snapshot};
use ogg_core::{Channel, Preset, PresetData};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use theme::{bold, pal, semi};

pub const TITLE: &str = "OpenGG — Open source Sonar replacement";
const UI_SLOT: &str = "OpenGG.ui";

#[derive(Clone, Copy, PartialEq)]
pub enum Tab { Mixer, Ch(Channel), Device, Settings, Hotkeys, About }

pub struct App {
    client: Option<Client>,
    last_connect: Instant,
    pub snap: Snapshot,
    pub tab: Tab,
    /// Body of the preset selected on the open channel page.
    pub preset: Option<Preset>,
    pub meters: [f32; 6],
    pub band: usize,
    pub search: String,
    pub naming: Option<(bool, String)>, // (is "save as", text)
    pub toast: Option<(String, Instant)>,
    /// The toast offers "Undo" (whole-EQ changes such as Flatten).
    pub toast_undo: bool,
    /// Previous preset bodies, newest last; Ctrl+Z or the toast's Undo restores them.
    pub undo: Vec<(String, PresetData)>,
    last_edit: Option<(String, Instant)>,
    pub setup: Option<setup::Wizard>,
    pub icons: HashMap<u32, Option<egui::TextureHandle>>,
    pub dismissed: Vec<String>,
    /// Headset values sent but not yet read back: shown at once, reverted if the headset does not confirm in 3 s.
    pub hs_pending: HashMap<&'static str, (i32, Instant)>,
    /// Hotkey row waiting for a key press.
    pub capturing: Option<ogg_core::hotkey::Action>,
    /// The "new version" dialog is open.
    pub update_open: bool,
    /// The driver installer is running (behind a UAC prompt); its reply arrives here.
    pub installing: Option<std::sync::mpsc::Receiver<Option<Reply>>>,
    /// "Hold for A/B" is pressed.
    pub ab_held: bool,
    /// The render channel last shown on the equalizer page.
    pub last_eq: Channel,
    /// The equalizer shows the band editor ("Detailed").
    pub detail: bool,
    /// The microphone page shows its parametric equalizer.
    pub mic_eq: bool,
    last_snap: Instant,
    show_req: Arc<AtomicBool>,
    hidden: bool,
    applied: Option<(String, String)>, // (language, theme) last applied
    /// Native title bar state last sent to the window.
    decorated: bool,
}

static CTX: OnceLock<egui::Context> = OnceLock::new();

impl App {
    fn new(cc: &eframe::CreationContext, show_req: Arc<AtomicBool>) -> Self {
        let _ = CTX.set(cc.egui_ctx.clone());
        theme::fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, theme::DARK);
        let mut a = Self {
            client: Client::connect(), last_connect: Instant::now(), snap: Snapshot::default(), tab: Tab::Mixer, preset: None,
            meters: [0.0; 6], band: 1, search: String::new(), naming: None, toast: None, toast_undo: false, undo: Vec::new(), last_edit: None, setup: None, icons: HashMap::new(), dismissed: Vec::new(), hs_pending: HashMap::new(), capturing: None, update_open: false, installing: None, ab_held: false, last_eq: Channel::Game, detail: false, mic_eq: false,
            last_snap: Instant::now() - Duration::from_secs(9), show_req, hidden: false, applied: None, decorated: false,
        };
        a.poll(true);
        if !a.snap.settings.setup_done && a.client.is_some() { a.setup = Some(setup::Wizard::default()); }
        a
    }

    pub fn call(&mut self, r: Request) -> Option<Reply> {
        if self.client.is_none() && self.last_connect.elapsed() > Duration::from_secs(2) {
            self.last_connect = Instant::now();
            self.client = Client::open(); // never respawn an engine the user quit
        }
        let reply = self.client.as_mut()?.call(&r);
        if reply.is_none() { self.client = None; }
        if let Some(Reply::Err(e)) = &reply { self.toast(e.clone()); }
        reply
    }

    /// Installs the driver over its own connection: the call lasts as long as the UAC prompt.
    pub fn install_driver(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let _ = tx.send(Client::open().and_then(|mut c| c.call(&Request::InstallVad))); });
        self.installing = Some(rx);
    }

    fn check_install(&mut self) {
        let Some(Ok(r)) = self.installing.as_ref().map(|rx| rx.try_recv()) else { return };
        self.installing = None;
        match r {
            Some(Reply::Ok) => self.toast(t("Driver installed")),
            Some(Reply::Err(e)) => self.toast(e),
            _ => self.toast(t("The OpenGG engine is not running.")),
        }
    }

    /// Sends a change and refreshes the snapshot right away so the UI never shows stale values.
    pub fn send(&mut self, r: Request) -> bool { let ok = matches!(self.call(r), Some(Reply::Ok)); if ok { self.poll(true); } ok }

    pub fn set_settings(&mut self, f: impl FnOnce(&mut AppSettings)) {
        let mut s = self.snap.settings.clone();
        f(&mut s);
        self.send(Request::SetSettings(s));
    }

    pub fn toast(&mut self, s: impl Into<String>) { self.toast = Some((s.into(), Instant::now())); self.toast_undo = false; }

    /// Remembers the open preset before a change. Edits within 0.7 s of each other (one drag) share one entry.
    pub fn push_undo(&mut self, force: bool) {
        let Some(p) = &self.preset else { return };
        let burst = self.last_edit.as_ref().is_some_and(|(id, at)| *id == p.id && at.elapsed() < Duration::from_millis(700));
        if force || !burst {
            self.undo.push((p.id.clone(), p.data.clone()));
            if self.undo.len() > 30 { self.undo.remove(0); }
        }
        self.last_edit = Some((p.id.clone(), Instant::now()));
    }

    /// Restores the newest undo entry (any channel's preset).
    pub fn undo_last(&mut self) {
        let Some((id, data)) = self.undo.pop() else { return };
        self.call(Request::SetPresetData { id, data });
        self.last_edit = None;
        self.preset = None;
        self.sync_preset();
        self.toast(t("Undone"));
    }

    /// A change to the whole EQ (Flatten, restore): undoable from a toast and with Ctrl+Z.
    pub fn edit_whole(&mut self, msg: impl Into<String>, f: impl FnOnce(&mut PresetData)) {
        self.push_undo(true);
        self.apply(f);
        self.last_edit = None;
        self.toast(msg);
        self.toast_undo = true;
    }

    fn poll(&mut self, force: bool) {
        // Faster while waiting on the headset or the update check, so their results show at once.
        let waiting = !self.hs_pending.is_empty() || matches!(self.snap.update_state, ogg_core::ipc::UpdateState::Checking | ogg_core::ipc::UpdateState::Installing);
        if !force && self.last_snap.elapsed() < Duration::from_millis(if waiting { 100 } else { 700 }) { return; }
        self.last_snap = Instant::now();
        let since = if force { 0 } else { self.snap.revision };
        if let Some(Reply::Snapshot(Some(s))) = self.call(Request::Snapshot { since }) { self.snap = *s; }
        self.sync_preset();
    }

    pub fn page_channel(&self) -> Option<Channel> { if let Tab::Ch(c) = self.tab { Some(c) } else { None } }

    pub fn open(&mut self, tab: Tab) {
        if self.tab == tab { return; }
        if let Tab::Ch(c) = tab { if c != Channel::Mic { self.last_eq = c; } }
        self.tab = tab;
        self.preset = None;
        self.search.clear();
        self.sync_preset();
    }

    /// Keeps `preset` equal to the selection of the open channel page.
    pub fn sync_preset(&mut self) {
        let want = self.page_channel().and_then(|c| self.snap.channels.get(&c)?.preset_id.clone());
        if want.as_deref() != self.preset.as_ref().map(|p| p.id.as_str()) {
            self.preset = match want { Some(id) => match self.call(Request::GetPreset(id)) { Some(Reply::Preset(p)) => p, _ => None }, None => None };
        }
    }

    /// Applies `f` to the open preset and pushes it to the engine (live).
    pub fn edit(&mut self, f: impl FnOnce(&mut PresetData)) {
        self.push_undo(false);
        self.apply(f);
    }

    fn apply(&mut self, f: impl FnOnce(&mut PresetData)) {
        let Some(p) = &mut self.preset else { return };
        f(&mut p.data);
        let r = Request::SetPresetData { id: p.id.clone(), data: p.data.clone() };
        self.call(r);
    }

    /// Texture of an app's icon, loaded once per process.
    pub fn icon(&mut self, ctx: &egui::Context, pid: u32) -> Option<egui::TextureHandle> {
        self.icons.entry(pid).or_insert_with(|| {
            let (side, rgba) = icons::app_icon(pid)?;
            Some(ctx.load_texture(format!("app{pid}"), egui::ColorImage::from_rgba_unmultiplied([side, side], &rgba), egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))))
        }).clone()
    }

    /// Render channels visible in the current mode (single mode: one EQ on Game).
    pub fn render_channels(&self) -> &'static [Channel] { if self.snap.mode == Mode::Multi { &Channel::RENDER } else { &[Channel::Game] } }

    pub fn device_name(&self, id: &Option<String>) -> String {
        id.as_ref().and_then(|id| self.snap.devices.iter().find(|d| &d.id == id)).map(|d| d.name.clone()).unwrap_or_else(|| t("Default").into_owned())
    }

    /// Re-reads the theme (a custom theme file may have changed).
    pub fn applied_theme_reset(&mut self) { self.applied = None; }

    /// Language and theme follow the engine's settings.
    fn apply_settings(&mut self, ctx: &egui::Context) {
        if self.decorated != self.snap.settings.native_titlebar {
            self.decorated = self.snap.settings.native_titlebar;
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(self.decorated));
        }
        let want = (self.snap.settings.language.clone(), self.snap.settings.theme.clone());
        if self.applied.as_ref() == Some(&want) { return; }
        ogg_core::i18n::set_language(&want.0);
        theme::apply(ctx, theme::resolve(&want.1));
        self.applied = Some(want);
    }

    fn window_events(&mut self, ctx: &egui::Context) {
        if self.show_req.swap(false, Ordering::Relaxed) {
            self.hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.poll(true);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.snap.settings.keep_window_warm && self.client.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden = true;
            self.icons.clear(); // textures are the biggest part of what stays
            trim_memory();
        }
    }
}

/// Gives unused pages back to Windows while the window is hidden.
fn trim_memory() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // SAFETY: (-1, -1) asks Windows to trim this process's working set.
    unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
}

/// Height of the built-in title bar strip: drag to move, double-click to maximize.
const TITLEBAR: f32 = 34.0;

/// The built-in title bar has no band of its own: the sidebar and the page run to the top of the window and
/// this strip over them moves the window. Registered before the panels, so their widgets still get clicks.
fn titlebar_drag(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let bar = egui::Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), TITLEBAR));
    let drag = ui.interact(bar, egui::Id::unique("titlebar_drag"), egui::Sense::click_and_drag());
    if drag.double_clicked() { ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max)); }
    else if drag.drag_started_by(egui::PointerButton::Primary) { ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag); }
}

/// Minimize, maximize and close, drawn over the top-right corner of the page.
fn window_buttons(ctx: &egui::Context) {
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let (w, s) = (46.0, 5.0); // button width, icon half-size
    let right = ctx.content_rect().max.x;
    egui::Area::new(egui::Id::unique("window_buttons")).order(egui::Order::Middle).fixed_pos(egui::pos2(right - 3.0 * w, 0.0)).show(ctx, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.horizontal(|ui| for kind in [2, 1, 0] {
            let (r, resp) = ui.allocate_exact_size(vec2(w, TITLEBAR), egui::Sense::click());
            let p = ui.painter();
            let hot = if kind == 0 { Color32::from_rgb(196, 43, 28) } else { pal().panel2 };
            p.rect_filled(r, 0.0, hot.gamma_multiply(ctx.animate_bool_with_time(resp.id, resp.hovered(), 0.12)));
            let col = if resp.hovered() && kind == 0 { Color32::WHITE } else { pal().text };
            let (c, st) = (r.center(), egui::Stroke::new(1.0, col));
            match kind {
                0 => { p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], st); p.line_segment([c + vec2(-s, s), c + vec2(s, -s)], st); }
                1 if max => {
                    p.rect_stroke(egui::Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(7.0, 7.0)), 1.0, st, egui::StrokeKind::Inside);
                    p.line_segment([c + vec2(-1.5, -3.5), c + vec2(4.5, -3.5)], st);
                    p.line_segment([c + vec2(4.5, -3.5), c + vec2(4.5, 2.5)], st);
                }
                1 => { p.rect_stroke(egui::Rect::from_center_size(c, vec2(10.0, 10.0)), 1.0, st, egui::StrokeKind::Inside); }
                _ => { p.line_segment([c + vec2(-s, 0.0), c + vec2(s, 0.0)], st); }
            }
            if resp.clicked() {
                ctx.send_viewport_cmd(match kind { 0 => egui::ViewportCommand::Close, 1 => egui::ViewportCommand::Maximized(!max), _ => egui::ViewportCommand::Minimized(true) });
            }
        });
    });
}

/// One destination in the left rail: icon above label.
fn nav_button(ui: &mut Ui, selected: bool, icon: Icon, label: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(80.0, 62.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let sel = widgets::fade(ui, resp.id.with("selected"), selected);
    let col = pal().dim.lerp_to_gamma(theme::on_accent(pal()), sel);
    let idle = widgets::shade(ui, &resp, pal().sidebar, pal().text);
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(18), idle.lerp_to_gamma(pal().accent, sel));
    widgets::paint_icon(p, egui::pos2(r.center().x, r.min.y + 22.0), 20.0, icon, col);
    p.text(egui::pos2(r.center().x, r.min.y + 46.0), egui::Align2::CENTER_CENTER, label, semi(13.0), col);
    resp.clicked()
}

fn rail(app: &mut App, ui: &mut Ui) {
    // Bottom block first, in its own panel, so it never overlaps the navigation.
    egui::Panel::bottom("nav_bottom").resizable(false).show_separator_line(false).frame(Frame::new()).show(ui, |ui| ui.vertical_centered(|ui| {
        if let Some(h) = app.snap.headset.clone() {
            let st = h.status;
            let resp = Frame::new().fill(pal().panel).corner_radius(CornerRadius::same(18)).inner_margin(10).show(ui, |ui| ui.vertical_centered(|ui| {
                ui.set_width(58.0);
                widgets::battery_ring(ui, st.filter(|s| s.connected).map(|s| s.battery), st.is_some_and(|s| s.charging), 46.0);
                ui.label(RichText::new(t("Headset")).font(semi(12.0)).color(pal().dim));
            })).response;
            if resp.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(h.product.replace("SteelSeries ", "")).clicked() { app.open(Tab::Device); }
            ui.add_space(8.0);
        }
        let mut on = app.snap.enabled;
        if widgets::switch(ui, &mut on).changed() { app.send(Request::SetEnabled(on)); }
        ui.label(RichText::new(if on { t("Effects on") } else { t("Effects off") }).font(semi(12.0)).color(pal().dim));
        ui.add_space(12.0);
    }));
    ui.vertical_centered(|ui| {
        ui.add_space(14.0);
        widgets::logo(ui, 30.0);
        // One label, so it centers under the mark whatever the font's width.
        let mut name = egui::text::LayoutJob::default();
        for (part, color) in [("Open", pal().text), ("GG", theme::BRAND)] { name.append(part, 0.0, egui::TextFormat::simple(bold(14.0), color)); }
        ui.label(name);
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        let tab = app.tab;
        if nav_button(ui, tab == Tab::Mixer, Icon::Mixer, &t("Mixer")) { app.open(Tab::Mixer); }
        if nav_button(ui, matches!(tab, Tab::Ch(c) if c != Channel::Mic), Icon::Wave, &t("Equalizer")) {
            let c = if app.render_channels().contains(&app.last_eq) { app.last_eq } else { Channel::Game };
            app.open(Tab::Ch(c));
        }
        if nav_button(ui, tab == Tab::Ch(Channel::Mic), Icon::Mic, &t("Microphone")) { app.open(Tab::Ch(Channel::Mic)); }
        if nav_button(ui, tab == Tab::Device, Icon::Headphones, &t("Headset")) { app.open(Tab::Device); }
        if nav_button(ui, matches!(tab, Tab::Settings | Tab::Hotkeys | Tab::About), Icon::Sliders, &t("Settings")) { app.open(Tab::Settings); }
    });
}

/// Page title, its one-line explanation, the update pill (and `extra` controls) on the right, then the warnings.
pub fn page_header(app: &mut App, ui: &mut Ui, title: &str, hint: &str, extra: impl FnOnce(&mut App, &mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 52.0), Layout::right_to_left(Align::Center), |ui| {
        about::pill(app, ui);
        extra(app, ui);
        // The controls take their width first; the text wraps in what is left.
        let width = ui.available_width() - 12.0;
        ui.allocate_ui_with_layout(vec2(width, 52.0), Layout::top_down(Align::Min), |ui| {
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(bold(26.0)));
            ui.add(egui::Label::new(RichText::new(hint).color(pal().dim)).wrap());
        });
    });
    ui.add_space(14.0);
    banners(app, ui);
}

/// Warnings with an action where there is one; dismissible for this session.
fn banners(app: &mut App, ui: &mut Ui) {
    let ws: Vec<String> = app.snap.warnings.iter().filter(|w| !app.dismissed.contains(w)).cloned().collect();
    for w in ws {
        banner(ui, pal().warn, &w, |ui| {
            if widgets::button(ui, "✕").clicked() { app.dismissed.push(w.clone()); }
            if app.snap.driver.backend == ogg_core::ipc::Backend::Missing && widgets::button(ui, t("Set up driver")).clicked() {
                app.setup = Some(setup::Wizard::only(setup::Step::Driver));
            }
        });
    }
    if app.client.is_none() {
        banner(ui, pal().danger, &t("The OpenGG engine is not running."), |ui| {
            if widgets::button(ui, t("Start it")).clicked() { app.client = Client::connect(); app.poll(true); }
        });
    }
}

fn banner(ui: &mut Ui, color: Color32, text: &str, actions: impl FnOnce(&mut Ui)) {
    Frame::new().fill(theme::soft(color)).stroke(egui::Stroke::new(1.0, color)).corner_radius(CornerRadius::same(18)).inner_margin(egui::Margin::symmetric(18, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
            widgets::paint_icon(ui.painter(), r.center(), 20.0, Icon::Warning, color);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                actions(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(text).color(pal().text)).wrap()));
            });
        });
    });
    ui.add_space(10.0);
}

fn overlays(app: &mut App, ctx: &egui::Context) {
    about::dialog(app, ctx);
    if let Some((save_as, mut text)) = app.naming.take() {
        let mut keep = true;
        egui::Modal::new(egui::Id::unique("naming")).show(ctx, |ui| {
            ui.label(RichText::new(if save_as { t("Save as") } else { t("Rename") }).font(bold(15.0)));
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(320.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)); // before focus is taken back
            r.request_focus();
            ui.horizontal(|ui| {
                if (widgets::button(ui, t("Save")).clicked() || enter) && !text.trim().is_empty() {
                    keep = false;
                    if let (Some(p), Some(c)) = (app.preset.clone(), app.page_channel()) {
                        app.send(if save_as { Request::SavePresetAs { channel: c, name: text.trim().into(), data: p.data } } else { Request::RenamePreset { id: p.id, name: text.trim().into() } });
                    }
                }
                if widgets::button(ui, t("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) { keep = false; }
            });
        });
        if keep { app.naming = Some((save_as, text)); }
    }
    if let Some((msg, at)) = app.toast.clone() {
        let undo = app.toast_undo;
        // Undoable toasts stay longer: there is something to click.
        if at.elapsed() > Duration::from_secs(if undo { 8 } else { 3 }) { app.toast = None; } else {
            egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).show(ctx, |ui| {
                Frame::new().fill(pal().panel2).corner_radius(CornerRadius::same(8)).inner_margin(12).show(ui, |ui| ui.horizontal(|ui| {
                    ui.label(msg.as_str());
                    if undo && widgets::styled(ui, &t("Undo"), widgets::Look::Soft, false, vec2(0.0, 32.0)).on_hover_text("Ctrl+Z").clicked() { app.undo_last(); }
                }));
            });
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.window_events(&ctx);
        if self.hidden { return; } // nothing to draw; no repaint requested until shown again
        self.poll(false);
        self.check_install();
        self.apply_settings(&ctx);
        // Ctrl+Z: undo the last EQ change, unless a text field has focus (it has its own undo).
        let typing = ctx.memory(|m| m.focused().is_some());
        if !typing && self.capturing.is_none() && ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z))) { self.undo_last(); }
        let live = matches!(self.tab, Tab::Mixer | Tab::Ch(Channel::Mic)) || self.setup.is_some();
        if live {
            if let Some(Reply::Meters(m)) = self.call(Request::Meters) {
                for (v, n) in self.meters.iter_mut().zip(m) { *v = n.max(*v * 0.85); }
            }
            // In silence the meters have nothing to move: draw a third as often.
            let quiet = self.meters.iter().all(|m| *m < 0.001);
            ctx.request_repaint_after(Duration::from_millis(if quiet { 100 } else { 33 }));
        } else {
            ctx.request_repaint_after(Duration::from_millis(700));
        }

        let custom = !self.snap.settings.native_titlebar;
        if custom { titlebar_drag(ui); }
        if self.setup.is_some() {
            setup::show(self, ui);
            if custom { window_buttons(&ctx); }
            overlays(self, &ctx);
            return;
        }
        egui::Panel::left("nav").exact_size(104.0).resizable(false).show_separator_line(false)
            .frame(Frame::new().fill(pal().sidebar))
            .show(ui, |ui| rail(self, ui));
        // With the built-in title bar the page starts below its strip, so nothing on it sits under the window buttons.
        let top = if custom { TITLEBAR as i8 + 8 } else { 20 };
        egui::CentralPanel::default().frame(Frame::new().fill(pal().bg).inner_margin(egui::Margin { left: 12, right: 24, top, bottom: 0 })).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).id_salt(("page", std::mem::discriminant(&self.tab))).show(ui, |ui| {
                match self.tab {
                    Tab::Mixer => mixer::show(self, ui),
                    Tab::Ch(c) => eq::show(self, ui, c),
                    Tab::Device => device::show(self, ui),
                    Tab::Settings | Tab::Hotkeys | Tab::About => settings::show(self, ui),
                }
                ui.add_space(20.0);
            });
        });
        if custom { window_buttons(&ctx); }
        overlays(self, &ctx);
    }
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

fn icon(size: usize) -> egui::IconData {
    egui::IconData { rgba: ogg_core::logo::rgba(size), width: size as u32, height: size as u32 }
}

fn main() -> eframe::Result {
    // One window: a second launch asks the first to show itself and exits.
    let show_req = Arc::new(AtomicBool::new(false));
    let sr = show_req.clone();
    let _guard = match fastframe_instance::Slot::new(UI_SLOT).claim("show", move |req| {
        if req == "quit" { std::process::exit(0); } // the engine is restarting into an update
        if req != "show" { return None; }
        sr.store(true, Ordering::Relaxed);
        // A hidden window gets no WM_PAINT, so egui never runs to handle show_req: show it here.
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
        // SAFETY: plain Win32 calls on our own top-level window, found by its unique title.
        unsafe {
            if let Ok(h) = FindWindowW(windows::core::PCWSTR::null(), &windows::core::HSTRING::from(TITLE)) {
                let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(h);
            }
        }
        if let Some(c) = CTX.get() { c.request_repaint(); }
        Some("ok".into())
    }) {
        fastframe_instance::Claim::First(g) => g,
        _ => return Ok(()),
    };
    join_app_job();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(TITLE).with_app_id("OpenGG").with_icon(icon(64)).with_decorations(false)
            .with_inner_size([1240.0, 820.0]).with_min_inner_size([960.0, 620.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native("OpenGG", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, show_req)))))
}

#[cfg(test)]
mod tests {
    /// Every `t("...")` literal in the window and engine has a Turkish translation.
    #[test]
    fn turkish_catalog_is_complete() {
        ogg_core::i18n::set_language("tr");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut missing = Vec::new();
        for dir in ["ui/src", "engine/src"] {
            for f in std::fs::read_dir(root.join(dir)).unwrap() {
                let src = std::fs::read_to_string(f.unwrap().path()).unwrap();
                for (i, _) in src.match_indices("t(\"") {
                    if src[..i].chars().last().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') { continue; } // get("..."), left("...")
                    let part = &src[i + 3..];
                    let Some(end) = part.find("\")") else { continue };
                    let lit = part[..end].replace("\\\"", "\"");
                    if lit.contains('"') { continue; } // not a plain literal
                    let s: &'static str = Box::leak(lit.into_boxed_str());
                    if ogg_core::i18n::t(s) == s && !["Ctrl+Alt+E", "Q", "Aux", "...", "Normal", "VB-Audio Virtual Cable"].contains(&s) { missing.push(s); }
                }
            }
        }
        assert!(missing.is_empty(), "untranslated: {missing:?}");
    }
}
