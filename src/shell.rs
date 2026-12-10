//! The shell thread: tray icon, tray menu and global hotkeys, on their own Win32 message
//! loop so they respond even while the window is hidden.

use crate::config::{Config, LeftClick};
use crate::link::{Anchor, UiCmd, UiLink};
use crate::service::{Cmd, Service, Snapshot, Source};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_APP, WM_QUIT,
};

const WM_WAKE: u32 = WM_APP + 1;

pub enum ShellCmd {
    /// Unregister hotkeys while one is being recorded in the UI.
    SuspendHotkeys(bool),
}

/// Lets the UI send commands to the shell thread (directly, or from the window process).
#[derive(Clone)]
pub struct ShellLink(Arc<dyn Fn(ShellCmd) + Send + Sync>);

impl ShellLink {
    pub fn new(f: impl Fn(ShellCmd) + Send + Sync + 'static) -> Self {
        ShellLink(Arc::new(f))
    }

    pub fn send(&self, cmd: ShellCmd) {
        (self.0)(cmd)
    }
}

pub struct ShellHandle {
    tid: u32,
    tx: Sender<ShellCmd>,
    join: std::thread::JoinHandle<()>,
}

impl ShellHandle {
    pub fn link(&self) -> ShellLink {
        let (tid, tx) = (self.tid, Mutex::new(self.tx.clone()));
        ShellLink::new(move |cmd| {
            let _ = tx.lock().unwrap().send(cmd);
            wake(tid);
        })
    }

    /// Removes the tray icon and ends the thread.
    pub fn quit(self) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        let _ = self.join.join();
    }
}

fn wake(tid: u32) {
    unsafe {
        let _ = PostThreadMessageW(tid, WM_WAKE, WPARAM(0), LPARAM(0));
    }
}

pub fn spawn(svc: Service, link: Arc<UiLink>) -> ShellHandle {
    let (tx, rx) = channel();
    let (tid_tx, tid_rx) = channel();
    let join = std::thread::Builder::new()
        .name("shell".into())
        .spawn(move || run(svc, link, rx, tid_tx))
        .expect("spawn shell thread");
    let tid = tid_rx.recv().unwrap_or(0);
    ShellHandle { tid, tx, join }
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Apply(String),
    Cycle(i32),
}

struct Shell {
    svc: Service,
    link: Arc<UiLink>,
    tray: TrayIcon,
    hotkeys: GlobalHotKeyManager,
    registered: Vec<(HotKey, String)>,
    actions: HashMap<u32, Action>,
    suspended: bool,
    icons: HashMap<Option<[u8; 3]>, Icon>,
    seen_rev: u64,
    seen_config_rev: Option<u64>,
    menu_key: String,
    tooltip: String,
    icon_key: Option<Option<[u8; 3]>>,
    suppress_next_up: bool,
}

fn make_icon(badge: Option<[u8; 3]>) -> Icon {
    // 32 px covers 100-200% scaling; Windows scales it for the tray.
    let size = 32;
    Icon::from_rgba(crate::art::render_icon(size, badge), size, size).expect("icon")
}

fn run(svc: Service, link: Arc<UiLink>, rx: Receiver<ShellCmd>, tid_tx: Sender<u32>) {
    let tid = unsafe { GetCurrentThreadId() };
    let tray = match TrayIconBuilder::new()
        .with_id("main")
        .with_icon(make_icon(None))
        .with_tooltip("Greg Audio Configurator")
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(true)
        .build()
    {
        Ok(t) => t,
        Err(e) => {
            log::error!("tray icon failed: {e}");
            let _ = tid_tx.send(tid);
            return;
        }
    };
    let hotkeys = GlobalHotKeyManager::new().expect("hotkey manager");
    let mut sh = Shell {
        svc: svc.clone(),
        link,
        tray,
        hotkeys,
        registered: Vec::new(),
        actions: HashMap::new(),
        suspended: false,
        icons: HashMap::new(),
        seen_rev: 0,
        seen_config_rev: None,
        menu_key: String::new(),
        tooltip: String::new(),
        icon_key: None,
        suppress_next_up: false,
    };
    svc.shared.on_change(move || wake(tid));
    sh.sync(&svc.snapshot());
    let _ = tid_tx.send(tid);
    log::info!("tray ready");

    let mut msg = MSG::default();
    loop {
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                ShellCmd::SuspendHotkeys(s) => {
                    sh.suspended = s;
                    sh.register_hotkeys(&sh.svc.snapshot().config.clone(), true);
                }
            }
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            sh.on_tray(ev);
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            sh.on_menu(&ev.id.0);
        }
        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state == HotKeyState::Pressed
                && let Some(a) = sh.actions.get(&ev.id).cloned()
            {
                match a {
                    Action::Apply(id) => sh.svc.send(Cmd::Apply(id, Source::User)),
                    Action::Cycle(d) => sh.svc.send(Cmd::Cycle(d)),
                }
            }
        }
        let snap = sh.svc.snapshot();
        if snap.rev != sh.seen_rev {
            sh.sync(&snap);
        }
    }
    let _ = sh.hotkeys.unregister_all(&sh.registered.iter().map(|(h, _)| *h).collect::<Vec<_>>());
    log::info!("tray removed");
}

fn anchor(rect: &tray_icon::Rect) -> Anchor {
    (rect.position.x as i32, rect.position.y as i32, rect.size.width as i32, rect.size.height as i32)
}

impl Shell {
    fn on_tray(&mut self, ev: TrayIconEvent) {
        match ev {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } => {
                if std::mem::take(&mut self.suppress_next_up) {
                    return;
                }
                if self.svc.snapshot().config.settings.left_click == LeftClick::Menu {
                    self.tray.show_menu();
                } else {
                    self.link.send(UiCmd::ToggleFlyout(Some(anchor(&rect))));
                }
            }
            TrayIconEvent::Click { button: MouseButton::Middle, button_state: MouseButtonState::Up, .. } => {
                self.svc.send(Cmd::Cycle(1));
            }
            TrayIconEvent::DoubleClick { button: MouseButton::Left, rect, .. } => {
                self.suppress_next_up = true;
                self.svc.send(Cmd::Cycle(1));
                if self.svc.snapshot().config.settings.left_click == LeftClick::Flyout {
                    self.link.send(UiCmd::ShowFlyout(Some(anchor(&rect))));
                }
            }
            _ => {}
        }
    }

    fn on_menu(&mut self, id: &str) {
        match id {
            "open" => self.link.send(UiCmd::ShowFull),
            "next" => self.svc.send(Cmd::Cycle(1)),
            "quit" => self.link.send(UiCmd::Quit),
            "autostart" => {
                let mut cfg = (*self.svc.snapshot().config).clone();
                cfg.settings.autostart = !cfg.settings.autostart;
                self.svc.send(Cmd::SetConfig(Box::new(cfg)));
            }
            _ => {
                if let Some(pid) = id.strip_prefix("p:") {
                    self.svc.send(Cmd::Apply(pid.to_string(), Source::User));
                }
            }
        }
    }

    fn sync(&mut self, snap: &Snapshot) {
        self.seen_rev = snap.rev;
        let active = snap.active_preset();

        let badge = active.map(|p| p.rgb());
        if self.icon_key != Some(badge) {
            let icon = self.icons.entry(badge).or_insert_with(|| make_icon(badge)).clone();
            let _ = self.tray.set_icon(Some(icon));
            self.icon_key = Some(badge);
        }

        let tip = format!(
            "Greg Audio Configurator\n{}",
            active.map(|p| p.name.clone()).unwrap_or_else(|| "Custom setup".into())
        );
        if tip != self.tooltip {
            let _ = self.tray.set_tooltip(Some(tip.chars().take(120).collect::<String>()));
            self.tooltip = tip;
        }

        let cfg = &snap.config;
        let key = format!(
            "{:?}|{}|{}",
            snap.active,
            cfg.settings.autostart,
            cfg.presets.iter().map(|p| format!("{}={}", p.id, p.name)).collect::<Vec<_>>().join(";")
        );
        if key != self.menu_key {
            self.tray.set_menu(Some(Box::new(build_menu(snap))));
            self.menu_key = key;
        }

        if self.seen_config_rev != Some(snap.config_rev) {
            self.seen_config_rev = Some(snap.config_rev);
            self.register_hotkeys(cfg, false);
        }
    }

    fn register_hotkeys(&mut self, cfg: &Config, force: bool) {
        let mut wanted: Vec<(String, String, Action)> = Vec::new();
        if !self.suspended {
            for p in &cfg.presets {
                if let Some(h) = &p.hotkey {
                    wanted.push((h.clone(), p.name.clone(), Action::Apply(p.id.clone())));
                }
            }
            if let Some(h) = &cfg.settings.next_hotkey {
                wanted.push((h.clone(), "Next preset".into(), Action::Cycle(1)));
            }
            if let Some(h) = &cfg.settings.prev_hotkey {
                wanted.push((h.clone(), "Previous preset".into(), Action::Cycle(-1)));
            }
        }
        let same = !force
            && wanted.len() == self.registered.len()
            && wanted.iter().zip(&self.registered).all(|(w, r)| w.0 == r.1);
        if same && self.actions.len() == wanted.len() {
            // Same hotkeys; only the targets may have changed.
            self.actions = self.registered.iter().zip(&wanted).map(|((hk, _), w)| (hk.id(), w.2.clone())).collect();
            return;
        }
        let old: Vec<HotKey> = self.registered.iter().map(|(h, _)| *h).collect();
        let _ = self.hotkeys.unregister_all(&old);
        self.registered.clear();
        self.actions.clear();
        let mut errors = Vec::new();
        for (text, owner, action) in wanted {
            let Some(hk) = crate::hotkey::parse(&text) else {
                errors.push(format!("{text} ({owner}) isn't a valid hotkey."));
                continue;
            };
            if self.actions.contains_key(&hk.id()) {
                errors.push(format!("{text} is assigned twice; {owner} doesn't get it."));
                continue;
            }
            match self.hotkeys.register(hk) {
                Ok(()) => {
                    self.registered.push((hk, text));
                    self.actions.insert(hk.id(), action);
                }
                Err(_) => errors.push(format!("{text} ({owner}) is already used by another app.")),
            }
        }
        if !self.suspended {
            for e in &errors {
                log::warn!("{e}");
            }
            *self.svc.shared.hotkey_errors.lock().unwrap() = errors;
            self.link.repaint();
        }
    }
}

fn build_menu(snap: &Snapshot) -> Menu {
    let menu = Menu::new();
    let cfg = &snap.config;
    for p in &cfg.presets {
        let label = match &p.hotkey {
            Some(h) => format!("{}\t{}", p.name, h),
            None => p.name.clone(),
        };
        let checked = snap.active.as_deref() == Some(p.id.as_str());
        let _ = menu.append(&CheckMenuItem::with_id(format!("p:{}", p.id), label, true, checked, None));
    }
    if cfg.presets.is_empty() {
        let _ = menu.append(&MenuItem::with_id("none", "No presets yet", false, None));
    }
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("next", "Next preset", cfg.presets.len() > 1, None));
    let _ = menu.append(&MenuItem::with_id("open", "Open Greg Audio Configurator", true, None));
    let _ = menu.append(&CheckMenuItem::with_id("autostart", "Start with Windows", true, cfg.settings.autostart, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("quit", "Quit", true, None));
    menu
}
