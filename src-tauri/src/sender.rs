//! Talks to the system: posts keys, clicks and text, and presses menu items.
//! macOS: CGEvent and the Accessibility API (both need the Accessibility permission).
//! Windows: SendInput and UI Automation.

use crate::config::MouseButton;
use crate::engine::KeyEvent;
use crate::keymap::Modifier;

/// Marks events posted by PadKey (for the modifier tap that comes later).
pub const OWN_EVENT_MARK: i64 = 0x5044_4B59; // "PDKY"

/// Filters Windows `SendInput` key events so releasing a modifier used by a tapped shortcut
/// (e.g. `Ctrl+Z`) does not release a modifier that is still held down by another hold action.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn filter_windows_events(events: &[KeyEvent], also_held: &[Modifier]) -> Vec<KeyEvent> {
    if also_held.is_empty() {
        return events.to_vec();
    }
    events
        .iter()
        .filter(|e| {
            !(!e.down && e.modifier_key && also_held.iter().any(|m| m.mac_code() == e.code))
        })
        .cloned()
        .collect()
}

/// Menu titles compare without case, surrounding spaces and a trailing "…" / "...".
pub fn menu_title_matches(actual: &str, wanted: &str) -> bool {
    fn norm(s: &str) -> String {
        s.trim()
            .trim_end_matches('…')
            .trim_end_matches("...")
            .trim()
            .to_lowercase()
    }
    norm(actual) == norm(wanted)
}

/// Splits `text` into UTF-16 slices of at most `max_units` code units without splitting surrogate pairs.
#[cfg(any(target_os = "macos", test))]
pub fn utf16_chunks(text: &str, max_units: usize) -> Vec<Vec<u16>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() || max_units == 0 {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let mut end = (i + max_units).min(units.len());
        if end < units.len()
            && end > i + 1
            && (0xD800..=0xDBFF).contains(&units[end - 1])
            && (0xDC00..=0xDFFF).contains(&units[end])
        {
            end -= 1;
        }
        chunks.push(units[i..end].to_vec());
        i = end;
    }
    chunks
}

/// Opens an application, file or folder like a double-click (`open` on macOS, `ShellExecuteW` on Windows).
pub fn open_target(target: &str) -> Result<(), String> {
    let target = target.trim();
    if !crate::config::is_absolute_target(target) {
        return Err("開くアプリかファイルは絶対パスで指定してください".into());
    }
    let path = std::path::Path::new(target);
    if !path.exists() {
        return Err(format!("見つかりません: {target}"));
    }
    launch(target)
}

/// Opens an https URL in the default browser. The caller checks the URL (`is_allowed_external_url`):
/// `open_target` refuses anything that is not an absolute path.
pub fn open_url(url: &str) -> Result<(), String> {
    launch(url.trim())
}

fn launch(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        open_target_windows(target)
    }
    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(target_os = "macos")]
        let status = std::process::Command::new("/usr/bin/open")
            .arg("--")
            .arg(target)
            .status();
        #[cfg(not(target_os = "macos"))]
        let status = std::process::Command::new("xdg-open").arg(target).status();
        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("開けませんでした ({target}, 終了コード {s})")),
            Err(e) => Err(format!("開けませんでした ({target}): {e}")),
        }
    }
}

#[cfg(target_os = "windows")]
fn open_target_windows(target: &str) -> Result<(), String> {
    use std::ffi::c_void;
    use std::iter::once;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> isize;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let op: Vec<u16> = "open".encode_utf16().chain(once(0)).collect();
    let file: Vec<u16> = target.encode_utf16().chain(once(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if res > 32 {
        Ok(())
    } else {
        Err(format!("開けませんでした ({target}, コード {res})"))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::thread;
    use std::time::Duration;

    use core_foundation::array::{CFArray, CFArrayRef};
    use core_foundation::base::{CFType, CFTypeRef, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::{CFString, CFStringRef};
    use core_graphics::display::CGDisplay;
    use core_graphics::event::{
        CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField,
    };
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use core_graphics::geometry::CGPoint;

    type AXUIElementRef = *const c_void;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXUIElementCreateSystemWide() -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> i32;
    }

    fn source() -> Result<CGEventSource, String> {
        CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|_| "入力を作れませんでした (CGEventSource)".to_string())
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
        let source = source()?;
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

    /// Types text as Unicode key events (up to 20 UTF-16 units per event, preserving surrogate pairs),
    /// without the clipboard.
    pub fn type_text(text: &str) -> Result<(), String> {
        let source = source()?;
        for chunk in utf16_chunks(text, 20) {
            for down in [true, false] {
                let ev = CGEvent::new_keyboard_event(source.clone(), 0, down)
                    .map_err(|_| "テキスト入力を作れませんでした (CGEvent)".to_string())?;
                ev.set_string_from_utf16_unchecked(&chunk);
                ev.set_flags(CGEventFlags::empty());
                ev.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, OWN_EVENT_MARK);
                ev.post(CGEventTapLocation::HID);
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    /// The pointer position (global coordinates).
    pub fn mouse_position() -> Result<(f64, f64), String> {
        let ev =
            CGEvent::new(source()?).map_err(|_| "マウスの位置を読めませんでした".to_string())?;
        let p = ev.location();
        Ok((p.x, p.y))
    }

    pub fn click(
        x: f64,
        y: f64,
        button: MouseButton,
        clicks: u8,
        restore: bool,
    ) -> Result<(), String> {
        let source = source()?;
        let before = if restore { mouse_position().ok() } else { None };
        let at = CGPoint::new(x, y);
        let (down_t, up_t, btn) = match button {
            MouseButton::Left => (
                CGEventType::LeftMouseDown,
                CGEventType::LeftMouseUp,
                CGMouseButton::Left,
            ),
            MouseButton::Right => (
                CGEventType::RightMouseDown,
                CGEventType::RightMouseUp,
                CGMouseButton::Right,
            ),
        };
        let mv = CGEvent::new_mouse_event(source.clone(), CGEventType::MouseMoved, at, btn)
            .map_err(|_| "マウスの入力を作れませんでした".to_string())?;
        mv.post(CGEventTapLocation::HID);
        thread::sleep(Duration::from_millis(15));
        for n in 1..=clicks.max(1) {
            for t in [down_t, up_t] {
                let ev = CGEvent::new_mouse_event(source.clone(), t, at, btn)
                    .map_err(|_| "マウスの入力を作れませんでした".to_string())?;
                ev.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, n as i64);
                ev.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, OWN_EVENT_MARK);
                ev.post(CGEventTapLocation::HID);
            }
            thread::sleep(Duration::from_millis(30));
        }
        if let Some((bx, by)) = before {
            CGDisplay::warp_mouse_cursor_position(CGPoint::new(bx, by))
                .map_err(|_| "マウスを元の位置に戻せませんでした".to_string())?;
        }
        Ok(())
    }

    // ---- Accessibility: menu items ----

    /// An AX element we own (released on drop).
    struct Element(CFType);

    impl Element {
        fn raw(&self) -> AXUIElementRef {
            self.0.as_CFTypeRef()
        }

        fn attr(&self, name: &str) -> Option<CFType> {
            let mut value: CFTypeRef = std::ptr::null();
            let key = CFString::new(name);
            let err = unsafe {
                AXUIElementCopyAttributeValue(self.raw(), key.as_concrete_TypeRef(), &mut value)
            };
            if err != 0 || value.is_null() {
                return None;
            }
            Some(unsafe { CFType::wrap_under_create_rule(value) })
        }

        fn element(&self, name: &str) -> Option<Element> {
            self.attr(name).map(Element)
        }

        fn title(&self) -> String {
            self.attr("AXTitle")
                .and_then(|v| v.downcast::<CFString>())
                .map(|s| s.to_string())
                .unwrap_or_default()
        }

        fn enabled(&self) -> bool {
            self.attr("AXEnabled")
                .and_then(|v| v.downcast::<CFBoolean>())
                .map(bool::from)
                .unwrap_or(true)
        }

        fn children(&self) -> Vec<Element> {
            let Some(v) = self.attr("AXChildren") else {
                return vec![];
            };
            if v.type_of() != CFArray::<CFType>::type_id() {
                return vec![];
            }
            let arr: CFArray<CFType> =
                unsafe { CFArray::wrap_under_get_rule(v.as_CFTypeRef() as CFArrayRef) };
            arr.iter().map(|c| Element(c.clone())).collect()
        }

        fn press(&self) -> Result<(), String> {
            let action = CFString::new("AXPress");
            match unsafe { AXUIElementPerformAction(self.raw(), action.as_concrete_TypeRef()) } {
                0 => Ok(()),
                e => Err(format!("メニューを押せませんでした (AXError {e})")),
            }
        }
    }

    /// Presses a menu item of the frontmost app by its titles, from the menu bar down.
    pub fn press_menu(path: &[String]) -> Result<(), String> {
        if !is_trusted() {
            return Err("アクセシビリティの許可がないため、メニューを操作できません".into());
        }
        let system =
            Element(unsafe { CFType::wrap_under_create_rule(AXUIElementCreateSystemWide()) });
        let app = system
            .element("AXFocusedApplication")
            .ok_or("いちばん手前のアプリが見つかりません")?;
        let bar = app
            .element("AXMenuBar")
            .ok_or("いちばん手前のアプリのメニューバーが見つかりません")?;
        let mut items = bar.children();
        for (depth, wanted) in path.iter().enumerate() {
            let Some(item) = items
                .into_iter()
                .find(|i| menu_title_matches(&i.title(), wanted))
            else {
                return Err(format!(
                    "メニュー「{}」が見つかりません",
                    path[..=depth].join(" > ")
                ));
            };
            if depth + 1 == path.len() {
                if !item.enabled() {
                    return Err(format!(
                        "メニュー「{}」は今は使えません (灰色)",
                        path.join(" > ")
                    ));
                }
                return item.press();
            }
            // A menu bar item or submenu item holds its menu as the only child.
            items = item
                .children()
                .into_iter()
                .flat_map(|menu| menu.children())
                .collect();
        }
        Err("メニューが指定されていません".into())
    }

    pub fn is_trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::mem::size_of;
    use std::thread;
    use std::time::Duration;

    use crate::keymap;
    use crate::menus;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, ExpandCollapseState_Collapsed, IUIAutomation, IUIAutomationElement,
        IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
        IUIAutomationLegacyIAccessiblePattern, TreeScope_Children, TreeScope_Subtree,
        UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId,
        UIA_MenuBarControlTypeId, UIA_MenuControlTypeId, UIA_MenuItemControlTypeId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_CHAR,
        MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK_EX, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MapVirtualKeyW, SendInput,
        VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetMenu, GetMenuItemCount, GetMenuItemID, GetMenuState,
        GetMenuStringW, GetSubMenu, GetWindowThreadProcessId, HMENU, MF_BYPOSITION, MF_DISABLED,
        MF_GRAYED, MF_POPUP, MF_SEPARATOR, PostMessageW, SetCursorPos, WM_COMMAND,
    };

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyboardLayout(id_thread: u32) -> *mut std::ffi::c_void;
        fn MapVirtualKeyExW(code: u32, map_type: u32, dwhkl: *mut std::ffi::c_void) -> u32;
    }

    fn send_inputs(inputs: &[INPUT]) -> Result<(), String> {
        if inputs.is_empty() {
            return Ok(());
        }
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err("入力を送れませんでした (SendInput)".into());
        }
        Ok(())
    }

    fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: OWN_EVENT_MARK as usize,
                },
            },
        }
    }

    fn foreground_keyboard_layout() -> Option<*mut std::ffi::c_void> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        let tid = unsafe { GetWindowThreadProcessId(hwnd, None) };
        if tid == 0 {
            return None;
        }
        let hkl = unsafe { GetKeyboardLayout(tid) };
        if hkl.is_null() { None } else { Some(hkl) }
    }

    /// `also_held`: on Windows, SendInput relies on the OS's global key state rather than per-event
    /// modifier flags. Modifiers held by another hold action must not be released when a tapped
    /// shortcut finishes, so we suppress key-up events for modifiers present in `also_held`.
    pub fn post(events: &[KeyEvent], also_held: &[Modifier]) -> Result<(), String> {
        let filtered = filter_windows_events(events, also_held);
        let fg_hkl = foreground_keyboard_layout();
        let mut inputs = Vec::with_capacity(filtered.len());
        for e in &filtered {
            let win_key = keymap::win_from_mac_code(e.code)?;
            let (vk, scan) = keymap::resolve_win_key(
                win_key,
                |sc| unsafe {
                    fg_hkl
                        .map(|hkl| MapVirtualKeyExW(sc, MAPVK_VSC_TO_VK_EX.0, hkl))
                        .filter(|&v| v != 0)
                        .unwrap_or_else(|| MapVirtualKeyW(sc, MAPVK_VSC_TO_VK_EX))
                },
                |v| unsafe {
                    fg_hkl
                        .map(|hkl| MapVirtualKeyExW(v, MAPVK_VK_TO_VSC.0, hkl))
                        .filter(|&sc| sc != 0)
                        .unwrap_or_else(|| MapVirtualKeyW(v, MAPVK_VK_TO_VSC))
                },
                |v| unsafe {
                    fg_hkl
                        .map(|hkl| MapVirtualKeyExW(v, MAPVK_VK_TO_CHAR.0, hkl))
                        .unwrap_or_else(|| MapVirtualKeyW(v, MAPVK_VK_TO_CHAR))
                },
            );
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if win_key.extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !e.down {
                flags |= KEYEVENTF_KEYUP;
            }
            inputs.push(key_input(vk, scan, flags));
        }
        send_inputs(&inputs)
    }

    /// Types text as Unicode key events (20 UTF-16 units per batch), without the clipboard.
    pub fn type_text(text: &str) -> Result<(), String> {
        let units: Vec<u16> = text.encode_utf16().collect();
        for chunk in units.chunks(20) {
            let mut inputs = Vec::with_capacity(chunk.len() * 2);
            for &unit in chunk {
                inputs.push(key_input(0, unit, KEYEVENTF_UNICODE));
                inputs.push(key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
            send_inputs(&inputs)?;
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    /// The pointer position (global screen coordinates).
    pub fn mouse_position() -> Result<(f64, f64), String> {
        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt) }
            .map_err(|_| "マウスの位置を読めませんでした".to_string())?;
        Ok((pt.x as f64, pt.y as f64))
    }

    pub fn click(
        x: f64,
        y: f64,
        button: MouseButton,
        clicks: u8,
        restore: bool,
    ) -> Result<(), String> {
        let before = if restore { mouse_position().ok() } else { None };
        unsafe { SetCursorPos(x.round() as i32, y.round() as i32) }
            .map_err(|_| "マウスを移動できませんでした".to_string())?;
        thread::sleep(Duration::from_millis(15));
        let (down_flag, up_flag) = match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        };
        for _ in 1..=clicks.max(1) {
            let pair = [
                INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: 0,
                            dwFlags: down_flag,
                            time: 0,
                            dwExtraInfo: OWN_EVENT_MARK as usize,
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: 0,
                            dwFlags: up_flag,
                            time: 0,
                            dwExtraInfo: OWN_EVENT_MARK as usize,
                        },
                    },
                },
            ];
            send_inputs(&pair)?;
            thread::sleep(Duration::from_millis(30));
        }
        if let Some((bx, by)) = before {
            unsafe { SetCursorPos(bx.round() as i32, by.round() as i32) }
                .map_err(|_| "マウスを元の位置に戻せませんでした".to_string())?;
        }
        Ok(())
    }

    // ---- Menu items: Win32 HMENU first, UI Automation fallback ----

    fn win_menu_matches(actual: &str, wanted: &str) -> bool {
        menu_title_matches(actual, wanted)
            || menu_title_matches(&menus::clean_win_menu_title(actual), wanted)
    }

    enum HmenuOutcome {
        Executed,
        TopLevelNotFound,
        Err(String),
    }

    fn press_win32_hmenu(hwnd: HWND, root_menu: HMENU, path: &[String]) -> HmenuOutcome {
        let mut cur_menu = root_menu;
        for (depth, wanted) in path.iter().enumerate() {
            let count = unsafe { GetMenuItemCount(Some(cur_menu)) };
            let mut matched_idx: Option<(i32, u32)> = None;
            for i in 0..count {
                let pos = i as u32;
                let state = unsafe { GetMenuState(cur_menu, pos, MF_BYPOSITION) };
                let is_popup = (state & MF_POPUP.0) != 0;
                if state == u32::MAX || (!is_popup && (state & MF_SEPARATOR.0) != 0) {
                    continue;
                }
                let mut buf = [0u16; 256];
                let len = unsafe { GetMenuStringW(cur_menu, pos, Some(&mut buf), MF_BYPOSITION) };
                if len <= 0 {
                    continue;
                }
                let raw_title = String::from_utf16_lossy(&buf[..len as usize]);
                if win_menu_matches(&raw_title, wanted) {
                    matched_idx = Some((i, state));
                    break;
                }
            }
            let Some((idx, state)) = matched_idx else {
                if depth == 0 {
                    return HmenuOutcome::TopLevelNotFound;
                }
                return HmenuOutcome::Err(format!(
                    "メニュー「{}」が見つかりません",
                    path[..=depth].join(" > ")
                ));
            };
            if depth + 1 == path.len() {
                if (state & (MF_DISABLED.0 | MF_GRAYED.0)) != 0 {
                    return HmenuOutcome::Err(format!(
                        "メニュー「{}」は今は使えません (灰色)",
                        path.join(" > ")
                    ));
                }
                let cmd_id = unsafe { GetMenuItemID(cur_menu, idx) };
                if cmd_id == u32::MAX {
                    return HmenuOutcome::Err(format!(
                        "メニュー「{}」は押せません (サブメニューです)",
                        path.join(" > ")
                    ));
                }
                if let Err(e) = unsafe {
                    PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(cmd_id as usize), LPARAM(0))
                } {
                    return HmenuOutcome::Err(format!("メニューを押せませんでした ({e})"));
                }
                return HmenuOutcome::Executed;
            }
            let sub = unsafe { GetSubMenu(cur_menu, idx) };
            if sub.0.is_null() {
                return HmenuOutcome::Err(format!(
                    "メニュー「{}」が見つかりません",
                    path[..=depth + 1].join(" > ")
                ));
            }
            cur_menu = sub;
        }
        HmenuOutcome::Err("メニューが指定されていません".into())
    }

    fn element_name(el: &IUIAutomationElement) -> String {
        unsafe { el.CurrentName() }
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    fn element_enabled(el: &IUIAutomationElement) -> bool {
        unsafe { el.CurrentIsEnabled() }
            .map(|b| b.as_bool())
            .unwrap_or(true)
    }

    fn find_matching(
        candidates: Vec<IUIAutomationElement>,
        wanted: &str,
    ) -> Option<IUIAutomationElement> {
        candidates
            .into_iter()
            .find(|el| win_menu_matches(&element_name(el), wanted))
    }

    fn expand_menu_item(el: &IUIAutomationElement) -> Result<(), String> {
        if let Ok(pat) = unsafe {
            el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                UIA_ExpandCollapsePatternId,
            )
        } {
            let state = unsafe { pat.CurrentExpandCollapseState() };
            if state == Ok(ExpandCollapseState_Collapsed) {
                let _ = unsafe { pat.Expand() };
            }
            return Ok(());
        }
        if let Ok(inv) =
            unsafe { el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
        {
            let _ = unsafe { inv.Invoke() };
            return Ok(());
        }
        if let Ok(leg) = unsafe {
            el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            )
        } {
            let _ = unsafe { leg.DoDefaultAction() };
            return Ok(());
        }
        Ok(())
    }

    fn invoke_menu_item(el: &IUIAutomationElement) -> Result<(), String> {
        if let Ok(inv) =
            unsafe { el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
        {
            return unsafe { inv.Invoke() }
                .map_err(|e| format!("メニューを押せませんでした ({e})"));
        }
        if let Ok(leg) = unsafe {
            el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            )
        } {
            return unsafe { leg.DoDefaultAction() }
                .map_err(|e| format!("メニューを押せませんでした ({e})"));
        }
        if let Ok(pat) = unsafe {
            el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                UIA_ExpandCollapsePatternId,
            )
        } {
            return unsafe { pat.Expand() }
                .map_err(|e| format!("メニューを押せませんでした ({e})"));
        }
        Err("メニューを押せませんでした (Invoke パターンに対応していません)".into())
    }

    /// Presses a menu item of the frontmost app by its titles, from the menu bar down.
    pub fn press_menu(path: &[String]) -> Result<(), String> {
        if path.is_empty() {
            return Err("メニューが指定されていません".into());
        }
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return Err("いちばん手前のアプリが見つかりません".into());
        }

        // 1. Standard Win32 HMENU path (works directly via WM_COMMAND without opening popups).
        //    Only fall through to UI Automation when the top-level menu title is absent from HMENU.
        let hmenu = unsafe { GetMenu(hwnd) };
        let hmenu_had_bar = !hmenu.0.is_null() && unsafe { GetMenuItemCount(Some(hmenu)) } > 0;
        if hmenu_had_bar {
            match press_win32_hmenu(hwnd, hmenu, path) {
                HmenuOutcome::Executed => return Ok(()),
                HmenuOutcome::Err(e) => return Err(e),
                HmenuOutcome::TopLevelNotFound => {}
            }
        }

        // 2. UI Automation path (WinUI 3, Qt, WPF, custom menu bars).
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| format!("UI Automation を初期化できませんでした ({e})"))?;
        let window = unsafe { uia.ElementFromHandle(hwnd) }
            .map_err(|_| "いちばん手前のアプリが見つかりません".to_string())?;

        let bar_cond = menus::control_type_condition(&uia, UIA_MenuBarControlTypeId.0)?;
        let menu_cond = menus::control_type_condition(&uia, UIA_MenuControlTypeId.0)?;
        let item_cond = menus::control_type_condition(&uia, UIA_MenuItemControlTypeId.0)?;

        // Prefer the application menu bar (excluding the window's system menu bar if there are multiple).
        let bars = unsafe { window.FindAll(TreeScope_Subtree, &bar_cond) }
            .map(menus::collect_elements)
            .unwrap_or_default();
        if bars.is_empty() {
            if hmenu_had_bar {
                return Err(format!("メニュー「{}」が見つかりません", path[0]));
            }
            return Err("いちばん手前のアプリのメニューバーが見つかりません".into());
        }
        let mut items: Vec<IUIAutomationElement> = bars
            .iter()
            .filter(|b| {
                let name = element_name(b);
                !name.eq_ignore_ascii_case("system") && name != "システム"
            })
            .flat_map(|b| {
                unsafe { b.FindAll(TreeScope_Children, &item_cond) }
                    .map(menus::collect_elements)
                    .unwrap_or_default()
            })
            .collect();

        for (depth, wanted) in path.iter().enumerate() {
            let Some(item) = find_matching(items, wanted) else {
                return Err(format!(
                    "メニュー「{}」が見つかりません",
                    path[..=depth].join(" > ")
                ));
            };
            if depth + 1 == path.len() {
                if !element_enabled(&item) {
                    return Err(format!(
                        "メニュー「{}」は今は使えません (灰色)",
                        path.join(" > ")
                    ));
                }
                return invoke_menu_item(&item);
            }
            let existing_menus = menus::snapshot_open_menus(&uia, &window, &menu_cond);
            expand_menu_item(&item)?;
            items = menus::find_submenu_items(
                &uia,
                &window,
                &item,
                &menu_cond,
                &item_cond,
                &existing_menus,
            );
        }
        Err("メニューが指定されていません".into())
    }

    pub fn is_trusted() -> bool {
        true
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use super::*;

    const NOT_YET: &str = "この OS ではまだ動きません";

    pub fn post(_events: &[KeyEvent], _also_held: &[Modifier]) -> Result<(), String> {
        Err(NOT_YET.into())
    }
    pub fn type_text(_text: &str) -> Result<(), String> {
        Err(NOT_YET.into())
    }
    pub fn mouse_position() -> Result<(f64, f64), String> {
        Err(NOT_YET.into())
    }
    pub fn click(_x: f64, _y: f64, _b: MouseButton, _c: u8, _r: bool) -> Result<(), String> {
        Err(NOT_YET.into())
    }
    pub fn press_menu(_path: &[String]) -> Result<(), String> {
        Err(NOT_YET.into())
    }
    pub fn is_trusted() -> bool {
        true
    }
}

pub use imp::{click, is_trusted, mouse_position, post, press_menu, type_text};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_titles() {
        assert!(menu_title_matches("新規レイヤー…", "新規レイヤー"));
        assert!(menu_title_matches("Save As...", "save as"));
        assert!(!menu_title_matches("保存", "別名で保存"));
    }

    #[test]
    fn windows_filter_preserves_held_modifiers_on_overlapping_shortcut() {
        let ctrl_z = crate::config::Action::Key {
            key: "KeyZ".into(),
            mods: vec![Modifier::Ctrl],
            hold: false,
        };
        let events = crate::engine::tap(&ctrl_z);
        let ctrl_code = Modifier::Ctrl.mac_code();

        // While Ctrl is held by another control, Ctrl key-up must be suppressed.
        let filtered = filter_windows_events(&events, &[Modifier::Ctrl]);
        assert!(
            !filtered
                .iter()
                .any(|e| !e.down && e.modifier_key && e.code == ctrl_code),
            "Ctrl key-up should be suppressed while Ctrl is still held"
        );
        // KeyZ down and up are still sent.
        let z_code = crate::keymap::mac_code("KeyZ").unwrap();
        assert_eq!(filtered.iter().filter(|e| e.code == z_code).count(), 2);

        // When no modifier is held, Ctrl key-up is sent normally.
        let unfiltered = filter_windows_events(&events, &[]);
        assert!(
            unfiltered
                .iter()
                .any(|e| !e.down && e.modifier_key && e.code == ctrl_code)
        );
    }

    #[test]
    fn utf16_chunks_do_not_split_surrogate_pairs() {
        // 19 ASCII chars + 1 emoji (2 UTF-16 code units) => boundary at 20 would split the surrogate pair.
        let text = format!("{}😀tail", "a".repeat(19));
        let chunks = utf16_chunks(&text, 20);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 19);
        for chunk in &chunks {
            assert!(
                String::from_utf16(chunk).is_ok(),
                "chunk must be valid UTF-16 without lone surrogates: {chunk:?}"
            );
        }
        let reconstructed: String = chunks
            .iter()
            .map(|c| String::from_utf16(c).unwrap())
            .collect();
        assert_eq!(reconstructed, text);
    }
}
