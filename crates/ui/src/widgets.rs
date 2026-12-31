//! Custom painted controls: cards, fader with meter, switch, speaker button, level meter, battery, EQ graph.
use crate::theme::*;
use ogg_core::i18n::t;
use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};
use ogg_core::{Filter, FilterType, PresetData};
use ogg_dsp::chain::ChainParams;

#[derive(Clone, Copy, PartialEq)]
pub enum Icon { Mixer, Wave, Mic, Headphones, Sliders, Speaker, Muted, Game, Chat, Music, Aux, Check, Warning, Info, Keys, Dots, Left, Right, Up }

/// Line icons drawn in a 20x20 box scaled to `size`, so no image or icon font is needed.
pub fn paint_icon(p: &egui::Painter, c: Pos2, size: f32, icon: Icon, color: Color32) {
    let k = size / 20.0;
    let at = |x: f32, y: f32| c + vec2(x - 10.0, y - 10.0) * k;
    let st = Stroke::new(1.7 * k.max(0.8), color);
    let line = |pts: &[(f32, f32)]| { p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), st)); };
    let dot = |x: f32, y: f32, r: f32| { p.circle_stroke(at(x, y), r * k, st); };
    let boxed = |a: (f32, f32), b: (f32, f32), round: u8| { p.rect_stroke(Rect::from_min_max(at(a.0, a.1), at(b.0, b.1)), CornerRadius::same(round), st, StrokeKind::Middle); };
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| { p.add(Shape::line((0..=12).map(|i| { let a = from + (to - from) * i as f32 / 12.0; at(x + r * a.cos(), y + r * a.sin()) }).collect(), st)); };
    use std::f32::consts::{PI, TAU};
    match icon {
        Icon::Mixer => { for (x, y) in [(4.0, 12.0), (10.0, 7.0), (16.0, 13.0)] { line(&[(x, 3.0), (x, 17.0)]); line(&[(x - 2.5, y), (x + 2.5, y)]); } }
        Icon::Wave => line(&[(2.0, 12.0), (5.0, 7.0), (8.0, 7.0), (12.0, 13.0), (15.0, 13.0), (18.0, 8.0)]),
        Icon::Mic => { boxed((7.0, 2.0), (13.0, 11.0), (3.0 * k) as u8); arc(10.0, 9.0, 6.0, 0.0, PI); line(&[(10.0, 15.0), (10.0, 18.0)]); }
        Icon::Headphones => { arc(10.0, 11.0, 7.0, PI, TAU); boxed((3.0, 11.0), (6.0, 17.0), 2); boxed((14.0, 11.0), (17.0, 17.0), 2); }
        Icon::Sliders => { for (y, x) in [(6.0, 13.0), (14.0, 7.0)] { line(&[(2.0, y), (x - 2.5, y)]); line(&[(x + 2.5, y), (18.0, y)]); dot(x, y, 2.5); } }
        Icon::Speaker | Icon::Muted => {
            line(&[(3.0, 8.0), (6.0, 8.0), (10.0, 4.0), (10.0, 16.0), (6.0, 12.0), (3.0, 12.0), (3.0, 8.0)]);
            if icon == Icon::Muted { line(&[(13.0, 8.0), (17.0, 12.0)]); line(&[(17.0, 8.0), (13.0, 12.0)]); } else { arc(10.0, 10.0, 4.0, -0.8, 0.8); arc(10.0, 10.0, 7.0, -0.8, 0.8); }
        }
        Icon::Game => { boxed((2.0, 6.0), (18.0, 15.0), (4.0 * k) as u8); line(&[(5.0, 10.5), (9.0, 10.5)]); line(&[(7.0, 8.5), (7.0, 12.5)]); dot(13.0, 9.5, 0.6); dot(15.0, 11.5, 0.6); }
        Icon::Chat => line(&[(3.0, 4.0), (17.0, 4.0), (17.0, 13.0), (9.0, 13.0), (5.0, 17.0), (5.0, 13.0), (3.0, 13.0), (3.0, 4.0)]),
        Icon::Music => { line(&[(7.0, 15.0), (7.0, 4.0), (16.0, 3.0), (16.0, 14.0)]); dot(5.0, 15.0, 2.0); dot(14.0, 14.0, 2.0); }
        Icon::Aux => { boxed((7.0, 7.0), (13.0, 14.0), 2); line(&[(10.0, 2.0), (10.0, 7.0)]); line(&[(10.0, 14.0), (10.0, 18.0)]); }
        Icon::Check => line(&[(4.0, 10.5), (8.0, 14.5), (16.0, 6.0)]),
        Icon::Warning => { line(&[(10.0, 3.0), (18.0, 17.0), (2.0, 17.0), (10.0, 3.0)]); line(&[(10.0, 8.0), (10.0, 12.5)]); line(&[(10.0, 14.5), (10.0, 15.0)]); }
        Icon::Info => { dot(10.0, 10.0, 8.0); line(&[(10.0, 9.0), (10.0, 14.0)]); line(&[(10.0, 6.0), (10.0, 6.5)]); }
        Icon::Keys => { boxed((2.0, 5.0), (18.0, 15.0), 2); for x in [5.5, 10.0, 14.5] { line(&[(x - 0.5, 8.5), (x + 0.5, 8.5)]); } line(&[(6.0, 12.0), (14.0, 12.0)]); }
        Icon::Dots => { for x in [5.0, 10.0, 15.0] { p.circle_filled(at(x, 10.0), 1.4 * k, color); } }
        Icon::Left => line(&[(12.0, 5.0), (7.0, 10.0), (12.0, 15.0)]),
        Icon::Right => line(&[(8.0, 5.0), (13.0, 10.0), (8.0, 15.0)]),
        Icon::Up => { line(&[(10.0, 17.0), (10.0, 4.0)]); line(&[(5.0, 9.0), (10.0, 4.0), (15.0, 9.0)]); }
    }
}

/// An icon on a filled rounded tile (channel badges).
pub fn tile(ui: &mut Ui, icon: Icon, fill: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same((size * 0.32) as u8), fill);
    paint_icon(ui.painter(), r.center(), size * 0.5, icon, crate::theme::on_fill(fill));
}

/// A round button showing only an icon; `label` names it for tooltips and screen readers.
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let hot = resp.hovered() || resp.has_focus();
    ui.painter().circle(r.center(), 16.5, if hot { pal().panel2 } else { pal().panel }, Stroke::new(1.0, if hot { pal().dim } else { pal().line }));
    paint_icon(ui.painter(), r.center(), 17.0, icon, pal().text);
    resp.on_hover_text(label)
}

/// Mute toggle: a round speaker button; while muted red with a crossed speaker (not color alone), and labelled
/// when `compact` is false.
pub fn mute_button(ui: &mut Ui, muted: &mut bool, mic: bool, compact: bool) -> Response {
    let mut resp = if *muted && compact {
        let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, true, t("Muted").as_ref()));
        ui.painter().circle_filled(r.center(), 17.0, pal().danger);
        paint_icon(ui.painter(), r.center(), 17.0, Icon::Muted, Color32::WHITE);
        resp.on_hover_text(t("Unmute"))
    } else if *muted {
        let label = t("Muted");
        let galley = ui.painter().layout_no_wrap(label.to_string(), semi(13.0), Color32::WHITE);
        let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 46.0, 34.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, true, label.as_ref()));
        ui.painter().rect_filled(r, CornerRadius::same(17), pal().danger);
        paint_icon(ui.painter(), pos2(r.min.x + 20.0, r.center().y), 16.0, Icon::Muted, Color32::WHITE);
        ui.painter().galley(pos2(r.min.x + 33.0, r.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
        resp.on_hover_text(t("Unmute"))
    } else {
        icon_button(ui, if mic { Icon::Mic } else { Icon::Speaker }, &t("Mute"))
    };
    if resp.clicked() { *muted = !*muted; resp.mark_changed(); }
    resp
}

pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
    if resp.clicked() { *on = !*on; resp.mark_changed(); }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, ""));
    let t = ui.ctx().animate_bool(resp.id, *on);
    let p = ui.painter();
    let knob = pos2(rect.min.x + 13.0 + t * 20.0, rect.center().y);
    if *on {
        p.rect_filled(rect, CornerRadius::same(13), pal().accent);
        p.circle_filled(knob, 10.0, crate::theme::on_accent(pal()));
        paint_icon(p, knob, 13.0, Icon::Check, pal().accent);
    } else {
        p.rect(rect, CornerRadius::same(13), pal().panel, Stroke::new(2.0, pal().dim), StrokeKind::Inside);
        p.circle_filled(knob, 7.0, pal().dim);
    }
    if resp.has_focus() { p.rect_stroke(rect.expand(3.0), CornerRadius::same(16), Stroke::new(1.5, pal().text), StrokeKind::Outside); }
    resp
}

/// Horizontal slider with a ring handle; arrow keys move it by 1/50 of the range (or `step`).
pub fn slider(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, width: f32, color: Color32, label: &str) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let track = Rect::from_center_size(rect.center(), vec2(width - 18.0, 8.0));
    let snap = |v: f64| if step > 0.0 { (v / step).round() * step } else { v }.clamp(lo, hi);
    let old = *value;
    if let Some(pt) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        *value = snap(lo + (hi - lo) * ((pt.x - track.min.x) / track.width()).clamp(0.0, 1.0) as f64);
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let by = if step > 0.0 { step } else { (hi - lo) / 50.0 };
        ui.input(|i| { *value = (*value + by * (i.num_presses(egui::Key::ArrowRight) as f64 - i.num_presses(egui::Key::ArrowLeft) as f64)).clamp(lo, hi); });
    }
    if *value != old { resp.mark_changed(); }
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, *value, label));
    let col = if enabled { color } else { pal().dim };
    let x = track.min.x + track.width() * (((*value - lo) / (hi - lo)).clamp(0.0, 1.0)) as f32;
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(4), pal().well);
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.max.y)), CornerRadius::same(4), col);
    p.circle(pos2(x, track.center().y), if resp.hovered() || resp.has_focus() { 10.5 } else { 9.0 }, pal().panel, Stroke::new(2.5, col));
    resp
}

/// One choice out of a few, as a pill-shaped group; the chosen one is filled and ticked. Returns the clicked index.
pub fn segmented(ui: &mut Ui, options: &[std::borrow::Cow<'_, str>], current: Option<usize>) -> Option<usize> {
    let mut clicked = None;
    egui::Frame::new().fill(pal().panel2).stroke(Stroke::new(1.0, pal().line)).corner_radius(CornerRadius::same(18)).inner_margin(2).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // In a right-to-left parent the first option must still be the leftmost.
            let rtl = ui.layout().prefer_right_to_left();
            for n in 0..options.len() {
                let i = if rtl { options.len() - 1 - n } else { n };
                let label = &options[i];
                let on = current == Some(i);
                let color = if on { crate::theme::on_accent(pal()) } else { pal().dim };
                let galley = ui.painter().layout_no_wrap(label.to_string(), semi(13.5), color);
                let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + if on { 44.0 } else { 26.0 }, 30.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label.as_ref()));
                if on { ui.painter().rect_filled(r, CornerRadius::same(15), pal().accent); paint_icon(ui.painter(), pos2(r.min.x + 18.0, r.center().y), 14.0, Icon::Check, color); }
                else if resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r, CornerRadius::same(15), pal().line.gamma_multiply(0.5)); }
                ui.painter().galley(pos2(r.max.x - galley.size().x - 13.0, r.center().y - galley.size().y / 2.0), galley, color);
                if resp.clicked() { clicked = Some(i); }
            }
        });
    });
    clicked
}

/// The one filled button of a view.
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let b = egui::Button::new(egui::RichText::new(text).font(semi(14.0)).color(crate::theme::on_accent(pal()))).fill(pal().accent).stroke(Stroke::NONE).min_size(vec2(96.0, 36.0));
    ui.add_enabled(enabled, b)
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
    let r = Rect::from_min_max(outer.min + vec2(60.0, 8.0), outer.max - vec2(16.0, 24.0));
    let p = ui.painter_at(outer);
    p.rect_filled(r, CornerRadius::same(8), pal().panel2);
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
    let nearest = ptr.and_then(|pt| bands.iter().map(|(i, f)| (*i, pos(f).distance(pt))).filter(|(_, d)| *d < 16.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i));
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
    let fill = if active { pal().accent.gamma_multiply(0.12) } else { Color32::TRANSPARENT };
    let mut area = egui::Mesh::default();
    for (i, pt) in curve.iter().enumerate() {
        area.colored_vertex(*pt, fill);
        area.colored_vertex(pos2(pt.x, y_of(0.0, r)), fill);
        if i > 0 { let n = 2 * i as u32; area.add_triangle(n - 2, n - 1, n); area.add_triangle(n - 1, n, n + 1); }
    }
    ui.painter_at(r).add(area);
    ui.painter_at(r).add(Shape::line(curve, Stroke::new(2.0, if active { pal().accent } else { curve_col })));
    let eq = data.parametric_eq.as_ref().unwrap();
    for (i, f) in eq.ordered() {
        let c = pal().bands[(i - 1) % 10];
        let c = if f.enabled { c } else { c.gamma_multiply(0.3) };
        let at = pos(&f);
        if i == *selected { p.circle_stroke(at, 13.0, Stroke::new(1.5, pal().text)); }
        p.circle_filled(at, 10.0, c);
        p.text(at, egui::Align2::CENTER_CENTER, i, bold(11.0), crate::theme::on_fill(c));
    }
    if nearest.is_some() { ui.ctx().set_cursor_icon(egui::CursorIcon::Grab); }
    changed
}

/// Grid line color that works on dark and light wells.
fn grid(alpha: u8) -> Color32 { if pal().dark { Color32::from_white_alpha(alpha) } else { Color32::from_black_alpha(alpha) } }

/// A rounded panel filling the available width.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_frame().show(ui, |ui| { ui.set_width(ui.available_width()); ui.vertical(add).inner }).inner
}

/// A card with a fixed content width, for cards side by side in a row.
pub fn card_w<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_frame().show(ui, |ui| { ui.set_width(width); ui.vertical(add).inner }).inner
}

/// The card's surface; `CARD_PAD` is its margin, for width sums.
pub fn card_frame() -> egui::Frame { egui::Frame::new().fill(pal().panel).corner_radius(CornerRadius::same(18)).inner_margin(CARD_PAD) }
pub const CARD_PAD: f32 = 18.0;

/// Section title with an optional hint under it.
pub fn header(ui: &mut Ui, title: &str, hint: Option<&str>) {
    ui.label(egui::RichText::new(title).font(bold(15.0)));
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
        p.text(c - vec2(0.0, if charging { 5.0 } else { 0.0 }), egui::Align2::CENTER_CENTER, t("%{n}%").replace("%{n}", &v.to_string()), bold(size * 0.22), pal().text);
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
