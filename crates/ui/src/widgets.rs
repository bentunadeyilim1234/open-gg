//! Custom painted controls: cards, fader with meter, switch, speaker button, level meter, battery, EQ graph.
use crate::theme::*;
use ogg_core::i18n::t;
use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};
use ogg_core::{Filter, FilterType, PresetData};
use ogg_dsp::chain::ChainParams;

/// Vertical fader 0..1 with a level meter. Double-click resets to 100%.
pub fn fader(ui: &mut Ui, value: &mut f32, meter: f32, color: Color32, height: f32) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(36.0, height), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(6.0, height - 20.0));
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(3), pal().well);
    let lvl = meter.clamp(0.0, 1.0).sqrt(); // sqrt reads closer to dB on a short bar
    if lvl > 0.001 {
        let m = Rect::from_min_max(pos2(track.min.x, track.max.y - track.height() * lvl), track.max);
        p.rect_filled(m, CornerRadius::same(3), color);
    }
    if let Some(pt) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        *value = ((track.max.y - pt.y) / track.height()).clamp(0.0, 1.0);
        resp.mark_changed();
    }
    if resp.double_clicked() { *value = 1.0; resp.mark_changed(); }
    let y = track.max.y - track.height() * *value;
    let h = Rect::from_center_size(pos2(track.center().x, y), vec2(18.0, 14.0));
    p.rect_filled(h, CornerRadius::same(3), if pal().dark { Color32::WHITE } else { pal().panel });
    p.rect_stroke(h, CornerRadius::same(3), Stroke::new(1.0, pal().line), StrokeKind::Inside);
    p.line_segment([pos2(h.min.x + 4.0, y), pos2(h.max.x - 4.0, y)], Stroke::new(2.0, pal().accent));
    resp.on_hover_text(format!("{:.0}%", *value * 100.0))
}

pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if resp.clicked() { *on = !*on; resp.mark_changed(); }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(11), pal().line.lerp_to_gamma(pal().accent, t));
    p.circle_filled(pos2(rect.min.x + 11.0 + t * 18.0, rect.center().y), 8.0, Color32::WHITE);
    resp
}

pub fn speaker(ui: &mut Ui, muted: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(26.0, 22.0), Sense::click());
    if resp.clicked() { *muted = !*muted; resp.mark_changed(); }
    let p = ui.painter();
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, if resp.hovered() { pal().dim } else { pal().line }), StrokeKind::Inside);
    let c = rect.center() - vec2(3.0, 0.0);
    let col = if *muted { pal().danger } else { pal().text };
    p.add(Shape::convex_polygon(vec![c + vec2(-5.0, -2.5), c + vec2(-2.0, -2.5), c + vec2(2.0, -6.0), c + vec2(2.0, 6.0), c + vec2(-2.0, 2.5), c + vec2(-5.0, 2.5)], col, Stroke::NONE));
    if *muted {
        p.line_segment([c + vec2(5.0, -4.0), c + vec2(11.0, 4.0)], Stroke::new(1.5, col));
        p.line_segment([c + vec2(11.0, -4.0), c + vec2(5.0, 4.0)], Stroke::new(1.5, col));
    } else {
        for r in [5.0f32, 8.0] {
            let pts: Vec<Pos2> = (0..=8).map(|i| { let a = -0.8 + 1.6 * i as f32 / 8.0; c + vec2(r * a.cos() + 2.0, r * a.sin()) }).collect();
            p.add(Shape::line(pts, Stroke::new(1.3, col)));
        }
    }
    resp.on_hover_text(if *muted { t("Unmute") } else { t("Mute") })
}

const FMIN: f64 = 20.0;
const FMAX: f64 = 20_000.0;
const DB: f64 = 12.0;

fn x_of(f: f64, r: Rect) -> f32 { r.min.x + r.width() * ((f / FMIN).ln() / (FMAX / FMIN).ln()) as f32 }
fn f_of(x: f32, r: Rect) -> f64 { FMIN * (FMAX / FMIN).powf(((x - r.min.x) / r.width()).clamp(0.0, 1.0) as f64) }
fn y_of(db: f64, r: Rect) -> f32 { r.center().y - (db / DB) as f32 * r.height() * 0.5 }

pub fn has_gain(k: FilterType) -> bool { matches!(k, FilterType::PeakingEq | FilterType::LowShelving | FilterType::HighShelving) }

/// Frequency-region header like Sonar's (SUB BAS ... TİZLER).
pub fn regions(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let graph = Rect::from_min_max(pos2(rect.min.x + 60.0, rect.min.y), rect.max);
    for (a, b, label) in [(20.0, 60.0, "SUB BASS"), (60.0, 250.0, "BASS"), (250.0, 500.0, "LOW MIDS"), (500.0, 2000.0, "MIDS"), (2000.0, 6000.0, "HIGH MIDS"), (6000.0, 20000.0, "HIGHS")] {
        let r = Rect::from_min_max(pos2(x_of(a, graph) + 1.0, rect.min.y), pos2(x_of(b, graph) - 1.0, rect.max.y));
        ui.painter().rect_filled(r, CornerRadius::same(3), pal().panel2);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, t(label), semi(11.0), pal().dim);
    }
}

/// Interactive parametric EQ. Drag a dot: frequency/gain; wheel over it: Q; click: select;
/// right-click: band on/off. Returns true when `data` changed.
pub fn eq_graph(ui: &mut Ui, data: &mut PresetData, selected: &mut usize, size: egui::Vec2, active: bool) -> bool {
    let (outer, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let r = Rect::from_min_max(outer.min + vec2(60.0, 8.0), outer.max - vec2(0.0, 24.0));
    let p = ui.painter_at(outer);
    p.rect_filled(r, CornerRadius::same(4), pal().well);
    for f in [20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0] {
        let x = x_of(f, r);
        p.line_segment([pos2(x, r.min.y), pos2(x, r.max.y)], Stroke::new(1.0, grid(10)));
        let label = if f >= 1000.0 { format!("{}kHz", f / 1000.0) } else { format!("{f}Hz") };
        p.text(pos2(x, r.max.y + 12.0), egui::Align2::CENTER_CENTER, label, semi(11.0), pal().dim);
    }
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = y_of(db, r);
        p.line_segment([pos2(r.min.x, y), pos2(r.max.x, y)], Stroke::new(1.0, grid(if db == 0.0 { 24 } else { 10 })));
        p.text(pos2(r.min.x - 10.0, y), egui::Align2::RIGHT_CENTER, format!("{db:+} dB").replace("+0", "0"), semi(11.0), pal().dim);
    }

    let mut changed = false;
    let eq = data.parametric_eq.get_or_insert_with(|| PresetData::flat().parametric_eq.unwrap());
    let bands = eq.ordered();
    let pos = |f: &Filter| pos2(x_of(f.frequency, r), y_of(if has_gain(f.kind) { f.gain } else { 0.0 }, r));

    // Pick the band under the pointer when a drag or click starts.
    // Where the button went down: by drag_started the pointer may already be past the threshold.
    let ptr = resp.ctx.input(|i| i.pointer.press_origin()).filter(|_| resp.drag_started()).or(resp.interact_pointer_pos()).or(resp.hover_pos());
    let nearest = ptr.and_then(|pt| bands.iter().map(|(i, f)| (*i, pos(f).distance(pt))).filter(|(_, d)| *d < 14.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i));
    if resp.drag_started() || resp.clicked() || resp.secondary_clicked() { if let Some(i) = nearest { *selected = i; } }
    if let Some((_, mut f)) = bands.iter().copied().find(|(i, _)| *i == *selected) {
        if resp.dragged() {
            if let Some(pt) = resp.interact_pointer_pos() {
                f.frequency = (f_of(pt.x, r)).round().clamp(20.0, 20000.0);
                if has_gain(f.kind) { f.gain = ((((r.center().y - pt.y) / (r.height() * 0.5)) as f64 * DB) * 2.0).round() / 2.0; f.gain = f.gain.clamp(-DB, DB); }
                changed = true;
            }
        }
        if resp.secondary_clicked() && nearest == Some(*selected) { f.enabled = !f.enabled; changed = true; }
        if nearest == Some(*selected) {
            let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            if scroll != 0.0 { f.q_factor = (f.q_factor * (1.0 + scroll as f64 * 0.004)).clamp(0.1, 20.0); changed = true; }
        }
        if changed { eq.set(*selected, f); }
    }

    // Curve.
    let params = ChainParams::from_preset(data);
    let curve: Vec<Pos2> = (0..=240).map(|i| {
        let f = FMIN * (FMAX / FMIN).powf(i as f64 / 240.0);
        pos2(x_of(f, r), y_of(params.response_db(f).clamp(-DB * 1.4, DB * 1.4), r))
    }).collect();
    let curve_col = if active { pal().text } else { pal().dim.gamma_multiply(0.6) };
    ui.painter_at(r).add(Shape::line(curve, Stroke::new(1.6, curve_col)));
    let eq = data.parametric_eq.as_ref().unwrap();
    for (i, f) in eq.ordered() {
        let c = pal().bands[(i - 1) % 10];
        let c = if f.enabled { c } else { c.gamma_multiply(0.3) };
        let at = pos(&f);
        if i == *selected { p.circle_stroke(at, 9.0, Stroke::new(1.5, pal().text)); }
        p.circle_filled(at, 5.5, c);
    }
    if nearest.is_some() { ui.ctx().set_cursor_icon(egui::CursorIcon::Grab); }
    changed
}

/// Grid line color that works on dark and light wells.
fn grid(alpha: u8) -> Color32 { if pal().dark { Color32::from_white_alpha(alpha) } else { Color32::from_black_alpha(alpha) } }

/// A rounded panel filling the available width.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new().fill(pal().panel).corner_radius(CornerRadius::same(10)).inner_margin(16)
        .show(ui, |ui| { ui.set_width(ui.available_width()); ui.vertical(add).inner }).inner
}

/// A card with a fixed content width, for cards side by side in a row.
pub fn card_w<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new().fill(pal().panel).corner_radius(CornerRadius::same(10)).inner_margin(16)
        .show(ui, |ui| { ui.set_width(width); ui.vertical(add).inner }).inner
}

/// Section title with an optional hint under it.
pub fn header(ui: &mut Ui, title: &str, hint: Option<&str>) {
    ui.label(egui::RichText::new(title).font(bold(14.0)));
    if let Some(h) = hint { ui.label(egui::RichText::new(h).small().color(pal().dim)); }
    ui.add_space(4.0);
}

/// Small rounded label, e.g. a status or a device badge.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) -> Response {
    egui::Frame::new().fill(color.gamma_multiply(0.18)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| ui.label(egui::RichText::new(text).small().color(color))).response
}

/// Horizontal level meter (peak 0..1 shown in dB from -60) with an optional threshold marker in dB.
pub fn level_meter(ui: &mut Ui, peak: f32, marker_db: Option<f32>, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(4), pal().well);
    let frac = |db: f32| ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let lvl = frac(20.0 * peak.max(1e-6).log10());
    if lvl > 0.0 { p.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * lvl, r.height())), CornerRadius::same(4), color); }
    if let Some(db) = marker_db {
        let x = r.min.x + r.width() * frac(db);
        p.line_segment([pos2(x, r.min.y - 3.0), pos2(x, r.max.y + 3.0)], Stroke::new(2.0, pal().text));
    }
}

/// Battery ring with the percentage inside.
pub fn battery_ring(ui: &mut Ui, pct: Option<u8>, charging: bool, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let rad = size * 0.5 - 4.0;
    p.circle_stroke(c, rad, Stroke::new(5.0, pal().well));
    if let Some(v) = pct {
        let col = if v <= 15 { pal().danger } else if v <= 30 { pal().warn } else { pal().ok };
        let n = (64.0 * v as f32 / 100.0).ceil() as usize;
        let pts: Vec<Pos2> = (0..=n).map(|i| { let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * (i as f32 / 64.0); c + vec2(a.cos(), a.sin()) * rad }).collect();
        if pts.len() > 1 { p.add(Shape::line(pts, Stroke::new(5.0, col))); }
        p.text(c - vec2(0.0, if charging { 5.0 } else { 0.0 }), egui::Align2::CENTER_CENTER, format!("{v}%"), bold(size * 0.22), pal().text);
        if charging { p.text(c + vec2(0.0, size * 0.18), egui::Align2::CENTER_CENTER, "⚡", semi(size * 0.16), col); }
    } else {
        p.text(c, egui::Align2::CENTER_CENTER, "—", bold(size * 0.25), pal().dim);
    }
}

/// The OpenGG mark, drawn once at 128 px and kept as a texture.
pub fn logo(ui: &mut Ui, size: f32) {
    let id = egui::Id::unique("opengg_logo");
    let tex = ui.ctx().data_mut(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let img = egui::ColorImage::from_rgba_unmultiplied([128, 128], &ogg_core::logo::rgba(128));
        let t = ui.ctx().load_texture("opengg_logo", img, egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    ui.add(egui::Image::new(&tex).fit_to_exact_size(egui::vec2(size, size)));
}
