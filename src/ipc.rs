//! The window runs in a child process (`--ui-host`) that exits after it has been hidden
//! for a while. Graphics drivers keep their memory (80 MB or more on NVIDIA) for the life
//! of a process once a window has used them, so this is the only way to give it back
//! while the app sits in the tray.
//!
//! The tray process sends snapshots and window requests to the child's stdin as JSON
//! lines; the child sends commands back on its stdout.

use crate::audio::{Flow, Role};
use crate::config::Config;
use crate::link::{UiCmd, UiLink};
use crate::service::{Cmd, Service, Shared, Snapshot, Source};
use crate::shell::{ShellCmd, ShellLink};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

#[derive(Serialize, Deserialize)]
pub enum ToUi {
    Snapshot { snap: Box<Snapshot>, hotkey_errors: Vec<String> },
    Ui(UiCmd),
}

#[derive(Serialize, Deserialize)]
pub enum FromUi {
    Apply(String),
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
    TestFeedback,
    TestDevice(String),
    SuspendHotkeys(bool),
    /// The window process is exiting; these requests arrived too late and need a new one.
    Closed(Vec<UiCmd>),
}

fn write_line<W: Write, T: Serialize>(w: &mut W, msg: &T) -> std::io::Result<()> {
    let mut s = serde_json::to_string(msg).map_err(std::io::Error::other)?;
    s.push('\n');
    w.write_all(s.as_bytes())?;
    w.flush()
}

// ---------------------------------------------------------------------------------------
// Tray side

enum Out {
    SnapshotChanged,
    Ui(UiCmd),
}

struct Live {
    child: Child,
    tx: Sender<Out>,
}

/// Starts the window process on demand and relays to it.
pub struct UiHost {
    svc: Service,
    shell: ShellLink,
    link: Arc<UiLink>,
    live: Arc<Mutex<Option<Live>>>,
}

impl UiHost {
    pub fn new(svc: Service, shell: ShellLink, link: Arc<UiLink>) -> Self {
        let live: Arc<Mutex<Option<Live>>> = Arc::default();
        {
            let live = live.clone();
            svc.shared.on_change(move || {
                if let Some(l) = live.lock().unwrap().as_ref() {
                    let _ = l.tx.send(Out::SnapshotChanged);
                }
            });
        }
        UiHost { svc, shell, link, live }
    }

    pub fn send(&self, cmd: UiCmd) {
        // The tray click gave this process the right to activate windows; pass it on.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
            );
        }
        let mut live = self.live.lock().unwrap();
        if let Some(l) = live.as_mut()
            && l.child.try_wait().ok().flatten().is_some()
        {
            *live = None;
        }
        if live.is_none() {
            match self.spawn() {
                Ok(l) => *live = Some(l),
                Err(e) => {
                    log::error!("could not start the window process: {e}");
                    return;
                }
            }
        }
        if let Some(l) = live.as_ref() {
            let _ = l.tx.send(Out::Ui(cmd));
        }
    }

    pub fn quit(&self) {
        if let Some(mut l) = self.live.lock().unwrap().take() {
            let _ = l.tx.send(Out::Ui(UiCmd::Quit));
            for _ in 0..20 {
                if l.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = l.child.kill();
        }
    }

    fn spawn(&self) -> std::io::Result<Live> {
        let started = std::time::Instant::now();
        let exe = std::env::current_exe()?;
        let mut child = Command::new(exe)
            .arg("--ui-host")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = channel();
        let _ = tx.send(Out::SnapshotChanged);
        {
            let shared = self.svc.shared.clone();
            std::thread::Builder::new().name("ui-writer".into()).spawn(move || writer(stdin, rx, shared))?;
        }
        {
            let (svc, shell, link, live) = (self.svc.clone(), self.shell.clone(), self.link.clone(), self.live.clone());
            let pid = child.id();
            std::thread::Builder::new()
                .name("ui-reader".into())
                .spawn(move || reader(BufReader::new(stdout), svc, shell, link, live, pid))?;
        }
        log::info!("window process {} started in {:.0} ms", child.id(), started.elapsed().as_secs_f64() * 1000.0);
        Ok(Live { child, tx })
    }
}

fn writer(mut stdin: ChildStdin, rx: Receiver<Out>, shared: Arc<Shared>) {
    let mut sent_rev = None;
    while let Ok(first) = rx.recv() {
        // Coalesce bursts (e.g. a volume slider being dragged) into one snapshot.
        let mut msgs = vec![first];
        msgs.extend(rx.try_iter());
        let mut snapshot_due = false;
        for m in msgs {
            let res = match m {
                Out::SnapshotChanged => {
                    snapshot_due = true;
                    Ok(())
                }
                Out::Ui(cmd) => {
                    let mut r = Ok(());
                    if std::mem::take(&mut snapshot_due) {
                        r = send_snapshot(&mut stdin, &shared, &mut sent_rev);
                    }
                    r.and_then(|_| write_line(&mut stdin, &ToUi::Ui(cmd)))
                }
            };
            if res.is_err() {
                return;
            }
        }
        if snapshot_due && send_snapshot(&mut stdin, &shared, &mut sent_rev).is_err() {
            return;
        }
    }
}

fn send_snapshot(stdin: &mut ChildStdin, shared: &Shared, sent_rev: &mut Option<(u64, usize)>) -> std::io::Result<()> {
    let snap = shared.snapshot();
    let errors = shared.hotkey_errors.lock().unwrap().clone();
    let key = (snap.rev, errors.len());
    if *sent_rev == Some(key) {
        return Ok(());
    }
    *sent_rev = Some(key);
    write_line(stdin, &ToUi::Snapshot { snap: Box::new((*snap).clone()), hotkey_errors: errors })
}

fn reader(
    stdout: BufReader<std::process::ChildStdout>,
    svc: Service,
    shell: ShellLink,
    link: Arc<UiLink>,
    live: Arc<Mutex<Option<Live>>>,
    pid: u32,
) {
    let mut leftover = Vec::new();
    for line in stdout.lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<FromUi>(&line) else {
            log::warn!("bad message from window process");
            continue;
        };
        match msg {
            FromUi::Apply(id) => svc.send(Cmd::Apply(id, Source::User)),
            FromUi::Cycle(d) => svc.send(Cmd::Cycle(d)),
            FromUi::SetDefault { id, flow, role } => svc.send(Cmd::SetDefault { id, flow, role }),
            FromUi::SetVolume { id, volume } => svc.send(Cmd::SetVolume { id, volume }),
            FromUi::SetMute { id, mute } => svc.send(Cmd::SetMute { id, mute }),
            FromUi::SetConfig(c) => svc.send(Cmd::SetConfig(c)),
            FromUi::TestFeedback => svc.send(Cmd::TestFeedback),
            FromUi::TestDevice(id) => svc.send(Cmd::TestDevice(id)),
            FromUi::SuspendHotkeys(s) => shell.send(ShellCmd::SuspendHotkeys(s)),
            FromUi::Closed(pending) => {
                leftover = pending;
                break;
            }
        }
    }
    // The window process has gone: forget it (unless a newer one replaced it), make sure
    // hotkeys aren't left suspended, and re-send anything it didn't get to.
    {
        let mut l = live.lock().unwrap();
        if l.as_ref().is_some_and(|l| l.child.id() == pid)
            && let Some(mut old) = l.take()
        {
            let _ = old.child.wait();
        }
    }
    shell.send(ShellCmd::SuspendHotkeys(false));
    log::info!("window process {pid} ended");
    for cmd in leftover {
        link.send(cmd);
    }
}

// ---------------------------------------------------------------------------------------
// Window process side

/// A `Service` whose commands go to the tray process and whose snapshots come from it.
pub fn remote_service(link: Arc<UiLink>) -> (Service, ShellLink, Sender<FromUi>) {
    let shared = Arc::new(Shared::default());
    let (out_tx, out_rx) = channel::<FromUi>();
    std::thread::Builder::new()
        .name("to-tray".into())
        .spawn(move || {
            let mut stdout = std::io::stdout().lock();
            for msg in out_rx {
                if write_line(&mut stdout, &msg).is_err() {
                    std::process::exit(0);
                }
            }
        })
        .expect("spawn writer");

    let (cmd_tx, cmd_rx) = channel::<Cmd>();
    {
        let out = out_tx.clone();
        std::thread::Builder::new()
            .name("cmd-forward".into())
            .spawn(move || {
                for cmd in cmd_rx {
                    let msg = match cmd {
                        Cmd::Apply(id, _) => FromUi::Apply(id),
                        Cmd::Cycle(d) => FromUi::Cycle(d),
                        Cmd::SetDefault { id, flow, role } => FromUi::SetDefault { id, flow, role },
                        Cmd::SetVolume { id, volume } => FromUi::SetVolume { id, volume },
                        Cmd::SetMute { id, mute } => FromUi::SetMute { id, mute },
                        Cmd::SetConfig(c) => FromUi::SetConfig(c),
                        Cmd::TestFeedback => FromUi::TestFeedback,
                        Cmd::TestDevice(id) => FromUi::TestDevice(id),
                        _ => continue,
                    };
                    let _ = out.send(msg);
                }
            })
            .expect("spawn forwarder");
    }

    {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("from-tray".into())
            .spawn(move || {
                for line in std::io::stdin().lock().lines() {
                    let Ok(line) = line else { break };
                    match serde_json::from_str::<ToUi>(&line) {
                        Ok(ToUi::Snapshot { snap, hotkey_errors }) => {
                            *shared.hotkey_errors.lock().unwrap() = hotkey_errors;
                            shared.publish(*snap);
                        }
                        Ok(ToUi::Ui(cmd)) => link.send(cmd),
                        Err(e) => log::warn!("bad message from tray process: {e}"),
                    }
                }
                // The tray process is gone, so this window has no reason to stay.
                std::process::exit(0);
            })
            .expect("spawn reader");
    }

    let shell = {
        let out = out_tx.clone();
        ShellLink::new(move |c| match c {
            ShellCmd::SuspendHotkeys(s) => {
                let _ = out.send(FromUi::SuspendHotkeys(s));
            }
        })
    };
    (Service::remote(cmd_tx, shared), shell, out_tx)
}
