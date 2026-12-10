//! Shared widgets: cards, preset tiles, icon buttons, volume rows, device pickers.

use super::theme::{Pal, icon, semibold};
use crate::audio::{Device, Flow};
use crate::config::Preset;
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, vec2,
};

pub fn card<R>(ui: &mut Ui, p: &Pal, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.stroke))
        .corner_radius(8)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(15.0)));
}

pub fn muted(ui: &mut Ui, p: &Pal, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text.into()).color(p.muted).size(12.5))
}

pub fn preset_color(preset: &Preset) -> Color32 {
    let c = preset.rgb();
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A clickable preset tile: colour dot, name and hotkey. Active tiles get a coloured
/// border; tiles whose devices are all disconnected are dimmed.
pub fn preset_tile(ui: &mut Ui, p: &Pal, preset: &Preset, active: bool, available: bool, size: egui::Vec2) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let color = preset_color(preset);
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = if active {
            p.surface.blend(color.gamma_multiply(if p.dark { 0.22 } else { 0.12 }))
        } else if hovered {
            p.surface_hover
        } else {
            p.surface
        };
        let stroke = if active { Stroke::new(2.0, color) } else { Stroke::new(1.0, p.stroke) };
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
        let alpha = if available { 1.0 } else { 0.45 };
        let dot = rect.left_center() + vec2(18.0, 0.0);
        painter.circle_filled(dot, 6.0, color.gamma_multiply(alpha));
        let text_x = rect.left() + 34.0;
        let name_width = rect.right() - text_x - 10.0;
        let name = fit(ui, &preset.name, semibold(15.0), name_width);
        let sub = match (&preset.hotkey, available) {
            (_, false) => Some("Not connected".to_string()),
            (Some(h), _) => Some(h.clone()),
            (None, _) => None,
        };
        let name_y = if sub.is_some() { rect.center().y - 9.0 } else { rect.center().y };
        painter.text(
            egui::pos2(text_x, name_y),
            Align2::LEFT_CENTER,
            name,
            semibold(15.0),
            p.text.gamma_multiply(alpha),
        );
        if let Some(s) = sub {
            painter.text(
                egui::pos2(text_x, rect.center().y + 10.0),
                Align2::LEFT_CENTER,
                s,
                FontId::proportional(12.0),
                p.muted,
            );
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Shortens text with an ellipsis so it fits `width`.
pub fn fit(ui: &Ui, text: &str, font: FontId, width: f32) -> String {
    let measure = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x);
    if measure(text) <= width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        n -= 1;
        let s: String = chars[..n].iter().collect::<String>() + "…";
        if measure(&s) <= width {
            return s;
        }
    }
    "…".into()
}

/// A frameless square button showing one icon glyph.
pub fn icon_button(ui: &mut Ui, p: &Pal, glyph: &str, tip: &str) -> Response {
    icon_button_colored(ui, p, glyph, tip, p.text)
}

pub fn icon_button_colored(ui: &mut Ui, p: &Pal, glyph: &str, tip: &str, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        if resp.hovered() && enabled {
            ui.painter().rect_filled(rect, CornerRadius::same(5), p.surface_hover);
        }
        let c = if enabled { color } else { p.muted.gamma_multiply(0.6) };
        let size = if glyph == icon::CLOSE { 10.5 } else { 15.0 };
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(size), c);
    }
    resp.on_hover_text(tip)
}

pub fn accent_button(ui: &mut Ui, p: &Pal, text: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(text).color(p.on_accent)).fill(p.accent).stroke(Stroke::NONE))
}

pub fn badge(ui: &mut Ui, text: &str, fill: Color32, color: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(11.5), color);
    let size = galley.size() + vec2(12.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// Mute toggle and a volume slider for one device. Returns (volume, mute) changes.
pub fn volume_row(
    ui: &mut Ui,
    p: &Pal,
    dev: &Device,
    edits: &mut std::collections::HashMap<String, f32>,
    width: f32,
) -> (Option<f32>, Option<bool>) {
    let mut out = (None, None);
    let muted = dev.muted.unwrap_or(false);
    let glyph = match (dev.flow, muted) {
        (Flow::Output, false) => icon::VOLUME,
        (Flow::Output, true) => icon::MUTE,
        (Flow::Input, false) => icon::MIC,
        (Flow::Input, true) => icon::MIC_OFF,
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let tip = if muted { "Unmute" } else { "Mute" };
        if icon_button(ui, p, glyph, tip).clicked() {
            out.1 = Some(!muted);
        }
        let current = edits.get(&dev.id).copied().or(dev.volume).unwrap_or(0.0);
        let mut pct = (current * 100.0).round();
        ui.spacing_mut().slider_width = (width - 32.0 - 48.0).max(60.0);
        let resp = ui.add_enabled(dev.volume.is_some(), egui::Slider::new(&mut pct, 0.0..=100.0).show_value(false));
        if resp.changed() {
            let v = pct / 100.0;
            edits.insert(dev.id.clone(), v);
            out.0 = Some(v);
        } else if !resp.dragged() && !resp.has_focus() {
            edits.remove(&dev.id);
        }
        ui.add_sized(vec2(40.0, 30.0), egui::Label::new(RichText::new(format!("{}", pct as i32)).color(p.muted)));
    });
    out
}

/// Combo box of devices in one direction. Returns the chosen device id.
pub fn device_picker(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    devices: &[Device],
    flow: Flow,
    selected: Option<&str>,
    width: f32,
    placeholder: &str,
) -> Option<String> {
    let current = selected.and_then(|id| devices.iter().find(|d| d.id == id));
    let text = current.map(|d| d.name.clone()).unwrap_or_else(|| placeholder.to_string());
    let mut chosen = None;
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(fit(ui, &text, FontId::proportional(14.0), width - 36.0))
        .width(width)
        .height(360.0)
        .show_ui(ui, |ui| {
            for d in devices.iter().filter(|d| d.flow == flow && d.active()) {
                if ui.selectable_label(Some(d.id.as_str()) == selected, &d.name).clicked() {
                    chosen = Some(d.id.clone());
                }
            }
        });
    chosen
}

/// Outline used to frame the selected-for-editing tile.
pub fn outline(ui: &Ui, rect: Rect, color: Color32) {
    ui.painter().rect_stroke(rect.expand(3.0), CornerRadius::same(10), Stroke::new(1.5, color), StrokeKind::Outside);
}
