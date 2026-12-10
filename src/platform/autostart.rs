//! Start with Windows through the per-user Run key.

use super::reg;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "GregAudioConfigurator";

fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" --minimized", exe.display()))
}

/// Registers or removes the Run entry. Enabling also clears a "disabled" flag set from
/// Task Manager's Startup apps page, and refreshes the path in case the exe moved.
pub fn set(enabled: bool) {
    if enabled {
        if let Some(cmd) = command() {
            if reg::get_string(HKEY_CURRENT_USER, RUN, NAME).as_deref() != Some(cmd.as_str()) {
                reg::set_string(HKEY_CURRENT_USER, RUN, NAME, &cmd);
            }
            if disabled_in_task_manager() {
                let mut v = vec![0u8; 12];
                v[0] = 2;
                reg::set_binary(HKEY_CURRENT_USER, APPROVED, NAME, &v);
            }
        }
    } else {
        reg::delete_value(HKEY_CURRENT_USER, RUN, NAME);
    }
}

/// Task Manager stores an odd first byte when the user disabled the entry there.
pub fn disabled_in_task_manager() -> bool {
    reg::get_binary(HKEY_CURRENT_USER, APPROVED, NAME).is_some_and(|v| v.first().is_some_and(|b| b & 1 == 1))
}
