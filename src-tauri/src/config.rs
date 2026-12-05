//! The settings file: registered devices and the bindings of each profile.
//! Stored as JSON in the app's config folder; written atomically (temp file + rename).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::keymap::{self, Modifier};

pub const FORMAT: &str = "padkey-config";
pub const PROFILE_FORMAT: &str = "padkey-profiles";
pub const VERSION: u32 = 1;
pub const LABEL_MAX: usize = 40;
pub const LONG_PRESS_DEFAULT_MS: u32 = 300;
pub const COMMON_PROFILE: &str = "common";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub layout: String,
    pub name: String,
    #[serde(default)]
    pub shift: i32,
    #[serde(default)]
    pub channel: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
}

fn one() -> u8 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    /// A key with modifiers. `hold`: pressed while the control is held, released with it.
    Key {
        key: String,
        #[serde(default)]
        mods: Vec<Modifier>,
        #[serde(default)]
        hold: bool,
    },
    /// A menu item of the frontmost app, by its titles from the menu bar down
    /// (e.g. ["レイヤー", "新規レイヤー", "ラスターレイヤー"]).
    Menu { path: Vec<String> },
    /// A click at a point on the screen (global coordinates, top-left of the main display).
    Mouse {
        x: f64,
        y: f64,
        #[serde(default)]
        button: MouseButton,
        #[serde(default = "one")]
        clicks: u8,
        /// Put the pointer back where it was after the click.
        #[serde(default)]
        restore: bool,
    },
    /// Types the text (as text input, without using the clipboard).
    Text { text: String },
    /// Opens an application, a file or a folder (a path), like double-clicking it.
    Open { target: String },
    /// Waits inside a sequence.
    Wait { ms: u32 },
    /// Several actions in order.
    Sequence { steps: Vec<Action> },
}

pub const MENU_DEPTH_MAX: usize = 6;
pub const TEXT_MAX: usize = 2000;
pub const SEQUENCE_MAX: usize = 50;
pub const WAIT_MAX_MS: u32 = 10_000;
pub const OPEN_MAX: usize = 1024;
pub const SHIFT_MIN: i32 = -127;
pub const SHIFT_MAX: i32 = 127;

/// Checks whether `target` is an absolute filesystem path (POSIX `/...`, Windows `C:\...` / `C:/...`,
/// or UNC `\\...`) without control characters, so shared profiles cannot smuggle CLI options or URL schemes.
pub fn is_absolute_target(target: &str) -> bool {
    let t = target.trim();
    if t.is_empty() || t.chars().any(|c| c.is_control()) {
        return false;
    }
    if t.starts_with('/') || t.starts_with("\\\\") {
        return true;
    }
    let bytes = t.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Checks one action. `in_sequence`: waits are only allowed inside a sequence, and sequences
/// do not nest.
pub fn validate_action(a: &Action, in_sequence: bool) -> Result<(), String> {
    match a {
        Action::Key { key, .. } => {
            if !keymap::is_known(key) {
                return Err(format!("送れないキーです ({key})"));
            }
        }
        Action::Menu { path } => {
            if path.is_empty() || path.len() > MENU_DEPTH_MAX {
                return Err(format!(
                    "メニューは 1〜{MENU_DEPTH_MAX} 段で指定してください"
                ));
            }
            if path.iter().any(|p| p.trim().is_empty()) {
                return Err("メニューの名前に空の段があります".into());
            }
        }
        Action::Mouse { x, y, clicks, .. } => {
            if !x.is_finite() || !y.is_finite() || x.abs() > 100_000.0 || y.abs() > 100_000.0 {
                return Err("マウスの位置が正しくありません".into());
            }
            if !(1..=3).contains(clicks) {
                return Err("クリックの回数は 1〜3 回です".into());
            }
        }
        Action::Text { text } => {
            if text.is_empty() || text.chars().count() > TEXT_MAX {
                return Err(format!("入力するテキストは 1〜{TEXT_MAX} 文字です"));
            }
        }
        Action::Open { target } => {
            if target.trim().is_empty() || target.chars().count() > OPEN_MAX {
                return Err("開くアプリかファイルを選んでください".into());
            }
            if !is_absolute_target(target) {
                return Err("開くアプリかファイルは絶対パスで指定してください".into());
            }
        }
        Action::Wait { ms } => {
            if !in_sequence {
                return Err("待ち時間はマクロの中だけで使えます".into());
            }
            if *ms > WAIT_MAX_MS {
                return Err(format!("待ち時間は {WAIT_MAX_MS} ミリ秒までです"));
            }
        }
        Action::Sequence { steps } => {
            if in_sequence {
                return Err("マクロの中にマクロは入れられません".into());
            }
            if steps.is_empty() || steps.len() > SEQUENCE_MAX {
                return Err(format!("マクロのアクションは 1〜{SEQUENCE_MAX} 個です"));
            }
            for s in steps {
                if matches!(s, Action::Key { hold: true, .. }) {
                    return Err("マクロの中のショートカットは「押し続ける」にできません".into());
                }
                validate_action(s, true)?;
            }
        }
    }
    Ok(())
}

impl Action {
    pub fn is_hold(&self) -> bool {
        matches!(self, Action::Key { hold: true, .. })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    /// Title of the tap action (shown on the control).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Icon shown above the title on buttons, keys and pads (a name from `src/js/icon-data.js`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<Action>,
    /// Title of the long-press action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_label: Option<String>,
    /// Icon shown for the long-press action (a name from `src/js/icon-data.js`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_press: Option<Action>,
    /// Knobs only: how many times one detent sends the action (missing = 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<u8>,
}

pub const REPEAT_MAX: u8 = 10;
pub const ICON_NAME_MAX: usize = 40;

impl Binding {
    /// Times one press/detent sends the action.
    pub fn repeat_count(&self) -> usize {
        self.repeat.unwrap_or(1).max(1) as usize
    }

    pub fn is_empty(&self) -> bool {
        let blank = |s: &Option<String>| s.as_deref().unwrap_or("").is_empty();
        blank(&self.label)
            && blank(&self.icon)
            && blank(&self.long_label)
            && blank(&self.long_icon)
            && self.press.is_none()
            && self.long_press.is_none()
            && self.repeat.unwrap_or(1) <= 1
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Target application name or bundle/executable identifier for app-specific profiles (`None` for the common profile).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Key: `<instance id>/<control id>` or `<instance id>/<control id>:cw|ccw` for knobs.
    #[serde(default)]
    pub bindings: BTreeMap<String, Binding>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileBundle {
    pub format: String,
    pub version: u32,
    pub profiles: Vec<Profile>,
}

impl ProfileBundle {
    pub fn new(profiles: Vec<Profile>) -> Self {
        ProfileBundle {
            format: PROFILE_FORMAT.into(),
            version: VERSION,
            profiles,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format != PROFILE_FORMAT {
            return Err("PadKey のプロファイルファイルではありません".into());
        }
        if self.version > VERSION {
            return Err(format!(
                "プロファイルファイルの形式が新しすぎます (version {})",
                self.version
            ));
        }
        if self.version != VERSION {
            return Err(format!(
                "この版のプロファイルファイルには対応していません (version: {})",
                self.version
            ));
        }
        if self.profiles.is_empty() {
            return Err("プロファイルが 1 つも含まれていません".into());
        }
        let mut ids = std::collections::HashSet::new();
        let mut apps = std::collections::HashSet::new();
        for p in &self.profiles {
            validate_profile(p)?;
            if !ids.insert(p.id.clone()) {
                return Err(format!("同じプロファイル ID が重複しています ({})", p.id));
            }
            if p.id != COMMON_PROFILE {
                let app_key = normalize_app_id(p.app.as_deref().unwrap_or(&p.name));
                if !app_key.is_empty() && !apps.insert(app_key) {
                    return Err(format!(
                        "同じ対象アプリのプロファイルが重複しています ({})",
                        p.app.as_deref().unwrap_or(&p.name)
                    ));
                }
            }
        }
        Ok(())
    }
}

pub fn validate_profile(p: &Profile) -> Result<(), String> {
    if p.id.trim().is_empty() {
        return Err("プロファイルの ID が空です".into());
    }
    if p.name.trim().is_empty() || p.name.chars().count() > LABEL_MAX {
        return Err(format!(
            "プロファイル名は 1〜{LABEL_MAX} 文字にしてください"
        ));
    }
    if p.id != COMMON_PROFILE {
        let app = p.app.as_deref().unwrap_or("").trim();
        if app.is_empty() {
            return Err(format!(
                "プロファイル「{}」の対象アプリが指定されていません",
                p.name
            ));
        }
    }
    for (key, b) in &p.bindings {
        validate_binding(key, b)?;
    }
    Ok(())
}

/// Merges imported `incoming` profiles into `existing`:
/// - Updates `common` if included in `incoming`.
/// - Replaces any existing app profile with the same `id` or the same normalized `app` target.
/// - Appends new app profiles at the end.
pub fn merge_profiles(existing: &[Profile], incoming: Vec<Profile>) -> Vec<Profile> {
    let mut out = existing.to_vec();
    for inc in incoming {
        if inc.id == COMMON_PROFILE {
            if let Some(slot) = out.iter_mut().find(|p| p.id == COMMON_PROFILE) {
                *slot = inc;
            } else {
                out.insert(0, inc);
            }
            continue;
        }
        let inc_app = normalize_app_id(inc.app.as_deref().unwrap_or(&inc.name));
        let by_app = if !inc_app.is_empty() {
            out.iter().position(|p| {
                p.id != COMMON_PROFILE
                    && normalize_app_id(p.app.as_deref().unwrap_or(&p.name)) == inc_app
            })
        } else {
            None
        };
        let target_idx = by_app.or_else(|| {
            out.iter()
                .position(|p| p.id != COMMON_PROFILE && p.id == inc.id)
        });
        if let Some(idx) = target_idx {
            let keep_id = out[idx].id.clone();
            out[idx] = Profile { id: keep_id, ..inc };
        } else {
            out.push(inc);
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub format: String,
    pub version: u32,
    #[serde(default = "default_long_press_ms")]
    pub long_press_ms: u32,
    #[serde(default)]
    pub show_in_dock: bool,
    /// Windows: the "PadKey keeps running in the system tray" notice was shown on the first close.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub close_hint_shown: bool,
    pub devices: Vec<Instance>,
    pub profiles: Vec<Profile>,
}

fn default_long_press_ms() -> u32 {
    LONG_PRESS_DEFAULT_MS
}

impl Default for Config {
    fn default() -> Self {
        Config {
            format: FORMAT.into(),
            version: VERSION,
            long_press_ms: LONG_PRESS_DEFAULT_MS,
            show_in_dock: false,
            close_hint_shown: false,
            // FM-1 only: an SMC-PAD Pocket is added from the "+" menu (本人 12-04).
            devices: vec![Instance {
                id: "fm1".into(),
                layout: "fm1".into(),
                name: "FM-1".into(),
                shift: 0,
                channel: None,
            }],
            profiles: vec![Profile {
                id: COMMON_PROFILE.into(),
                name: "共通プロファイル".into(),
                app: None,
                bindings: BTreeMap::new(),
            }],
        }
    }
}

impl Config {
    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn profile_mut(&mut self, id: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    /// Finds the app-specific profile matching a frontmost app name / executable / bundle path.
    pub fn profile_for_app(&self, app_name: &str) -> Option<&Profile> {
        let needle = normalize_app_id(app_name);
        if needle.is_empty() {
            return None;
        }
        self.profiles.iter().find(|p| {
            if p.id == COMMON_PROFILE {
                return false;
            }
            let target = p.app.as_deref().unwrap_or(&p.name);
            app_matches(target, &needle)
        })
    }

    /// Resolves the effective binding for `key` when `active_profile_id` is in front, along with
    /// whether the resolved binding comes from the common profile (`common`).
    pub fn effective_binding_with_source(
        &self,
        active_profile_id: &str,
        key: &str,
    ) -> Option<(Binding, bool)> {
        let common = self
            .profile(COMMON_PROFILE)
            .and_then(|p| p.bindings.get(key));
        if active_profile_id == COMMON_PROFILE {
            return common.cloned().map(|b| (b, true));
        }
        let specific = self
            .profile(active_profile_id)
            .and_then(|p| p.bindings.get(key));
        match (specific, common) {
            (Some(s), _) if !s.is_empty() => Some((s.clone(), false)),
            (_, Some(c)) => Some((c.clone(), true)),
            _ => None,
        }
    }

    /// Resolves the effective binding for `key` when `active_profile_id` is in front:
    /// if the app-specific profile defines a non-empty binding for `key`, replaces the control's
    /// binding with it; otherwise falls back to the common profile (`common`).
    #[cfg(test)]
    pub fn effective_binding(&self, active_profile_id: &str, key: &str) -> Option<Binding> {
        self.effective_binding_with_source(active_profile_id, key)
            .map(|(b, _)| b)
    }

    /// Checks everything a hand-edited or old file could get wrong. Returns a message for the user.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!(
                "PadKey の設定ファイルではありません (format: {})",
                self.format
            ));
        }
        if self.version != VERSION {
            return Err(format!(
                "この版の設定ファイルには対応していません (version: {})",
                self.version
            ));
        }
        if !(150..=2000).contains(&self.long_press_ms) {
            return Err(format!(
                "長押しの時間は 150〜2000 ミリ秒にしてください ({})",
                self.long_press_ms
            ));
        }
        if self.profile(COMMON_PROFILE).is_none() {
            return Err("共通プロファイルがありません".into());
        }
        let mut device_ids = std::collections::HashSet::new();
        for d in &self.devices {
            if d.id.trim().is_empty() {
                return Err("機器の ID が空です".into());
            }
            if !device_ids.insert(d.id.clone()) {
                return Err(format!("同じ機器 ID が重複しています ({})", d.id));
            }
            if d.name.trim().is_empty() || d.name.chars().count() > LABEL_MAX {
                return Err(format!("機器名は 1〜{LABEL_MAX} 文字にしてください"));
            }
            if !crate::layouts::is_known_layout(&d.layout) {
                return Err(format!("未対応の機器レイアウトです ({})", d.layout));
            }
            if let Some(ch) = d.channel
                && !(1..=16).contains(&ch)
            {
                return Err(format!("MIDI チャンネルは 1〜16 にしてください ({ch})"));
            }
            if !(SHIFT_MIN..=SHIFT_MAX).contains(&d.shift) {
                return Err(format!(
                    "ノートのずらし量は {SHIFT_MIN}〜{SHIFT_MAX} にしてください ({})",
                    d.shift
                ));
            }
        }
        let mut ids = std::collections::HashSet::new();
        for p in &self.profiles {
            validate_profile(p)?;
            if !ids.insert(p.id.clone()) {
                return Err(format!("同じプロファイル ID が重複しています ({})", p.id));
            }
        }
        Ok(())
    }
}

/// Normalizes an application name or path (`"/Applications/CLIP STUDIO.app"` -> `"clip studio"`,
/// `"Photoshop.exe"` -> `"photoshop"`).
pub fn normalize_app_id(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(['/', '\\']);
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).trim();
    let stem = base
        .strip_suffix(".app")
        .or_else(|| base.strip_suffix(".APP"))
        .or_else(|| base.strip_suffix(".exe"))
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base);
    stem.trim().to_lowercase()
}

fn app_matches(profile_target: &str, normalized_front: &str) -> bool {
    let a = normalize_app_id(profile_target);
    !a.is_empty() && a == normalized_front
}

pub fn validate_binding(key: &str, b: &Binding) -> Result<(), String> {
    for l in [&b.label, &b.long_label].into_iter().flatten() {
        if l.chars().count() > LABEL_MAX {
            return Err(format!("{key}: 表示名は {LABEL_MAX} 文字までです"));
        }
    }
    let is_knob = key.ends_with(":cw") || key.ends_with(":ccw");
    for icon in [&b.icon, &b.long_icon].into_iter().flatten() {
        if is_knob {
            return Err(format!("{key}: ノブにはアイコンを付けられません"));
        }
        let ok = !icon.is_empty()
            && icon.len() <= ICON_NAME_MAX
            && icon
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !ok {
            return Err(format!("{key}: アイコンの名前が正しくありません"));
        }
    }
    if let Some(n) = b.repeat {
        if !is_knob && n != 1 {
            return Err(format!("{key}: 回数を変えられるのはノブだけです"));
        }
        if !(1..=REPEAT_MAX).contains(&n) {
            return Err(format!("{key}: 回数は 1〜{REPEAT_MAX} にしてください"));
        }
    }
    for a in [&b.press, &b.long_press].into_iter().flatten() {
        validate_action(a, false).map_err(|e| format!("{key}: {e}"))?;
        if a.is_hold() && is_knob {
            return Err(format!("{key}: ノブは押し続ける設定にできません"));
        }
    }
    if b.long_press.is_some() {
        if is_knob {
            return Err(format!("{key}: ノブには長押しを設定できません"));
        }
        if b.press.as_ref().is_some_and(Action::is_hold) {
            return Err(format!(
                "{key}: 長押しを使うときは、タップの操作を「押し続ける」にできません"
            ));
        }
        if b.long_press.as_ref().is_some_and(Action::is_hold) {
            return Err(format!("{key}: 長押しの操作は「押し続ける」にできません"));
        }
    }
    Ok(())
}

pub fn load(path: &Path) -> Result<Config, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => {
            return Err(format!(
                "設定ファイルを読めませんでした ({}): {e}",
                path.display()
            ));
        }
    };
    let config: Config = serde_json::from_str(&text).map_err(|e| {
        format!(
            "設定ファイルの形が正しくありません ({}): {e}",
            path.display()
        )
    })?;
    config.validate()?;
    Ok(config)
}

pub fn save(path: &Path, config: &Config) -> Result<(), String> {
    config.validate()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|e| format!("設定フォルダを作れませんでした ({}): {e}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("設定を書き出せませんでした: {e}"))?;
    let tmp: PathBuf = path.with_extension("json.tmp");
    fs::write(&tmp, json + "\n")
        .map_err(|e| format!("設定を保存できませんでした ({}): {e}", tmp.display()))?;
    fs::rename(&tmp, path)
        .map_err(|e| format!("設定を保存できませんでした ({}): {e}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: &str, hold: bool) -> Action {
        Action::Key {
            key: k.into(),
            mods: vec![Modifier::Cmd],
            hold,
        }
    }

    #[test]
    fn default_is_valid_and_round_trips() {
        let c = Config::default();
        assert!(!c.show_in_dock);
        c.validate().unwrap();
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);

        // Older config files without `showInDock` deserialize with `show_in_dock: false`.
        let mut raw = serde_json::to_value(&c).unwrap();
        raw.as_object_mut().unwrap().remove("showInDock");
        let from_old: Config = serde_json::from_value(raw).unwrap();
        assert!(!from_old.show_in_dock);
        assert_eq!(from_old, c);

        // `showInDock: true` round-trips cleanly.
        let with_dock = Config {
            show_in_dock: true,
            ..Default::default()
        };
        let back_dock: Config =
            serde_json::from_str(&serde_json::to_string(&with_dock).unwrap()).unwrap();
        assert!(back_dock.show_in_dock);
    }

    #[test]
    fn rules() {
        let ok = Binding {
            label: Some("取り消し".into()),
            press: Some(key("KeyZ", false)),
            long_label: Some("別名で保存".into()),
            long_press: Some(key("KeyS", false)),
            repeat: None,
            icon: None,
            long_icon: None,
        };
        validate_binding("fm1/btn.FX", &ok).unwrap();
        let hold_and_long = Binding {
            press: Some(key("KeyZ", true)),
            long_press: Some(key("KeyS", false)),
            ..Default::default()
        };
        assert!(validate_binding("fm1/btn.FX", &hold_and_long).is_err());
        let knob_long = Binding {
            press: Some(key("KeyZ", false)),
            long_press: Some(key("KeyS", false)),
            ..Default::default()
        };
        assert!(validate_binding("fm1/knob.KNOB1:cw", &knob_long).is_err());
        let knob_hold = Binding {
            press: Some(key("KeyZ", true)),
            ..Default::default()
        };
        assert!(validate_binding("fm1/knob.KNOB1:cw", &knob_hold).is_err());
        let bad_key = Binding {
            press: Some(key("Nope", false)),
            ..Default::default()
        };
        assert!(validate_binding("fm1/btn.FX", &bad_key).is_err());
    }

    #[test]
    fn other_actions() {
        let menu = Action::Menu {
            path: vec!["レイヤー".into(), "新規レイヤー".into()],
        };
        let seq = Action::Sequence {
            steps: vec![
                key("KeyA", false),
                Action::Wait { ms: 200 },
                Action::Text {
                    text: "こんにちは".into(),
                },
                menu.clone(),
            ],
        };
        validate_action(&seq, false).unwrap();
        assert!(validate_action(&Action::Wait { ms: 100 }, false).is_err());
        assert!(validate_action(&Action::Menu { path: vec![] }, false).is_err());
        assert!(
            validate_action(
                &Action::Sequence {
                    steps: vec![seq.clone()]
                },
                false
            )
            .is_err()
        );
        assert!(
            validate_action(
                &Action::Sequence {
                    steps: vec![key("KeyA", true)]
                },
                false
            )
            .is_err()
        );
        validate_action(
            &Action::Open {
                target: "/Applications/TextEdit.app".into(),
            },
            false,
        )
        .unwrap();
        assert!(validate_action(&Action::Open { target: " ".into() }, false).is_err());
        let mouse = Action::Mouse {
            x: 10.0,
            y: 20.0,
            button: MouseButton::Left,
            clicks: 2,
            restore: true,
        };
        validate_action(&mouse, false).unwrap();
        // The JSON shape the window sends.
        let parsed: Action = serde_json::from_str(r#"{"type":"mouse","x":1,"y":2}"#).unwrap();
        assert_eq!(
            parsed,
            Action::Mouse {
                x: 1.0,
                y: 2.0,
                button: MouseButton::Left,
                clicks: 1,
                restore: false
            }
        );
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("padkey-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let mut c = Config::default();
        c.profile_mut(COMMON_PROFILE).unwrap().bindings.insert(
            "fm1/btn.FX".into(),
            Binding {
                press: Some(key("KeyZ", false)),
                ..Default::default()
            },
        );
        save(&path, &c).unwrap();
        assert_eq!(load(&path).unwrap(), c);
        assert_eq!(load(&dir.join("missing.json")).unwrap(), Config::default());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn app_profiles_and_inheritance() {
        let mut c = Config::default();
        c.profile_mut(COMMON_PROFILE).unwrap().bindings.insert(
            "fm1/btn.FX".into(),
            Binding {
                label: Some("共通の取り消し".into()),
                press: Some(key("KeyZ", false)),
                ..Default::default()
            },
        );
        c.profile_mut(COMMON_PROFILE).unwrap().bindings.insert(
            "fm1/btn.SEL".into(),
            Binding {
                label: Some("共通の保存".into()),
                press: Some(key("KeyS", false)),
                ..Default::default()
            },
        );
        let mut csp_bindings = BTreeMap::new();
        csp_bindings.insert(
            "fm1/btn.FX".into(),
            Binding {
                label: Some("クリスタ専用".into()),
                press: Some(key("KeyP", false)),
                ..Default::default()
            },
        );
        c.profiles.push(Profile {
            id: "app:clip-studio-paint".into(),
            name: "CLIP STUDIO PAINT".into(),
            app: Some("CLIP STUDIO PAINT".into()),
            bindings: csp_bindings,
        });
        c.validate().unwrap();

        assert_eq!(
            c.profile_for_app("/Applications/CLIP STUDIO PAINT.app")
                .map(|p| p.id.as_str()),
            Some("app:clip-studio-paint")
        );
        assert_eq!(
            c.profile_for_app("CLIP STUDIO PAINT.exe")
                .map(|p| p.id.as_str()),
            Some("app:clip-studio-paint")
        );
        assert!(c.profile_for_app("Finder").is_none());

        // Overridden control uses app profile; non-overridden control inherits common profile.
        assert_eq!(
            c.effective_binding("app:clip-studio-paint", "fm1/btn.FX")
                .unwrap()
                .label
                .as_deref(),
            Some("クリスタ専用")
        );
        assert_eq!(
            c.effective_binding("app:clip-studio-paint", "fm1/btn.SEL")
                .unwrap()
                .label
                .as_deref(),
            Some("共通の保存")
        );
        assert!(
            c.effective_binding("app:clip-studio-paint", "fm1/btn.HOME")
                .is_none()
        );
    }

    #[test]
    fn profile_bundle_validation_and_merge() {
        let mut common = Profile {
            id: COMMON_PROFILE.into(),
            name: "共通プロファイル".into(),
            app: None,
            bindings: BTreeMap::new(),
        };
        common.bindings.insert(
            "fm1/btn.FX".into(),
            Binding {
                label: Some("取り消し".into()),
                press: Some(key("KeyZ", false)),
                ..Default::default()
            },
        );
        let csp = Profile {
            id: "app:clip-studio-paint".into(),
            name: "CLIP STUDIO PAINT".into(),
            app: Some("CLIP STUDIO PAINT".into()),
            bindings: BTreeMap::new(),
        };
        let bundle = ProfileBundle::new(vec![csp.clone()]);
        bundle.validate().unwrap();

        let existing = vec![common.clone()];
        let merged = merge_profiles(&existing, bundle.profiles.clone());
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[1].name, "CLIP STUDIO PAINT");

        // Re-importing an updated profile for the same app overwrites it in place without duplicating.
        let mut csp_updated = csp.clone();
        csp_updated.bindings.insert(
            "fm1/key.53".into(),
            Binding {
                label: Some("Gペン".into()),
                press: Some(key("KeyP", false)),
                ..Default::default()
            },
        );
        let merged2 = merge_profiles(&merged, vec![csp_updated]);
        assert_eq!(merged2.len(), 2);
        assert_eq!(
            merged2[1]
                .bindings
                .get("fm1/key.53")
                .unwrap()
                .label
                .as_deref(),
            Some("Gペン")
        );
    }

    #[test]
    fn repeat_defaults_to_one_and_is_checked() {
        let old: Binding =
            serde_json::from_str(r#"{"press":{"type":"menu","path":["A"]}}"#).unwrap();
        assert_eq!(old.repeat, None);
        assert_eq!(old.repeat_count(), 1);
        let three = Binding {
            repeat: Some(3),
            ..old.clone()
        };
        assert!(validate_binding("fm1/knob.KNOB1:ccw", &three).is_ok());
        assert!(validate_binding("fm1/btn.X", &three).is_err());
        let zero = Binding {
            repeat: Some(0),
            ..old.clone()
        };
        assert!(validate_binding("fm1/knob.KNOB1:cw", &zero).is_err());
        let big = Binding {
            repeat: Some(REPEAT_MAX + 1),
            ..old
        };
        assert!(validate_binding("fm1/knob.KNOB1:cw", &big).is_err());
    }

    #[test]
    fn icon_rules() {
        // Old files without `icon` or `longIcon` still load, and both fields survive a round trip.
        let old: Binding = serde_json::from_str(r#"{"label":"A"}"#).unwrap();
        assert_eq!(old.icon, None);
        assert_eq!(old.long_icon, None);
        let with_icon = Binding {
            icon: Some("paint-bucket".into()),
            long_icon: Some("eraser".into()),
            ..old.clone()
        };
        let json = serde_json::to_string(&with_icon).unwrap();
        assert!(json.contains(r#""icon":"paint-bucket""#));
        assert!(json.contains(r#""longIcon":"eraser""#));
        let back: Binding = serde_json::from_str(&json).unwrap();
        assert_eq!(back, with_icon);
        assert!(validate_binding("fm1/btn.FX", &with_icon).is_ok());
        // An icon (or longIcon) alone keeps the binding.
        assert!(
            !Binding {
                icon: Some("pen".into()),
                ..Binding::default()
            }
            .is_empty()
        );
        assert!(
            !Binding {
                long_icon: Some("eraser".into()),
                ..Binding::default()
            }
            .is_empty()
        );
        // Knobs cannot have icons; names are lowercase words joined by '-'.
        assert!(validate_binding("fm1/knob.KNOB1:cw", &with_icon).is_err());
        assert!(
            validate_binding(
                "fm1/knob.KNOB1:cw",
                &Binding {
                    long_icon: Some("eraser".into()),
                    ..old.clone()
                }
            )
            .is_err()
        );
        for bad in [
            "",
            "Pen",
            "pen tool",
            "../x",
            &"a".repeat(ICON_NAME_MAX + 1),
        ] {
            let b = Binding {
                icon: Some(bad.to_string()),
                ..old.clone()
            };
            assert!(
                validate_binding("fm1/btn.FX", &b).is_err(),
                "{bad:?} should be rejected for icon"
            );
            let b_long = Binding {
                long_icon: Some(bad.to_string()),
                ..old.clone()
            };
            assert!(
                validate_binding("fm1/btn.FX", &b_long).is_err(),
                "{bad:?} should be rejected for long_icon"
            );
        }
    }

    #[test]
    fn effective_binding_with_source_tracks_common_inheritance() {
        let mut cfg = Config::default();
        let common_binding = Binding {
            label: Some("共通".into()),
            press: Some(Action::Menu {
                path: vec!["ファイル".into(), "保存".into()],
            }),
            ..Binding::default()
        };
        let app_binding = Binding {
            label: Some("アプリ専用".into()),
            press: Some(key("KeyS", false)),
            ..Binding::default()
        };
        cfg.profile_mut(COMMON_PROFILE)
            .unwrap()
            .bindings
            .insert("fm1/btn.FX".into(), common_binding.clone());
        cfg.profile_mut(COMMON_PROFILE)
            .unwrap()
            .bindings
            .insert("fm1/btn.HOME".into(), common_binding.clone());

        let mut app_bindings = BTreeMap::new();
        app_bindings.insert("fm1/btn.HOME".into(), app_binding.clone());
        cfg.profiles.push(Profile {
            id: "app:csp".into(),
            name: "CLIP STUDIO PAINT".into(),
            app: Some("CLIP STUDIO PAINT".into()),
            bindings: app_bindings,
        });

        // Common profile -> from_common is true.
        assert_eq!(
            cfg.effective_binding_with_source(COMMON_PROFILE, "fm1/btn.FX"),
            Some((common_binding.clone(), true))
        );
        // App profile inheriting from common -> from_common is true.
        assert_eq!(
            cfg.effective_binding_with_source("app:csp", "fm1/btn.FX"),
            Some((common_binding, true))
        );
        // App profile overriding common -> from_common is false.
        assert_eq!(
            cfg.effective_binding_with_source("app:csp", "fm1/btn.HOME"),
            Some((app_binding, false))
        );
        // Unassigned -> None.
        assert_eq!(
            cfg.effective_binding_with_source("app:csp", "fm1/btn.SEL"),
            None
        );
    }

    #[test]
    fn repeat_alone_keeps_binding_non_empty() {
        assert!(Binding::default().is_empty());
        assert!(
            Binding {
                repeat: Some(1),
                ..Default::default()
            }
            .is_empty()
        );
        assert!(
            !Binding {
                repeat: Some(5),
                ..Default::default()
            }
            .is_empty()
        );
    }

    #[test]
    fn profile_for_app_ignores_display_name_when_app_is_set() {
        let mut cfg = Config::default();
        cfg.profiles.push(Profile {
            id: "app:photoshop".into(),
            name: "Finder".into(),
            app: Some("Adobe Photoshop".into()),
            bindings: BTreeMap::new(),
        });
        assert!(cfg.profile_for_app("Finder").is_none());
        assert_eq!(
            cfg.profile_for_app("Adobe Photoshop")
                .map(|p| p.id.as_str()),
            Some("app:photoshop")
        );
    }

    #[test]
    fn validate_checks_devices_and_open_paths_and_bundle_duplicate_apps() {
        // Invalid device ID / layout / channel / shift
        let mut dup = Config::default();
        dup.devices.push(dup.devices[0].clone());
        assert!(dup.validate().is_err());

        let mut bad_layout = Config::default();
        bad_layout.devices[0].layout = "unknown-device".into();
        assert!(bad_layout.validate().is_err());

        let mut bad_ch = Config::default();
        bad_ch.devices[0].channel = Some(0);
        assert!(bad_ch.validate().is_err());
        bad_ch.devices[0].channel = Some(17);
        assert!(bad_ch.validate().is_err());

        let mut bad_shift = Config::default();
        bad_shift.devices[0].shift = i32::MAX;
        assert!(bad_shift.validate().is_err());

        // Action::Open requires absolute filesystem path
        assert!(
            validate_action(
                &Action::Open {
                    target: "/Applications/Safari.app".into()
                },
                false
            )
            .is_ok()
        );
        assert!(
            validate_action(
                &Action::Open {
                    target: r"C:\Windows\notepad.exe".into()
                },
                false
            )
            .is_ok()
        );
        assert!(
            validate_action(
                &Action::Open {
                    target: r"\\server\share\file.txt".into()
                },
                false
            )
            .is_ok()
        );
        for bad in [
            "-a",
            "relative/path",
            "https://example.com",
            "file:///etc/passwd",
            "/tmp/\nfoo",
        ] {
            assert!(
                validate_action(&Action::Open { target: bad.into() }, false).is_err(),
                "{bad:?} should be rejected for Action::Open"
            );
        }

        // ProfileBundle rejects duplicate normalized app targets
        let p1 = Profile {
            id: "app:one".into(),
            name: "Photoshop 1".into(),
            app: Some("/Applications/Photoshop.app".into()),
            bindings: BTreeMap::new(),
        };
        let p2 = Profile {
            id: "app:two".into(),
            name: "Photoshop 2".into(),
            app: Some("Photoshop.exe".into()),
            bindings: BTreeMap::new(),
        };
        assert!(ProfileBundle::new(vec![p1, p2]).validate().is_err());

        // merge_profiles prefers app match over id match when they differ
        let existing = vec![
            Config::default().profiles.remove(0),
            Profile {
                id: "app:a".into(),
                name: "App A".into(),
                app: Some("AppA".into()),
                bindings: BTreeMap::new(),
            },
            Profile {
                id: "app:b".into(),
                name: "App B".into(),
                app: Some("AppB".into()),
                bindings: BTreeMap::new(),
            },
        ];
        let incoming = vec![Profile {
            id: "app:a".into(),
            name: "App B Updated".into(),
            app: Some("AppB".into()),
            bindings: BTreeMap::new(),
        }];
        let merged = merge_profiles(&existing, incoming);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[1].name, "App A");
        assert_eq!(merged[2].name, "App B Updated");
        assert_eq!(merged[2].id, "app:b");
    }
}
