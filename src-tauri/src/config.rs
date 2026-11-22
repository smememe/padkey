//! The settings file: registered devices and the bindings of each profile.
//! Stored as JSON in the app's config folder; written atomically (temp file + rename).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::keymap::{self, Modifier};

pub const FORMAT: &str = "padkey-config";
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
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_press: Option<Action>,
}

impl Binding {
    pub fn is_empty(&self) -> bool {
        self.label.as_deref().unwrap_or("").is_empty() && self.press.is_none() && self.long_press.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Key: `<instance id>/<control id>` or `<instance id>/<control id>:cw|ccw` for knobs.
    #[serde(default)]
    pub bindings: BTreeMap<String, Binding>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub format: String,
    pub version: u32,
    #[serde(default = "default_long_press_ms")]
    pub long_press_ms: u32,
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
            devices: vec![
                Instance { id: "fm1".into(), layout: "fm1".into(), name: "FM-1".into(), shift: 0, channel: None },
                Instance {
                    id: "smc-1".into(),
                    layout: "smc-pad-pocket".into(),
                    name: "SMC-PAD Pocket 1".into(),
                    shift: 0,
                    channel: None,
                },
            ],
            profiles: vec![Profile { id: COMMON_PROFILE.into(), name: "共通プロファイル".into(), bindings: BTreeMap::new() }],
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

    /// Checks everything a hand-edited or old file could get wrong. Returns a message for the user.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("PadKey の設定ファイルではありません (format: {})", self.format));
        }
        if self.version != VERSION {
            return Err(format!("この版の設定ファイルには対応していません (version: {})", self.version));
        }
        if !(150..=2000).contains(&self.long_press_ms) {
            return Err(format!("長押しの時間は 150〜2000 ミリ秒にしてください ({})", self.long_press_ms));
        }
        if self.profile(COMMON_PROFILE).is_none() {
            return Err("共通プロファイルがありません".into());
        }
        for p in &self.profiles {
            for (key, b) in &p.bindings {
                validate_binding(key, b)?;
            }
        }
        Ok(())
    }
}

pub fn validate_binding(key: &str, b: &Binding) -> Result<(), String> {
    if let Some(l) = &b.label {
        if l.chars().count() > LABEL_MAX {
            return Err(format!("{key}: 表示名は {LABEL_MAX} 文字までです"));
        }
    }
    let is_knob = key.ends_with(":cw") || key.ends_with(":ccw");
    for a in [&b.press, &b.long_press].into_iter().flatten() {
        let Action::Key { key: k, hold, .. } = a;
        if !keymap::is_known(k) {
            return Err(format!("{key}: 送れないキーです ({k})"));
        }
        if *hold && is_knob {
            return Err(format!("{key}: ノブは押し続ける設定にできません"));
        }
    }
    if b.long_press.is_some() {
        if is_knob {
            return Err(format!("{key}: ノブには長押しを設定できません"));
        }
        if matches!(b.press, Some(Action::Key { hold: true, .. })) {
            return Err(format!("{key}: 長押しを使うときは、押したときの操作を「押し続ける」にできません"));
        }
        if matches!(b.long_press, Some(Action::Key { hold: true, .. })) {
            return Err(format!("{key}: 長押しの操作は「押し続ける」にできません"));
        }
    }
    Ok(())
}

pub fn load(path: &Path) -> Result<Config, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("設定ファイルを読めませんでした ({}): {e}", path.display())),
    };
    let config: Config =
        serde_json::from_str(&text).map_err(|e| format!("設定ファイルの形が正しくありません ({}): {e}", path.display()))?;
    config.validate()?;
    Ok(config)
}

pub fn save(path: &Path, config: &Config) -> Result<(), String> {
    config.validate()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("設定フォルダを作れませんでした ({}): {e}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(config).map_err(|e| format!("設定を書き出せませんでした: {e}"))?;
    let tmp: PathBuf = path.with_extension("json.tmp");
    fs::write(&tmp, json + "\n").map_err(|e| format!("設定を保存できませんでした ({}): {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("設定を保存できませんでした ({}): {e}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: &str, hold: bool) -> Action {
        Action::Key { key: k.into(), mods: vec![Modifier::Cmd], hold }
    }

    #[test]
    fn default_is_valid_and_round_trips() {
        let c = Config::default();
        c.validate().unwrap();
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn rules() {
        let ok = Binding { label: Some("取り消し".into()), press: Some(key("KeyZ", false)), long_press: Some(key("KeyS", false)) };
        validate_binding("fm1/btn.FX", &ok).unwrap();
        let hold_and_long = Binding { press: Some(key("KeyZ", true)), long_press: Some(key("KeyS", false)), ..Default::default() };
        assert!(validate_binding("fm1/btn.FX", &hold_and_long).is_err());
        let knob_long = Binding { press: Some(key("KeyZ", false)), long_press: Some(key("KeyS", false)), ..Default::default() };
        assert!(validate_binding("fm1/knob.KNOB1:cw", &knob_long).is_err());
        let knob_hold = Binding { press: Some(key("KeyZ", true)), ..Default::default() };
        assert!(validate_binding("fm1/knob.KNOB1:cw", &knob_hold).is_err());
        let bad_key = Binding { press: Some(key("Nope", false)), ..Default::default() };
        assert!(validate_binding("fm1/btn.FX", &bad_key).is_err());
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("padkey-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let mut c = Config::default();
        c.profile_mut(COMMON_PROFILE).unwrap().bindings.insert(
            "fm1/btn.FX".into(),
            Binding { label: None, press: Some(key("KeyZ", false)), long_press: None },
        );
        save(&path, &c).unwrap();
        assert_eq!(load(&path).unwrap(), c);
        assert_eq!(load(&dir.join("missing.json")).unwrap(), Config::default());
        fs::remove_dir_all(&dir).ok();
    }
}
