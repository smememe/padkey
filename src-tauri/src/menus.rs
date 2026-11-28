//! Lists running foreground applications and reads their menu bars so the user can pick a menu
//! item from a tree instead of typing its path by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub pid: i32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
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

/// Encodes bytes as standard RFC 4648 base64 without adding external crate dependencies.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Parses the output of `/usr/bin/lsappinfo metainfo` and `/usr/bin/lsappinfo list` into a
/// front-to-back list of foreground applications (with optional bundle path), excluding `own_pid` and PadKey itself.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn parse_lsappinfo_with_paths(
    metainfo: &str,
    list_text: &str,
    own_pid: i32,
) -> Vec<(AppInfo, Option<String>)> {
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
    struct Entry {
        asn: String,
        name: String,
        pid: Option<i32>,
        bundle_path: Option<String>,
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
                bundle_path: None,
                is_foreground: false,
            });
            continue;
        }
        if let Some(ref mut e) = current {
            if trimmed.contains("type=\"Foreground\"") {
                e.is_foreground = true;
            }
            if e.bundle_path.is_none() {
                if let Some(rest) = trimmed.strip_prefix("bundle path=\"") {
                    if let Some(end) = rest.find('"') {
                        let p = rest[..end].trim();
                        if p.ends_with(".app") {
                            e.bundle_path = Some(p.to_string());
                        }
                    }
                }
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

    let mut foreground: Vec<(String, AppInfo, Option<String>)> = entries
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
                    icon: None,
                },
                e.bundle_path,
            ))
        })
        .collect();

    foreground.sort_by_key(|(asn, info, _)| {
        let rank = order.iter().position(|a| a == asn).unwrap_or(usize::MAX);
        (rank, info.name.to_lowercase())
    });

    let mut seen_pids = std::collections::HashSet::new();
    foreground
        .into_iter()
        .filter_map(|(_, info, bpath)| {
            if seen_pids.insert(info.pid) {
                Some((info, bpath))
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
pub fn parse_lsappinfo(metainfo: &str, list_text: &str, own_pid: i32) -> Vec<AppInfo> {
    parse_lsappinfo_with_paths(metainfo, list_text, own_pid)
        .into_iter()
        .map(|(info, _)| info)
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

    #[link(name = "objc")]
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        fn objc_getClass(name: *const std::ffi::c_char) -> *mut c_void;
        fn sel_registerName(name: *const std::ffi::c_char) -> *mut c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        origin: NSPoint,
        size: NSSize,
    }

    unsafe fn cls(name: &std::ffi::CStr) -> *mut c_void {
        unsafe { objc_getClass(name.as_ptr()) }
    }

    unsafe fn sel(name: &std::ffi::CStr) -> *mut c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    /// Extracts a 32x32 PNG data URL for any `.app` bundle in-process via `NSWorkspace.sharedWorkspace.iconForFile:`.
    fn nsworkspace_icon_data_url(app_path: &str) -> Option<String> {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let res = (|| -> Option<String> {
                let msg0: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                    std::mem::transmute(objc_msgSend as *const ());
                let msg1: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> *mut c_void =
                    std::mem::transmute(objc_msgSend as *const ());
                let msg_cg: unsafe extern "C" fn(
                    *mut c_void,
                    *mut c_void,
                    *mut NSRect,
                    *mut c_void,
                    *mut c_void,
                ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
                let msg_png: unsafe extern "C" fn(
                    *mut c_void,
                    *mut c_void,
                    usize,
                    *mut c_void,
                ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
                let msg_len: unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize =
                    std::mem::transmute(objc_msgSend as *const ());
                let msg_bytes: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *const u8 =
                    std::mem::transmute(objc_msgSend as *const ());

                let ws_cls = cls(c"NSWorkspace");
                if ws_cls.is_null() {
                    return None;
                }
                let ws = msg0(ws_cls, sel(c"sharedWorkspace"));
                if ws.is_null() {
                    return None;
                }
                let cf_path = CFString::new(app_path);
                let ns_img = msg1(ws, sel(c"iconForFile:"), cf_path.as_concrete_TypeRef() as *mut c_void);
                if ns_img.is_null() {
                    return None;
                }
                let mut rect = NSRect {
                    origin: NSPoint { x: 0.0, y: 0.0 },
                    size: NSSize { width: 32.0, height: 32.0 },
                };
                let cg_img = msg_cg(
                    ns_img,
                    sel(c"CGImageForProposedRect:context:hints:"),
                    &mut rect,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                if cg_img.is_null() {
                    return None;
                }
                let rep_cls = cls(c"NSBitmapImageRep");
                let rep_alloc = msg0(rep_cls, sel(c"alloc"));
                if rep_alloc.is_null() {
                    return None;
                }
                let rep = msg1(rep_alloc, sel(c"initWithCGImage:"), cg_img);
                if rep.is_null() {
                    return None;
                }
                let dict_cls = cls(c"NSDictionary");
                let empty_dict = msg0(dict_cls, sel(c"dictionary"));
                // NSBitmapImageFileTypePNG = 4
                let data = msg_png(
                    rep,
                    sel(c"representationUsingType:properties:"),
                    4,
                    empty_dict,
                );
                if data.is_null() {
                    return None;
                }
                let len = msg_len(data, sel(c"length"));
                let ptr = msg_bytes(data, sel(c"bytes"));
                if len == 0 || ptr.is_null() {
                    return None;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                Some(format!("data:image/png;base64,{}", base64_encode(slice)))
            })();
            objc_autoreleasePoolPop(pool);
            res
        }
    }

    /// Reads the frontmost application's localized name in-process via `NSWorkspace.sharedWorkspace.frontmostApplication.localizedName`.
    fn nsworkspace_frontmost_app() -> Option<String> {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let res = (|| -> Option<String> {
                let msg0: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                    std::mem::transmute(objc_msgSend as *const ());
                let ws_cls = cls(c"NSWorkspace");
                if ws_cls.is_null() {
                    return None;
                }
                let ws = msg0(ws_cls, sel(c"sharedWorkspace"));
                if ws.is_null() {
                    return None;
                }
                let front = msg0(ws, sel(c"frontmostApplication"));
                if front.is_null() {
                    return None;
                }
                let ns_name = msg0(front, sel(c"localizedName"));
                if ns_name.is_null() {
                    return None;
                }
                let cf_str = CFString::wrap_under_get_rule(ns_name as CFStringRef);
                let name = cf_str.to_string().trim().to_string();
                if name.is_empty() {
                    None
                } else {
                    Some(name)
                }
            })();
            objc_autoreleasePoolPop(pool);
            res
        }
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
        let parsed = parse_lsappinfo_with_paths(&meta_str, &list_str, own_pid);
        let out = parsed
            .into_iter()
            .map(|(mut info, bpath)| {
                info.icon = bpath
                    .as_deref()
                    .and_then(icon_for_bundle_path)
                    .or_else(|| app_icon(&info.name));
                info
            })
            .collect();
        Ok(out)
    }

    fn icon_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, Option<String>>> {
        static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Option<String>>>> =
            std::sync::OnceLock::new();
        CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
    }

    fn resolve_icns_in_bundle(bundle: &std::path::Path) -> Option<std::path::PathBuf> {
        let res_dir = bundle.join("Contents").join("Resources");
        if !res_dir.is_dir() {
            return None;
        }
        let plist = bundle.join("Contents").join("Info.plist");
        if plist.is_file() {
            for key in ["CFBundleIconFile", "CFBundleIconName"] {
                if let Ok(out) = Command::new("/usr/libexec/PlistBuddy")
                    .args(["-c", &format!("Print :{key}"), &plist.display().to_string()])
                    .output()
                {
                    if out.status.success() {
                        let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        if !raw.is_empty() {
                            let fname = if raw.ends_with(".icns") { raw } else { format!("{raw}.icns") };
                            let candidate = res_dir.join(&fname);
                            if candidate.is_file() {
                                return Some(candidate);
                            }
                        }
                    }
                }
            }
        }
        for fallback in ["AppIcon.icns", "icon.icns"] {
            let p = res_dir.join(fallback);
            if p.is_file() {
                return Some(p);
            }
        }
        std::fs::read_dir(&res_dir).ok()?.flatten().find_map(|entry| {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("icns") {
                Some(p)
            } else {
                None
            }
        })
    }

    fn convert_icns_to_data_url(icns_path: &std::path::Path) -> Option<String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = std::env::temp_dir().join(format!("padkey-icon-{}-{n}.png", std::process::id()));
        let status = Command::new("/usr/bin/sips")
            .args([
                "-s",
                "format",
                "png",
                "-z",
                "32",
                "32",
                &icns_path.display().to_string(),
                "--out",
                &tmp.display().to_string(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .ok()?;
        if !status.success() {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
        let bytes = std::fs::read(&tmp).ok();
        let _ = std::fs::remove_file(&tmp);
        let bytes = bytes?;
        if bytes.is_empty() {
            return None;
        }
        Some(format!("data:image/png;base64,{}", base64_encode(&bytes)))
    }

    fn icon_for_bundle_path(bundle_path: &str) -> Option<String> {
        let key = format!("bundle:{bundle_path}");
        if let Some(cached) = icon_cache().lock().unwrap_or_else(|p| p.into_inner()).get(&key).cloned() {
            return cached;
        }
        // Fast in-process extraction via NSWorkspace (handles .icns, Assets.car, and bundle icons in <1ms),
        // with PlistBuddy + sips as a fallback.
        let url = nsworkspace_icon_data_url(bundle_path).or_else(|| {
            let icns = resolve_icns_in_bundle(std::path::Path::new(bundle_path));
            icns.as_deref().and_then(convert_icns_to_data_url)
        });
        icon_cache().lock().unwrap_or_else(|p| p.into_inner()).insert(key, url.clone());
        url
    }

    fn find_bundle_for_name(app_name: &str) -> Option<std::path::PathBuf> {
        let clean = app_name.trim();
        if clean.is_empty() {
            return None;
        }
        if clean.ends_with(".app") && std::path::Path::new(clean).is_dir() {
            return Some(std::path::PathBuf::from(clean));
        }
        let target_file = format!("{}.app", clean.to_lowercase());
        let roots = [
            "/Applications",
            "/System/Applications",
            "/System/Applications/Utilities",
            "/System/Library/CoreServices",
        ];
        // Direct match first (`/Applications/Safari.app`), then up to 2 subfolder levels
        // (`/Applications/CLIP STUDIO 1.5/App/CLIP STUDIO PAINT.app`).
        for root in roots {
            let root_path = std::path::Path::new(root);
            let direct = root_path.join(format!("{clean}.app"));
            if direct.is_dir() {
                return Some(direct);
            }
        }
        fn search_dir(dir: &std::path::Path, target_lower: &str, depth: usize) -> Option<std::path::PathBuf> {
            if depth == 0 {
                return None;
            }
            for entry in std::fs::read_dir(dir).ok()?.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().to_lowercase();
                if fname == target_lower {
                    return Some(p);
                }
                if !fname.ends_with(".app") {
                    if let Some(found) = search_dir(&p, target_lower, depth - 1) {
                        return Some(found);
                    }
                }
            }
            None
        }
        for root in roots {
            if let Some(found) = search_dir(std::path::Path::new(root), &target_file, 3) {
                return Some(found);
            }
        }
        // Also check running processes via lsappinfo list in case the app has a localized display name (e.g. "メモ" -> Notes.app).
        if let Ok(list_out) = Command::new("/usr/bin/lsappinfo").arg("list").output() {
            let list_str = String::from_utf8_lossy(&list_out.stdout);
            for (info, bpath) in parse_lsappinfo_with_paths("", &list_str, -1) {
                if info.name.eq_ignore_ascii_case(clean) {
                    if let Some(bp) = bpath {
                        return Some(std::path::PathBuf::from(bp));
                    }
                }
            }
        }
        None
    }

    /// Returns a 32x32 PNG data URL (`data:image/png;base64,...`) for an application name or bundle path.
    pub fn app_icon(app_name: &str) -> Option<String> {
        let key = format!("name:{}", app_name.trim().to_lowercase());
        if let Some(cached) = icon_cache().lock().unwrap_or_else(|p| p.into_inner()).get(&key).cloned() {
            return cached;
        }
        let bundle = find_bundle_for_name(app_name);
        let url = bundle
            .as_ref()
            .and_then(|b| b.to_str())
            .and_then(icon_for_bundle_path);
        icon_cache().lock().unwrap_or_else(|p| p.into_inner()).insert(key, url.clone());
        url
    }

    pub fn query_frontmost_app() -> Option<String> {
        if let Some(name) = nsworkspace_frontmost_app() {
            return Some(name);
        }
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

    pub fn query_frontmost_app() -> Option<String> {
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
                    out.push(AppInfo { pid: pid as i32, name, icon: None });
                }
            }
        }
        Ok(out)
    }

    pub fn app_icon(_app_name: &str) -> Option<String> {
        None
    }

    pub fn app_menus(_pid: i32) -> Result<Vec<MenuNode>, String> {
        Err(NOT_YET.into())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use super::*;

    const NOT_YET: &str = "この OS ではまだ一覧から選べません";

    pub fn query_frontmost_app() -> Option<String> {
        None
    }

    pub fn app_icon(_app_name: &str) -> Option<String> {
        None
    }

    pub fn running_apps() -> Result<Vec<AppInfo>, String> {
        Err(NOT_YET.into())
    }

    pub fn app_menus(_pid: i32) -> Result<Vec<MenuNode>, String> {
        Err(NOT_YET.into())
    }
}

pub use imp::{app_icon, app_menus, running_apps};

/// Returns the display name of the current frontmost application, cached for 150 ms so rapid
/// knob turns or chorded presses do not query the OS on every detent.
pub fn frontmost_app() -> Option<String> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<Option<(std::time::Instant, Option<String>)>>,
    > = std::sync::OnceLock::new();
    const TTL: std::time::Duration = std::time::Duration::from_millis(150);

    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(None));
    let now = std::time::Instant::now();
    if let Some((at, ref cached)) = *cache.lock().unwrap_or_else(|p| p.into_inner()) {
        if now.saturating_duration_since(at) < TTL {
            return cached.clone();
        }
    }
    let fresh = imp::query_frontmost_app();
    *cache.lock().unwrap_or_else(|p| p.into_inner()) = Some((now, fresh.clone()));
    fresh
}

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
                AppInfo { pid: 1234, name: "メモ".into(), icon: None },
                AppInfo { pid: 660, name: "Finder".into(), icon: None },
            ]
        );
        assert_eq!(base64_encode(b"PadKey"), "UGFkS2V5");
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

    #[cfg(target_os = "macos")]
    #[test]
    fn nsworkspace_extracts_icons_and_frontmost_app_in_process() {
        let t0 = std::time::Instant::now();
        let finder_icon = app_icon("Finder");
        let csp_icon = app_icon("CLIP STUDIO PAINT");
        let ps_icon = app_icon("Adobe Photoshop 2026");
        let front = frontmost_app();
        println!(
            "NSWorkspace icon & frontmost in {:?}: front={:?}, finder={}, csp={}, ps={}",
            t0.elapsed(),
            front,
            finder_icon.as_deref().map(str::len).unwrap_or(0),
            csp_icon.as_deref().map(str::len).unwrap_or(0),
            ps_icon.as_deref().map(str::len).unwrap_or(0),
        );
        assert!(finder_icon.as_deref().unwrap_or("").starts_with("data:image/png;base64,"));
        assert!(csp_icon.as_deref().unwrap_or("").starts_with("data:image/png;base64,"));
        assert!(ps_icon.as_deref().unwrap_or("").starts_with("data:image/png;base64,"));
        assert!(front.is_some());
    }
}
