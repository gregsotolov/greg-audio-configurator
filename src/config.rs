//! Presets, rules and settings, stored as JSON with safe saves and a backup.

use crate::audio::{Defaults, Device, Flow};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const CONFIG_VERSION: u32 = 1;
pub const APP_DIR: &str = "GregAudioConfigurator";

pub const PALETTE: [&str; 8] = ["#1f9d6b", "#2f6fdf", "#f08a24", "#e0533d", "#8a5cd6", "#0e9aa7", "#d6457a", "#6b7280"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub presets: Vec<Preset>,
    pub rules: Vec<Rule>,
    pub settings: Settings,
    /// Fields written by newer versions are kept on save.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CONFIG_VERSION,
            presets: Vec::new(),
            rules: Vec::new(),
            settings: Settings::default(),
            extra: Map::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub color: String,
    pub hotkey: Option<String>,
    pub in_cycle: bool,
    pub output: Slot,
    pub input: Slot,
    pub comm_output: Slot,
    pub comm_input: Slot,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Preset {
    fn default() -> Self {
        Preset {
            id: new_id("p"),
            name: "New preset".into(),
            color: PALETTE[0].into(),
            hotkey: None,
            in_cycle: true,
            output: Slot::default(),
            input: Slot::default(),
            comm_output: Slot::same_as_default(),
            comm_input: Slot::same_as_default(),
            extra: Map::new(),
        }
    }
}

impl Preset {
    pub fn rgb(&self) -> [u8; 3] {
        parse_hex(&self.color).unwrap_or([0x6b, 0x72, 0x80])
    }

    pub fn slot(&self, kind: SlotKind) -> &Slot {
        match kind {
            SlotKind::Output => &self.output,
            SlotKind::Input => &self.input,
            SlotKind::CommOutput => &self.comm_output,
            SlotKind::CommInput => &self.comm_input,
        }
    }

    pub fn slot_mut(&mut self, kind: SlotKind) -> &mut Slot {
        match kind {
            SlotKind::Output => &mut self.output,
            SlotKind::Input => &mut self.input,
            SlotKind::CommOutput => &mut self.comm_output,
            SlotKind::CommInput => &mut self.comm_input,
        }
    }

    /// A preset that reproduces the current default devices and their volumes.
    pub fn capture(&mut self, devices: &[Device], defaults: &Defaults) {
        let find = |id: &Option<String>| id.as_ref().and_then(|id| devices.iter().find(|d| &d.id == id));
        let fill = |slot: &mut Slot, dev: Option<&Device>| {
            if let Some(d) = dev {
                slot.mode = SlotMode::Devices;
                slot.devices = vec![DeviceRef::of(d)];
                slot.volume = d.volume.map(|v| (v * 100.0).round() / 100.0);
                slot.mute = None;
            }
        };
        fill(&mut self.output, find(&defaults.output));
        fill(&mut self.input, find(&defaults.input));
        for (slot, comm, main) in [
            (&mut self.comm_output, &defaults.comm_output, &defaults.output),
            (&mut self.comm_input, &defaults.comm_input, &defaults.input),
        ] {
            if comm == main {
                *slot = Slot::same_as_default();
            } else {
                fill(slot, find(comm));
                slot.volume = None;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SlotKind {
    Output,
    Input,
    CommOutput,
    CommInput,
}

impl SlotKind {
    pub const ALL: [SlotKind; 4] = [SlotKind::Output, SlotKind::Input, SlotKind::CommOutput, SlotKind::CommInput];

    pub fn flow(self) -> Flow {
        match self {
            SlotKind::Output | SlotKind::CommOutput => Flow::Output,
            SlotKind::Input | SlotKind::CommInput => Flow::Input,
        }
    }

    pub fn is_comm(self) -> bool {
        matches!(self, SlotKind::CommOutput | SlotKind::CommInput)
    }

    pub fn main(self) -> SlotKind {
        match self {
            SlotKind::CommOutput => SlotKind::Output,
            SlotKind::CommInput => SlotKind::Input,
            k => k,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SlotKind::Output => "Output",
            SlotKind::Input => "Input",
            SlotKind::CommOutput => "Communications output",
            SlotKind::CommInput => "Communications input",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SlotMode {
    /// Leave this role as it is.
    #[default]
    Unchanged,
    /// Use the first connected device from the list.
    Devices,
    /// Communications slots only: follow the main device for this direction.
    SameAsDefault,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Slot {
    pub mode: SlotMode,
    pub devices: Vec<DeviceRef>,
    pub volume: Option<f32>,
    pub mute: Option<bool>,
}

impl Slot {
    pub fn same_as_default() -> Self {
        Slot { mode: SlotMode::SameAsDefault, ..Default::default() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct DeviceRef {
    pub id: String,
    pub name: String,
}

impl DeviceRef {
    pub fn of(d: &Device) -> Self {
        DeviceRef { id: d.id.clone(), name: d.name.clone() }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RuleEvent {
    #[default]
    Connected,
    Disconnected,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    pub enabled: bool,
    pub event: RuleEvent,
    pub device: DeviceRef,
    /// Preset id.
    pub preset: String,
}

impl Default for Rule {
    fn default() -> Self {
        Rule {
            id: new_id("r"),
            enabled: true,
            event: RuleEvent::Connected,
            device: DeviceRef::default(),
            preset: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LeftClick {
    #[default]
    Flyout,
    Menu,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub autostart: bool,
    /// Keep a Start menu shortcut so the app can be found by searching.
    pub start_menu: bool,
    pub toast: bool,
    pub sound_cue: bool,
    pub next_hotkey: Option<String>,
    pub prev_hotkey: Option<String>,
    pub left_click: LeftClick,
    /// Preset id applied when the app starts.
    pub startup_preset: Option<String>,
    pub show_inactive_devices: bool,
    /// Last size and position of the full window, in physical pixels.
    pub window: Option<WinRect>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            autostart: true,
            start_menu: true,
            toast: true,
            sound_cue: true,
            next_hotkey: Some("Ctrl+Alt+0".into()),
            prev_hotkey: Some("Ctrl+Alt+9".into()),
            left_click: LeftClick::Flyout,
            startup_preset: None,
            show_inactive_devices: false,
            window: None,
        }
    }
}

impl Config {
    pub fn preset(&self, id: &str) -> Option<&Preset> {
        self.presets.iter().find(|p| p.id == id)
    }

    pub fn preset_by_name(&self, name: &str) -> Option<&Preset> {
        let n = name.trim().to_lowercase();
        self.presets.iter().find(|p| p.name.trim().to_lowercase() == n)
    }

    /// The default hotkey for the n-th preset (Ctrl+Alt+1 to Ctrl+Alt+8), if still free.
    pub fn suggest_hotkey(&self, index: usize) -> Option<String> {
        if index >= 8 {
            return None;
        }
        let hk = format!("Ctrl+Alt+{}", index + 1);
        let taken = self.presets.iter().any(|p| p.hotkey.as_deref() == Some(&hk))
            || self.settings.next_hotkey.as_deref() == Some(&hk)
            || self.settings.prev_hotkey.as_deref() == Some(&hk);
        (!taken).then_some(hk)
    }

    pub fn next_color(&self) -> String {
        PALETTE
            .iter()
            .find(|c| !self.presets.iter().any(|p| p.color.eq_ignore_ascii_case(c)))
            .unwrap_or(&PALETTE[self.presets.len() % PALETTE.len()])
            .to_string()
    }
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn to_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn new_id(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mixed = nanos ^ COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    format!("{prefix}_{:08x}", (mixed ^ (mixed >> 32)) as u32)
}

// ---------------------------------------------------------------------------------------
// Storage

/// `config.json` next to the exe switches to fully portable mode.
pub fn config_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join("config.json").is_file()
    {
        return dir.to_path_buf();
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_DIR)
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub struct Loaded {
    pub config: Config,
    pub first_run: bool,
    pub warning: Option<String>,
}

pub fn load() -> Loaded {
    load_from(&config_path())
}

pub fn load_from(path: &Path) -> Loaded {
    let bak = path.with_extension("json.bak");
    match std::fs::read_to_string(path) {
        Err(_) if !path.exists() => Loaded { config: Config::default(), first_run: true, warning: None },
        Err(e) => Loaded {
            config: Config::default(),
            first_run: false,
            warning: Some(format!("Could not read {}: {e}", path.display())),
        },
        Ok(text) => match parse(&text) {
            Ok(config) => Loaded { config, first_run: false, warning: None },
            Err(e) => {
                let broken = path.with_extension("json.broken");
                let _ = std::fs::copy(path, &broken);
                match std::fs::read_to_string(&bak).ok().and_then(|t| parse(&t).ok()) {
                    Some(config) => Loaded {
                        config,
                        first_run: false,
                        warning: Some(format!(
                            "config.json was damaged ({e}). Restored the previous copy; the damaged file was kept as config.json.broken."
                        )),
                    },
                    None => Loaded {
                        config: Config::default(),
                        first_run: false,
                        warning: Some(format!(
                            "config.json was damaged ({e}) and no backup could be read. Started with empty settings; the damaged file was kept as config.json.broken."
                        )),
                    },
                }
            }
        },
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut cfg: Config = serde_json::from_str(text).map_err(|e| e.to_string())?;
    migrate(&mut cfg);
    Ok(cfg)
}

fn migrate(cfg: &mut Config) {
    // Version 1 is the first format. Future migrations go here, keyed on cfg.version.
    if cfg.version < CONFIG_VERSION {
        cfg.version = CONFIG_VERSION;
    }
}

pub fn save(cfg: &Config) -> Result<(), String> {
    save_to(cfg, &config_path())
}

/// Writes a temp file and swaps it in, keeping the previous file as `config.json.bak`.
pub fn save_to(cfg: &Config, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = std::fs::copy(path, path.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gac-test-{}-{}", name, new_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("config.json")
    }

    #[test]
    fn round_trip_keeps_unknown_fields() {
        let text = r##"{"version":1,"presets":[{"id":"p1","name":"Gaming","color":"#112233","app_routes":[1,2]}],"future":true}"##;
        let cfg = parse(text).unwrap();
        assert_eq!(cfg.presets[0].name, "Gaming");
        assert_eq!(cfg.presets[0].rgb(), [0x11, 0x22, 0x33]);
        let out = serde_json::to_string(&cfg).unwrap();
        assert!(out.contains("\"future\":true"));
        assert!(out.contains("\"app_routes\":[1,2]"));
        assert_eq!(parse(&out).unwrap(), cfg);
    }

    #[test]
    fn missing_file_is_first_run() {
        let p = temp_path("missing");
        let l = load_from(&p);
        assert!(l.first_run);
        assert!(l.warning.is_none());
    }

    #[test]
    fn save_and_load() {
        let p = temp_path("save");
        let mut cfg = Config::default();
        cfg.presets.push(Preset { name: "Music".into(), ..Default::default() });
        save_to(&cfg, &p).unwrap();
        cfg.presets[0].name = "Music 2".into();
        save_to(&cfg, &p).unwrap();
        let l = load_from(&p);
        assert_eq!(l.config, cfg);
        assert!(p.with_extension("json.bak").exists());
    }

    #[test]
    fn corrupted_file_falls_back_to_backup() {
        let p = temp_path("corrupt");
        let mut cfg = Config::default();
        cfg.presets.push(Preset { name: "Backup me".into(), ..Default::default() });
        save_to(&cfg, &p).unwrap();
        save_to(&cfg, &p).unwrap(); // creates the .bak
        std::fs::write(&p, "{ not json").unwrap();
        let l = load_from(&p);
        assert_eq!(l.config.presets[0].name, "Backup me");
        assert!(l.warning.is_some());
        assert!(p.with_extension("json.broken").exists());
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex("#1f9d6b"), Some([0x1f, 0x9d, 0x6b]));
        assert_eq!(to_hex([1, 2, 255]), "#0102ff");
        assert_eq!(parse_hex("nope"), None);
    }
}
