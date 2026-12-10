//! Single instance: a named mutex, plus a named pipe so a second launch (or a shortcut
//! such as `--apply "Gaming"`) can pass its command to the running instance.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GENERIC_WRITE, GetLastError, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_MESSAGE, PIPE_WAIT, WaitNamedPipeW,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::{HSTRING, w};

pub struct InstanceGuard(HANDLE);

// The mutex handle is only closed on drop.
unsafe impl Send for InstanceGuard {}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Returns None when another instance is already running in this session.
pub fn acquire() -> Option<InstanceGuard> {
    unsafe {
        let h = CreateMutexW(None, true, w!("Local\\GregAudioConfigurator.Instance")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return None;
        }
        Some(InstanceGuard(h))
    }
}

fn pipe_name() -> HSTRING {
    let mut session = 0u32;
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut session);
    }
    HSTRING::from(format!(r"\\.\pipe\GregAudioConfigurator-{session}"))
}

/// Sends one command line to the running instance.
pub fn send(message: &str) -> bool {
    let name = pipe_name();
    unsafe {
        // Let the running instance bring its window to the front.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        for _ in 0..20 {
            match CreateFileW(
                &name,
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            ) {
                Ok(h) => {
                    let mut written = 0;
                    let ok = WriteFile(h, Some(message.as_bytes()), Some(&mut written), None).is_ok();
                    let _ = CloseHandle(h);
                    return ok;
                }
                Err(_) => {
                    let _ = WaitNamedPipeW(&name, 250);
                }
            }
        }
    }
    false
}

/// Serves commands from later launches on a background thread.
pub fn serve(handler: impl Fn(String) + Send + 'static) {
    std::thread::Builder::new()
        .name("instance-pipe".into())
        .spawn(move || {
            let name = pipe_name();
            loop {
                let pipe = unsafe {
                    CreateNamedPipeW(
                        &name,
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                        1,
                        0,
                        4096,
                        0,
                        None,
                    )
                };
                if pipe.is_invalid() {
                    log::error!("could not create instance pipe");
                    return;
                }
                unsafe {
                    let _ = ConnectNamedPipe(pipe, None);
                    let mut buf = [0u8; 4096];
                    let mut read = 0u32;
                    if ReadFile(pipe, Some(&mut buf), Some(&mut read), None).is_ok() {
                        handler(String::from_utf8_lossy(&buf[..read as usize]).into_owned());
                    }
                    let _ = DisconnectNamedPipe(pipe);
                    let _ = CloseHandle(pipe);
                }
            }
        })
        .ok();
}
