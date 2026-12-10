//! Hotkeys are stored as text such as "Ctrl+Alt+1" and converted to `global_hotkey`
//! hotkeys for registration, or from egui key presses when recording.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};

macro_rules! keys {
    ($( $name:literal => $code:ident, $egui:ident; )*) => {
        const KEYS: &[(&str, Code, egui::Key)] = &[ $( ($name, Code::$code, egui::Key::$egui), )* ];
    };
}

keys! {
    "A" => KeyA, A; "B" => KeyB, B; "C" => KeyC, C; "D" => KeyD, D; "E" => KeyE, E; "F" => KeyF, F;
    "G" => KeyG, G; "H" => KeyH, H; "I" => KeyI, I; "J" => KeyJ, J; "K" => KeyK, K; "L" => KeyL, L;
    "M" => KeyM, M; "N" => KeyN, N; "O" => KeyO, O; "P" => KeyP, P; "Q" => KeyQ, Q; "R" => KeyR, R;
    "S" => KeyS, S; "T" => KeyT, T; "U" => KeyU, U; "V" => KeyV, V; "W" => KeyW, W; "X" => KeyX, X;
    "Y" => KeyY, Y; "Z" => KeyZ, Z;
    "0" => Digit0, Num0; "1" => Digit1, Num1; "2" => Digit2, Num2; "3" => Digit3, Num3; "4" => Digit4, Num4;
    "5" => Digit5, Num5; "6" => Digit6, Num6; "7" => Digit7, Num7; "8" => Digit8, Num8; "9" => Digit9, Num9;
    "F1" => F1, F1; "F2" => F2, F2; "F3" => F3, F3; "F4" => F4, F4; "F5" => F5, F5; "F6" => F6, F6;
    "F7" => F7, F7; "F8" => F8, F8; "F9" => F9, F9; "F10" => F10, F10; "F11" => F11, F11; "F12" => F12, F12;
    "F13" => F13, F13; "F14" => F14, F14; "F15" => F15, F15; "F16" => F16, F16; "F17" => F17, F17;
    "F18" => F18, F18; "F19" => F19, F19; "F20" => F20, F20; "F21" => F21, F21; "F22" => F22, F22;
    "F23" => F23, F23; "F24" => F24, F24;
    "Space" => Space, Space; "Up" => ArrowUp, ArrowUp; "Down" => ArrowDown, ArrowDown;
    "Left" => ArrowLeft, ArrowLeft; "Right" => ArrowRight, ArrowRight; "Home" => Home, Home; "End" => End, End;
    "PageUp" => PageUp, PageUp; "PageDown" => PageDown, PageDown; "Insert" => Insert, Insert;
    "Delete" => Delete, Delete; "-" => Minus, Minus; "=" => Equal, Equals; "," => Comma, Comma;
    "." => Period, Period; "/" => Slash, Slash; ";" => Semicolon, Semicolon; "'" => Quote, Quote;
    "\\" => Backslash, Backslash; "`" => Backquote, Backtick; "[" => BracketLeft, OpenBracket;
    "]" => BracketRight, CloseBracket;
}

/// Parses "Ctrl+Alt+Shift+Win+Key". Returns None for an unknown key.
pub fn parse(text: &str) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    let mut code = None;
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    // A trailing "+" means the key itself is "+"; not supported, but "=" is.
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "win" | "super" | "meta" => mods |= Modifiers::META,
            "" => return None,
            _ => code = Some(KEYS.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(part))?.1),
        }
    }
    Some(HotKey::new(if mods.is_empty() { None } else { Some(mods) }, code?))
}

/// Text for a key press while recording, or None if the key can't be a hotkey.
/// Plain letters and digits need a modifier so normal typing isn't captured.
pub fn from_egui(mods: egui::Modifiers, key: egui::Key) -> Option<String> {
    let name = KEYS.iter().find(|(_, _, k)| *k == key)?.0;
    let has_mod = mods.ctrl || mods.alt || mods.shift;
    let is_function = name.starts_with('F') && name.len() > 1;
    if !has_mod && !is_function {
        return None;
    }
    let mut s = String::new();
    if mods.ctrl {
        s.push_str("Ctrl+");
    }
    if mods.alt {
        s.push_str("Alt+");
    }
    if mods.shift {
        s.push_str("Shift+");
    }
    s.push_str(name);
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        let hk = parse("Ctrl+Alt+1").unwrap();
        assert_eq!(hk, HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Digit1));
        assert_eq!(parse("ctrl+shift+f5").unwrap(), HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::F5));
        assert!(parse("Ctrl+Nope").is_none());
        assert!(parse("Ctrl+").is_none());
        let m = egui::Modifiers { ctrl: true, alt: true, ..Default::default() };
        assert_eq!(from_egui(m, egui::Key::Num0).as_deref(), Some("Ctrl+Alt+0"));
        assert_eq!(from_egui(egui::Modifiers::NONE, egui::Key::A), None);
        assert_eq!(from_egui(egui::Modifiers::NONE, egui::Key::F9).as_deref(), Some("F9"));
    }
}
