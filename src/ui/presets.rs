//! Presets page: big tiles to switch, and the editor for the selected preset.

use super::theme::{Pal, icon, semibold};
use super::{App, HotkeyTarget, widgets};
use crate::audio::{DevState, Flow};
use crate::config::{self, Config, DeviceRef, Preset, Slot, SlotKind, SlotMode};
use crate::engine;
use crate::service::{Cmd, Snapshot, Source};
use egui::{Rect, RichText, vec2};

enum SlotAction {
    Up(usize),
    Down(usize),
    Remove(usize),
}

impl App {
    pub(super) fn page_presets(&mut self, ui: &mut egui::Ui, snap: &Snapshot, cfg: &mut Config, p: &Pal) {
        ui.horizontal(|ui| {
            ui.heading("Presets");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::accent_button(ui, p, &format!("{}  New preset", icon::ADD)).clicked() {
                    let mut preset =
                        Preset { name: unique_name(cfg, "New preset"), color: cfg.next_color(), ..Default::default() };
                    preset.capture(&snap.devices, &snap.defaults);
                    preset.hotkey = cfg.suggest_hotkey(cfg.presets.len());
                    self.selected = Some(preset.id.clone());
                    cfg.presets.push(preset);
                }
            });
        });
        widgets::muted(ui, p, "Click a preset to switch to it. The pencil opens it in the editor below.");
        ui.add_space(4.0);

        if cfg.presets.is_empty() {
            widgets::card(ui, p, |ui| {
                ui.label(RichText::new("No presets yet").font(semibold(16.0)));
                ui.label("A preset remembers your output, microphone and communication devices, with their volumes. Start from what you're using now and adjust it.");
                if widgets::accent_button(ui, p, "Create from current setup").clicked() {
                    let mut preset = Preset { name: "My setup".into(), color: cfg.next_color(), ..Default::default() };
                    preset.capture(&snap.devices, &snap.defaults);
                    preset.hotkey = cfg.suggest_hotkey(0);
                    self.selected = Some(preset.id.clone());
                    cfg.presets.push(preset);
                }
            });
            return;
        }

        if !self.selected.as_ref().is_some_and(|id| cfg.preset(id).is_some()) {
            self.selected = snap
                .active
                .clone()
                .filter(|id| cfg.preset(id).is_some())
                .or_else(|| cfg.presets.first().map(|p| p.id.clone()));
        }

        // Tile grid.
        let avail = ui.available_width();
        let cols = ((avail + 10.0) / 230.0).floor().max(1.0) as usize;
        let w = (avail - (cols as f32 - 1.0) * 10.0) / cols as f32;
        let snapshot_presets = cfg.presets.clone();
        for row in snapshot_presets.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for preset in row {
                    let is_active = snap.active.as_deref() == Some(preset.id.as_str());
                    let available = engine::available(preset, &snap.devices);
                    let resp = widgets::preset_tile(ui, p, preset, is_active, available, vec2(w, 64.0));
                    let editing = self.selected.as_deref() == Some(preset.id.as_str());
                    if editing {
                        widgets::outline(ui, resp.rect, p.accent);
                    }
                    let pencil = Rect::from_min_size(resp.rect.right_top() + vec2(-38.0, 17.0), vec2(32.0, 30.0));
                    let edit =
                        ui.put(pencil, |ui: &mut egui::Ui| widgets::icon_button(ui, p, icon::EDIT, "Edit this preset"));
                    if edit.clicked() {
                        self.selected = Some(preset.id.clone());
                        self.confirm_delete = None;
                    } else if resp.clicked() {
                        self.svc.send(Cmd::Apply(preset.id.clone(), Source::User));
                    }
                }
            });
        }

        ui.add_space(10.0);
        let Some(idx) = self.selected.as_ref().and_then(|id| cfg.presets.iter().position(|p| &p.id == id)) else {
            return;
        };
        self.preset_editor(ui, snap, cfg, p, idx);
    }

    fn preset_editor(&mut self, ui: &mut egui::Ui, snap: &Snapshot, cfg: &mut Config, p: &Pal, idx: usize) {
        let id = cfg.presets[idx].id.clone();
        let mut action: Option<&str> = None;
        widgets::card(ui, p, |ui| {
            ui.push_id(&id, |ui| {
                egui::Grid::new("preset-basics").num_columns(2).spacing(vec2(16.0, 10.0)).show(ui, |ui| {
                    ui.label("Name");
                    ui.horizontal(|ui| {
                        let preset = &mut cfg.presets[idx];
                        ui.add(egui::TextEdit::singleline(&mut preset.name).desired_width(240.0).char_limit(40));
                        let mut rgb = preset.rgb();
                        if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).on_hover_text("Colour").changed() {
                            preset.color = config::to_hex(rgb);
                        }
                    });
                    ui.end_row();
                    ui.label("Hotkey");
                    let mut hk = cfg.presets[idx].hotkey.clone();
                    self.hotkey_field(ui, p, HotkeyTarget::Preset(id.clone()), &mut hk);
                    let preset = &mut cfg.presets[idx];
                    if hk != preset.hotkey {
                        preset.hotkey = hk;
                    }
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut cfg.presets[idx].in_cycle, "Include when cycling with Next preset");
                    ui.end_row();
                });

                for kind in SlotKind::ALL {
                    ui.add_space(6.0);
                    ui.separator();
                    let preset = &mut cfg.presets[idx];
                    slot_editor(ui, snap, p, kind, preset.slot_mut(kind));
                }

                ui.add_space(6.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if widgets::accent_button(ui, p, &format!("{}  Apply now", icon::PLAY)).clicked() {
                        action = Some("apply");
                    }
                    if ui
                        .button(format!("{}  Use current devices", icon::CAPTURE))
                        .on_hover_text("Fill this preset with the devices and volumes in use right now")
                        .clicked()
                    {
                        action = Some("capture");
                    }
                    if ui.button(format!("{}  Duplicate", icon::COPY)).clicked() {
                        action = Some("duplicate");
                    }
                    ui.add_enabled_ui(idx > 0, |ui| {
                        if widgets::icon_button(ui, p, icon::LEFT, "Move earlier").clicked() {
                            action = Some("left");
                        }
                    });
                    ui.add_enabled_ui(idx + 1 < cfg.presets.len(), |ui| {
                        if widgets::icon_button(ui, p, icon::RIGHT, "Move later").clicked() {
                            action = Some("right");
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.confirm_delete.as_deref() == Some(id.as_str()) {
                            if ui.button("Cancel").clicked() {
                                self.confirm_delete = None;
                            }
                            let del = egui::Button::new(RichText::new("Delete").color(egui::Color32::WHITE))
                                .fill(egui::Color32::from_rgb(0xc4, 0x2b, 0x1c));
                            if ui.add(del).clicked() {
                                action = Some("delete");
                            }
                            ui.label(RichText::new("Delete this preset?").color(p.danger));
                        } else if ui
                            .button(RichText::new(format!("{}  Delete", icon::DELETE)).color(p.danger))
                            .clicked()
                        {
                            self.confirm_delete = Some(id.clone());
                        }
                    });
                });
            });
        });

        match action {
            Some("apply") => self.svc.send(Cmd::Apply(id, Source::User)),
            Some("capture") => {
                let preset = &mut cfg.presets[idx];
                preset.capture(&snap.devices, &snap.defaults);
                self.notify(format!("{} now uses your current devices", preset.name));
            }
            Some("duplicate") => {
                let mut copy = cfg.presets[idx].clone();
                copy.id = config::new_id("p");
                copy.name = unique_name(cfg, &format!("{} copy", copy.name));
                copy.hotkey = None;
                copy.color = cfg.next_color();
                self.selected = Some(copy.id.clone());
                cfg.presets.insert(idx + 1, copy);
            }
            Some("left") => cfg.presets.swap(idx, idx - 1),
            Some("right") => cfg.presets.swap(idx, idx + 1),
            Some("delete") => {
                let removed = cfg.presets.remove(idx);
                cfg.rules.retain(|r| r.preset != removed.id);
                if cfg.settings.startup_preset.as_deref() == Some(removed.id.as_str()) {
                    cfg.settings.startup_preset = None;
                }
                self.confirm_delete = None;
                self.selected = None;
                self.notify(format!("Deleted {}", removed.name));
                self.undo = Some((removed, idx));
            }
            _ => {}
        }
    }
}

fn unique_name(cfg: &Config, base: &str) -> String {
    if cfg.preset_by_name(base).is_none() {
        return base.to_string();
    }
    (2..).map(|n| format!("{base} {n}")).find(|n| cfg.preset_by_name(n).is_none()).unwrap()
}

fn slot_editor(ui: &mut egui::Ui, snap: &Snapshot, p: &Pal, kind: SlotKind, slot: &mut Slot) {
    let flow = kind.flow();
    ui.push_id(kind.label(), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(kind.label()).font(semibold(14.5)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let same = if flow == Flow::Output { "Same as output" } else { "Same as input" };
                let label = |m: SlotMode| match m {
                    SlotMode::Devices => "Use these devices",
                    SlotMode::Unchanged => "Don't change",
                    SlotMode::SameAsDefault => same,
                };
                egui::ComboBox::from_id_salt("mode").selected_text(label(slot.mode)).width(180.0).show_ui(ui, |ui| {
                    if kind.is_comm() {
                        ui.selectable_value(&mut slot.mode, SlotMode::SameAsDefault, same);
                    }
                    ui.selectable_value(&mut slot.mode, SlotMode::Devices, "Use these devices");
                    ui.selectable_value(&mut slot.mode, SlotMode::Unchanged, "Don't change");
                });
            });
        });

        match slot.mode {
            SlotMode::Unchanged => {
                widgets::muted(ui, p, "This preset leaves it as it is.");
                return;
            }
            SlotMode::SameAsDefault => {
                widgets::muted(ui, p, "Apps like Teams and Discord use the same device as everything else.");
                return;
            }
            SlotMode::Devices => {}
        }

        let in_use = engine::resolve(slot, flow, &snap.devices).map(|(i, _)| i);
        let mut act = None;
        let n = slot.devices.len();
        for (i, r) in slot.devices.iter().enumerate() {
            let dev = engine::find_ref(r, flow, &snap.devices);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}.", i + 1)).color(p.muted));
                let state = dev.map(|d| d.state).unwrap_or(DevState::NotPresent);
                let name_color = if state == DevState::Active { p.text } else { p.muted };
                let w = (ui.available_width() - 230.0).max(120.0);
                let name = widgets::fit(ui, &r.name, egui::FontId::proportional(14.0), w);
                ui.allocate_ui_with_layout(vec2(w, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(w);
                    ui.label(RichText::new(name).color(name_color)).on_hover_text(&r.name);
                });
                if in_use == Some(i) {
                    widgets::badge(ui, "In use", p.accent.gamma_multiply(0.25), p.text);
                } else if state != DevState::Active {
                    let text = if dev.is_none() { "Not found" } else { state.label() };
                    widgets::badge(ui, text, p.surface_hover, p.muted);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, p, icon::CLOSE, "Remove").clicked() {
                        act = Some(SlotAction::Remove(i));
                    }
                    ui.add_enabled_ui(i + 1 < n, |ui| {
                        if widgets::icon_button(ui, p, icon::DOWN, "Lower priority").clicked() {
                            act = Some(SlotAction::Down(i));
                        }
                    });
                    ui.add_enabled_ui(i > 0, |ui| {
                        if widgets::icon_button(ui, p, icon::UP, "Higher priority").clicked() {
                            act = Some(SlotAction::Up(i));
                        }
                    });
                });
            });
        }
        match act {
            Some(SlotAction::Up(i)) => slot.devices.swap(i, i - 1),
            Some(SlotAction::Down(i)) => slot.devices.swap(i, i + 1),
            Some(SlotAction::Remove(i)) => {
                slot.devices.remove(i);
            }
            None => {}
        }

        ui.horizontal(|ui| {
            let placeholder = if slot.devices.is_empty() { "Choose a device…" } else { "Add a backup device…" };
            egui::ComboBox::from_id_salt("add")
                .selected_text(RichText::new(placeholder).color(p.muted))
                .width(280.0)
                .height(360.0)
                .show_ui(ui, |ui| {
                    for d in snap.devices.iter().filter(|d| d.flow == flow) {
                        if slot.devices.iter().any(|r| r.id == d.id) {
                            continue;
                        }
                        let text = if d.active() {
                            d.name.clone()
                        } else {
                            format!("{}  ({})", d.name, d.state.label().to_lowercase())
                        };
                        if ui.selectable_label(false, text).clicked() {
                            slot.devices.push(DeviceRef::of(d));
                        }
                    }
                });
            if slot.devices.len() > 1 {
                widgets::muted(ui, p, "The first connected device in the list is used.");
            }
        });
        if slot.devices.is_empty() {
            widgets::muted(ui, p, "Add at least one device. Add more as backups in case the first isn't connected.");
        }

        ui.horizontal(|ui| {
            let mut set_vol = slot.volume.is_some();
            if ui.checkbox(&mut set_vol, "Set volume").changed() {
                slot.volume = if set_vol { Some(0.5) } else { None };
            }
            if let Some(v) = slot.volume.as_mut() {
                let mut pct = (*v * 100.0).round();
                ui.spacing_mut().slider_width = 160.0;
                if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix("%")).changed() {
                    *v = pct / 100.0;
                }
            }
            ui.add_space(12.0);
            let mute_label = |m: Option<bool>| match m {
                None => "Mute: don't change",
                Some(true) => "Mute",
                Some(false) => "Unmute",
            };
            egui::ComboBox::from_id_salt("mute").selected_text(mute_label(slot.mute)).width(150.0).show_ui(ui, |ui| {
                for m in [None, Some(true), Some(false)] {
                    ui.selectable_value(&mut slot.mute, m, mute_label(m));
                }
            });
        });
    });
}
