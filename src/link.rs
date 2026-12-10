//! Requests from other threads (tray, hotkeys, second launch) to the UI.
//!
//! The window only exists while it is needed: the main thread waits here until something
//! asks for it, then runs the window until it has been hidden for a while. This keeps the
//! graphics driver (around 100 MB on some GPUs) out of memory while the app sits in the tray.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

/// Tray icon rectangle in physical pixels: x, y, width, height.
pub type Anchor = (i32, i32, i32, i32);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum UiCmd {
    ToggleFlyout(Option<Anchor>),
    ShowFlyout(Option<Anchor>),
    ShowFull,
    /// Open the full window on a page: presets, devices, rules or settings.
    ShowPage(String),
    Quit,
}

#[derive(Default)]
pub struct UiLink {
    ctx: Mutex<Option<egui::Context>>,
    queue: Mutex<Vec<UiCmd>>,
    wake: Condvar,
    quit: AtomicBool,
}

impl UiLink {
    pub fn set_ctx(&self, ctx: Option<egui::Context>) {
        *self.ctx.lock().unwrap() = ctx;
    }

    pub fn send(&self, cmd: UiCmd) {
        if matches!(cmd, UiCmd::Quit) {
            self.quit.store(true, Ordering::SeqCst);
        }
        self.queue.lock().unwrap().push(cmd);
        self.wake.notify_all();
        self.repaint();
    }

    pub fn repaint(&self) {
        if let Some(ctx) = self.ctx.lock().unwrap().as_ref() {
            ctx.request_repaint();
        }
    }

    pub fn take(&self) -> Vec<UiCmd> {
        std::mem::take(&mut *self.queue.lock().unwrap())
    }

    /// Blocks until a request arrives (without removing it).
    pub fn wait(&self) {
        let mut q = self.queue.lock().unwrap();
        while q.is_empty() {
            q = self.wake.wait(q).unwrap();
        }
    }

    pub fn quitting(&self) -> bool {
        self.quit.load(Ordering::SeqCst)
    }
}
