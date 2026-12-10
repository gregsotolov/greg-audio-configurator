//! Devices page: every playback and recording device, updated live.

use super::theme::{Pal, icon, semibold};
use super::{App, widgets};
use crate::audio::{Device, Flow, Role};
use crate::config::Config;
use crate::service::{Cmd, Snapshot};
use egui::{RichText, vec2};

impl App {
    pub(super) fn page_devices(&mut self, ui: &mut egui::Ui, snap: &Snapshot, cfg: &mut Config, p: &Pal) {
        ui.horizontal(|ui| {
            ui.heading("Devices");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(&mut cfg.settings.show_inactive_devices, "Show disabled and disconnected");
            });
        });
        widgets::muted(
            ui,
            p,
            "Updates as you plug devices in. Default is what apps use; Communications is what calling apps use. The play button sounds a chime on that device.",
        );
        ui.add_space(4.0);
        for (flow, title) in [(Flow::Output, "Playback"), (Flow::Input, "Recording")] {
            widgets::section_title(ui, title);
            let mut list: Vec<&Device> = snap
                .devices
                .iter()
                .filter(|d| d.flow == flow && (d.active() || cfg.settings.show_inactive_devices))
                .collect();
            list.sort_by_key(|d| !d.active());
            widgets::card(ui, p, |ui| {
                if list.is_empty() {
                    widgets::muted(ui, p, "No devices.");
                }
                for (i, d) in list.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.push_id(&d.id, |ui| self.device_row(ui, snap, p, d));
                }
            });
            ui.add_space(8.0);
        }
    }

    fn device_row(&mut self, ui: &mut egui::Ui, snap: &Snapshot, p: &Pal, d: &Device) {
        let is_default = snap.defaults.get(d.flow, Role::Default) == Some(d.id.as_str());
        let is_comm = snap.defaults.get(d.flow, Role::Communications) == Some(d.id.as_str());
        let total = ui.available_width();
        let controls = if d.active() { 510.0 } else { 0.0 };
        ui.horizontal(|ui| {
            ui.set_min_height(44.0);
            ui.vertical(|ui| {
                ui.set_width((total - controls - 8.0).max(160.0));
                ui.spacing_mut().item_spacing.y = 2.0;
                let name = widgets::fit(ui, &d.name, semibold(14.0), ui.available_width());
                let color = if d.active() { p.text } else { p.muted };
                ui.label(RichText::new(name).font(semibold(14.0)).color(color)).on_hover_text(&d.name);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if is_default {
                        widgets::badge(ui, "Default", p.accent, p.on_accent);
                    }
                    if is_comm {
                        widgets::badge(ui, "Communications", p.accent.gamma_multiply(0.25), p.text);
                    }
                    let sub =
                        if d.active() { d.adapter.clone() } else { format!("{} · {}", d.state.label(), d.adapter) };
                    let sub = widgets::fit(ui, &sub, egui::FontId::proportional(12.5), ui.available_width());
                    widgets::muted(ui, p, sub);
                });
            });
            if !d.active() {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!is_comm, |ui| {
                    if ui
                        .add(egui::Button::new("Set comms").min_size(vec2(96.0, 30.0)))
                        .on_hover_text("Make this the communications device")
                        .clicked()
                    {
                        self.svc.send(Cmd::SetDefault { id: d.id.clone(), flow: d.flow, role: Role::Communications });
                    }
                });
                ui.add_enabled_ui(!is_default, |ui| {
                    if ui.add(egui::Button::new("Set default").min_size(vec2(96.0, 30.0))).clicked() {
                        self.svc.send(Cmd::SetDefault { id: d.id.clone(), flow: d.flow, role: Role::Default });
                    }
                });
                let (vol, mute) = ui
                    .allocate_ui_with_layout(
                        vec2(250.0, 32.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| widgets::volume_row(ui, p, d, &mut self.vol_edits, 250.0),
                    )
                    .inner;
                if let Some(v) = vol {
                    self.svc.send(Cmd::SetVolume { id: d.id.clone(), volume: v });
                }
                if let Some(m) = mute {
                    self.svc.send(Cmd::SetMute { id: d.id.clone(), mute: m });
                }
                if d.flow == Flow::Output {
                    if widgets::icon_button(ui, p, icon::PLAY, "Play a test chime on this device").clicked() {
                        self.svc.send(Cmd::TestDevice(d.id.clone()));
                    }
                } else {
                    ui.add_space(32.0); // keeps the columns lined up with the playback rows
                }
            });
        });
    }
}
