//! The window: a compact flyout above the tray icon, or the full configurator.

mod devices;
mod flyout;
mod presets;
mod rules;
mod settings;
pub mod theme;
mod widgets;

use crate::config::{Config, Preset};
use crate::link::{Anchor, UiCmd, UiLink};
use crate::platform::window::{self, Hwnd};
use crate::service::{Cmd, Service, Snapshot};
use crate::shell::{ShellCmd, ShellLink};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, PointerButton, Rect, ResizeDirection, RichText, Sense, Theme,
    UiBuilder, ViewportCommand, pos2, vec2,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::{Pal, icon, semibold};

pub const FLYOUT_WIDTH: f32 = 360.0;
const TITLE_H: f32 = 40.0;
const NAV_W: f32 = 210.0;
const RESIZE_BORDER: f32 = 6.0;
/// How long a hidden window is kept before it is released.
const KEEP_WINDOW: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Hidden,
    Flyout,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Presets,
    Devices,
    Rules,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyTarget {
    Preset(String),
    Next,
    Prev,
}

pub struct App {
    svc: Service,
    link: Arc<UiLink>,
    shell: ShellLink,
    hwnd: Hwnd,
    hidden_at: Instant,
    closing: bool,
    mode: Mode,
    page: Page,
    selected: Option<String>,
    pending: Option<Config>,
    recording: Option<HotkeyTarget>,
    confirm_delete: Option<String>,
    undo: Option<(Preset, usize)>,
    notice: Option<(String, Instant)>,
    shown_at: Instant,
    had_focus: bool,
    last_flyout_hide: Option<Instant>,
    vol_edits: HashMap<String, f32>,
    accent: [u8; 3],
    icon_tex: egui::TextureHandle,
    frame: u64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, svc: Service, link: Arc<UiLink>, shell: ShellLink) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        let accent = crate::platform::accent_color().unwrap_or(crate::art::ICON_TOP);
        theme::install_style(&ctx, accent);

        let hwnd = hwnd_of(cc);
        window::prepare_hidden(hwnd);
        window::style(hwnd);

        link.set_ctx(Some(ctx.clone()));
        {
            let ctx = ctx.clone();
            svc.shared.on_change(move || ctx.request_repaint());
        }
        let rgba = crate::art::render_icon(32, None);
        let icon_tex = ctx.load_texture(
            "app-icon",
            egui::ColorImage::from_rgba_unmultiplied([32, 32], &rgba),
            egui::TextureOptions::LINEAR,
        );
        ctx.request_repaint();
        App {
            svc,
            link,
            shell,
            hwnd,
            hidden_at: Instant::now(),
            closing: false,
            mode: Mode::Hidden,
            page: Page::Presets,
            selected: None,
            pending: None,
            recording: None,
            confirm_delete: None,
            undo: None,
            notice: None,
            shown_at: Instant::now(),
            had_focus: false,
            last_flyout_hide: None,
            vol_edits: HashMap::new(),
            accent,
            icon_tex,
            frame: 0,
        }
    }

    fn config_now(&self) -> Config {
        self.pending.clone().unwrap_or_else(|| (*self.svc.snapshot().config).clone())
    }

    fn commit(&mut self, cfg: Config) {
        if self.svc.snapshot().rev == 0 {
            return; // no state from the tray process yet; never save an empty config
        }
        self.pending = Some(cfg.clone());
        self.svc.send(Cmd::SetConfig(Box::new(cfg)));
    }

    fn flyout_height(&self) -> f32 {
        let n = self.svc.snapshot().config.presets.len().max(1);
        (372.0 + n.div_ceil(2) as f32 * 68.0).min(760.0)
    }

    fn show_flyout(&mut self, ctx: &egui::Context, anchor: Option<Anchor>) {
        self.stop_recording();
        let r = window::flyout_rect(anchor, FLYOUT_WIDTH, self.flyout_height());
        self.mode = Mode::Flyout;
        window::show(self.hwnd, r, true, true);
        self.shown_at = Instant::now();
        self.had_focus = false;
        ctx.request_repaint();
    }

    fn show_full(&mut self, ctx: &egui::Context) {
        let saved = self.config_now().settings.window;
        let r = window::full_rect(saved, 980.0, 700.0);
        self.mode = Mode::Full;
        window::show(self.hwnd, r, false, false);
        ctx.request_repaint();
    }

    fn hide(&mut self) {
        self.stop_recording();
        match self.mode {
            Mode::Full => self.remember_window_rect(),
            Mode::Flyout => self.last_flyout_hide = Some(Instant::now()),
            Mode::Hidden => {}
        }
        self.mode = Mode::Hidden;
        self.hidden_at = Instant::now();
        window::hide(self.hwnd);
    }

    fn remember_window_rect(&mut self) {
        if let Some(r) = window::rect(self.hwnd) {
            let mut cfg = self.config_now();
            if cfg.settings.window != Some(r) {
                cfg.settings.window = Some(r);
                self.commit(cfg);
            }
        }
    }

    /// Closes the window; the main thread then shuts down (on Quit) or waits to be
    /// asked for the window again.
    fn close_window(&mut self, ctx: &egui::Context) {
        if self.mode == Mode::Full {
            self.remember_window_rect();
        }
        self.stop_recording();
        window::hide(self.hwnd);
        self.mode = Mode::Hidden;
        self.closing = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn start_recording(&mut self, target: HotkeyTarget) {
        self.recording = Some(target);
        self.shell.send(ShellCmd::SuspendHotkeys(true));
    }

    fn stop_recording(&mut self) {
        if self.recording.take().is_some() {
            self.shell.send(ShellCmd::SuspendHotkeys(false));
        }
    }

    /// While recording a hotkey, key presses go to the recorder instead of the widgets.
    fn capture_hotkey(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let Some(target) = self.recording.clone() else { return };
        let mut result: Option<Option<String>> = None;
        let mut cancel = false;
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Key { key, physical_key, pressed, modifiers, .. } => {
                    if *pressed {
                        let k = physical_key.unwrap_or(*key);
                        let plain = !(modifiers.ctrl || modifiers.alt || modifiers.shift);
                        match k {
                            egui::Key::Escape => cancel = true,
                            egui::Key::Backspace | egui::Key::Delete if plain => result = Some(None),
                            _ => {
                                if let Some(s) = crate::hotkey::from_egui(*modifiers, k) {
                                    result = Some(Some(s));
                                }
                            }
                        }
                    }
                    false
                }
                egui::Event::Text(_) => false,
                _ => true,
            })
        });
        let done = cancel || result.is_some();
        if let Some(v) = result {
            match &target {
                HotkeyTarget::Preset(id) => {
                    if let Some(p) = cfg.presets.iter_mut().find(|p| &p.id == id) {
                        p.hotkey = v;
                    }
                }
                HotkeyTarget::Next => cfg.settings.next_hotkey = v,
                HotkeyTarget::Prev => cfg.settings.prev_hotkey = v,
            }
        }
        if done {
            self.stop_recording();
        }
    }

    /// Button that records a hotkey when clicked.
    fn hotkey_field(&mut self, ui: &mut egui::Ui, p: &Pal, target: HotkeyTarget, value: &mut Option<String>) {
        let rec = self.recording.as_ref() == Some(&target);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let (text, color) = if rec {
                ("Press the keys…".to_string(), p.accent)
            } else {
                match value {
                    Some(v) => (v.clone(), p.text),
                    None => ("Not set".to_string(), p.muted),
                }
            };
            let stroke = if rec { egui::Stroke::new(1.5, p.accent) } else { egui::Stroke::new(1.0, p.stroke) };
            let btn = egui::Button::new(RichText::new(text).color(color)).min_size(vec2(170.0, 30.0)).stroke(stroke);
            if ui
                .add(btn)
                .on_hover_text("Click, then press a key combination. Esc cancels, Backspace clears.")
                .clicked()
            {
                if rec {
                    self.stop_recording();
                } else {
                    self.start_recording(target.clone());
                }
            }
            if value.is_some() && !rec && widgets::icon_button(ui, p, icon::CLOSE, "Remove hotkey").clicked() {
                *value = None;
            }
        });
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    /// Lets the borderless full window be resized from its edges.
    fn resize_edges(&self, ctx: &egui::Context, screen: Rect) {
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let b = RESIZE_BORDER;
        let (l, r) = (pos.x - screen.left() < b, screen.right() - pos.x < b);
        let (t, bt) = (pos.y - screen.top() < b, screen.bottom() - pos.y < b);
        let dir = match (l, r, t, bt) {
            (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest)),
            (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast)),
            (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest)),
            (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast)),
            (true, ..) => Some((ResizeDirection::West, CursorIcon::ResizeWest)),
            (_, true, ..) => Some((ResizeDirection::East, CursorIcon::ResizeEast)),
            (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeNorth)),
            (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeSouth)),
            _ => None,
        };
        if let Some((d, c)) = dir {
            ctx.set_cursor_icon(c);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
            }
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui, p: &Pal, rect: Rect) {
        let ctx = ui.ctx().clone();
        let resp = ui.interact(rect, ui.scope_id().with("title-bar"), Sense::click_and_drag());
        if resp.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let painter = ui.painter();
        let icon_rect = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(18.0, 18.0));
        painter.image(
            self.icon_tex.id(),
            icon_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        painter.text(
            pos2(rect.left() + 44.0, rect.center().y),
            Align2::LEFT_CENTER,
            "Greg Audio Configurator",
            FontId::proportional(13.0),
            p.text,
        );
        let bw = 46.0;
        let close = Rect::from_min_size(pos2(rect.right() - bw, rect.top()), vec2(bw, rect.height()));
        let min = close.translate(vec2(-bw, 0.0));
        for (r, glyph, is_close) in [(min, icon::MINIMIZE, false), (close, icon::CLOSE, true)] {
            let resp = ui.interact(r, ui.scope_id().with(("title-btn", is_close)), Sense::click());
            let hovered = resp.hovered();
            let (fill, color) = match (is_close, hovered) {
                (true, true) => (Color32::from_rgb(0xc4, 0x2b, 0x1c), Color32::WHITE),
                (false, true) => (p.surface_hover, p.text),
                _ => (Color32::TRANSPARENT, p.text),
            };
            let cr = if is_close { CornerRadius { ne: 8, ..Default::default() } } else { CornerRadius::ZERO };
            ui.painter().rect_filled(r, cr, fill);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(10.0), color);
            let resp = resp.on_hover_text(if is_close { "Close to tray" } else { "Minimize" });
            if resp.clicked() {
                if is_close {
                    self.hide();
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
            }
        }
    }

    fn nav(&mut self, ui: &mut egui::Ui, p: &Pal, snap: &Snapshot, rect: Rect) {
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 6.0))), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (page, glyph, label) in [
                (Page::Presets, icon::PRESETS, "Presets"),
                (Page::Devices, icon::DEVICES, "Devices"),
                (Page::Rules, icon::RULES, "Rules"),
                (Page::Settings, icon::SETTINGS, "Settings"),
            ] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                let selected = self.page == page;
                if selected || resp.hovered() {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(5),
                        if selected { p.surface } else { p.surface_hover },
                    );
                }
                if selected {
                    let pill = Rect::from_center_size(pos2(r.left() + 2.0, r.center().y), vec2(3.0, 16.0));
                    ui.painter().rect_filled(pill, CornerRadius::same(2), p.accent);
                }
                ui.painter().text(
                    pos2(r.left() + 16.0, r.center().y),
                    Align2::LEFT_CENTER,
                    glyph,
                    FontId::proportional(16.0),
                    p.text,
                );
                ui.painter().text(
                    pos2(r.left() + 44.0, r.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(14.0),
                    p.text,
                );
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.page = page;
                    self.stop_recording();
                }
            }
            // Active preset summary at the bottom of the nav.
            let active = snap.active_preset();
            let bottom = Rect::from_min_max(
                pos2(rect.left() + 8.0, rect.bottom() - 64.0),
                pos2(rect.right() - 8.0, rect.bottom() - 12.0),
            );
            ui.painter().text(
                bottom.left_top() + vec2(8.0, 4.0),
                Align2::LEFT_TOP,
                "Active preset",
                FontId::proportional(12.0),
                p.muted,
            );
            let (name, color) = match active {
                Some(a) => (a.name.clone(), widgets::preset_color(a)),
                None => ("Custom setup".into(), p.muted),
            };
            ui.painter().circle_filled(bottom.left_top() + vec2(13.0, 34.0), 5.0, color);
            let name = widgets::fit(ui, &name, semibold(14.0), bottom.width() - 30.0);
            ui.painter().text(bottom.left_top() + vec2(26.0, 34.0), Align2::LEFT_CENTER, name, semibold(14.0), p.text);
        });
    }

    fn full(&mut self, ui: &mut egui::Ui, snap: &Snapshot, cfg: &mut Config, p: &Pal) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let title = Rect::from_min_size(screen.min, vec2(screen.width(), TITLE_H));
        let nav = Rect::from_min_max(pos2(screen.left(), title.bottom()), pos2(screen.left() + NAV_W, screen.bottom()));
        let content = Rect::from_min_max(pos2(nav.right(), title.bottom()), screen.max);

        self.title_bar(ui, p, title);
        self.nav(ui, p, snap, nav);

        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 28, top: 8, bottom: 24 }).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        if let Some(w) = &snap.warning {
                            widgets::card(ui, p, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(icon::WARNING).color(p.danger));
                                    ui.label(w);
                                });
                            });
                            ui.add_space(8.0);
                        }
                        match self.page {
                            Page::Presets => self.page_presets(ui, snap, cfg, p),
                            Page::Devices => self.page_devices(ui, snap, cfg, p),
                            Page::Rules => self.page_rules(ui, snap, cfg, p),
                            Page::Settings => self.page_settings(ui, snap, cfg, p),
                        }
                    },
                );
            });
        });

        self.notice_bar(ui, cfg, p, content);
        self.resize_edges(&ctx, screen);
    }

    fn notice_bar(&mut self, ui: &mut egui::Ui, cfg: &mut Config, p: &Pal, content: Rect) {
        let Some((text, at)) = self.notice.clone() else { return };
        let ttl = if self.undo.is_some() { 8.0 } else { 4.0 };
        if at.elapsed().as_secs_f32() > ttl {
            self.notice = None;
            self.undo = None;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        let w = (content.width() - 48.0).min(520.0);
        let r = Rect::from_center_size(pos2(content.center().x, content.bottom() - 36.0), vec2(w, 44.0));
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            egui::Frame::new()
                .fill(if p.dark { Color32::from_rgb(0x3a, 0x3a, 0x3a) } else { Color32::from_rgb(0x2b, 0x2b, 0x2b) })
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(14, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(text).color(Color32::WHITE));
                        if self.undo.is_some() {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Undo").clicked()
                                    && let Some((preset, idx)) = self.undo.take()
                                {
                                    let i = idx.min(cfg.presets.len());
                                    self.selected = Some(preset.id.clone());
                                    cfg.presets.insert(i, preset);
                                    self.notice = None;
                                }
                            });
                        }
                    });
                });
        });
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.closing {
            // Requests that arrive now are left queued for the next window.
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        for cmd in self.link.take() {
            match cmd {
                UiCmd::ToggleFlyout(a) => {
                    let just_hidden = self.last_flyout_hide.is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                    if self.mode == Mode::Flyout && window::visible(self.hwnd) {
                        self.hide();
                    } else if !just_hidden {
                        self.show_flyout(ctx, a);
                    }
                }
                UiCmd::ShowFlyout(a) => self.show_flyout(ctx, a),
                UiCmd::ShowFull => self.show_full(ctx),
                UiCmd::ShowPage(name) => {
                    self.page = match name.to_ascii_lowercase().as_str() {
                        "devices" => Page::Devices,
                        "rules" => Page::Rules,
                        "settings" => Page::Settings,
                        _ => Page::Presets,
                    };
                    self.show_full(ctx);
                }
                UiCmd::Quit => self.close_window(ctx),
            }
        }
        // Release the window (and the graphics driver's memory) once it has been
        // hidden for a while; it is recreated on demand.
        if self.mode == Mode::Hidden && !self.closing {
            if self.hidden_at.elapsed() >= KEEP_WINDOW {
                log::info!("releasing the window after {} s hidden", KEEP_WINDOW.as_secs());
                self.close_window(ctx);
            } else {
                ctx.request_repaint_after(
                    KEEP_WINDOW.saturating_sub(self.hidden_at.elapsed()) + Duration::from_millis(50),
                );
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame += 1;
        let ctx = ui.ctx().clone();
        if self.mode == Mode::Hidden {
            // eframe shows the window after its first frame; keep it hidden.
            if window::visible(self.hwnd) {
                window::hide(self.hwnd);
            }
            if self.frame < 4 {
                ctx.request_repaint();
            }
            if self.closing {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide();
            return;
        }
        if self.mode == Mode::Flyout {
            let focused = ctx.input(|i| i.viewport().focused);
            if focused == Some(true) {
                self.had_focus = true;
            } else if self.had_focus || self.shown_at.elapsed() > Duration::from_millis(600) {
                if !window::is_foreground(self.hwnd) {
                    self.hide();
                    return;
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.recording.is_none() {
                self.hide();
                return;
            }
        }

        let snap = self.svc.snapshot();
        let dark = ctx.theme() == Theme::Dark;
        let p = theme::pal(dark, self.accent);
        ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, p.bg);

        if self.pending.as_ref() == Some(&*snap.config) {
            self.pending = None;
        }
        let base = self.pending.clone().unwrap_or_else(|| (*snap.config).clone());
        let mut cfg = base.clone();
        self.capture_hotkey(&ctx, &mut cfg);

        match self.mode {
            Mode::Flyout => self.flyout(ui, &snap, &mut cfg, &p),
            Mode::Full => self.full(ui, &snap, &mut cfg, &p),
            Mode::Hidden => {}
        }
        if cfg != base {
            self.commit(cfg);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn hwnd_of(cc: &eframe::CreationContext<'_>) -> Hwnd {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => Hwnd(h.hwnd.get()),
        _ => Hwnd(0),
    }
}
