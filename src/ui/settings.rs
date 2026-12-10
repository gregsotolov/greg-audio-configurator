//! Settings page.

use super::theme::{Pal, icon};
use super::{App, HotkeyTarget, widgets};
use crate::config::{self, Config, LeftClick};
use crate::platform;
use crate::service::{Cmd, Snapshot};
use egui::{RichText, vec2};

pub const REPO_URL: &str = "https://github.com/gregsotolov/greg-audio-configurator";

impl App {
    pub(super) fn page_settings(&mut self, ui: &mut egui::Ui, _snap: &Snapshot, cfg: &mut Config, p: &Pal) {
        ui.heading("Settings");
        ui.add_space(4.0);

        widgets::card(ui, p, |ui| {
            widgets::section_title(ui, "General");
            ui.checkbox(&mut cfg.settings.autostart, "Start with Windows (in the tray, without opening a window)");
            ui.checkbox(&mut cfg.settings.start_menu, "Show in the Start menu, so you can search for it");
            if cfg.settings.autostart && platform::autostart::disabled_in_task_manager() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(icon::WARNING).color(p.danger));
                    ui.label("Turned off in Task Manager's Startup apps, so it won't start.");
                    if ui.button("Turn it back on").clicked() {
                        platform::autostart::set(true);
                    }
                });
            }
            ui.add_space(6.0);
            ui.label("Left-clicking the tray icon");
            ui.radio_value(&mut cfg.settings.left_click, LeftClick::Flyout, "Opens the quick switcher");
            ui.radio_value(&mut cfg.settings.left_click, LeftClick::Menu, "Opens the menu");
            widgets::muted(
                ui,
                p,
                "Middle-click the tray icon to move to the next preset. Double-click it to open this window.",
            );
        });
        ui.add_space(8.0);

        widgets::card(ui, p, |ui| {
            widgets::section_title(ui, "When a preset is applied");
            ui.checkbox(&mut cfg.settings.toast, "Show a notification");
            ui.checkbox(&mut cfg.settings.sound_cue, "Play a short chime on the new output");
            if ui.button("Try it").clicked() {
                self.svc.send(Cmd::TestFeedback);
            }
        });
        ui.add_space(8.0);

        widgets::card(ui, p, |ui| {
            widgets::section_title(ui, "Hotkeys");
            egui::Grid::new("hotkeys").num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
                ui.label("Next preset");
                let mut next = cfg.settings.next_hotkey.clone();
                self.hotkey_field(ui, p, HotkeyTarget::Next, &mut next);
                ui.end_row();
                ui.label("Previous preset");
                let mut prev = cfg.settings.prev_hotkey.clone();
                self.hotkey_field(ui, p, HotkeyTarget::Prev, &mut prev);
                ui.end_row();
                if next != cfg.settings.next_hotkey {
                    cfg.settings.next_hotkey = next;
                }
                if prev != cfg.settings.prev_hotkey {
                    cfg.settings.prev_hotkey = prev;
                }
            });
            widgets::muted(
                ui,
                p,
                "Each preset's own hotkey is set in its editor on the Presets page. Hotkeys work in every app, including games.",
            );
            let errors = self.svc.shared.hotkey_errors.lock().unwrap().clone();
            for e in errors {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(icon::WARNING).color(p.danger));
                    ui.label(RichText::new(e).color(p.danger));
                });
            }
        });
        ui.add_space(8.0);

        widgets::card(ui, p, |ui| {
            widgets::section_title(ui, "Your presets");
            let dir = config::config_dir();
            ui.label(RichText::new(dir.display().to_string()).monospace().color(p.muted));
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}  Open folder", icon::FOLDER)).clicked() {
                    platform::open(&dir.display().to_string());
                }
                if ui.button("Export presets…").clicked() {
                    self.export(cfg);
                }
                if ui.button("Import presets…").clicked() {
                    self.import(cfg);
                }
            });
            widgets::muted(ui, p, "To keep everything next to the exe instead, put a config.json beside it.");
        });
        ui.add_space(8.0);

        widgets::card(ui, p, |ui| {
            widgets::section_title(ui, "About");
            ui.label(format!("Greg Audio Configurator {}", env!("CARGO_PKG_VERSION")));
            widgets::muted(
                ui,
                p,
                "MIT License. Switches Windows' default devices with the same interface Windows' own Sound settings use.",
            );
            if ui.link(REPO_URL).clicked() {
                platform::open(REPO_URL);
            }
        });
    }

    fn export(&mut self, cfg: &Config) {
        let Some(path) = platform::save_dialog(Some(self.hwnd.get()), "greg-audio-presets.json") else { return };
        let mut out = cfg.clone();
        out.settings.window = None;
        match serde_json::to_string_pretty(&out)
            .map_err(|e| e.to_string())
            .and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string()))
        {
            Ok(()) => self.notify(format!("Exported {} presets", cfg.presets.len())),
            Err(e) => self.notify(format!("Export failed: {e}")),
        }
    }

    fn import(&mut self, cfg: &mut Config) {
        let Some(path) = platform::open_dialog(Some(self.hwnd.get())) else { return };
        let parsed = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| config::parse(&t));
        match parsed {
            Ok(other) => {
                let (np, nr) = (other.presets.len(), other.rules.len());
                for preset in other.presets {
                    match cfg.presets.iter_mut().find(|p| p.id == preset.id) {
                        Some(existing) => *existing = preset,
                        None => cfg.presets.push(preset),
                    }
                }
                for rule in other.rules {
                    match cfg.rules.iter_mut().find(|r| r.id == rule.id) {
                        Some(existing) => *existing = rule,
                        None => cfg.rules.push(rule),
                    }
                }
                self.notify(format!("Imported {np} presets and {nr} rules"));
            }
            Err(e) => self.notify(format!("Couldn't import that file: {e}")),
        }
    }
}
