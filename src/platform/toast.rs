//! Windows toast notifications for an unpackaged, portable exe. Windows needs an
//! AppUserModelID registered under HKCU to show toasts with our name and icon.

use super::reg;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::HSTRING;

pub const AUMID: &str = "GregSotolov.GregAudioConfigurator";

/// Registers the app id with a display name and icon, and adopts it for this process.
pub fn register(icon_png: &std::path::Path) {
    let key = format!(r"Software\Classes\AppUserModelId\{AUMID}");
    reg::set_string(HKEY_CURRENT_USER, &key, "DisplayName", "Greg Audio Configurator");
    reg::set_string(HKEY_CURRENT_USER, &key, "IconUri", &icon_png.display().to_string());
    reg::set_string(HKEY_CURRENT_USER, &key, "IconBackgroundColor", "FF2F6FDF");
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID));
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Shows a silent toast. A shared tag means a new one replaces the previous one.
/// Call from a thread with COM (or WinRT) initialized.
pub fn show(title: &str, lines: &[String]) -> windows::core::Result<()> {
    let body: String = lines.iter().take(2).map(|l| format!("<text>{}</text>", esc(l))).collect();
    let xml = format!(
        r#"<toast duration="short"><visual><binding template="ToastGeneric"><text>{}</text>{body}</binding></visual><audio silent="true"/></toast>"#,
        esc(title)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    toast.SetTag(&HSTRING::from("switch"))?;
    toast.SetGroup(&HSTRING::from("presets"))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)
}
