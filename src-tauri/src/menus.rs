//! Lists running foreground applications and reads their menu bars so the user can pick a menu
//! item from a tree instead of typing its path by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub pid: i32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuNode {
    pub title: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<MenuNode>,
}

/// Whether a top-level menu bar item is the macOS Apple menu (`` / `Apple`) that should be skipped.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn is_apple_menu(index: usize, title: &str) -> bool {
    let t = title.trim();
    t == "Apple" || t == "\u{f8ff}" || (index == 0 && t.is_empty())
}

/// Filters and cleans raw menu nodes up to `max_depth` levels (excluding empty titles / separators).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn clean_menu_tree(nodes: Vec<MenuNode>, depth: usize, max_depth: usize) -> Vec<MenuNode> {
    if depth == 0 || depth > max_depth {
        return vec![];
    }
    let mut out = Vec::new();
    for (idx, node) in nodes.into_iter().enumerate() {
        let title = node.title.trim().to_string();
        if depth == 1 && is_apple_menu(idx, &title) {
            continue;
        }
        if title.is_empty() {
            continue;
        }
        let children = if depth < max_depth {
            clean_menu_tree(node.children, depth + 1, max_depth)
        } else {
            vec![]
        };
        out.push(MenuNode {
            title,
            enabled: node.enabled,
            children,
        });
    }
    out
}

/// Parses the output of `/usr/bin/lsappinfo metainfo` and `/usr/bin/lsappinfo list` into a
/// front-to-back list of foreground applications, excluding `own_pid` and PadKey itself.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn parse_lsappinfo(metainfo: &str, list_text: &str, own_pid: i32) -> Vec<AppInfo> {
    // 1. Extract front-to-back ASN order from `bringForwardOrder = "Name" ASN:0x0-0x...: ...`
    let mut order: Vec<String> = Vec::new();
    for line in metainfo.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("bringForwardOrder") {
            for token in trimmed.split_whitespace() {
                if token.starts_with("ASN:") {
                    let asn = token.trim_end_matches(':').to_string();
                    if !asn.is_empty() && !order.contains(&asn) {
                        order.push(asn);
                    }
                }
            }
        }
    }

    // 2. Parse each entry in `lsappinfo list`.
    // Header line example: `11) "Finder" ASN:0x0-0x10010:`
    // Detail line example: `pid = 660 type="Foreground" ...`
    struct Entry {
        asn: String,
        name: String,
        pid: Option<i32>,
        is_foreground: bool,
    }
    let mut entries: Vec<Entry> = Vec::new();
    let mut current: Option<Entry> = None;

    for line in list_text.lines() {
        let trimmed = line.trim();
        if let Some((name, asn)) = parse_list_header(trimmed) {
            if let Some(e) = current.take() {
                entries.push(e);
            }
            current = Some(Entry {
                asn,
                name,
                pid: None,
                is_foreground: false,
            });
            continue;
        }
        if let Some(ref mut e) = current {
            if trimmed.contains("type=\"Foreground\"") {
                e.is_foreground = true;
            }
            if e.pid.is_none() {
                if let Some(pid) = parse_pid_field(trimmed) {
                    e.pid = Some(pid);
                }
            }
        }
    }
    if let Some(e) = current.take() {
        entries.push(e);
    }

    let mut foreground: Vec<(String, AppInfo)> = entries
        .into_iter()
        .filter_map(|e| {
            let pid = e.pid?;
            if !e.is_foreground || pid <= 0 || pid == own_pid {
                return None;
            }
            let lower = e.name.trim().to_lowercase();
            if lower == "padkey" || e.name.trim().is_empty() {
                return None;
            }
            Some((
                e.asn,
                AppInfo {
                    pid,
                    name: e.name.trim().to_string(),
                },
            ))
        })
        .collect();

    foreground.sort_by_key(|(asn, info)| {
        let rank = order.iter().position(|a| a == asn).unwrap_or(usize::MAX);
        (rank, info.name.to_lowercase())
    });

    let mut seen_pids = std::collections::HashSet::new();
    foreground
        .into_iter()
        .filter_map(|(_, info)| {
            if seen_pids.insert(info.pid) {
                Some(info)
            } else {
                None
            }
        })
        .collect()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_list_header(trimmed: &str) -> Option<(String, String)> {
    // Matches `<number>) "<name>" ASN:<asn>:`
    let close_paren = trimmed.find(") \"")?;
    if !trimmed[..close_paren].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let after_quote = &trimmed[close_paren + 3..];
    let asn_pos = after_quote.rfind("\" ASN:")?;
    let name = after_quote[..asn_pos].to_string();
    let asn_part = &after_quote[asn_pos + 2..];
    let asn = asn_part.split_whitespace().next()?.trim_end_matches(':').to_string();
    Some((name, asn))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_pid_field(trimmed: &str) -> Option<i32> {
    let idx = trimmed.find("pid = ")?;
    let rest = &trimmed[idx + 6..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i32>().ok()
}

/// Parses `lsappinfo info -only name <front>` output such as `"LSDisplayName"="Finder"`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn parse_lsappinfo_front_name(info_text: &str) -> Option<String> {
    for line in info_text.lines() {
        let trimmed = line.trim();
        for key in ["\"LSDisplayName\"=", "\"CFBundleName\"="] {
            if let Some(rest) = trimmed.strip_prefix(key) {
                let unquoted = rest.trim().trim_matches('"').trim();
                if !unquoted.is_empty() {
                    return Some(unquoted.to_string());
                }
            }
        }
    }
    None
}

/// Extracts a clean application display name from a chosen path (`/Applications/Safari.app` -> `Safari`,
/// `C:\Program Files\App\Photoshop.exe` -> `Photoshop`).
pub fn app_name_from_path(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).trim();
    let stem = base
        .strip_suffix(".app")
        .or_else(|| base.strip_suffix(".APP"))
        .or_else(|| base.strip_suffix(".exe"))
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base)
        .trim();
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_string())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::process::Command;

    use core_foundation::array::{CFArray, CFArrayRef};
    use core_foundation::base::{CFType, CFTypeRef, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::{CFString, CFStringRef};

    use crate::config::MENU_DEPTH_MAX;
    use crate::sender;

    type AXUIElementRef = *const c_void;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
    }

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

        fn string_attr(&self, name: &str) -> String {
            self.attr(name)
                .and_then(|v| v.downcast::<CFString>())
                .map(|s| s.to_string())
                .unwrap_or_default()
        }

        fn title(&self) -> String {
            let t = self.string_attr("AXTitle");
            if !t.trim().is_empty() {
                return t;
            }
            // No need to fall back to AXDescription for separators, which should stay empty.
            String::new()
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
    }

    pub fn running_apps() -> Result<Vec<AppInfo>, String> {
        let metainfo = Command::new("/usr/bin/lsappinfo")
            .arg("metainfo")
            .output()
            .map_err(|e| format!("起動中のアプリ一覧を取得できませんでした: {e}"))?;
        let list_out = Command::new("/usr/bin/lsappinfo")
            .arg("list")
            .output()
            .map_err(|e| format!("起動中のアプリ一覧を取得できませんでした: {e}"))?;
        let meta_str = String::from_utf8_lossy(&metainfo.stdout);
        let list_str = String::from_utf8_lossy(&list_out.stdout);
        let own_pid = std::process::id() as i32;
        Ok(parse_lsappinfo(&meta_str, &list_str, own_pid))
    }

    /// Returns the display name of the current frontmost application (fast single call to `lsappinfo`).
    pub fn frontmost_app() -> Option<String> {
        let front_out = Command::new("/usr/bin/lsappinfo").arg("front").output().ok()?;
        let asn = String::from_utf8_lossy(&front_out.stdout).trim().to_string();
        if asn.is_empty() || !asn.starts_with("ASN:") {
            return None;
        }
        let info_out = Command::new("/usr/bin/lsappinfo")
            .args(["info", "-only", "name", &asn])
            .output()
            .ok()?;
        let info_str = String::from_utf8_lossy(&info_out.stdout);
        parse_lsappinfo_front_name(&info_str)
    }

    fn read_raw_items(items: Vec<Element>, depth: usize) -> Vec<MenuNode> {
        if depth > MENU_DEPTH_MAX {
            return vec![];
        }
        let mut nodes = Vec::new();
        for item in items {
            let title = item.title();
            let enabled = item.enabled();
            let children = if depth < MENU_DEPTH_MAX {
                let sub_items: Vec<Element> = item
                    .children()
                    .into_iter()
                    .flat_map(|menu| menu.children())
                    .collect();
                read_raw_items(sub_items, depth + 1)
            } else {
                vec![]
            };
            nodes.push(MenuNode {
                title,
                enabled,
                children,
            });
        }
        nodes
    }

    pub fn app_menus(pid: i32) -> Result<Vec<MenuNode>, String> {
        if !sender::is_trusted() {
            return Err("アクセシビリティの許可がないため、メニューを読み取れません".into());
        }
        if pid <= 0 {
            return Err("アプリが指定されていません".into());
        }
        let raw_app = unsafe { AXUIElementCreateApplication(pid) };
        if raw_app.is_null() {
            return Err("アプリのメニューバーを読み取れませんでした".into());
        }
        let app = Element(unsafe { CFType::wrap_under_create_rule(raw_app) });
        let bar = app
            .element("AXMenuBar")
            .ok_or("このアプリのメニューバーが見つかりません (アプリが起動しているか確かめてください)")?;
        let raw = read_raw_items(bar.children(), 1);
        let tree = clean_menu_tree(raw, 1, MENU_DEPTH_MAX);
        if tree.is_empty() {
            return Err("読み取れるメニュー項目がありませんでした".into());
        }
        Ok(tree)
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::collections::HashSet;
    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
    };

    const NOT_YET: &str = "この OS ではまだ一覧から選べません";

    fn app_name_for_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
        };
        let _ = unsafe { CloseHandle(handle) };
        ok.ok()?;
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        app_name_from_path(&full)
    }

    pub fn frontmost_app() -> Option<String> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        app_name_for_pid(pid)
    }

    pub fn running_apps() -> Result<Vec<AppInfo>, String> {
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
                return BOOL(1);
            }
            let mut pid: u32 = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            if pid != 0 {
                let list = unsafe { &mut *(lparam.0 as *mut Vec<u32>) };
                list.push(pid);
            }
            BOOL(1)
        }

        let mut pids: Vec<u32> = Vec::new();
        let lparam = LPARAM(&mut pids as *mut Vec<u32> as isize);
        let _ = unsafe { EnumWindows(Some(enum_cb), lparam) };

        let own_pid = std::process::id();
        let mut seen_names = HashSet::new();
        let mut out = Vec::new();
        for pid in pids {
            if pid == own_pid {
                continue;
            }
            if let Some(name) = app_name_for_pid(pid) {
                let lower = name.to_lowercase();
                if lower == "padkey" || lower == "applicationframehost" || lower == "textinputhost" {
                    continue;
                }
                if seen_names.insert(lower) {
                    out.push(AppInfo { pid: pid as i32, name });
                }
            }
        }
        Ok(out)
    }

    pub fn app_menus(_pid: i32) -> Result<Vec<MenuNode>, String> {
        Err(NOT_YET.into())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use super::*;

    const NOT_YET: &str = "この OS ではまだ一覧から選べません";

    pub fn frontmost_app() -> Option<String> {
        None
    }

    pub fn running_apps() -> Result<Vec<AppInfo>, String> {
        Err(NOT_YET.into())
    }

    pub fn app_menus(_pid: i32) -> Result<Vec<MenuNode>, String> {
        Err(NOT_YET.into())
    }
}

pub use imp::{app_menus, frontmost_app, running_apps};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MENU_DEPTH_MAX;

    #[test]
    fn parses_lsappinfo_in_front_order_and_excludes_self_and_background() {
        let meta = r#"
    sessionID=100025
    bringForwardOrder = "メモ" ASN:0x0-0x8f08f:  "PadKey" ASN:0x0-0x99999:  "Finder" ASN:0x0-0x10010:  
"#;
        let list = r#"
 1) "loginwindow" ASN:0x0-0x2002: 
    bundleID="com.apple.loginwindow"
    pid = 429 type="UIElement" flavor=3
11) "Finder" ASN:0x0-0x10010: 
    bundleID="com.apple.finder"
    pid = 660 type="Foreground" flavor=3
12) "メモ" ASN:0x0-0x8f08f: 
    bundleID="com.apple.Notes"
    pid = 1234 type="Foreground" flavor=3
13) "PadKey" ASN:0x0-0x99999: 
    bundleID="com.padkey.app"
    pid = 5555 type="Foreground" flavor=3
14) "SelfProc" ASN:0x0-0x77777: 
    bundleID="com.example.self"
    pid = 9999 type="Foreground" flavor=3
"#;
        let apps = parse_lsappinfo(meta, list, 9999);
        assert_eq!(
            apps,
            vec![
                AppInfo { pid: 1234, name: "メモ".into() },
                AppInfo { pid: 660, name: "Finder".into() },
            ]
        );
    }

    #[test]
    fn cleans_apple_menu_separators_and_limits_depth() {
        let raw = vec![
            MenuNode {
                title: "Apple".into(),
                enabled: true,
                children: vec![MenuNode { title: "この Mac について".into(), enabled: true, children: vec![] }],
            },
            MenuNode {
                title: "ファイル".into(),
                enabled: true,
                children: vec![
                    MenuNode { title: "新規".into(), enabled: true, children: vec![] },
                    MenuNode { title: "".into(), enabled: false, children: vec![] },
                    MenuNode { title: "保存".into(), enabled: false, children: vec![] },
                ],
            },
        ];
        let cleaned = clean_menu_tree(raw, 1, MENU_DEPTH_MAX);
        assert_eq!(cleaned.len(), 1);
        assert_eq!(cleaned[0].title, "ファイル");
        assert_eq!(cleaned[0].children.len(), 2);
        assert_eq!(cleaned[0].children[0].title, "新規");
        assert!(cleaned[0].children[0].enabled);
        assert_eq!(cleaned[0].children[1].title, "保存");
        assert!(!cleaned[0].children[1].enabled);

        // Depth limit check (max_depth = 2 truncates level 3 children).
        let deep = vec![MenuNode {
            title: "レイヤー".into(),
            enabled: true,
            children: vec![MenuNode {
                title: "新規レイヤー".into(),
                enabled: true,
                children: vec![MenuNode {
                    title: "ラスターレイヤー".into(),
                    enabled: true,
                    children: vec![],
                }],
            }],
        }];
        let limited = clean_menu_tree(deep, 1, 2);
        assert_eq!(limited[0].children[0].title, "新規レイヤー");
        assert!(limited[0].children[0].children.is_empty());
    }

    #[test]
    fn extracts_app_names_from_paths_and_lsappinfo_front() {
        assert_eq!(
            app_name_from_path("/Applications/CLIP STUDIO 1.5/App/CLIP STUDIO PAINT.app"),
            Some("CLIP STUDIO PAINT".into())
        );
        assert_eq!(
            app_name_from_path(r"C:\Program Files\Adobe\Adobe Photoshop 2026\Photoshop.exe"),
            Some("Photoshop".into())
        );
        assert_eq!(
            parse_lsappinfo_front_name("\"LSDisplayName\"=\"Finder\"\n"),
            Some("Finder".into())
        );
    }
}
