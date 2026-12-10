//! Small Windows helpers: registry, shell, dialogs, message boxes, console.

pub mod autostart;
pub mod instance;
pub mod keepalive;
pub mod shortcut;
pub mod sound;
pub mod toast;
pub mod window;

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Registry::{
    HKEY, KEY_READ, REG_BINARY, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegCloseKey, RegDeleteKeyValueW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONWARNING, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

pub use crate::audio::wasapi::wide;

pub mod reg {
    use super::*;

    pub fn set_string(root: HKEY, sub: &str, name: &str, value: &str) -> bool {
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let (sub, name) = (HSTRING::from(sub), HSTRING::from(name));
        unsafe {
            RegSetKeyValueW(root, &sub, &name, REG_SZ.0, Some(data.as_ptr() as *const _), (data.len() * 2) as u32)
                == ERROR_SUCCESS
        }
    }

    pub fn set_dword(root: HKEY, sub: &str, name: &str, value: u32) -> bool {
        let (sub, name) = (HSTRING::from(sub), HSTRING::from(name));
        let bytes = value.to_le_bytes();
        unsafe { RegSetKeyValueW(root, &sub, &name, REG_DWORD.0, Some(bytes.as_ptr() as *const _), 4) == ERROR_SUCCESS }
    }

    /// Names of the subkeys of a key.
    pub fn subkeys(root: HKEY, sub: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut key = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, &HSTRING::from(sub), None, KEY_READ, &mut key) != ERROR_SUCCESS {
                return out;
            }
            for i in 0.. {
                let mut buf = [0u16; 256];
                let mut len = buf.len() as u32;
                if RegEnumKeyExW(key, i, Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None)
                    != ERROR_SUCCESS
                {
                    break;
                }
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            let _ = RegCloseKey(key);
        }
        out
    }

    pub fn set_binary(root: HKEY, sub: &str, name: &str, value: &[u8]) -> bool {
        let (sub, name) = (HSTRING::from(sub), HSTRING::from(name));
        unsafe {
            RegSetKeyValueW(root, &sub, &name, REG_BINARY.0, Some(value.as_ptr() as *const _), value.len() as u32)
                == ERROR_SUCCESS
        }
    }

    fn get_raw(
        root: HKEY,
        sub: &str,
        name: &str,
        flags: windows::Win32::System::Registry::REG_ROUTINE_FLAGS,
    ) -> Option<Vec<u8>> {
        let (sub, name) = (HSTRING::from(sub), HSTRING::from(name));
        let mut size = 0u32;
        let mut ty = REG_VALUE_TYPE(0);
        unsafe {
            if RegGetValueW(root, &sub, &name, flags, Some(&mut ty), None, Some(&mut size)) != ERROR_SUCCESS {
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            if RegGetValueW(root, &sub, &name, flags, Some(&mut ty), Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
                != ERROR_SUCCESS
            {
                return None;
            }
            buf.truncate(size as usize);
            Some(buf)
        }
    }

    pub fn get_string(root: HKEY, sub: &str, name: &str) -> Option<String> {
        let raw = get_raw(root, sub, name, RRF_RT_REG_SZ)?;
        let units: Vec<u16> =
            raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0).collect();
        Some(String::from_utf16_lossy(&units))
    }

    pub fn get_dword(root: HKEY, sub: &str, name: &str) -> Option<u32> {
        let raw = get_raw(root, sub, name, RRF_RT_REG_DWORD)?;
        Some(u32::from_le_bytes(raw.get(..4)?.try_into().ok()?))
    }

    pub fn get_binary(root: HKEY, sub: &str, name: &str) -> Option<Vec<u8>> {
        get_raw(root, sub, name, RRF_RT_REG_BINARY)
    }

    pub fn delete_value(root: HKEY, sub: &str, name: &str) {
        let (sub, name) = (HSTRING::from(sub), HSTRING::from(name));
        unsafe {
            let _ = RegDeleteKeyValueW(root, &sub, &name);
        }
    }
}

/// Opens a file, folder or URL with its default handler.
pub fn open(target: &str) {
    let t = HSTRING::from(target);
    unsafe {
        ShellExecuteW(None, w!("open"), &t, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

pub fn error_box(text: &str) {
    let t = HSTRING::from(text);
    unsafe {
        MessageBoxW(None, &t, w!("Greg Audio Configurator"), MB_OK | MB_ICONERROR);
    }
}

pub fn warning_box(text: &str) {
    let t = HSTRING::from(text);
    unsafe {
        MessageBoxW(None, &t, w!("Greg Audio Configurator"), MB_OK | MB_ICONWARNING);
    }
}

/// Lets `println!` reach the terminal the app was started from (for --list and --help).
pub fn attach_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn file_dialog(owner: Option<HWND>, save: bool, default_name: &str) -> Option<std::path::PathBuf> {
    let filter: Vec<u16> = "JSON files (*.json)\0*.json\0All files\0*.*\0\0".encode_utf16().collect();
    let mut buf = [0u16; 1024];
    for (i, u) in default_name.encode_utf16().take(1000).enumerate() {
        buf[i] = u;
    }
    let ext = wide("json");
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: PCWSTR(ext.as_ptr()),
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let ok = unsafe { if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) } };
    if !ok.as_bool() {
        return None;
    }
    let len = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]).into())
}

pub fn save_dialog(owner: Option<HWND>, default_name: &str) -> Option<std::path::PathBuf> {
    file_dialog(owner, true, default_name)
}

pub fn open_dialog(owner: Option<HWND>) -> Option<std::path::PathBuf> {
    file_dialog(owner, false, "")
}

/// The Windows accent colour as RGB, if set.
pub fn accent_color() -> Option<[u8; 3]> {
    let v = reg::get_dword(
        windows::Win32::System::Registry::HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\DWM",
        "AccentColor",
    )?;
    Some([(v & 0xff) as u8, ((v >> 8) & 0xff) as u8, ((v >> 16) & 0xff) as u8])
}
