#![windows_subsystem = "windows"]
//! Greg Audio Configurator: switch Windows' default audio devices with presets, from the
//! tray, with hotkeys, or automatically when devices are plugged in.

mod art;
mod audio;
mod config;
mod engine;
mod hotkey;
mod ipc;
mod link;
mod logger;
mod platform;
mod service;
mod shell;
mod ui;

use link::{UiCmd, UiLink};
use service::{Cmd, Service};
use std::sync::Arc;
use std::time::Instant;

const HELP: &str = "Greg Audio Configurator

Usage: GregAudioConfigurator.exe [options]

  --minimized         Start in the tray without opening the window
  --apply <name>      Apply the preset with this name
  --next, --prev      Apply the next or previous preset
  --show [page]       Open the window, optionally on a page:
                      presets, devices, rules or settings
  --flyout            Open the quick switcher
  --quit              Quit the running app
  --list              Print audio devices and their ids, then exit
  --test-sound <id>   Play the chime on one output device (ids from --list)
  --help              Show this help

When the app is already running, these are passed to it.";

#[derive(Default)]
struct Args {
    minimized: bool,
    apply: Option<String>,
    next: bool,
    prev: bool,
    show: bool,
    page: Option<String>,
    flyout: bool,
    quit: bool,
    list: bool,
    test_sound: Option<String>,
    help: bool,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1).collect::<Vec<_>>().into_iter();
    while let Some(arg) = it.next() {
        match arg.to_ascii_lowercase().as_str() {
            "--minimized" | "/minimized" => a.minimized = true,
            "--apply" => a.apply = it.next(),
            "--next" => a.next = true,
            "--prev" | "--previous" => a.prev = true,
            "--show" => {
                a.show = true;
                let mut peek = it.clone();
                if let Some(p) = peek.next().filter(|p| !p.starts_with('-')) {
                    a.page = Some(p);
                    it = peek;
                }
            }
            "--flyout" => a.flyout = true,
            "--quit" => a.quit = true,
            "--list" => a.list = true,
            "--test-sound" => a.test_sound = it.next(),
            "--help" | "-h" | "/?" => a.help = true,
            _ => {}
        }
    }
    a
}

/// The command a second launch forwards to the running instance.
fn forward_message(a: &Args) -> String {
    if a.quit {
        "quit".into()
    } else if let Some(name) = &a.apply {
        format!("apply:{name}")
    } else if a.next {
        "next".into()
    } else if a.prev {
        "prev".into()
    } else if a.flyout {
        "flyout".into()
    } else if let Some(p) = &a.page {
        format!("show:{p}")
    } else {
        "show".into()
    }
}

fn list_devices() {
    platform::attach_console();
    let _com = audio::com::ComGuard::mta();
    let w = match audio::wasapi::Wasapi::new() {
        Ok(w) => w,
        Err(e) => {
            println!("Core Audio unavailable: {e}");
            return;
        }
    };
    let t = Instant::now();
    let devices = w.list();
    let defaults = w.defaults();
    println!("\n{} devices ({:.1} ms)\n", devices.len(), t.elapsed().as_secs_f64() * 1000.0);
    for d in devices {
        let mut tags = Vec::new();
        if defaults.get(d.flow, audio::Role::Default) == Some(d.id.as_str()) {
            tags.push("default");
        }
        if defaults.get(d.flow, audio::Role::Communications) == Some(d.id.as_str()) {
            tags.push("comms");
        }
        println!("{:<6} {:<13} {}  {}", format!("{:?}", d.flow), d.state.label(), d.name, tags.join(", "));
        println!("       {}", d.id);
    }
}

fn main() {
    let started = Instant::now();
    let args = parse_args();
    if args.help {
        platform::attach_console();
        println!("\n{HELP}");
        return;
    }
    if args.list {
        list_devices();
        return;
    }
    if let Some(id) = &args.test_sound {
        platform::attach_console();
        let t = Instant::now();
        match platform::sound::play_on(id) {
            Ok(()) => println!("\nPlayed the chime on {id} ({:.0} ms)", t.elapsed().as_secs_f64() * 1000.0),
            Err(e) => println!("\nCould not play on {id}: {e}"),
        }
        return;
    }
    if std::env::args().any(|a| a == "--ui-host") {
        run_window_process();
        return;
    }

    let Some(_instance) = platform::instance::acquire() else {
        if !platform::instance::send(&forward_message(&args)) {
            platform::warning_box("Greg Audio Configurator is already running but isn't responding.");
        }
        return;
    };
    if args.quit {
        return; // nothing running to quit
    }

    let dir = config::config_dir();
    logger::init(&dir, "");
    log::info!("starting {} from {:?}", env!("CARGO_PKG_VERSION"), std::env::current_exe().ok());
    // No message box on a crash: Windows restarts the app (see keepalive), and a box
    // would hold the dead process open until someone clicked it.
    std::panic::set_hook(Box::new(|info| {
        log::error!("crash: {info}");
        log::logger().flush();
    }));
    platform::keepalive::register_restart();

    let loaded = config::load();
    if let Some(w) = &loaded.warning {
        log::warn!("{w}");
    }
    // Refresh the Run entry (the exe may have moved), or add it on first run.
    platform::autostart::set(loaded.config.settings.autostart);

    let icon_path = dir.join("icon.png");
    if !icon_path.exists() {
        let _ = std::fs::write(&icon_path, art::encode_png(128, 128, &art::render_icon(128, None)));
    }
    platform::toast::register(&icon_path);

    let (svc, service_thread) = Service::spawn(loaded);
    let link = Arc::new(UiLink::default());
    let shell = shell::spawn(svc.clone(), link.clone());
    log::info!("tray up in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
    platform::keepalive::pin_tray_icon_soon();

    {
        let (svc, link) = (svc.clone(), link.clone());
        platform::instance::serve(move |msg| {
            let msg = msg.trim();
            log::info!("command from another launch: {msg}");
            if let Some(name) = msg.strip_prefix("apply:") {
                svc.send(Cmd::ApplyByName(name.to_string()));
            } else if msg == "next" {
                svc.send(Cmd::Cycle(1));
            } else if msg == "prev" {
                svc.send(Cmd::Cycle(-1));
            } else if msg == "quit" {
                link.send(UiCmd::Quit);
            } else if msg == "flyout" {
                link.send(UiCmd::ShowFlyout(None));
            } else if let Some(page) = msg.strip_prefix("show:") {
                link.send(UiCmd::ShowPage(page.to_string()));
            } else {
                link.send(UiCmd::ShowFull);
            }
        });
    }

    if let Some(name) = &args.apply {
        svc.send(Cmd::ApplyByName(name.clone()));
    }
    if args.flyout {
        link.send(UiCmd::ShowFlyout(None));
    } else if let Some(p) = &args.page {
        link.send(UiCmd::ShowPage(p.clone()));
    } else if !args.minimized || args.show {
        link.send(UiCmd::ShowFull);
    }

    // The tray process dispatches window requests to a window process started on demand.
    let host = ipc::UiHost::new(svc.clone(), shell.link(), link.clone());
    loop {
        link.wait();
        if link.quitting() {
            break;
        }
        for cmd in link.take() {
            host.send(cmd);
        }
    }

    log::info!("quitting");
    host.quit();
    svc.send(Cmd::Shutdown);
    shell.quit();
    let _ = service_thread.join();
    log::logger().flush();
}

/// `--ui-host`: the window, started by the tray process and talking to it over stdin and
/// stdout. Exits once the window has been hidden for a while, or when the tray quits.
fn run_window_process() {
    let started = Instant::now();
    logger::init(&config::config_dir(), "[window] ");
    std::panic::set_hook(Box::new(|info| {
        log::error!("crash: {info}");
        log::logger().flush();
    }));
    let link = Arc::new(UiLink::default());
    let (svc, shell, out) = ipc::remote_service(link.clone());
    let ui_link = link.clone();
    let result = eframe::run_native(
        "Greg Audio Configurator",
        native_options(),
        Box::new(move |cc| {
            log::info!("window ready {:.0} ms after process start", started.elapsed().as_secs_f64() * 1000.0);
            Ok(Box::new(ui::App::new(cc, svc, ui_link, shell)))
        }),
    );
    if let Err(e) = result {
        log::error!("window failed: {e}");
    }
    let leftover: Vec<UiCmd> = link.take().into_iter().filter(|c| !matches!(c, UiCmd::Quit)).collect();
    let _ = out.send(ipc::FromUi::Closed(leftover));
    // Give the writer thread a moment to deliver the last message.
    std::thread::sleep(std::time::Duration::from_millis(50));
    log::logger().flush();
}
fn native_options() -> eframe::NativeOptions {
    let rgba = art::render_icon(64, None);
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Greg Audio Configurator")
            .with_app_id("GregAudioConfigurator")
            .with_decorations(false)
            .with_resizable(true)
            .with_visible(false)
            .with_position([-32000.0, -32000.0])
            .with_inner_size([980.0, 700.0])
            .with_min_inner_size([340.0, 300.0])
            .with_icon(egui::IconData { rgba, width: 64, height: 64 }),
        renderer: eframe::Renderer::Glow,
        run_and_return: true,
        centered: false,
        persist_window: false,
        ..Default::default()
    }
}
