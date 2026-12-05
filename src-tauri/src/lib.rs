mod actions;
mod config;
mod engine;
mod keymap;
mod layouts;
mod menus;
mod midi;
mod modtap;
mod runtime;
mod sender;

use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, RunEvent, State, WindowEvent};

use config::{Binding, Config, Instance, Profile};
use runtime::{Runtime, Shared};

const MENU_EXPORT_CONFIG: &str = "export_config";
const MENU_IMPORT_CONFIG: &str = "import_config";
const TRAY_EXPORT_CONFIG: &str = "tray_export_config";
const TRAY_IMPORT_CONFIG: &str = "tray_import_config";
const MENU_EXPORT_PROFILES: &str = "export_profiles";
const MENU_IMPORT_PROFILES: &str = "import_profiles";
const MENU_TOGGLE_LOG: &str = "toggle_log";
#[cfg(not(target_os = "macos"))]
const MENU_QUIT: &str = "file_quit";
const TRAY_OPEN: &str = "tray_open";
const TRAY_AUTOSTART: &str = "tray_autostart";
#[cfg(target_os = "macos")]
const TRAY_SHOW_IN_DOCK: &str = "tray_show_in_dock";
const TRAY_QUIT: &str = "tray_quit";
#[cfg(target_os = "macos")]
const TRAY_SETTINGS: &str = "tray_settings";
const IMPORT_CONFIRM_MESSAGE: &str = "今の設定 (割り当て・登録した機器・長押しの長さ) はすべて置き換わります。読み込みますか? 今の設定は config.json.bak に残ります。";
const IMPORT_PROFILES_CONFIRM_MESSAGE: &str = "選択したファイルのプロファイルを読み込みます。同じアプリのプロファイルがある場合は上書きされます (登録した機器やほかのプロファイルはそのまま残ります)。読み込みますか? 今の設定は config.json.bak に残ります。";

struct AutostartMenuItem(CheckMenuItem<tauri::Wry>);
#[cfg(target_os = "macos")]
struct ShowInDockMenuItem(CheckMenuItem<tauri::Wry>);

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigReplacedEvent {
    config: Config,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigIoEvent {
    log: Option<String>,
    error: Option<String>,
}

/// The current list of MIDI input ports (the window also receives `ports` events on change).
#[tauri::command]
fn midi_ports(state: State<'_, Arc<midi::MidiState>>) -> Vec<midi::PortInfo> {
    state.ports()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigView {
    config: Config,
    path: String,
    /// Set when the file on disk could not be read (it is left untouched until the next change).
    problem: Option<String>,
}

struct LoadProblem(Option<String>);

#[tauri::command]
fn get_config(shared: State<'_, Arc<Shared>>, problem: State<'_, LoadProblem>) -> ConfigView {
    let rt = shared.rt.lock().unwrap_or_else(|p| p.into_inner());
    ConfigView {
        config: rt.config.clone(),
        path: rt.path().display().to_string(),
        problem: problem.0.clone(),
    }
}

#[tauri::command]
fn set_binding(
    shared: State<'_, Arc<Shared>>,
    profile: Option<String>,
    key: String,
    binding: Option<Binding>,
) -> Result<Config, String> {
    shared.set_binding(profile, key, binding)
}

#[tauri::command]
fn set_profiles(shared: State<'_, Arc<Shared>>, profiles: Vec<Profile>) -> Result<Config, String> {
    shared.set_profiles(profiles)
}

#[tauri::command]
fn set_devices(shared: State<'_, Arc<Shared>>, devices: Vec<Instance>) -> Result<Config, String> {
    shared.set_devices(devices)
}

/// Small JSON kept in the public repository; edited by hand on each release (owner 12-03).
/// Shape: `{"format":"padkey-latest","version":"0.2.0","url":"https://<shop>.booth.pm/items/<id>"}`.
const LATEST_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/smememe/padkey/main/latest.json";
const LATEST_MANIFEST_FORMAT: &str = "padkey-latest";
/// Page opened when the manifest gives no usable URL.
const RELEASES_PAGE_URL: &str = "https://github.com/smememe/padkey/releases";
/// note article opened by 「作者を支援する」. Empty until the article is published: the link stays hidden.
const SUPPORT_URL: &str = "";
const HELP_URL: &str = "https://github.com/smememe/padkey#readme";
const ISSUES_URL: &str = "https://github.com/smememe/padkey/issues/new/choose";
const COPYRIGHT: &str = "© 2026 Smeagol Kobayashi\nPolyForm Shield 1.0.0";
const MENU_HELP: &str = "help_usage";
const MENU_REPORT_BUG: &str = "help_report_bug";

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppSettings {
    autostart: bool,
    show_in_dock: bool,
    is_macos: bool,
    version: String,
    /// note article for 「作者を支援する」; empty hides the link.
    support_url: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    current: String,
    latest: Option<String>,
    has_update: bool,
    url: String,
}

fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Whether the app may open this URL in the browser: the GitHub repository, a BOOTH page, or note.
fn is_allowed_external_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('@') || host.contains(':') {
        return false;
    }
    let github = host == "github.com" && rest.starts_with("github.com/smememe/padkey");
    let booth = host == "booth.pm" || host.ends_with(".booth.pm");
    let note = host == "note.com";
    github || booth || note
}

/// Turns the manifest body into the update state for `current`.
fn parse_latest_manifest(body: &str, current: &str) -> Result<UpdateInfo, String> {
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("最新版の情報の形式が正しくありません: {e}"))?;
    if json.get("format").and_then(|v| v.as_str()) != Some(LATEST_MANIFEST_FORMAT) {
        return Err("最新版の情報の形式が正しくありません (format)".into());
    }
    let version = json
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| parse_semver(v).is_some())
        .ok_or("最新のバージョン番号を読み取れませんでした")?;
    let url = json
        .get("url")
        .and_then(|v| v.as_str())
        .filter(|u| is_allowed_external_url(u))
        .unwrap_or(RELEASES_PAGE_URL)
        .to_string();
    Ok(UpdateInfo {
        current: current.to_string(),
        latest: Some(format!("v{}", version.trim_start_matches(['v', 'V']))),
        has_update: is_newer_version(current, version),
        url,
    })
}

fn fetch_latest_release() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let curl = if cfg!(target_os = "macos") {
        "/usr/bin/curl"
    } else {
        "curl"
    };
    let mut cmd = std::process::Command::new(curl);
    cmd.args([
        "-sS",
        "-L",
        "--max-time",
        "8",
        "-w",
        "\n%{http_code}",
        "-H",
        &format!("User-Agent: PadKey/{current}"),
        LATEST_MANIFEST_URL,
    ]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("アップデートを確認できませんでした: {e}"))?;
    if !output.status.success() {
        return Err(
            "アップデートの情報に接続できませんでした (ネットワーク接続を確かめてください)".into(),
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, status_str) = text.rsplit_once('\n').unwrap_or((text.as_ref(), ""));
    let status = status_str.trim().parse::<u16>().unwrap_or(0);
    if status == 404 {
        // Not published yet (the repository is still private or latest.json is missing).
        return Ok(UpdateInfo {
            current,
            latest: None,
            has_update: false,
            url: RELEASES_PAGE_URL.into(),
        });
    }
    if !(200..300).contains(&status) {
        return Err(format!(
            "アップデートを確認できませんでした (HTTP {status})"
        ));
    }
    parse_latest_manifest(body, &current)
}

#[tauri::command]
async fn check_update() -> Result<UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(fetch_latest_release)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_release_url(url: String) -> Result<(), String> {
    if !is_allowed_external_url(&url) {
        return Err("許可されていない URL です".into());
    }
    sender::open_target(&url)
}

/// Set by the tray's 「設定…」; taken (and cleared) by the page, so the request survives a window recreate.
static OPEN_SETTINGS_PENDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn take_open_settings() -> bool {
    OPEN_SETTINGS_PENDING.swap(false, std::sync::atomic::Ordering::SeqCst)
}

#[tauri::command]
fn get_app_settings(app: tauri::AppHandle, shared: State<'_, Arc<Shared>>) -> AppSettings {
    use tauri_plugin_autostart::ManagerExt;
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    let show_in_dock = shared
        .rt
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .config
        .show_in_dock;
    AppSettings {
        autostart,
        show_in_dock,
        is_macos: cfg!(target_os = "macos"),
        version: env!("CARGO_PKG_VERSION").to_string(),
        support_url: SUPPORT_URL.to_string(),
    }
}

#[tauri::command]
fn set_autostart(app: tauri::AppHandle, on: bool) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    let res = if on {
        manager.enable()
    } else {
        manager.disable()
    };
    if let Err(e) = res {
        let msg = format!("ログイン時の起動を切り替えられませんでした: {e}");
        eprintln!("PadKey: {msg}");
        return Err(msg);
    }
    let next_enabled = manager.is_enabled().unwrap_or(on);
    if let Some(item) = app.try_state::<AutostartMenuItem>() {
        let _ = item.0.set_checked(next_enabled);
    }
    Ok(next_enabled)
}

#[tauri::command]
fn set_show_in_dock(
    app: tauri::AppHandle,
    shared: State<'_, Arc<Shared>>,
    on: bool,
) -> Result<Config, String> {
    #[cfg(target_os = "macos")]
    {
        let next = shared.set_show_in_dock(on)?;
        apply_dock_policy(&app, next.show_in_dock);
        if next.show_in_dock
            && let Some(w) = app.get_webview_window("main")
            && w.is_visible().unwrap_or(false)
        {
            show_main_window(&app);
        }
        Ok(next)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, on);
        Ok(shared
            .rt
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .config
            .clone())
    }
}

#[tauri::command]
fn set_long_press_ms(shared: State<'_, Arc<Shared>>, ms: u32) -> Result<Config, String> {
    shared.set_long_press_ms(ms)
}

/// Lets the user choose an application from the Applications / Program Files folder for an app-specific profile.
#[tauri::command]
async fn pick_app(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let dir = if cfg!(target_os = "macos") {
        "/Applications"
    } else if cfg!(target_os = "windows") {
        r"C:\Program Files"
    } else {
        ""
    };
    let mut dialog = app
        .dialog()
        .file()
        .set_title("プロファイルを作るアプリを選ぶ");
    if !dir.is_empty() {
        dialog = dialog.set_directory(dir);
    }
    #[cfg(target_os = "windows")]
    {
        dialog = dialog.add_filter("アプリケーション", &["exe"]);
    }
    let path = dialog
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())?;
    menus::app_name_from_path(&path)
}

/// Lets the user choose an application or file for an "open" action. None when cancelled.
#[tauri::command]
async fn pick_path(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let dir = if cfg!(target_os = "macos") {
        "/Applications"
    } else {
        ""
    };
    let mut dialog = app.dialog().file().set_title("開くアプリかファイルを選ぶ");
    if !dir.is_empty() {
        dialog = dialog.set_directory(dir);
    }
    dialog
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// Parses and validates an imported settings JSON string.
fn parse_imported_config(text: &str, display_path: &str) -> Result<Config, String> {
    let raw: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("設定ファイルの形が正しくありません ({display_path}): {e}"))?;
    let fmt = raw.get("format").and_then(|v| v.as_str());
    if fmt == Some(config::PROFILE_FORMAT) {
        return Err(
            "これはプロファイルのファイルです。「プロファイルを読み込む…」から読み込んでください"
                .into(),
        );
    }
    if fmt != Some(config::FORMAT) {
        return Err("PadKey の設定ファイルではありません".into());
    }
    if let Some(ver) = raw.get("version").and_then(|v| v.as_u64()) {
        if ver > config::VERSION as u64 {
            return Err(format!("設定ファイルの形式が新しすぎます (version {ver})"));
        }
        if ver != config::VERSION as u64 {
            return Err(format!(
                "この版の設定ファイルには対応していません (version: {ver})"
            ));
        }
    }
    let next: Config = serde_json::from_str(text)
        .map_err(|e| format!("設定ファイルの形が正しくありません ({display_path}): {e}"))?;
    next.validate()?;
    Ok(next)
}

/// Parses and validates an imported profile bundle JSON string.
fn parse_imported_profiles(
    text: &str,
    display_path: &str,
) -> Result<config::ProfileBundle, String> {
    let raw: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("プロファイルファイルの形が正しくありません ({display_path}): {e}"))?;
    let fmt = raw.get("format").and_then(|v| v.as_str());
    if fmt == Some(config::FORMAT) {
        return Err(
            "これは設定全体のファイルです。「設定を読み込む…」から読み込んでください".into(),
        );
    }
    if fmt != Some(config::PROFILE_FORMAT) {
        return Err("PadKey のプロファイルファイルではありません".into());
    }
    if let Some(ver) = raw.get("version").and_then(|v| v.as_u64()) {
        if ver > config::VERSION as u64 {
            return Err(format!(
                "プロファイルファイルの形式が新しすぎます (version {ver})"
            ));
        }
        if ver != config::VERSION as u64 {
            return Err(format!(
                "この版のプロファイルファイルには対応していません (version: {ver})"
            ));
        }
    }
    let bundle: config::ProfileBundle = serde_json::from_str(text)
        .map_err(|e| format!("プロファイルファイルの形が正しくありません ({display_path}): {e}"))?;
    bundle.validate()?;
    Ok(bundle)
}

fn backup_current_config(shared: &Shared) -> Result<(), String> {
    let rt = shared.rt.lock().unwrap_or_else(|p| p.into_inner());
    let cur_path = rt.path().clone();
    let bak_path = cur_path.with_extension("json.bak");
    if cur_path.exists() {
        if let Some(dir) = bak_path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("設定フォルダを作れませんでした ({}): {e}", dir.display()))?;
        }
        std::fs::copy(&cur_path, &bak_path).map_err(|e| {
            format!(
                "今の設定をバックアップできませんでした ({}): {e}",
                bak_path.display()
            )
        })?;
    } else {
        config::save(&bak_path, &rt.config).map_err(|e| {
            format!(
                "今の設定をバックアップできませんでした ({}): {e}",
                bak_path.display()
            )
        })?;
    }
    Ok(())
}

/// Reads, validates, backs up (`config.json.bak`), and replaces the current configuration.
fn import_config_from_path(shared: &Shared, src: &std::path::Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(src)
        .map_err(|e| format!("設定ファイルを読めませんでした ({}): {e}", src.display()))?;
    let next = parse_imported_config(&text, &src.display().to_string())?;
    backup_current_config(shared)?;
    shared.replace_config(next)
}

/// Reads, validates, backs up (`config.json.bak`), and merges imported profiles into the current configuration.
fn import_profiles_from_path(
    shared: &Shared,
    src: &std::path::Path,
) -> Result<(Config, usize), String> {
    let text = std::fs::read_to_string(src).map_err(|e| {
        format!(
            "プロファイルファイルを読めませんでした ({}): {e}",
            src.display()
        )
    })?;
    let bundle = parse_imported_profiles(&text, &src.display().to_string())?;
    let count = bundle.profiles.len();
    backup_current_config(shared)?;
    let existing = {
        let rt = shared.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.config.profiles.clone()
    };
    let merged = config::merge_profiles(&existing, bundle.profiles);
    let next_cfg = shared.set_profiles(merged)?;
    Ok((next_cfg, count))
}

fn sanitize_filename(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = s.trim();
    if trimmed.is_empty() {
        "profile".into()
    } else {
        trimmed.to_string()
    }
}

/// Exports one profile (when `profile_id` is `Some`) or all profiles (`None`) to a JSON file chosen by the user.
fn run_export_profiles(
    app: &tauri::AppHandle,
    shared: &Shared,
    profile_id: Option<String>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let date = today_yyyymmdd();
    let (selected_profiles, default_name, title) = {
        let rt = shared.rt.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(id) = profile_id {
            let p = rt
                .config
                .profile(&id)
                .ok_or_else(|| format!("プロファイルが見つかりません ({id})"))?
                .clone();
            let fname = format!("padkey-profile-{}-{date}.json", sanitize_filename(&p.name));
            (vec![p], fname, "プロファイルを書き出す")
        } else {
            (
                rt.config.profiles.clone(),
                format!("padkey-profiles-{date}.json"),
                "すべてのプロファイルを書き出す",
            )
        }
    };
    let picked = app
        .dialog()
        .file()
        .set_title(title)
        .set_file_name(&default_name)
        .add_filter("JSON", &["json"])
        .blocking_save_file()
        .and_then(|p| p.into_path().ok());
    let Some(dest) = picked else { return Ok(None) };
    let bundle = config::ProfileBundle::new(selected_profiles);
    bundle.validate()?;
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("フォルダを作れませんでした ({}): {e}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(&bundle)
        .map_err(|e| format!("プロファイルを書き出せませんでした: {e}"))?;
    std::fs::write(&dest, json + "\n").map_err(|e| {
        format!(
            "プロファイルを保存できませんでした ({}): {e}",
            dest.display()
        )
    })?;
    Ok(Some(dest.display().to_string()))
}

/// Imports profiles from a JSON file chosen by the user after confirmation, validation and backup.
fn run_import_profiles(app: &tauri::AppHandle, shared: &Shared) -> Result<Option<Config>, String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let picked = app
        .dialog()
        .file()
        .set_title("読み込むプロファイルファイルを選ぶ")
        .add_filter("JSON", &["json"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok());
    let Some(src) = picked else { return Ok(None) };
    let confirmed = app
        .dialog()
        .message(IMPORT_PROFILES_CONFIRM_MESSAGE)
        .title("プロファイルを読み込む")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "読み込む".into(),
            "キャンセル".into(),
        ))
        .blocking_show();
    if !confirmed {
        return Ok(None);
    }
    let (next, count) = import_profiles_from_path(shared, &src)?;
    let _ = app.emit(
        "config-replaced",
        ConfigReplacedEvent {
            config: next.clone(),
        },
    );
    let _ = app.emit(
        "config-io",
        ConfigIoEvent {
            log: Some(format!("プロファイル {count} 件を読み込みました")),
            error: None,
        },
    );
    Ok(Some(next))
}

/// Formats a Unix timestamp (seconds) as `YYYYMMDD` in JST (UTC+9) using Howard Hinnant's civil-from-days algorithm.
fn format_date_yyyymmdd(unix_secs: i64) -> String {
    let local_secs = unix_secs + 9 * 3600;
    let z = local_secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}{m:02}{d:02}")
}

fn today_yyyymmdd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_date_yyyymmdd(secs)
}

/// Exports the current settings to a JSON file chosen by the user. `None` when cancelled.
fn run_export_config(app: &tauri::AppHandle, shared: &Shared) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let default_name = format!("padkey-config-{}.json", today_yyyymmdd());
    let picked = app
        .dialog()
        .file()
        .set_title("設定を書き出す")
        .set_file_name(&default_name)
        .add_filter("JSON", &["json"])
        .blocking_save_file()
        .and_then(|p| p.into_path().ok());
    let Some(dest) = picked else { return Ok(None) };
    let cfg = {
        let rt = shared.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.config.clone()
    };
    config::save(&dest, &cfg)?;
    Ok(Some(dest.display().to_string()))
}

/// Imports settings from a JSON file chosen by the user after confirmation, validation and backup. `None` when cancelled.
fn run_import_config(app: &tauri::AppHandle, shared: &Shared) -> Result<Option<Config>, String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let picked = app
        .dialog()
        .file()
        .set_title("読み込む設定ファイルを選ぶ")
        .add_filter("JSON", &["json"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok());
    let Some(src) = picked else { return Ok(None) };
    let confirmed = app
        .dialog()
        .message(IMPORT_CONFIRM_MESSAGE)
        .title("設定を読み込む")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "読み込む".into(),
            "キャンセル".into(),
        ))
        .blocking_show();
    if !confirmed {
        return Ok(None);
    }
    let next = import_config_from_path(shared, &src)?;
    apply_dock_policy(app, next.show_in_dock);
    let _ = app.emit(
        "config-replaced",
        ConfigReplacedEvent {
            config: next.clone(),
        },
    );
    Ok(Some(next))
}

#[tauri::command]
async fn export_config(
    app: tauri::AppHandle,
    shared: State<'_, Arc<Shared>>,
) -> Result<Option<String>, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || run_export_config(&app, &shared))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn import_config(
    app: tauri::AppHandle,
    shared: State<'_, Arc<Shared>>,
) -> Result<Option<Config>, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || run_import_config(&app, &shared))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_profiles(
    app: tauri::AppHandle,
    shared: State<'_, Arc<Shared>>,
    profile_id: Option<String>,
) -> Result<Option<String>, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || run_export_profiles(&app, &shared, profile_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn import_profiles(
    app: tauri::AppHandle,
    shared: State<'_, Arc<Shared>>,
) -> Result<Option<Config>, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || run_import_profiles(&app, &shared))
        .await
        .map_err(|e| e.to_string())?
}

/// Lists running foreground applications (excluding PadKey itself) for the menu picker.
#[tauri::command]
async fn running_apps() -> Result<Vec<menus::AppInfo>, String> {
    tauri::async_runtime::spawn_blocking(menus::running_apps)
        .await
        .map_err(|e| e.to_string())?
}

/// Reads the menu bar tree of a running application by its process ID.
#[tauri::command]
async fn app_menus(pid: i32) -> Result<Vec<menus::MenuNode>, String> {
    tauri::async_runtime::spawn_blocking(move || menus::app_menus(pid))
        .await
        .map_err(|e| e.to_string())?
}

/// Returns a 32x32 PNG data URL for an application's official icon.
#[tauri::command]
async fn app_icon(name: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || menus::app_icon(&name))
        .await
        .ok()
        .flatten()
}

fn build_about_item<R: tauri::Runtime>(
    handle: &tauri::AppHandle<R>,
) -> tauri::Result<PredefinedMenuItem<R>> {
    PredefinedMenuItem::about(
        handle,
        Some("PadKey について"),
        Some(tauri::menu::AboutMetadata {
            name: Some("PadKey".into()),
            version: Some(env!("CARGO_PKG_VERSION").into()),
            copyright: Some(COPYRIGHT.into()),
            authors: Some(vec!["Smeagol Kobayashi".into()]),
            license: Some("PolyForm Shield 1.0.0".into()),
            website: Some(HELP_URL.into()),
            ..Default::default()
        }),
    )
}

fn build_menu<R: tauri::Runtime>(handle: &tauri::AppHandle<R>) -> tauri::Result<Menu<R>> {
    let export_item = MenuItem::with_id(
        handle,
        MENU_EXPORT_CONFIG,
        "設定を書き出す…",
        true,
        None::<&str>,
    )?;
    let import_item = MenuItem::with_id(
        handle,
        MENU_IMPORT_CONFIG,
        "設定を読み込む…",
        true,
        None::<&str>,
    )?;
    let export_prof_item = MenuItem::with_id(
        handle,
        MENU_EXPORT_PROFILES,
        "すべてのプロファイルを書き出す…",
        true,
        None::<&str>,
    )?;
    let import_prof_item = MenuItem::with_id(
        handle,
        MENU_IMPORT_PROFILES,
        "プロファイルを読み込む…",
        true,
        None::<&str>,
    )?;
    let toggle_log_item = MenuItem::with_id(
        handle,
        MENU_TOGGLE_LOG,
        "受信ログを表示 / 隠す",
        true,
        Some("CmdOrCtrl+L"),
    )?;

    #[cfg(not(target_os = "macos"))]
    {
        let quit_item = MenuItem::with_id(handle, MENU_QUIT, "終了", true, None::<&str>)?;
        let file_menu = Submenu::with_items(
            handle,
            "ファイル",
            true,
            &[
                &export_item,
                &import_item,
                &PredefinedMenuItem::separator(handle)?,
                &export_prof_item,
                &import_prof_item,
                &PredefinedMenuItem::separator(handle)?,
                &toggle_log_item,
                &PredefinedMenuItem::separator(handle)?,
                &quit_item,
            ],
        )?;
        let help_item =
            MenuItem::with_id(handle, MENU_HELP, "PadKey の使い方", true, None::<&str>)?;
        let report_item =
            MenuItem::with_id(handle, MENU_REPORT_BUG, "不具合を報告…", true, None::<&str>)?;
        let about_item = build_about_item(handle)?;
        let help_menu = Submenu::with_items(
            handle,
            "ヘルプ",
            true,
            &[
                &help_item,
                &report_item,
                &PredefinedMenuItem::separator(handle)?,
                &about_item,
            ],
        )?;
        Menu::with_items(handle, &[&file_menu, &help_menu])
    }

    #[cfg(target_os = "macos")]
    {
        let menu = Menu::default(handle)?;
        attach_about_and_help(handle, &menu)?;
        // If a File submenu already exists in the default menu, prepend our items to it; otherwise insert a "ファイル" submenu.
        let mut attached = false;
        for item in menu.items()? {
            if let tauri::menu::MenuItemKind::Submenu(sub) = item {
                let text = sub.text().unwrap_or_default();
                if text == "File" || text == "ファイル" {
                    let _ = sub.set_text("ファイル");
                    sub.insert(&PredefinedMenuItem::separator(handle)?, 0)?;
                    sub.insert(&toggle_log_item, 0)?;
                    sub.insert(&PredefinedMenuItem::separator(handle)?, 0)?;
                    sub.insert(&import_prof_item, 0)?;
                    sub.insert(&export_prof_item, 0)?;
                    sub.insert(&PredefinedMenuItem::separator(handle)?, 0)?;
                    sub.insert(&import_item, 0)?;
                    sub.insert(&export_item, 0)?;
                    attached = true;
                    break;
                }
            }
        }
        if !attached {
            let file_menu = Submenu::with_items(
                handle,
                "ファイル",
                true,
                &[
                    &export_item,
                    &import_item,
                    &PredefinedMenuItem::separator(handle)?,
                    &export_prof_item,
                    &import_prof_item,
                    &PredefinedMenuItem::separator(handle)?,
                    &toggle_log_item,
                    &PredefinedMenuItem::separator(handle)?,
                    &PredefinedMenuItem::close_window(handle, None)?,
                ],
            )?;
            menu.insert(&file_menu, 1)?;
        }
        Ok(menu)
    }
}

/// Replaces the default About item (to show the copyright) and fills the Help menu on macOS.
#[cfg(target_os = "macos")]
fn attach_about_and_help<R: tauri::Runtime>(
    handle: &tauri::AppHandle<R>,
    menu: &Menu<R>,
) -> tauri::Result<()> {
    let about = build_about_item(handle)?;
    let help_item = MenuItem::with_id(handle, MENU_HELP, "PadKey の使い方", true, None::<&str>)?;
    let report_item =
        MenuItem::with_id(handle, MENU_REPORT_BUG, "不具合を報告…", true, None::<&str>)?;
    let mut help_menu = None;
    for (i, item) in menu.items()?.into_iter().enumerate() {
        let tauri::menu::MenuItemKind::Submenu(sub) = item else {
            continue;
        };
        let text = sub.text().unwrap_or_default();
        // On macOS the first submenu is the app menu, whose first item is About.
        if i == 0 {
            if !sub.items()?.is_empty() {
                sub.remove_at(0)?;
            }
            sub.insert(&about, 0)?;
        }
        if text == "Help" || text == "ヘルプ" {
            help_menu = Some(sub);
        }
    }
    let help_menu = match help_menu {
        Some(sub) => sub,
        None => {
            let sub = Submenu::new(handle, "ヘルプ", true)?;
            menu.append(&sub)?;
            sub
        }
    };
    help_menu.set_text("ヘルプ")?;
    help_menu.append(&help_item)?;
    help_menu.append(&report_item)?;
    Ok(())
}

#[cfg(target_os = "windows")]
const DIAG_LOG_MAX_BYTES: usize = 64 * 1024;

#[cfg(target_os = "windows")]
static DIAG_LOG_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

#[cfg(target_os = "windows")]
fn init_diag_log(path: std::path::PathBuf) {
    let _ = DIAG_LOG_PATH.set(path);
    diag_log("startup");
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown".into());
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("(non-string panic)");
        diag_log(&format!("panic at {loc}: {msg}"));
        prev(info);
    }));
}

#[cfg(target_os = "windows")]
fn diag_log(event: &str) {
    if let Some(path) = DIAG_LOG_PATH.get() {
        append_diag_log(path, event, DIAG_LOG_MAX_BYTES);
    }
}

/// Appends one timestamped lifecycle line to a size-bounded diagnostic log file.
/// Never logs user input, keystrokes, or configuration secrets.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn append_diag_log(path: &std::path::Path, event: &str, max_bytes: usize) {
    use std::io::Write;
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    let _guard = LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|p| p.into_inner());

    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let clean = event.replace(['\r', '\n'], " ");
    let entry = format!("[{secs}] {clean}\n");

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let existing = std::fs::read(path).unwrap_or_default();
    if existing.len() + entry.len() > max_bytes && max_bytes > entry.len() {
        // Keep the newest half of the log (aligned to a line boundary).
        let keep_target = max_bytes / 2;
        let start = existing.len().saturating_sub(keep_target);
        let cut = existing[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|i| start + i + 1)
            .unwrap_or(existing.len());
        let mut trimmed = Vec::with_capacity(existing.len() - cut + entry.len());
        trimmed.extend_from_slice(&existing[cut..]);
        trimmed.extend_from_slice(entry.as_bytes());
        let _ = std::fs::write(path, trimmed);
    } else if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(entry.as_bytes());
    }
}

/// Returns a clamped `(x, y)` position if the window's title bar / body has drifted off-screen
/// (for example after unplugging a display or changing DPI scale while hidden); returns `None`
/// when the window is already comfortably reachable inside the work area.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn clamp_window_position(
    pos: (i32, i32),
    size: (u32, u32),
    work_pos: (i32, i32),
    work_size: (u32, u32),
) -> Option<(i32, i32)> {
    const MIN_VISIBLE_X: i32 = 80;
    const MIN_VISIBLE_Y: i32 = 40;

    let (x, y) = pos;
    let w = size.0 as i32;
    let h = size.1 as i32;
    let (wx, wy) = work_pos;
    let ww = work_size.0 as i32;
    let wh = work_size.1 as i32;
    if ww <= 0 || wh <= 0 || w <= 0 || h <= 0 {
        return None;
    }

    let title_above_top = y < wy;
    let title_below_bottom = y > wy + wh - MIN_VISIBLE_Y;
    let off_left = x + w < wx + MIN_VISIBLE_X;
    let off_right = x > wx + ww - MIN_VISIBLE_X;
    if !title_above_top && !title_below_bottom && !off_left && !off_right {
        return None;
    }

    let max_x = wx + (ww - w).max(0);
    let max_y = wy + (wh - h).max(0);
    let new_x = x.clamp(wx, max_x);
    let new_y = y.clamp(wy, max_y);
    if (new_x, new_y) == (x, y) {
        None
    } else {
        Some((new_x, new_y))
    }
}

#[cfg(target_os = "windows")]
fn ensure_window_on_screen(w: &tauri::WebviewWindow) {
    let Ok(pos) = w.outer_position() else {
        return;
    };
    let Ok(size) = w.outer_size() else {
        return;
    };
    let monitor = w
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| w.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let area = monitor.work_area();
    if let Some((nx, ny)) = clamp_window_position(
        (pos.x, pos.y),
        (size.width, size.height),
        (area.position.x, area.position.y),
        (area.size.width, area.size.height),
    ) {
        diag_log(&format!(
            "clamp_window ({},{}) -> ({nx},{ny}) size={}x{} work=({},{}) {}x{}",
            pos.x,
            pos.y,
            size.width,
            size.height,
            area.position.x,
            area.position.y,
            area.size.width,
            area.size.height
        ));
        let _ = w.set_position(tauri::PhysicalPosition::new(nx, ny));
    }
}

const RECREATE_MAX_CONSECUTIVE_FAILURES: u32 = 3;
const RECREATE_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(5);

struct RecreateLimiter {
    in_progress: bool,
    consecutive_failures: u32,
    last_failure: Option<std::time::Instant>,
}

impl RecreateLimiter {
    fn new() -> Self {
        Self {
            in_progress: false,
            consecutive_failures: 0,
            last_failure: None,
        }
    }

    fn try_begin(&mut self, now: std::time::Instant) -> bool {
        if self.in_progress || self.consecutive_failures >= RECREATE_MAX_CONSECUTIVE_FAILURES {
            return false;
        }
        if let Some(last) = self.last_failure
            && now.saturating_duration_since(last) < RECREATE_COOLDOWN
        {
            return false;
        }
        self.in_progress = true;
        true
    }

    fn finish_success(&mut self) {
        self.in_progress = false;
        self.consecutive_failures = 0;
        self.last_failure = None;
    }

    fn finish_failure(&mut self, now: std::time::Instant) {
        self.in_progress = false;
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.last_failure = Some(now);
    }
}

fn recreate_limiter() -> &'static std::sync::Mutex<RecreateLimiter> {
    static LIMITER: std::sync::OnceLock<std::sync::Mutex<RecreateLimiter>> =
        std::sync::OnceLock::new();
    LIMITER.get_or_init(|| std::sync::Mutex::new(RecreateLimiter::new()))
}

const DEFAULT_WINDOW_WIDTH: f64 = 1280.0;
const DEFAULT_WINDOW_HEIGHT: f64 = 800.0;

/// Returns a smaller logical inner size only when the default `1280x800` window plus its OS frame
/// would exceed the monitor's logical work area (e.g. 1920x1080 at 150% Windows scaling).
/// Returns `None` when the default size fits cleanly.
fn fit_window_size_to_work_area(
    desired: (f64, f64),
    work_area_logical: (f64, f64),
    frame_overhead: (f64, f64),
) -> Option<(f64, f64)> {
    let max_w = (work_area_logical.0 - frame_overhead.0).max(320.0);
    let max_h = (work_area_logical.1 - frame_overhead.1).max(320.0);
    let w = desired.0.min(max_w).floor();
    let h = desired.1.min(max_h).floor();
    if w < desired.0 - 0.5 || h < desired.1 - 0.5 {
        Some((w, h))
    } else {
        None
    }
}

fn fit_window_to_monitor(w: &tauri::WebviewWindow) {
    let monitor = w
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| w.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale_factor().max(1.0);
    let wa = monitor.work_area();
    let wa_logical = (wa.size.width as f64 / scale, wa.size.height as f64 / scale);
    let frame_overhead = match (w.outer_size(), w.inner_size()) {
        (Ok(outer), Ok(inner)) => (
            outer.width.saturating_sub(inner.width) as f64 / scale,
            outer.height.saturating_sub(inner.height) as f64 / scale,
        ),
        _ => (0.0, 0.0),
    };
    // Shrink to fit, or grow back to the default once there is room again (e.g. moved to a bigger monitor).
    let (nw, nh) = fit_window_size_to_work_area(
        (DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT),
        wa_logical,
        frame_overhead,
    )
    .unwrap_or((DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT));
    let current = w
        .inner_size()
        .ok()
        .map(|s| (s.width as f64 / scale, s.height as f64 / scale));
    if needs_resize(current, (nw, nh)) {
        let _ = w.set_size(tauri::LogicalSize::new(nw, nh));
    }
}

/// True when the window's logical inner size differs from `target` (or is unknown).
fn needs_resize(current: Option<(f64, f64)>, target: (f64, f64)) -> bool {
    match current {
        Some((cw, ch)) => (cw - target.0).abs() > 1.0 || (ch - target.1).abs() > 1.0,
        None => true,
    }
}

fn configure_main_window(w: &tauri::WebviewWindow) {
    // Match the dark UI: dark native title bar (and menu bar) on Windows.
    #[cfg(target_os = "windows")]
    let _ = w.set_theme(Some(tauri::Theme::Dark));
    fit_window_to_monitor(w);
}

fn recreate_main_window(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    {
        let mut limiter = recreate_limiter().lock().unwrap_or_else(|p| p.into_inner());
        if !limiter.try_begin(std::time::Instant::now()) {
            return None;
        }
    }

    let cfg = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .or_else(|| app.config().app.windows.first());
    let built = match cfg {
        Some(c) => tauri::WebviewWindowBuilder::from_config(app, c).and_then(|b| b.build()),
        None => tauri::WebviewWindowBuilder::new(
            app,
            "main",
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title("PadKey")
        .inner_size(1280.0, 800.0)
        .resizable(false)
        .maximizable(false)
        .fullscreen(false)
        .build(),
    };

    match built {
        Ok(w) => {
            #[cfg(not(target_os = "macos"))]
            if let Ok(menu) = build_menu(app) {
                let _ = w.set_menu(menu);
            }
            configure_main_window(&w);
            recreate_limiter()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .finish_success();
            #[cfg(target_os = "windows")]
            diag_log("window_recreated");
            Some(w)
        }
        Err(e) => {
            recreate_limiter()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .finish_failure(std::time::Instant::now());
            eprintln!("PadKey: failed to recreate main window: {e}");
            #[cfg(target_os = "windows")]
            diag_log(&format!("window_recreate_failed: {e}"));
            None
        }
    }
}

fn show_main_window(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.show();
    let win = app
        .get_webview_window("main")
        .or_else(|| recreate_main_window(app));
    if let Some(w) = win {
        fit_window_to_monitor(&w);
        let _ = w.show();
        let _ = w.unminimize();
        #[cfg(target_os = "windows")]
        ensure_window_on_screen(&w);
        let _ = w.set_focus();
    }
}

#[cfg(target_os = "windows")]
const CLOSE_HINT_TEXT: &str = "PadKey はバックグラウンドで動作し続けています。完全に終了するには、システムトレイの PadKey のアイコンを右クリックして「PadKey を終了」を選んでください。";

/// Windows: on the first window close, tells the user that PadKey keeps running in the tray (本人 12-04).
#[cfg(target_os = "windows")]
fn show_close_hint_once(app: &tauri::AppHandle) {
    use tauri_plugin_notification::NotificationExt;
    let Some(shared) = app.try_state::<Arc<Shared>>() else {
        return;
    };
    match shared.take_close_hint() {
        Ok(true) => {
            if let Err(e) = app
                .notification()
                .builder()
                .title("PadKey")
                .body(CLOSE_HINT_TEXT)
                .show()
            {
                eprintln!("PadKey: could not show the close notice: {e}");
            }
        }
        Ok(false) => {}
        Err(e) => eprintln!("PadKey: could not save the close notice flag: {e}"),
    }
}

fn apply_dock_policy(app: &tauri::AppHandle, show_in_dock: bool) {
    #[cfg(target_os = "macos")]
    {
        let policy = if show_in_dock {
            tauri::ActivationPolicy::Regular
        } else {
            tauri::ActivationPolicy::Accessory
        };
        let _ = app.set_activation_policy(policy);
        if let Some(item) = app.try_state::<ShowInDockMenuItem>() {
            let _ = item.0.set_checked(show_in_dock);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, show_in_dock);
}

#[cfg(target_os = "macos")]
fn toggle_show_in_dock(app: &tauri::AppHandle) {
    let Some(shared) = app.try_state::<Arc<Shared>>() else {
        return;
    };
    let current = {
        let rt = shared.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.config.show_in_dock
    };
    match shared.set_show_in_dock(!current) {
        Ok(next) => {
            apply_dock_policy(app, next.show_in_dock);
            if next.show_in_dock
                && let Some(w) = app.get_webview_window("main")
                && w.is_visible().unwrap_or(false)
            {
                show_main_window(app);
            }
            let _ = app.emit("config-replaced", ConfigReplacedEvent { config: next });
        }
        Err(e) => {
            eprintln!("PadKey: {e}");
            apply_dock_policy(app, current);
            let _ = app.emit(
                "config-io",
                ConfigIoEvent {
                    log: None,
                    error: Some(e),
                },
            );
        }
    }
}

fn toggle_autostart(app: &tauri::AppHandle) {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    let currently_enabled = manager.is_enabled().unwrap_or(false);
    let res = if currently_enabled {
        manager.disable()
    } else {
        manager.enable()
    };
    if let Err(e) = res {
        let msg = format!("ログイン時の起動を切り替えられませんでした: {e}");
        eprintln!("PadKey: {msg}");
        let _ = app.emit(
            "config-io",
            ConfigIoEvent {
                log: None,
                error: Some(msg),
            },
        );
    }
    let next_enabled = manager.is_enabled().unwrap_or(currently_enabled);
    if let Some(item) = app.try_state::<AutostartMenuItem>() {
        let _ = item.0.set_checked(next_enabled);
    }
}

fn setup_tray(app: &tauri::App, initial_show_in_dock: bool) -> tauri::Result<()> {
    use tauri_plugin_autostart::ManagerExt;
    let handle = app.handle();
    let initial_autostart = app.autolaunch().is_enabled().unwrap_or(false);

    let open_item = MenuItem::with_id(handle, TRAY_OPEN, "PadKey を開く", true, None::<&str>)?;
    let export_item = MenuItem::with_id(
        handle,
        TRAY_EXPORT_CONFIG,
        "設定を書き出す…",
        true,
        None::<&str>,
    )?;
    let import_item = MenuItem::with_id(
        handle,
        TRAY_IMPORT_CONFIG,
        "設定を読み込む…",
        true,
        None::<&str>,
    )?;
    let autostart_item = CheckMenuItem::with_id(
        handle,
        TRAY_AUTOSTART,
        "ログイン時に起動",
        true,
        initial_autostart,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(handle, TRAY_QUIT, "PadKey を終了", true, None::<&str>)?;
    app.manage(AutostartMenuItem(autostart_item.clone()));

    #[cfg(target_os = "macos")]
    let tray_menu = {
        let dock_item = CheckMenuItem::with_id(
            handle,
            TRAY_SHOW_IN_DOCK,
            "Dock にも表示する",
            true,
            initial_show_in_dock,
            None::<&str>,
        )?;
        app.manage(ShowInDockMenuItem(dock_item.clone()));
        // Without the Dock icon the app menu bar is hidden, so Settings and About must be reachable from the tray.
        let settings_item = MenuItem::with_id(handle, TRAY_SETTINGS, "設定…", true, None::<&str>)?;
        let about_item = build_about_item(handle)?;
        Menu::with_items(
            handle,
            &[
                &open_item,
                &settings_item,
                &PredefinedMenuItem::separator(handle)?,
                &export_item,
                &import_item,
                &PredefinedMenuItem::separator(handle)?,
                &autostart_item,
                &dock_item,
                &PredefinedMenuItem::separator(handle)?,
                &about_item,
                &quit_item,
            ],
        )?
    };
    #[cfg(not(target_os = "macos"))]
    let tray_menu = {
        let _ = initial_show_in_dock;
        Menu::with_items(
            handle,
            &[
                &open_item,
                &PredefinedMenuItem::separator(handle)?,
                &export_item,
                &import_item,
                &PredefinedMenuItem::separator(handle)?,
                &autostart_item,
                &PredefinedMenuItem::separator(handle)?,
                &quit_item,
            ],
        )?
    };

    let mut builder = TrayIconBuilder::new()
        .menu(&tray_menu)
        .tooltip("PadKey")
        .icon_as_template(cfg!(target_os = "macos"))
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_tray_icon_event(|tray, event| {
            if !cfg!(target_os = "macos")
                && let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    #[cfg(target_os = "macos")]
    {
        let icon =
            tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template@2x.png"))?;
        builder = builder.icon(icon);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}

fn handle_menu_event(app: &tauri::AppHandle, id: &str) {
    match id {
        TRAY_OPEN => {
            show_main_window(app);
            return;
        }
        TRAY_AUTOSTART => {
            toggle_autostart(app);
            return;
        }
        #[cfg(target_os = "macos")]
        TRAY_SETTINGS => {
            // A recreated window may not be listening yet; the page also takes this flag once it starts.
            OPEN_SETTINGS_PENDING.store(true, std::sync::atomic::Ordering::SeqCst);
            show_main_window(app);
            let _ = app.emit("open-settings", ());
            return;
        }
        #[cfg(target_os = "macos")]
        TRAY_SHOW_IN_DOCK => {
            toggle_show_in_dock(app);
            return;
        }
        TRAY_QUIT => {
            if let Some(shared) = app.try_state::<Arc<Shared>>() {
                shared.release_all_keys();
            }
            app.exit(0);
            return;
        }
        #[cfg(not(target_os = "macos"))]
        MENU_QUIT => {
            if let Some(shared) = app.try_state::<Arc<Shared>>() {
                shared.release_all_keys();
            }
            app.exit(0);
            return;
        }
        MENU_HELP | MENU_REPORT_BUG => {
            let url = if id == MENU_HELP {
                HELP_URL
            } else {
                ISSUES_URL
            };
            if let Err(e) = sender::open_target(url) {
                eprintln!("could not open {url}: {e}");
            }
            return;
        }
        MENU_TOGGLE_LOG => {
            show_main_window(app);
            let _ = app.emit("toggle-log", ());
            return;
        }
        MENU_EXPORT_CONFIG | TRAY_EXPORT_CONFIG | MENU_IMPORT_CONFIG | TRAY_IMPORT_CONFIG
        | MENU_EXPORT_PROFILES | MENU_IMPORT_PROFILES => {}
        _ => return,
    }
    let app = app.clone();
    let action = match id {
        TRAY_EXPORT_CONFIG => MENU_EXPORT_CONFIG,
        TRAY_IMPORT_CONFIG => MENU_IMPORT_CONFIG,
        other => other,
    }
    .to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.state::<Arc<Shared>>().inner().clone();
        match action.as_str() {
            MENU_EXPORT_CONFIG => match run_export_config(&app, &shared) {
                Ok(Some(path)) => {
                    let _ = app.emit(
                        "config-io",
                        ConfigIoEvent {
                            log: Some(format!("設定を書き出しました ({path})")),
                            error: None,
                        },
                    );
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = app.emit(
                        "config-io",
                        ConfigIoEvent {
                            log: None,
                            error: Some(e),
                        },
                    );
                }
            },
            MENU_IMPORT_CONFIG => match run_import_config(&app, &shared) {
                Ok(Some(_)) => {
                    let _ = app.emit(
                        "config-io",
                        ConfigIoEvent {
                            log: Some("設定を読み込みました".into()),
                            error: None,
                        },
                    );
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = app.emit(
                        "config-io",
                        ConfigIoEvent {
                            log: None,
                            error: Some(e),
                        },
                    );
                }
            },
            MENU_EXPORT_PROFILES => match run_export_profiles(&app, &shared, None) {
                Ok(Some(path)) => {
                    let _ = app.emit(
                        "config-io",
                        ConfigIoEvent {
                            log: Some(format!("プロファイルを書き出しました ({path})")),
                            error: None,
                        },
                    );
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = app.emit(
                        "config-io",
                        ConfigIoEvent {
                            log: None,
                            error: Some(e),
                        },
                    );
                }
            },
            MENU_IMPORT_PROFILES => {
                if let Err(e) = run_import_profiles(&app, &shared) {
                    let _ = app.emit(
                        "config-io",
                        ConfigIoEvent {
                            log: None,
                            error: Some(e),
                        },
                    );
                }
            }
            _ => {}
        }
    });
}

/// The pointer position, for recording where a mouse action clicks.
#[tauri::command]
fn mouse_position() -> Result<(f64, f64), String> {
    sender::mouse_position()
}

/// Runs an action once (the "試す" button), after `delay_ms` so the user can switch apps.
#[tauri::command]
async fn try_action(
    action: config::Action,
    delay_ms: u64,
    is_common: Option<bool>,
    profile_app: Option<String>,
) -> Result<(), String> {
    config::validate_action(&action, false)?;
    let ctx = actions::RunContext::for_current_os(
        is_common.unwrap_or(false),
        profile_app.filter(|s| !s.trim().is_empty()),
    );
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(delay_ms.min(10_000)));
        actions::run_with_context(&action, &ctx)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn accessibility(prompt: bool) -> bool {
    if prompt {
        // Open the Accessibility pane directly instead of the system prompt:
        // the system prompt stays on screen after the user grants access in System Settings.
        let trusted = sender::is_trusted();
        #[cfg(target_os = "macos")]
        if !trusted {
            let _ = std::process::Command::new("/usr/bin/open")
                .arg(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                )
                .status();
        }
        trusted
    } else {
        sender::is_trusted()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Must be the first plugin: a second launch only brings the running PadKey's window to the
    // front and exits (two copies would fight over the MIDI ports and send every key twice).
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init());
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_notification::init());
    let app = builder
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .menu(build_menu)
        .on_menu_event(|app, event| handle_menu_event(app, event.id().0.as_str()))
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
                #[cfg(target_os = "windows")]
                {
                    diag_log("window_hidden");
                    show_close_hint_once(window.app_handle());
                }
            }
            #[cfg(target_os = "windows")]
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                new_inner_size,
                ..
            } => {
                diag_log(&format!(
                    "scale_factor_changed scale={scale_factor:.2} size={}x{}",
                    new_inner_size.width, new_inner_size.height
                ));
            }
            #[cfg(target_os = "windows")]
            WindowEvent::Destroyed => {
                diag_log("window_destroyed");
            }
            _ => {}
        })
        .setup(|app| {
            let dir = app
                .path()
                .app_config_dir()
                .map_err(|e| format!("設定フォルダが見つかりません: {e}"))?;
            #[cfg(target_os = "windows")]
            init_diag_log(dir.join("padkey.log"));
            if let Some(w) = app.get_webview_window("main") {
                configure_main_window(&w);
            }
            #[cfg(debug_assertions)]
            if let Ok(raw) = std::env::var("PADKEY_DEBUG_DESTROY_SECS")
                && let Ok(secs) = raw.trim().parse::<u64>()
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(secs));
                    if let Some(w) = handle.get_webview_window("main") {
                        eprintln!("PadKey [debug]: destroying main window after {secs}s");
                        let _ = w.destroy();
                    }
                });
            }
            let (rt, problem) = Runtime::load(dir.join("config.json"));
            if let Some(p) = &problem {
                eprintln!("PadKey: {p}");
            }
            let initial_show_in_dock = rt.config.show_in_dock;
            let shared = Shared::new(app.handle().clone(), rt);
            app.manage(shared.clone());
            app.manage(LoadProblem(problem));

            setup_tray(app, initial_show_in_dock)?;
            apply_dock_policy(app.handle(), initial_show_in_dock);
            modtap::start();

            let midi_state = Arc::new(midi::MidiState::default());
            app.manage(midi_state.clone());
            let shared_on_disconnect = shared.clone();
            let handler: midi::Handler = Arc::new(move |port, message| match message {
                midi::MidiMessage::NoteOn { channel, note, .. } => {
                    shared.on_note(&port.name, *channel, *note, true)
                }
                midi::MidiMessage::NoteOff { channel, note, .. } => {
                    shared.on_note(&port.name, *channel, *note, false)
                }
                _ => {}
            });
            let on_disconnect: midi::DisconnectHandler = Arc::new(move || {
                shared_on_disconnect.release_all_keys();
            });
            midi::start(app.handle().clone(), midi_state, handler, on_disconnect);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            midi_ports,
            get_config,
            set_binding,
            set_profiles,
            set_devices,
            get_app_settings,
            take_open_settings,
            set_autostart,
            set_show_in_dock,
            set_long_press_ms,
            check_update,
            open_release_url,
            accessibility,
            mouse_position,
            try_action,
            pick_path,
            pick_app,
            export_config,
            import_config,
            export_profiles,
            import_profiles,
            running_apps,
            app_menus,
            app_icon
        ])
        .build(tauri::generate_context!())
        .expect("error while building PadKey");

    app.run(|app_handle, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => {
            show_main_window(app_handle);
        }
        RunEvent::ExitRequested {
            #[cfg(target_os = "windows")]
            api,
            code,
            ..
        } => {
            #[cfg(target_os = "windows")]
            if code.is_none() {
                diag_log("exit_requested_prevented code=none");
                api.prevent_exit();
                return;
            }
            #[cfg(target_os = "windows")]
            diag_log(&format!("exit_requested code={code:?}"));
            #[cfg(not(target_os = "windows"))]
            let _ = code;
            if let Some(shared) = app_handle.try_state::<Arc<Shared>>() {
                shared.release_all_keys();
            }
        }
        RunEvent::Exit => {
            #[cfg(target_os = "windows")]
            diag_log("exit");
            if let Some(shared) = app_handle.try_state::<Arc<Shared>>() {
                shared.release_all_keys();
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_manifest_is_parsed_and_urls_are_restricted() {
        let ok = r#"{"format":"padkey-latest","version":"0.2.0","url":"https://padkey.booth.pm/items/1"}"#;
        let info = parse_latest_manifest(ok, "0.1.0").unwrap();
        assert_eq!(info.latest.as_deref(), Some("v0.2.0"));
        assert!(info.has_update);
        assert_eq!(info.url, "https://padkey.booth.pm/items/1");

        let same =
            parse_latest_manifest(r#"{"format":"padkey-latest","version":"v0.1.0"}"#, "0.1.0")
                .unwrap();
        assert!(!same.has_update);
        assert_eq!(same.url, RELEASES_PAGE_URL);

        let evil =
            r#"{"format":"padkey-latest","version":"9.0.0","url":"https://evil.example/booth.pm"}"#;
        assert_eq!(
            parse_latest_manifest(evil, "0.1.0").unwrap().url,
            RELEASES_PAGE_URL
        );
        assert!(parse_latest_manifest(r#"{"format":"x","version":"1.0.0"}"#, "0.1.0").is_err());
        assert!(
            parse_latest_manifest(r#"{"format":"padkey-latest","version":"abc"}"#, "0.1.0")
                .is_err()
        );

        assert!(is_allowed_external_url("https://booth.pm/ja/items/1"));
        assert!(is_allowed_external_url("https://note.com/someone/n/abc"));
        assert!(is_allowed_external_url(
            "https://github.com/smememe/padkey/releases"
        ));
        assert!(!is_allowed_external_url("https://github.com/other/repo"));
        assert!(!is_allowed_external_url("https://booth.pm.evil.example/"));
        assert!(!is_allowed_external_url("https://user@booth.pm/"));
        assert!(!is_allowed_external_url("http://booth.pm/"));
        assert!(!is_allowed_external_url("file:///etc/passwd"));
    }
    use std::fs;

    #[test]
    fn parse_imported_rejects_wrong_format_and_version() {
        let mut val = serde_json::to_value(Config::default()).unwrap();
        val["format"] = serde_json::Value::String("other-app".into());
        let err = parse_imported_config(&val.to_string(), "bad.json").unwrap_err();
        assert_eq!(err, "PadKey の設定ファイルではありません");

        let mut val2 = serde_json::to_value(Config::default()).unwrap();
        val2["version"] = serde_json::Value::Number(99.into());
        let err2 = parse_imported_config(&val2.to_string(), "future.json").unwrap_err();
        assert_eq!(err2, "設定ファイルの形式が新しすぎます (version 99)");

        let bundle = config::ProfileBundle::new(Config::default().profiles);
        let err3 = parse_imported_config(&serde_json::to_string(&bundle).unwrap(), "profiles.json")
            .unwrap_err();
        assert_eq!(
            err3,
            "これはプロファイルのファイルです。「プロファイルを読み込む…」から読み込んでください"
        );
    }

    #[test]
    fn parse_imported_profiles_validates_format_and_rejects_full_config() {
        let full_cfg = serde_json::to_string(&Config::default()).unwrap();
        let err = parse_imported_profiles(&full_cfg, "config.json").unwrap_err();
        assert_eq!(
            err,
            "これは設定全体のファイルです。「設定を読み込む…」から読み込んでください"
        );

        let bundle = config::ProfileBundle::new(Config::default().profiles);
        let parsed =
            parse_imported_profiles(&serde_json::to_string(&bundle).unwrap(), "profiles.json")
                .unwrap();
        assert_eq!(parsed, bundle);
        // 2026-11-28 00:00:00 JST = 1795791600 Unix seconds
        assert_eq!(format_date_yyyymmdd(1_795_791_600), "20261128");
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.0", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
    }

    #[test]
    fn replace_config_updates_memory_and_disk() {
        let dir = std::env::temp_dir().join(format!("padkey-replace-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let initial = Config::default();
        config::save(&path, &initial).unwrap();

        let (mut rt, problem) = Runtime::load(path.clone());
        assert!(problem.is_none());
        assert_eq!(rt.config, initial);

        let valid_next = Config {
            long_press_ms: 450,
            ..Default::default()
        };
        let released = rt.replace_config(valid_next.clone()).unwrap();
        assert!(released.is_empty());
        assert_eq!(rt.config, valid_next);
        assert_eq!(config::load(&path).unwrap(), valid_next);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn clamp_window_position_keeps_visible_and_rescues_offscreen() {
        let work_pos = (0, 0);
        let work_size = (1920, 1040);
        let win_size = (1280, 800);

        // Comfortably on-screen: leave untouched.
        assert_eq!(
            clamp_window_position((100, 80), win_size, work_pos, work_size),
            None
        );
        // Title bar drifted above top edge: pull back to top of work area.
        assert_eq!(
            clamp_window_position((100, -50), win_size, work_pos, work_size),
            Some((100, 0))
        );
        // Completely off to the right (e.g. unplugged secondary display): pull back inside.
        assert_eq!(
            clamp_window_position((2200, 100), win_size, work_pos, work_size),
            Some((640, 100))
        );
        // Window larger than work area (e.g. 200% scale on 1920x1080): pin top-left to work_pos.
        assert_eq!(
            clamp_window_position((-300, -100), (2560, 1600), work_pos, work_size),
            Some((0, 0))
        );
    }

    #[test]
    fn append_diag_log_trims_when_exceeding_limit() {
        let dir = std::env::temp_dir().join(format!("padkey-diaglog-test-{}", std::process::id()));
        let path = dir.join("padkey.log");
        let _ = fs::remove_dir_all(&dir);

        for i in 0..30 {
            append_diag_log(&path, &format!("event-{i}"), 256);
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.len() <= 256, "log exceeded max_bytes: {}", text.len());
        assert!(text.contains("event-29"), "newest entry should remain");
        assert!(
            !text.contains("event-0\n"),
            "oldest entry should be trimmed"
        );

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn recreate_limiter_prevents_reentry_and_repeated_failures() {
        let mut lim = RecreateLimiter::new();
        let t0 = std::time::Instant::now();

        // First attempt succeeds to start; concurrent attempt is rejected.
        assert!(lim.try_begin(t0));
        assert!(!lim.try_begin(t0));

        // Failure #1 triggers cooldown.
        lim.finish_failure(t0);
        assert!(!lim.try_begin(t0 + std::time::Duration::from_secs(1)));
        assert!(lim.try_begin(t0 + RECREATE_COOLDOWN));

        // Failure #2 and #3 exhaust consecutive failure budget.
        let t1 = t0 + RECREATE_COOLDOWN;
        lim.finish_failure(t1);
        let t2 = t1 + RECREATE_COOLDOWN;
        assert!(lim.try_begin(t2));
        lim.finish_failure(t2);

        // After reaching max consecutive failures, even after cooldown no more retries occur.
        let t3 = t2 + RECREATE_COOLDOWN * 10;
        assert!(!lim.try_begin(t3));

        // Success resets the counter and cooldown.
        let mut lim2 = RecreateLimiter::new();
        assert!(lim2.try_begin(t0));
        lim2.finish_failure(t0);
        assert!(lim2.try_begin(t1));
        lim2.finish_success();
        assert!(lim2.try_begin(t1));
    }

    #[test]
    fn fit_window_size_to_work_area_shrinks_only_when_needed() {
        // Plenty of room (e.g. 2560x1440): stays 1280x800 (None).
        assert_eq!(
            fit_window_size_to_work_area((1280.0, 800.0), (2560.0, 1400.0), (16.0, 60.0)),
            None
        );
        // 1920x1080 at 150% Windows scaling -> logical work area ~1280x693, frame overhead ~16x60.
        assert_eq!(
            fit_window_size_to_work_area((1280.0, 800.0), (1280.0, 693.0), (16.0, 60.0)),
            Some((1264.0, 633.0))
        );
        // Exact fit with zero frame overhead: stays 1280x800 (None).
        assert_eq!(
            fit_window_size_to_work_area((1280.0, 800.0), (1280.0, 800.0), (0.0, 0.0)),
            None
        );
    }

    #[test]
    fn needs_resize_grows_back_after_shrinking() {
        // Shrunk on a small monitor, now on a big one: grow back to 1280x800.
        assert!(needs_resize(Some((1264.0, 633.0)), (1280.0, 800.0)));
        // Already the default size: leave it.
        assert!(!needs_resize(Some((1280.0, 800.0)), (1280.0, 800.0)));
        // Rounding from the scale factor is ignored.
        assert!(!needs_resize(Some((1279.6, 800.4)), (1280.0, 800.0)));
        // Unknown size: set it.
        assert!(needs_resize(None, (1280.0, 800.0)));
    }
}
