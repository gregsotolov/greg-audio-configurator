//! Plays the confirmation chime, on the default output or on one chosen device.

use crate::audio::com::ComGuard;
use crate::audio::wasapi::wide;
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, PlaySoundW, SND_ASYNC, SND_MEMORY,
    SND_NODEFAULT, WAVE_FORMAT_PCM, WAVEFORMATEX,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::PCWSTR;

const WAV_HEADER: usize = 44;
const RATE: u32 = 44_100;

static CHIME: OnceLock<Vec<u8>> = OnceLock::new();

fn chime() -> &'static [u8] {
    CHIME.get_or_init(crate::art::chime_wav)
}

/// Plays the chime on the default output (used after a preset is applied).
pub fn play_chime() {
    let wav = chime();
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// Plays the chime on one output device, whether or not it is the default.
/// Returns at once; playback runs on its own thread.
pub fn play_chime_on(device_id: &str) {
    let id = device_id.to_string();
    let _ = std::thread::Builder::new().name("test-sound".into()).spawn(move || {
        if let Err(e) = play_on(&id) {
            log::warn!("test sound failed: {e}");
        }
    });
}

/// Plays the chime on one device and waits until it has finished.
pub fn play_on(id: &str) -> windows::core::Result<()> {
    let _com = ComGuard::mta();
    let pcm = &chime()[WAV_HEADER..];
    let frames = (pcm.len() / 2) as u32;
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let w = wide(id);
        let device = enumerator.GetDevice(PCWSTR(w.as_ptr()))?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        // 16-bit mono at 44.1 kHz; Windows converts it to the device's own format.
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let one_second = 10_000_000i64;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            one_second,
            0,
            &format,
            None,
        )?;
        let capacity = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        let n = frames.min(capacity);
        let buf = render.GetBuffer(n)?;
        std::ptr::copy_nonoverlapping(pcm.as_ptr(), buf, (n * 2) as usize);
        render.ReleaseBuffer(n, 0)?;
        client.Start()?;
        // Wait for the buffer to drain, then stop.
        let deadline = std::time::Instant::now() + Duration::from_millis(n as u64 * 1000 / RATE as u64 + 500);
        while std::time::Instant::now() < deadline && client.GetCurrentPadding().unwrap_or(0) > 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
        client.Stop()?;
    }
    Ok(())
}
