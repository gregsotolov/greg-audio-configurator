//! Plays the confirmation chime on the current default output.

use std::sync::OnceLock;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

static CHIME: OnceLock<Vec<u8>> = OnceLock::new();

pub fn play_chime() {
    let wav = CHIME.get_or_init(crate::art::chime_wav);
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}
