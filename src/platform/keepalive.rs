//! Keeping the app around: Windows restarts it after a crash, and its tray icon is shown
//! on the taskbar instead of being tucked into the overflow menu.

use super::reg;
use windows::Win32::System::Recovery::{RESTART_NO_PATCH, RESTART_NO_REBOOT, RegisterApplicationRestart};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::core::w;

/// Asks Windows Error Reporting to restart the tray app (minimized) if it crashes or
/// hangs. Windows only does this once the process has run for 60 seconds.
pub fn register_restart() {
    unsafe {
        if let Err(e) = RegisterApplicationRestart(w!("--minimized"), RESTART_NO_PATCH | RESTART_NO_REBOOT) {
            log::warn!("could not register for restart after a crash: {e}");
        }
    }
}

const ICONS: &str = r"Control Panel\NotifyIconSettings";

/// Windows 11 hides new tray icons in the overflow (^) menu. Explorer records each icon
/// under NotifyIconSettings; marking ours promoted shows it on the taskbar. This is done
/// only once (while the value is unset), so hiding it again in Settings sticks.
/// Returns true if our entry was found.
pub fn pin_tray_icon() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = exe.to_string_lossy().to_lowercase();
    let mut found = false;
    for key in reg::subkeys(HKEY_CURRENT_USER, ICONS) {
        let sub = format!(r"{ICONS}\{key}");
        let Some(path) = reg::get_string(HKEY_CURRENT_USER, &sub, "ExecutablePath") else { continue };
        if expand_known_folder(&path).to_lowercase() != exe {
            continue;
        }
        found = true;
        if reg::get_dword(HKEY_CURRENT_USER, &sub, "IsPromoted").is_none() {
            reg::set_dword(HKEY_CURRENT_USER, &sub, "IsPromoted", 1);
            log::info!("tray icon pinned to the taskbar");
        }
    }
    found
}

/// Explorer writes some paths with a known-folder GUID prefix, e.g. "{GUID}\app.exe".
fn expand_known_folder(path: &str) -> String {
    let Some(rest) = path.strip_prefix('{') else { return path.to_string() };
    let Some((guid, tail)) = rest.split_once('}') else { return path.to_string() };
    let Ok(id) = windows::core::GUID::try_from(guid) else { return path.to_string() };
    unsafe {
        match windows::Win32::UI::Shell::SHGetKnownFolderPath(&id, windows::Win32::UI::Shell::KF_FLAG_DEFAULT, None) {
            Ok(p) => {
                let base = p.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
                format!("{base}{tail}")
            }
            Err(_) => path.to_string(),
        }
    }
}

/// Tries to pin the tray icon for a short while after startup, since Explorer creates
/// its entry a moment after the icon first appears.
pub fn pin_tray_icon_soon() {
    let _ = std::thread::Builder::new().name("tray-pin".into()).spawn(|| {
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if pin_tray_icon() {
                return;
            }
        }
    });
}
