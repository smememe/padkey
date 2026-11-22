//! Key names stored in the config (`KeyboardEvent.code`, i.e. the physical key position) and
//! their macOS virtual key codes (`kVK_*` in Carbon's Events.h). Ported from the FM-1 runner.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Cmd,
}

impl Modifier {
    pub const ALL: [Modifier; 4] = [Modifier::Ctrl, Modifier::Alt, Modifier::Shift, Modifier::Cmd];

    /// macOS key code of the left-hand modifier key.
    pub fn mac_code(self) -> u16 {
        match self {
            Modifier::Ctrl => 0x3B,
            Modifier::Alt => 0x3A,
            Modifier::Shift => 0x38,
            Modifier::Cmd => 0x37,
        }
    }
}

const MAC_CODES: &[(&str, u16)] = &[
    // Letters
    ("KeyA", 0x00), ("KeyS", 0x01), ("KeyD", 0x02), ("KeyF", 0x03), ("KeyH", 0x04), ("KeyG", 0x05),
    ("KeyZ", 0x06), ("KeyX", 0x07), ("KeyC", 0x08), ("KeyV", 0x09), ("KeyB", 0x0B), ("KeyQ", 0x0C),
    ("KeyW", 0x0D), ("KeyE", 0x0E), ("KeyR", 0x0F), ("KeyY", 0x10), ("KeyT", 0x11), ("KeyO", 0x1F),
    ("KeyU", 0x20), ("KeyI", 0x22), ("KeyP", 0x23), ("KeyL", 0x25), ("KeyJ", 0x26), ("KeyK", 0x28),
    ("KeyN", 0x2D), ("KeyM", 0x2E),
    // Digits
    ("Digit1", 0x12), ("Digit2", 0x13), ("Digit3", 0x14), ("Digit4", 0x15), ("Digit6", 0x16),
    ("Digit5", 0x17), ("Digit9", 0x19), ("Digit7", 0x1A), ("Digit8", 0x1C), ("Digit0", 0x1D),
    // Function keys
    ("F1", 0x7A), ("F2", 0x78), ("F3", 0x63), ("F4", 0x76), ("F5", 0x60), ("F6", 0x61), ("F7", 0x62),
    ("F8", 0x64), ("F9", 0x65), ("F10", 0x6D), ("F11", 0x67), ("F12", 0x6F), ("F13", 0x69),
    ("F14", 0x6B), ("F15", 0x71), ("F16", 0x6A), ("F17", 0x40), ("F18", 0x4F), ("F19", 0x50),
    ("F20", 0x5A),
    // Navigation and editing
    ("Space", 0x31), ("Enter", 0x24), ("Tab", 0x30), ("Escape", 0x35), ("Backspace", 0x33),
    ("Delete", 0x75), ("ArrowLeft", 0x7B), ("ArrowRight", 0x7C), ("ArrowUp", 0x7E),
    ("ArrowDown", 0x7D), ("Home", 0x73), ("End", 0x77), ("PageUp", 0x74), ("PageDown", 0x79),
    // Symbols (US positions) and JIS keys
    ("Minus", 0x1B), ("Equal", 0x18), ("BracketLeft", 0x21), ("BracketRight", 0x1E),
    ("Backslash", 0x2A), ("Semicolon", 0x29), ("Quote", 0x27), ("Backquote", 0x32), ("Comma", 0x2B),
    ("Period", 0x2F), ("Slash", 0x2C), ("IntlYen", 0x5D), ("IntlRo", 0x5E), ("Lang1", 0x68),
    ("Lang2", 0x66),
    // Numeric keypad
    ("Numpad0", 0x52), ("Numpad1", 0x53), ("Numpad2", 0x54), ("Numpad3", 0x55), ("Numpad4", 0x56),
    ("Numpad5", 0x57), ("Numpad6", 0x58), ("Numpad7", 0x59), ("Numpad8", 0x5B), ("Numpad9", 0x5C),
    ("NumpadAdd", 0x45), ("NumpadSubtract", 0x4E), ("NumpadMultiply", 0x43),
    ("NumpadDivide", 0x4B), ("NumpadDecimal", 0x41), ("NumpadEnter", 0x4C), ("NumpadEqual", 0x51),
    // Modifiers on their own (for bindings that hold a modifier)
    ("ShiftLeft", 0x38), ("ControlLeft", 0x3B), ("AltLeft", 0x3A), ("MetaLeft", 0x37),
];

pub fn mac_code(key: &str) -> Option<u16> {
    MAC_CODES.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

pub fn is_known(key: &str) -> bool {
    mac_code(key).is_some()
}

/// The modifier a modifier key stands for (a held ⇧ also sets the shift flag).
pub fn modifier_of(key: &str) -> Option<Modifier> {
    match key {
        "ShiftLeft" => Some(Modifier::Shift),
        "ControlLeft" => Some(Modifier::Ctrl),
        "AltLeft" => Some(Modifier::Alt),
        "MetaLeft" => Some(Modifier::Cmd),
        _ => None,
    }
}

#[cfg(test)]
pub fn all_keys() -> impl Iterator<Item = &'static str> {
    MAC_CODES.iter().map(|(k, _)| *k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_and_codes_are_unique() {
        let names: HashSet<_> = all_keys().collect();
        assert_eq!(names.len(), MAC_CODES.len());
        let codes: HashSet<_> = MAC_CODES.iter().map(|(_, c)| c).collect();
        assert_eq!(codes.len(), MAC_CODES.len());
    }

    #[test]
    fn lookups() {
        assert_eq!(mac_code("KeyZ"), Some(0x06));
        assert_eq!(mac_code("Nope"), None);
        assert_eq!(modifier_of("AltLeft"), Some(Modifier::Alt));
    }
}
