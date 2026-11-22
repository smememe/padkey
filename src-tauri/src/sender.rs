//! Posts key events to the system. macOS: CGEvent (needs the Accessibility permission).
//! Windows: not yet (stage 4).

use crate::engine::KeyEvent;
use crate::keymap::Modifier;

/// Marks events posted by PadKey (for the modifier tap that comes later).
pub const OWN_EVENT_MARK: i64 = 0x5044_4B59; // "PDKY"

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, EventField};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> bool;
    }

    fn flags(mods: &[Modifier]) -> CGEventFlags {
        let mut f = CGEventFlags::empty();
        for m in mods {
            f |= match m {
                Modifier::Ctrl => CGEventFlags::CGEventFlagControl,
                Modifier::Alt => CGEventFlags::CGEventFlagAlternate,
                Modifier::Shift => CGEventFlags::CGEventFlagShift,
                Modifier::Cmd => CGEventFlags::CGEventFlagCommand,
            };
        }
        f
    }

    /// `also_held`: modifiers held by other controls apply to these events too
    /// (FM-1 ⇧ held + FM-1 "a" = "A").
    pub fn post(events: &[KeyEvent], also_held: &[Modifier]) -> Result<(), String> {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|_| "キー入力を作れませんでした (CGEventSource)".to_string())?;
        for e in events {
            let ev = CGEvent::new_keyboard_event(source.clone(), e.code, e.down)
                .map_err(|_| "キー入力を作れませんでした (CGEvent)".to_string())?;
            if e.modifier_key {
                ev.set_type(CGEventType::FlagsChanged);
            }
            let mut all = e.mods.clone();
            all.extend_from_slice(also_held);
            ev.set_flags(flags(&all));
            ev.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, OWN_EVENT_MARK);
            ev.post(CGEventTapLocation::HID);
        }
        Ok(())
    }

    pub fn is_trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    /// Shows the system prompt that leads to Privacy & Security > Accessibility.
    pub fn request_trust() -> bool {
        let key = CFString::new("AXTrustedCheckOptionPrompt");
        let dict = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::true_value().as_CFType())]);
        unsafe { AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef()) }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub fn post(_events: &[KeyEvent], _also_held: &[Modifier]) -> Result<(), String> {
        Err("この OS でのキー送信はまだ作っていません".into())
    }

    pub fn is_trusted() -> bool {
        true
    }

    pub fn request_trust() -> bool {
        true
    }
}

pub use imp::{is_trusted, post, request_trust};
