//! Start menu shortcut, so the app shows up when you search for it. The shortcut carries
//! the app's AppUserModelID, which also ties its notifications to the Start menu entry.

use super::toast::AUMID;
use std::path::PathBuf;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink};
use windows::core::{HSTRING, Interface};

pub const NAME: &str = "Greg Audio Configurator.lnk";

pub fn path() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        Some(PathBuf::from(s?).join(NAME))
    }
}

/// The exe an existing shortcut points to.
fn current_target(link: &IShellLinkW, file: &std::path::Path) -> Option<String> {
    unsafe {
        let pf: IPersistFile = link.cast().ok()?;
        pf.Load(&HSTRING::from(file.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

/// Creates or refreshes the shortcut (when the exe has moved), or removes it.
/// Call on a thread with COM initialized.
pub fn set(enabled: bool) {
    let Some(file) = path() else { return };
    if !enabled {
        if file.exists() {
            let _ = std::fs::remove_file(&file);
            log::info!("removed Start menu shortcut");
        }
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let result = (|| -> windows::core::Result<bool> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            if file.exists()
                && current_target(&link, &file).is_some_and(|t| t.eq_ignore_ascii_case(&exe.to_string_lossy()))
            {
                return Ok(false);
            }
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            if let Some(dir) = exe.parent() {
                link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
            link.SetDescription(&HSTRING::from("Switch audio devices with presets"))?;
            let store: IPropertyStore = link.cast()?;
            store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(AUMID))?;
            store.Commit()?;
            let pf: IPersistFile = link.cast()?;
            pf.Save(&HSTRING::from(file.as_os_str()), true)?;
            Ok(true)
        }
    })();
    match result {
        Ok(true) => log::info!("Start menu shortcut written: {}", file.display()),
        Ok(false) => {}
        Err(e) => log::warn!("could not write Start menu shortcut: {e}"),
    }
}
