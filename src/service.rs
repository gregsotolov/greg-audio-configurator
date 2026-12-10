//! The audio service thread: owns every COM object, the device snapshot and the config.
//! The UI, tray and hotkeys only send commands and read snapshots, so they never block.

use crate::audio::notify::{DeviceRegistration, Sink, VolumeRegistration};
use crate::audio::wasapi::Wasapi;
use crate::audio::{AudioBackend, AudioEvent, Defaults, Device, Flow, Role, com::ComGuard};
use crate::config::{self, Config, Preset};
use crate::engine::{self, ApplyReport, StateMap};
use crate::platform;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

const DEVICE_DEBOUNCE: Duration = Duration::from_millis(250);
const DEVICE_DEBOUNCE_MAX: Duration = Duration::from_millis(1000);
const SAVE_DELAY: Duration = Duration::from_millis(400);
const RULE_COOLDOWN: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    User,
    Startup,
    Rule(String),
}

pub enum Cmd {
    Apply(String, Source),
    ApplyByName(String),
    Cycle(i32),
    SetDefault {
        id: String,
        flow: Flow,
        role: Role,
    },
    SetVolume {
        id: String,
        volume: f32,
    },
    SetMute {
        id: String,
        mute: bool,
    },
    SetConfig(Box<Config>),
    Audio(AudioEvent),
    TestFeedback,
    /// Play the chime on one output device.
    TestDevice(String),
    Shutdown,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub devices: Vec<Device>,
    pub defaults: Defaults,
    pub active: Option<String>,
    pub last_report: Option<ApplyReport>,
    pub config: Arc<Config>,
    pub rev: u64,
    pub config_rev: u64,
    pub warning: Option<String>,
}

impl Snapshot {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn active_preset(&self) -> Option<&Preset> {
        self.active.as_deref().and_then(|id| self.config.preset(id))
    }

    pub fn default_device(&self, flow: Flow) -> Option<&Device> {
        self.defaults.get(flow, Role::Default).and_then(|id| self.device(id))
    }
}

type Listener = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Shared {
    snap: RwLock<Arc<Snapshot>>,
    listeners: Mutex<Vec<Listener>>,
    pub hotkey_errors: Mutex<Vec<String>>,
}

impl Shared {
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snap.read().unwrap().clone()
    }

    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.listeners.lock().unwrap().push(Box::new(f));
    }

    pub fn publish(&self, s: Snapshot) {
        *self.snap.write().unwrap() = Arc::new(s);
        self.notify();
    }

    pub fn notify(&self) {
        for l in self.listeners.lock().unwrap().iter() {
            l();
        }
    }
}

#[derive(Clone)]
pub struct Service {
    tx: Sender<Cmd>,
    pub shared: Arc<Shared>,
}

impl Service {
    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.shared.snapshot()
    }

    /// A service handle whose commands go elsewhere (the window process).
    pub fn remote(tx: Sender<Cmd>, shared: Arc<Shared>) -> Service {
        Service { tx, shared }
    }

    /// Starts the service and waits (up to 3 s) for the first device snapshot.
    pub fn spawn(loaded: config::Loaded) -> (Service, std::thread::JoinHandle<()>) {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared::default());
        let (ready_tx, ready_rx) = channel();
        let svc = Service { tx: tx.clone(), shared: shared.clone() };
        let join = std::thread::Builder::new()
            .name("audio-service".into())
            .spawn(move || run(rx, tx, shared, loaded, ready_tx))
            .expect("spawn audio service");
        let _ = ready_rx.recv_timeout(Duration::from_secs(3));
        (svc, join)
    }
}

enum Feedback {
    Applied { report: ApplyReport, toast: bool, sound: bool, note: Option<String> },
}

struct State {
    wasapi: Wasapi,
    shared: Arc<Shared>,
    sink: Sink,
    config: Arc<Config>,
    devices: Vec<Device>,
    defaults: Defaults,
    active: Option<String>,
    last_applied: Option<String>,
    last_report: Option<ApplyReport>,
    rev: u64,
    config_rev: u64,
    warning: Option<String>,
    volume_regs: HashMap<String, VolumeRegistration>,
    prev_states: StateMap,
    rule_fired: HashMap<String, Instant>,
    save_due: Option<Instant>,
    refresh_first: Option<Instant>,
    refresh_due: Option<Instant>,
    feedback: Sender<Feedback>,
}

fn run(rx: Receiver<Cmd>, tx: Sender<Cmd>, shared: Arc<Shared>, loaded: config::Loaded, ready: Sender<()>) {
    let _com = ComGuard::mta();
    let wasapi = match Wasapi::new() {
        Ok(w) => w,
        Err(e) => {
            log::error!("Core Audio unavailable: {e}");
            platform::error_box(&format!("Windows audio services could not be opened.\n\n{}", e.message()));
            std::process::exit(1);
        }
    };
    let sink: Sink = {
        let tx = Mutex::new(tx.clone());
        Arc::new(move |ev| {
            let _ = tx.lock().unwrap().send(Cmd::Audio(ev));
        })
    };
    let _device_reg = DeviceRegistration::register(wasapi.enumerator(), sink.clone())
        .map_err(|e| log::error!("device notifications unavailable: {e}"))
        .ok();

    let mut st = State {
        devices: wasapi.list(),
        defaults: wasapi.defaults(),
        wasapi,
        shared,
        sink,
        config: Arc::new(loaded.config),
        active: None,
        last_applied: None,
        last_report: None,
        rev: 0,
        config_rev: 0,
        warning: loaded.warning,
        volume_regs: HashMap::new(),
        prev_states: StateMap::new(),
        rule_fired: HashMap::new(),
        save_due: None,
        refresh_first: None,
        refresh_due: None,
        feedback: spawn_feedback(),
    };
    st.prev_states = engine::state_map(&st.devices);
    log::info!("{} audio endpoints found", st.devices.len());

    if loaded.first_run && st.config.presets.is_empty() {
        let mut cfg = (*st.config).clone();
        let mut p = Preset { name: "Current setup".into(), color: cfg.next_color(), ..Default::default() };
        p.capture(&st.devices, &st.defaults);
        p.hotkey = cfg.suggest_hotkey(0);
        cfg.presets.push(p);
        st.config = Arc::new(cfg);
        st.save_now();
    }

    st.sync_volume_watchers();
    st.recompute_active();
    st.publish();
    let _ = ready.send(());
    // Create or refresh the Start menu shortcut (the exe may have moved).
    platform::shortcut::set(st.config.settings.start_menu);

    if let Some(id) = st.config.settings.startup_preset.clone() {
        st.apply(&id, Source::Startup);
    }

    loop {
        let deadline = [st.save_due, st.refresh_due].into_iter().flatten().min();
        let msg = match deadline {
            Some(d) => rx.recv_timeout(d.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match msg {
            Ok(Cmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(cmd) => st.handle(cmd),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if st.refresh_due.is_some_and(|d| d <= now) {
            st.refresh();
        }
        if st.save_due.is_some_and(|d| d <= now) {
            st.save_now();
        }
    }
    if st.save_due.is_some() {
        st.save_now();
    }
    st.volume_regs.clear();
    log::info!("audio service stopped");
}

impl State {
    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Apply(id, source) => self.apply(&id, source),
            Cmd::ApplyByName(name) => match self.config.preset_by_name(&name).map(|p| p.id.clone()) {
                Some(id) => self.apply(&id, Source::User),
                None => log::warn!("no preset named {name:?}"),
            },
            Cmd::Cycle(dir) => {
                let current = self.active.clone().or_else(|| self.last_applied.clone());
                if let Some(id) = engine::cycle(&self.config, &self.devices, current.as_deref(), dir) {
                    self.apply(&id, Source::User);
                }
            }
            Cmd::SetDefault { id, flow, role } => {
                if let Err(e) = self.wasapi.set_default(&id, flow, role) {
                    log::warn!("{e}");
                }
                self.defaults = self.wasapi.defaults();
                self.recompute_active();
                self.publish();
            }
            Cmd::SetVolume { id, volume } => {
                if let Err(e) = self.wasapi.set_volume(&id, volume) {
                    log::warn!("set volume: {e}");
                }
                if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
                    d.volume = Some(volume);
                }
                self.publish();
            }
            Cmd::SetMute { id, mute } => {
                if let Err(e) = self.wasapi.set_mute(&id, mute) {
                    log::warn!("set mute: {e}");
                }
                if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
                    d.muted = Some(mute);
                }
                self.publish();
            }
            Cmd::SetConfig(cfg) => {
                if *cfg == *self.config {
                    return;
                }
                if cfg.settings.autostart != self.config.settings.autostart {
                    platform::autostart::set(cfg.settings.autostart);
                }
                if cfg.settings.start_menu != self.config.settings.start_menu {
                    platform::shortcut::set(cfg.settings.start_menu);
                }
                self.config = Arc::new(*cfg);
                self.config_rev += 1;
                self.save_due = Some(Instant::now() + SAVE_DELAY);
                self.recompute_active();
                self.publish();
            }
            Cmd::Audio(AudioEvent::Volume { id, volume, muted }) => {
                if let Some(d) = self.devices.iter_mut().find(|d| d.id == id)
                    && (d.volume != Some(volume) || d.muted != Some(muted))
                {
                    d.volume = Some(volume);
                    d.muted = Some(muted);
                    self.publish();
                }
            }
            Cmd::Audio(_) => {
                let now = Instant::now();
                let first = *self.refresh_first.get_or_insert(now);
                self.refresh_due = Some((now + DEVICE_DEBOUNCE).min(first + DEVICE_DEBOUNCE_MAX));
            }
            Cmd::TestFeedback => {
                let report = ApplyReport {
                    preset_name: "Test notification".into(),
                    output: self.wasapi_default_name(Flow::Output),
                    input: self.wasapi_default_name(Flow::Input),
                    ..Default::default()
                };
                let _ = self.feedback.send(Feedback::Applied {
                    report,
                    toast: self.config.settings.toast,
                    sound: self.config.settings.sound_cue,
                    note: None,
                });
            }
            Cmd::TestDevice(id) => platform::sound::play_chime_on(&id),
            Cmd::Shutdown => {}
        }
    }

    fn wasapi_default_name(&self, flow: Flow) -> Option<String> {
        let id = self.defaults.get(flow, Role::Default)?;
        self.devices.iter().find(|d| d.id == id).map(|d| d.name.clone())
    }

    fn apply(&mut self, id: &str, source: Source) {
        let Some(preset) = self.config.preset(id).cloned() else {
            log::warn!("preset {id} not found");
            return;
        };
        let report = engine::apply(&self.wasapi, &preset, &self.devices, &self.defaults);
        log::info!(
            "applied {:?} ({:?}) in {:.1} ms; fallbacks {:?}; missing {:?}; errors {:?}",
            preset.name,
            source,
            report.elapsed_ms,
            report.fallbacks,
            report.missing,
            report.errors
        );
        self.defaults = self.wasapi.defaults();
        self.last_applied = Some(preset.id.clone());
        self.last_report = Some(report.clone());
        self.recompute_active();
        self.publish();
        let s = &self.config.settings;
        let note = match &source {
            Source::Rule(n) => Some(n.clone()),
            _ => None,
        };
        let _ = self.feedback.send(Feedback::Applied {
            report,
            toast: s.toast,
            sound: s.sound_cue && source != Source::Startup,
            note,
        });
    }

    fn refresh(&mut self) {
        self.refresh_due = None;
        self.refresh_first = None;
        let devices = self.wasapi.list();
        let fired = engine::rule_to_fire(&self.config.rules, &self.prev_states, &devices).cloned();
        self.prev_states = engine::state_map(&devices);
        self.devices = devices;
        self.defaults = self.wasapi.defaults();
        self.sync_volume_watchers();
        self.recompute_active();
        self.publish();

        if let Some(rule) = fired {
            let recently = self.rule_fired.get(&rule.id).is_some_and(|t| t.elapsed() < RULE_COOLDOWN);
            if !recently {
                self.rule_fired.insert(rule.id.clone(), Instant::now());
                let what = match rule.event {
                    config::RuleEvent::Connected => "connected",
                    config::RuleEvent::Disconnected => "disconnected",
                };
                let note = format!("{} {what}", rule.device.name);
                log::info!("rule fired: {note}");
                self.apply(&rule.preset, Source::Rule(note));
            }
        }
    }

    /// Volume callbacks on every active endpoint, so sliders follow volume keys.
    fn sync_volume_watchers(&mut self) {
        let active: Vec<&Device> = self.devices.iter().filter(|d| d.active()).collect();
        self.volume_regs.retain(|id, _| active.iter().any(|d| &d.id == id));
        for d in active {
            if self.volume_regs.contains_key(&d.id) {
                continue;
            }
            if let Ok(ep) = self.wasapi.endpoint_volume(&d.id)
                && let Ok(reg) = VolumeRegistration::register(ep, &d.id, self.sink.clone())
            {
                self.volume_regs.insert(d.id.clone(), reg);
            }
        }
    }

    fn recompute_active(&mut self) {
        self.active = engine::active_preset(&self.config, &self.devices, &self.defaults, self.last_applied.as_deref());
    }

    fn publish(&mut self) {
        self.rev += 1;
        self.shared.publish(Snapshot {
            devices: self.devices.clone(),
            defaults: self.defaults.clone(),
            active: self.active.clone(),
            last_report: self.last_report.clone(),
            config: self.config.clone(),
            rev: self.rev,
            config_rev: self.config_rev,
            warning: self.warning.clone(),
        });
    }

    fn save_now(&mut self) {
        self.save_due = None;
        if let Err(e) = config::save(&self.config) {
            log::error!("could not save config: {e}");
            self.warning = Some(format!("Could not save settings: {e}"));
        }
    }
}

/// Toasts and the chime run on their own thread so rapid switching never waits on them.
fn spawn_feedback() -> Sender<Feedback> {
    let (tx, rx) = channel::<Feedback>();
    std::thread::Builder::new()
        .name("feedback".into())
        .spawn(move || {
            let _com = ComGuard::mta();
            while let Ok(Feedback::Applied { report, toast, sound, note }) = rx.recv() {
                if sound && report.errors.is_empty() {
                    // Give Windows a moment to route the default stream to the new device.
                    std::thread::sleep(Duration::from_millis(120));
                    platform::sound::play_chime();
                }
                if toast {
                    let (title, lines) = toast_text(&report, note.as_deref());
                    if let Err(e) = platform::toast::show(&title, &lines) {
                        log::warn!("toast failed: {e}");
                    }
                }
            }
        })
        .expect("spawn feedback thread");
    tx
}

pub fn toast_text(r: &ApplyReport, note: Option<&str>) -> (String, Vec<String>) {
    let mut lines = Vec::new();
    if let Some(n) = note {
        lines.push(format!("{n}, switched automatically"));
    }
    lines.extend(r.errors.iter().map(|e| format!("Couldn't finish: {e}")));
    lines.extend(r.fallbacks.iter().cloned());
    for k in &r.missing {
        lines.push(format!("No {} device connected", k.label().to_lowercase()));
    }
    let devices = match (&r.output, &r.input) {
        (Some(o), Some(i)) if !o.is_empty() && !i.is_empty() => Some(format!("{o}  ·  {i}")),
        (Some(o), _) if !o.is_empty() => Some(o.clone()),
        (_, Some(i)) if !i.is_empty() => Some(i.clone()),
        _ => None,
    };
    if let Some(d) = devices {
        lines.push(d);
    }
    (r.preset_name.clone(), lines)
}
