//! Rules page: apply a preset when a device connects or disconnects.

use super::theme::{Pal, icon};
use super::{App, widgets};
use crate::audio::Flow;
use crate::config::{Config, DeviceRef, Rule, RuleEvent};
use crate::service::Snapshot;
use egui::RichText;

impl App {
    pub(super) fn page_rules(&mut self, ui: &mut egui::Ui, snap: &Snapshot, cfg: &mut Config, p: &Pal) {
        ui.horizontal(|ui| {
            ui.heading("Rules");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!cfg.presets.is_empty(), |ui| {
                    if widgets::accent_button(ui, p, &format!("{}  Add rule", icon::ADD)).clicked() {
                        cfg.rules.push(Rule {
                            preset: cfg.presets.first().map(|p| p.id.clone()).unwrap_or_default(),
                            ..Default::default()
                        });
                    }
                });
            });
        });
        widgets::muted(
            ui,
            p,
            "Switch presets on their own when a device is plugged in or removed. If several rules match at once, the lowest one wins.",
        );
        ui.add_space(4.0);

        widgets::card(ui, p, |ui| {
            if cfg.rules.is_empty() {
                ui.label("No rules yet.");
                widgets::muted(
                    ui,
                    p,
                    "Example: when your headset connects, apply Gaming; when it disconnects, apply Speakers.",
                );
            }
            let mut remove = None;
            let presets = cfg.presets.clone();
            for (i, rule) in cfg.rules.iter_mut().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                ui.push_id(&rule.id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut rule.enabled, "");
                        ui.label("When");
                        let current = if rule.device.name.is_empty() {
                            "Choose a device…".to_string()
                        } else {
                            rule.device.name.clone()
                        };
                        egui::ComboBox::from_id_salt("device")
                            .selected_text(widgets::fit(ui, &current, egui::FontId::proportional(14.0), 250.0))
                            .width(280.0)
                            .height(360.0)
                            .show_ui(ui, |ui| {
                                for (flow, title) in [(Flow::Output, "Playback"), (Flow::Input, "Recording")] {
                                    ui.label(RichText::new(title).color(p.muted).size(12.0));
                                    for d in snap.devices.iter().filter(|d| d.flow == flow) {
                                        let text = if d.active() {
                                            d.name.clone()
                                        } else {
                                            format!("{}  ({})", d.name, d.state.label().to_lowercase())
                                        };
                                        if ui.selectable_label(rule.device.id == d.id, text).clicked() {
                                            rule.device = DeviceRef::of(d);
                                        }
                                    }
                                }
                            });
                        ui.label("is");
                        let ev = |e: RuleEvent| match e {
                            RuleEvent::Connected => "connected",
                            RuleEvent::Disconnected => "disconnected",
                        };
                        egui::ComboBox::from_id_salt("event").selected_text(ev(rule.event)).width(130.0).show_ui(
                            ui,
                            |ui| {
                                for e in [RuleEvent::Connected, RuleEvent::Disconnected] {
                                    ui.selectable_value(&mut rule.event, e, ev(e));
                                }
                            },
                        );
                        ui.label("apply");
                        let name = presets
                            .iter()
                            .find(|p| p.id == rule.preset)
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| "Choose…".into());
                        egui::ComboBox::from_id_salt("preset").selected_text(name).width(160.0).show_ui(ui, |ui| {
                            for pr in &presets {
                                ui.selectable_value(&mut rule.preset, pr.id.clone(), &pr.name);
                            }
                        });
                        if widgets::icon_button(ui, p, icon::DELETE, "Delete rule").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                cfg.rules.remove(i);
            }
        });

        ui.add_space(8.0);
        widgets::card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.label("When Greg Audio Configurator starts, apply");
                let name = cfg
                    .settings
                    .startup_preset
                    .as_ref()
                    .and_then(|id| cfg.preset(id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "nothing".into());
                let presets = cfg.presets.clone();
                egui::ComboBox::from_id_salt("startup").selected_text(name).width(180.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut cfg.settings.startup_preset, None, "nothing");
                    for pr in &presets {
                        ui.selectable_value(&mut cfg.settings.startup_preset, Some(pr.id.clone()), &pr.name);
                    }
                });
            });
        });
        ui.add_space(8.0);
        widgets::muted(
            ui,
            p,
            "Bluetooth headsets appear as two devices: Headphones (stereo) and Headset (hands-free, for calls). Pick the one you want the rule to watch.",
        );
    }
}
