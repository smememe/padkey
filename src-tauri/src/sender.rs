//! Talks to the system: posts keys, clicks and text, and presses menu items.
//! macOS: CGEvent and the Accessibility API (both need the Accessibility permission).
//! Windows: SendInput and UI Automation.

use crate::config::MouseButton;
use crate::engine::KeyEvent;
use crate::keymap::Modifier;

/// Marks events posted by PadKey (for the modifier tap that comes later).
pub const OWN_EVENT_MARK: i64 = 0x5044_4B59; // "PDKY"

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

/// Opens an application, file or folder like a double-click (`open` on macOS).
pub fn open_target(target: &str) -> Result<(), String> {
    let path = std::path::Path::new(target);
    if path.is_absolute() && !path.exists() {
        return Err(format!("見つかりません: {target}"));
    }
    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("/usr/bin/open")
        .arg(target)
        .status();
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("cmd")
        .args(["/C", "start", "", target])
        .status();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let status = std::process::Command::new("xdg-open").arg(target).status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("開けませんでした ({target}, 終了コード {s})")),
        Err(e) => Err(format!("開けませんでした ({target}): {e}")),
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
    use core_foundation::dictionary::CFDictionary;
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
        fn AXIsProcessTrustedWithOptions(
            options: core_foundation::dictionary::CFDictionaryRef,
        ) -> bool;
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

    /// Types text as Unicode key events (20 UTF-16 units per event), without the clipboard.
    pub fn type_text(text: &str) -> Result<(), String> {
        let source = source()?;
        let units: Vec<u16> = text.encode_utf16().collect();
        for chunk in units.chunks(20) {
            for down in [true, false] {
                let ev = CGEvent::new_keyboard_event(source.clone(), 0, down)
                    .map_err(|_| "テキスト入力を作れませんでした (CGEvent)".to_string())?;
                ev.set_string_from_utf16_unchecked(chunk);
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

    /// Shows the system prompt that leads to Privacy & Security > Accessibility.
    pub fn request_trust() -> bool {
        let key = CFString::new("AXTrustedCheckOptionPrompt");
        let dict = CFDictionary::from_CFType_pairs(&[(
            key.as_CFType(),
            CFBoolean::true_value().as_CFType(),
        )]);
        unsafe { AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef()) }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::mem::size_of;
    use std::thread;
    use std::time::Duration;

    use crate::keymap;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, ExpandCollapseState_Collapsed, IUIAutomation, IUIAutomationCondition,
        IUIAutomationElement, IUIAutomationElementArray, IUIAutomationExpandCollapsePattern,
        IUIAutomationInvokePattern, IUIAutomationLegacyIAccessiblePattern, TreeScope_Children,
        TreeScope_Subtree, UIA_ControlTypePropertyId, UIA_ExpandCollapsePatternId,
        UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId, UIA_MenuBarControlTypeId,
        UIA_MenuControlTypeId, UIA_MenuItemControlTypeId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, SetCursorPos,
    };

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

    /// `also_held`: on Windows, SendInput relies on the OS's global key state rather than per-event
    /// modifier flags. Modifiers held by a hold action are already pressed down at hold start and
    /// released at hold end, so `also_held` is intentionally unused here.
    pub fn post(events: &[KeyEvent], _also_held: &[Modifier]) -> Result<(), String> {
        let mut inputs = Vec::with_capacity(events.len());
        for e in events {
            let win_key = keymap::win_from_mac_code(e.code)?;
            let scan = unsafe { MapVirtualKeyW(win_key.vk as u32, MAPVK_VK_TO_VSC) } as u16;
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if win_key.extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !e.down {
                flags |= KEYEVENTF_KEYUP;
            }
            inputs.push(key_input(win_key.vk, scan, flags));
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

    // ---- UI Automation: menu items ----

    fn collect_elements(arr: IUIAutomationElementArray) -> Vec<IUIAutomationElement> {
        let count = unsafe { arr.Length() }.unwrap_or(0);
        let mut out = Vec::with_capacity(count.max(0) as usize);
        for i in 0..count {
            if let Ok(el) = unsafe { arr.GetElement(i) } {
                out.push(el);
            }
        }
        out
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

    /// Strips access-key mnemonics such as "ファイル(&F)" or "&File" so "ファイル" / "File" matches.
    fn strip_mnemonic(title: &str) -> String {
        let mut s = title.to_string();
        // Remove Japanese-style parenthesized access keys like "(&F)" or "（&F）".
        for (open, close) in [("(&", ")"), ("（&", "）")] {
            while let Some(start) = s.find(open) {
                let after = &s[start + open.len()..];
                if let Some(end) = after.find(close) {
                    if end <= 4 {
                        s.replace_range(start..start + open.len() + end + close.len(), "");
                        continue;
                    }
                }
                break;
            }
        }
        // Remove standalone '&' before an access key letter (keep "&&" as "&").
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '&' {
                if chars.peek() == Some(&'&') {
                    out.push(chars.next().unwrap());
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn win_menu_matches(actual: &str, wanted: &str) -> bool {
        menu_title_matches(actual, wanted) || menu_title_matches(&strip_mnemonic(actual), wanted)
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
                thread::sleep(Duration::from_millis(40));
            }
            return Ok(());
        }
        if let Ok(inv) =
            unsafe { el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
        {
            let _ = unsafe { inv.Invoke() };
            thread::sleep(Duration::from_millis(40));
            return Ok(());
        }
        if let Ok(leg) = unsafe {
            el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            )
        } {
            let _ = unsafe { leg.DoDefaultAction() };
            thread::sleep(Duration::from_millis(40));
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

    fn control_type_condition(
        uia: &IUIAutomation,
        control_type: i32,
    ) -> Result<IUIAutomationCondition, String> {
        unsafe {
            uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(control_type))
        }
        .map_err(|e| format!("UI Automation の条件を作れませんでした ({e})"))
    }

    /// Finds the MenuItems of the submenu opened by `item`:
    /// 1. Look for a Menu control under `item` (Children) and take its Children MenuItems.
    /// 2. Otherwise look for a popup Menu control under the desktop root (`GetRootElement` Children,
    ///    where Win32 `#32768` popup menus live) and take its Children MenuItems.
    /// Retries every 50 ms up to 500 ms for slow-opening menus.
    fn submenu_items(
        uia: &IUIAutomation,
        item: &IUIAutomationElement,
        menu_cond: &IUIAutomationCondition,
        item_cond: &IUIAutomationCondition,
    ) -> Vec<IUIAutomationElement> {
        const RETRIES: usize = 10;
        const INTERVAL: Duration = Duration::from_millis(50);

        for attempt in 0..=RETRIES {
            // 1. Menu controls directly under `item`.
            let child_menus = unsafe { item.FindAll(TreeScope_Children, menu_cond) }
                .map(collect_elements)
                .unwrap_or_default();
            let from_item: Vec<IUIAutomationElement> = child_menus
                .iter()
                .flat_map(|m| {
                    unsafe { m.FindAll(TreeScope_Children, item_cond) }
                        .map(collect_elements)
                        .unwrap_or_default()
                })
                .collect();
            if !from_item.is_empty() {
                return from_item;
            }

            // 2. Top-level popup Menu controls under the root element.
            if let Ok(root) = unsafe { uia.GetRootElement() } {
                let popup_menus = unsafe { root.FindAll(TreeScope_Children, menu_cond) }
                    .map(collect_elements)
                    .unwrap_or_default();
                let from_root: Vec<IUIAutomationElement> = popup_menus
                    .iter()
                    .flat_map(|m| {
                        unsafe { m.FindAll(TreeScope_Children, item_cond) }
                            .map(collect_elements)
                            .unwrap_or_default()
                    })
                    .collect();
                if !from_root.is_empty() {
                    return from_root;
                }
            }

            if attempt < RETRIES {
                thread::sleep(INTERVAL);
            }
        }
        vec![]
    }

    /// Presses a menu item of the frontmost app by its titles, from the menu bar down.
    pub fn press_menu(path: &[String]) -> Result<(), String> {
        if path.is_empty() {
            return Err("メニューが指定されていません".into());
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| format!("UI Automation を初期化できませんでした ({e})"))?;
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return Err("いちばん手前のアプリが見つかりません".into());
        }
        let window = unsafe { uia.ElementFromHandle(hwnd) }
            .map_err(|_| "いちばん手前のアプリが見つかりません".to_string())?;

        let bar_cond = control_type_condition(&uia, UIA_MenuBarControlTypeId.0)?;
        let menu_cond = control_type_condition(&uia, UIA_MenuControlTypeId.0)?;
        let item_cond = control_type_condition(&uia, UIA_MenuItemControlTypeId.0)?;

        // Prefer the application menu bar (excluding the window's system menu bar if there are multiple).
        let bars = unsafe { window.FindAll(TreeScope_Subtree, &bar_cond) }
            .map(collect_elements)
            .unwrap_or_default();
        if bars.is_empty() {
            return Err("いちばん手前のアプリのメニューバーが見つかりません".into());
        }
        let mut items: Vec<IUIAutomationElement> = bars
            .iter()
            .flat_map(|b| {
                unsafe { b.FindAll(TreeScope_Children, &item_cond) }
                    .map(collect_elements)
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
            expand_menu_item(&item)?;
            items = submenu_items(&uia, &item, &menu_cond, &item_cond);
        }
        Err("メニューが指定されていません".into())
    }

    pub fn is_trusted() -> bool {
        true
    }

    pub fn request_trust() -> bool {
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
    pub fn request_trust() -> bool {
        true
    }
}

pub use imp::{click, is_trusted, mouse_position, post, press_menu, request_trust, type_text};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_titles() {
        assert!(menu_title_matches("新規レイヤー…", "新規レイヤー"));
        assert!(menu_title_matches("Save As...", "save as"));
        assert!(!menu_title_matches("保存", "別名で保存"));
    }
}
