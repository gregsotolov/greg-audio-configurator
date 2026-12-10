//! Direct Win32 control of the app window: placement above the tray, taskbar button,
//! rounded corners, and showing or hiding it without waiting for a repaint.

use crate::config::WinRect;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromRect,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindowVisible, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// The window handle as a plain integer so it can be shared between threads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hwnd(pub isize);

impl Hwnd {
    pub fn get(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

pub struct WorkArea {
    pub monitor: RECT,
    pub work: RECT,
    pub scale: f32,
}

fn monitor_info(m: HMONITOR) -> Option<WorkArea> {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if !GetMonitorInfoW(m, &mut mi).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Some(WorkArea { monitor: mi.rcMonitor, work: mi.rcWork, scale: dx as f32 / 96.0 })
    }
}

pub fn area_at(x: i32, y: i32) -> Option<WorkArea> {
    monitor_info(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

pub fn primary_area() -> Option<WorkArea> {
    monitor_info(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) })
}

/// Where the flyout goes: against the taskbar, next to the tray icon, like Windows' own
/// flyouts. `anchor` is the tray icon rectangle in physical pixels (x, y, w, h).
pub fn flyout_rect(anchor: Option<(i32, i32, i32, i32)>, w_logical: f32, h_logical: f32) -> WinRect {
    let area = match anchor {
        Some((x, y, w, h)) => area_at(x + w / 2, y + h / 2),
        None => primary_area(),
    };
    let Some(a) = area else {
        return WinRect { x: 100, y: 100, w: w_logical as i32, h: h_logical as i32 };
    };
    let (w, h) = ((w_logical * a.scale).round() as i32, (h_logical * a.scale).round() as i32);
    let m = (12.0 * a.scale) as i32;
    let (wk, mon) = (a.work, a.monitor);
    let cx = anchor.map(|(x, _, w, _)| x + w / 2).unwrap_or(wk.right);
    let cy = anchor.map(|(_, y, _, h)| y + h / 2).unwrap_or(wk.bottom);
    let clamp_x = |x: i32| x.clamp(wk.left + m, (wk.right - w - m).max(wk.left + m));
    let clamp_y = |y: i32| y.clamp(wk.top + m, (wk.bottom - h - m).max(wk.top + m));
    let (x, y) = if wk.top > mon.top {
        (clamp_x(cx - w / 2), wk.top + m) // taskbar at the top
    } else if wk.left > mon.left {
        (wk.left + m, clamp_y(cy - h / 2)) // taskbar on the left
    } else if wk.right < mon.right {
        (wk.right - w - m, clamp_y(cy - h / 2)) // taskbar on the right
    } else {
        (clamp_x(cx - w / 2), wk.bottom - h - m) // taskbar at the bottom (or hidden)
    };
    WinRect { x, y, w, h }
}

/// Where the full window goes: its saved place if still on a monitor, else centred.
pub fn full_rect(saved: Option<WinRect>, w_logical: f32, h_logical: f32) -> WinRect {
    if let Some(r) = saved {
        let rc = RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
        if !unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONULL) }.is_invalid() && r.w > 200 && r.h > 200 {
            return r;
        }
    }
    let Some(a) = primary_area() else {
        return WinRect { x: 100, y: 100, w: w_logical as i32, h: h_logical as i32 };
    };
    let wk = a.work;
    let w = ((w_logical * a.scale) as i32).min(wk.right - wk.left);
    let h = ((h_logical * a.scale) as i32).min(wk.bottom - wk.top);
    WinRect { x: wk.left + (wk.right - wk.left - w) / 2, y: wk.top + (wk.bottom - wk.top - h) / 2, w, h }
}

/// Shows the window at `r`. A tool window has no taskbar button (used for the flyout).
pub fn show(hwnd: Hwnd, r: WinRect, topmost: bool, tool: bool) {
    let h = hwnd.get();
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let new_ex = if tool {
            (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize)
        } else {
            (ex | WS_EX_APPWINDOW.0 as isize) & !(WS_EX_TOOLWINDOW.0 as isize)
        };
        if new_ex != ex {
            let was_visible = IsWindowVisible(h).as_bool();
            if was_visible {
                let _ = ShowWindow(h, SW_HIDE);
            }
            SetWindowLongPtrW(h, GWL_EXSTYLE, new_ex);
        }
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(h, Some(after), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_FRAMECHANGED);
        let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
    }
    bring_to_front(hwnd);
}

/// SetForegroundWindow, with the usual fallback of briefly sharing input state with the
/// current foreground window when Windows refuses (e.g. when started from a shortcut
/// while another app has focus).
pub fn bring_to_front(hwnd: Hwnd) {
    let h = hwnd.get();
    unsafe {
        if SetForegroundWindow(h).as_bool() && GetForegroundWindow() == h {
            return;
        }
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        if fg_thread != 0 && fg_thread != me {
            let _ = AttachThreadInput(me, fg_thread, true);
            let _ = BringWindowToTop(h);
            let _ = SetForegroundWindow(h);
            let _ = AttachThreadInput(me, fg_thread, false);
        }
    }
}

pub fn hide(hwnd: Hwnd) {
    unsafe {
        let _ = ShowWindow(hwnd.get(), SW_HIDE);
    }
}

pub fn visible(hwnd: Hwnd) -> bool {
    unsafe { IsWindowVisible(hwnd.get()).as_bool() }
}

pub fn rect(hwnd: Hwnd) -> Option<WinRect> {
    let mut rc = RECT::default();
    unsafe { GetWindowRect(hwnd.get(), &mut rc).ok()? };
    Some(WinRect { x: rc.left, y: rc.top, w: rc.right - rc.left, h: rc.bottom - rc.top })
}

/// Windows 11 rounded corners and the system border colour.
pub fn style(hwnd: Hwnd) {
    let h = hwnd.get();
    unsafe {
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
        let color = COLORREF(0xFFFF_FFFF); // DWMWA_COLOR_DEFAULT
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_BORDER_COLOR,
            &color as *const _ as *const _,
            std::mem::size_of::<COLORREF>() as u32,
        );
    }
}

/// Before the first frame: no taskbar button and off-screen, so starting minimized to
/// the tray doesn't flash a window (eframe shows the window after its first frame).
pub fn prepare_hidden(hwnd: Hwnd) {
    let h = hwnd.get();
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize));
        let _ = SetWindowPos(h, None, -32000, -32000, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER);
    }
}

pub fn is_foreground(hwnd: Hwnd) -> bool {
    unsafe { GetForegroundWindow() == hwnd.get() }
}

/// Changes the height, keeping the edge nearest the taskbar where it is.
pub fn set_height(hwnd: Hwnd, h: i32, keep_bottom: bool) {
    if let Some(r) = rect(hwnd) {
        let y = if keep_bottom { r.y + r.h - h } else { r.y };
        unsafe {
            let _ = SetWindowPos(hwnd.get(), None, r.x, y, r.w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }
}
