//! The quick switcher shown above the tray icon.

use super::theme::{Pal, icon, semibold};
use super::{App, Page, widgets};
use crate::audio::{Flow, Role};
use crate::config::Config;
use crate::engine;
use crate::platform::window;
use crate::service::{Cmd, Snapshot, Source};
use egui::{RichText, UiBuilder, vec2};

impl App {
    pub(super) fn flyout(&mut self, ui: &mut egui::Ui, snap: &Snapshot, _cfg: &mut Config, p: &Pal) {
        let ctx = ui.ctx().clone();
        let inner = ui.max_rect().shrink(16.0);
        let used = ui
            .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.icon_tex).fit_to_exact_size(vec2(18.0, 18.0)));
                    ui.label(RichText::new("Greg Audio Configurator").font(semibold(14.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button(ui, p, icon::OPEN, "Open the configurator").clicked() {
                            self.page = Page::Presets;
                            self.show_full(&ctx);
                        }
                    });
                });
                let active = snap.active_preset();
                widgets::muted(
                    ui,
                    p,
                    match active {
                        Some(a) => format!("Active: {}", a.name),
                        None => "Custom setup".to_string(),
                    },
                );

                if let Some(r) = snap.last_report.as_ref().filter(|r| active.is_some_and(|a| a.id == r.preset_id)) {
                    for note in r.fallbacks.iter().chain(r.errors.iter()) {
                        widgets::muted(ui, p, note);
                    }
                    for k in &r.missing {
                        widgets::muted(ui, p, format!("No {} device connected", k.label().to_lowercase()));
                    }
                }

                let presets = &snap.config.presets;
                if presets.is_empty() {
                    widgets::card(ui, p, |ui| {
                        ui.label("No presets yet.");
                        if widgets::accent_button(ui, p, "Create a preset").clicked() {
                            self.page = Page::Presets;
                            self.show_full(&ctx);
                        }
                    });
                } else {
                    let w = (ui.available_width() - 8.0) / 2.0;
                    for row in presets.chunks(2) {
                        ui.horizontal(|ui| {
                            for preset in row {
                                let is_active = active.is_some_and(|a| a.id == preset.id);
                                let available = engine::available(preset, &snap.devices);
                                let resp = widgets::preset_tile(ui, p, preset, is_active, available, vec2(w, 60.0));
                                if resp.clicked() {
                                    self.svc.send(Cmd::Apply(preset.id.clone(), Source::User));
                                }
                            }
                        });
                    }
                }

                ui.add_space(2.0);
                ui.separator();
                for flow in [Flow::Output, Flow::Input] {
                    self.flyout_device(ui, snap, p, flow);
                }
            })
            .response
            .rect;

        // Fit the window to the content, staying against the taskbar.
        let want = (used.height() + 32.0) * ctx.pixels_per_point();
        let have = ui.max_rect().height() * ctx.pixels_per_point();
        if (want - have).abs() > 4.0 && self.frame > 1 {
            let keep_bottom = window::rect(self.hwnd)
                .and_then(|r| window::area_at(r.x + r.w / 2, r.y + r.h / 2).map(|a| (r, a)))
                .is_some_and(|(r, a)| (a.work.bottom - (r.y + r.h)).abs() < (r.y - a.work.top).abs());
            window::set_height(self.hwnd, want.round() as i32, keep_bottom);
        }
    }

    fn flyout_device(&mut self, ui: &mut egui::Ui, snap: &Snapshot, p: &Pal, flow: Flow) {
        let (label, glyph) = match flow {
            Flow::Output => ("Output", icon::VOLUME),
            Flow::Input => ("Input", icon::MIC),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(glyph).color(p.muted));
            widgets::muted(ui, p, label);
        });
        let current = snap.defaults.get(flow, Role::Default).map(str::to_string);
        let width = ui.available_width();
        if let Some(id) =
            widgets::device_picker(ui, ("flyout", label), &snap.devices, flow, current.as_deref(), width, "No device")
        {
            // Keep communications on the same device when it was following the default.
            let follow = snap.defaults.get(flow, Role::Communications) == current.as_deref();
            self.svc.send(Cmd::SetDefault { id: id.clone(), flow, role: Role::Default });
            if follow {
                self.svc.send(Cmd::SetDefault { id, flow, role: Role::Communications });
            }
        }
        if let Some(dev) = snap.default_device(flow) {
            let (vol, mute) = widgets::volume_row(ui, p, dev, &mut self.vol_edits, width);
            if let Some(v) = vol {
                self.svc.send(Cmd::SetVolume { id: dev.id.clone(), volume: v });
            }
            if let Some(m) = mute {
                self.svc.send(Cmd::SetMute { id: dev.id.clone(), mute: m });
            }
        }
    }
}
