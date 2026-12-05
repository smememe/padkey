//! The running part: settings, note lookup and the engine behind one lock, plus the timer
//! thread that fires long presses. MIDI comes in on midir's threads; key events go out from here.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::actions::{Executor, RunContext};
use crate::config::{self, Binding, COMMON_PROFILE, Config, Instance, Profile};
use crate::engine::{Effect, Engine, Fired, KeyEvent};
use crate::layouts::{self, Index};
use crate::menus;
use crate::modtap;
use crate::sender;

pub struct Runtime {
    pub config: Config,
    path: PathBuf,
    index: Index,
    engine: Engine,
    /// Active profile in use (updated from the frontmost application when app-specific profiles exist).
    profile: String,
    /// Active profile ID and whether the resolved binding came from `common`, recorded when each
    /// currently held / pending control was pressed.
    pressed_profiles: HashMap<String, (String, bool)>,
    /// True when the initial `config.json` failed to load; prevents background writes (such as
    /// `take_close_hint`) from silently overwriting a broken file before the user explicitly saves.
    load_failed: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FiredEvent {
    binding_key: String,
    profile: String,
    what: &'static str,
    error: Option<String>,
}

pub struct Shared {
    pub rt: Mutex<Runtime>,
    /// Serializes `modtap::set_held` + `sender::post` across threads in the exact order state transitions occurred.
    /// Always acquired while holding `rt` (lock order: `rt` -> `send_lock`), then held across the post after `rt` is dropped.
    send_lock: Mutex<()>,
    wake: Condvar,
    app: AppHandle,
    executor: Executor,
}

impl Runtime {
    pub fn load(path: PathBuf) -> (Runtime, Option<String>) {
        let (config, problem) = match config::load(&path) {
            Ok(c) => (c, None),
            // A broken file is kept as it is (not overwritten) until the user changes something.
            Err(e) => (Config::default(), Some(e)),
        };
        let load_failed = problem.is_some();
        let index = Index::new(layouts::built_in(), &config.devices);
        (
            Runtime {
                config,
                path,
                index,
                engine: Engine::default(),
                profile: COMMON_PROFILE.into(),
                pressed_profiles: HashMap::new(),
                load_failed,
            },
            problem,
        )
    }

    fn binding_with_source(&self, key: &str) -> Option<(Binding, bool)> {
        self.config
            .effective_binding_with_source(&self.profile, key)
    }

    fn has_app_profiles(&self) -> bool {
        self.config.profiles.iter().any(|p| p.id != COMMON_PROFILE)
    }

    fn resolve_profile_for_app(&self, front_app: Option<&str>) -> String {
        if let Some(app_name) = front_app
            && let Some(p) = self.config.profile_for_app(app_name)
        {
            return p.id.clone();
        }
        COMMON_PROFILE.into()
    }

    fn commit(&mut self, next: Config) -> Result<(), String> {
        if self.load_failed && self.path.exists() {
            let bak = self.path.with_extension("json.broken.bak");
            if let Some(dir) = bak.parent() {
                std::fs::create_dir_all(dir).map_err(|e| {
                    format!("設定フォルダを作れませんでした ({}): {e}", dir.display())
                })?;
            }
            std::fs::copy(&self.path, &bak).map_err(|e| {
                format!(
                    "壊れた設定ファイルを退避できませんでした ({}): {e}",
                    bak.display()
                )
            })?;
        }
        config::save(&self.path, &next)?;
        self.config = next;
        self.index = Index::new(layouts::built_in(), &self.config.devices);
        self.load_failed = false;
        Ok(())
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }
}

impl Shared {
    pub fn new(app: AppHandle, rt: Runtime) -> Arc<Shared> {
        let err_app = app.clone();
        let executor = Executor::start(Box::new(move |key, e| {
            let _ = err_app.emit(
                "fired",
                FiredEvent {
                    binding_key: key.to_string(),
                    profile: COMMON_PROFILE.into(),
                    what: "error",
                    error: Some(e.to_string()),
                },
            );
        }));
        let shared = Arc::new(Shared {
            rt: Mutex::new(rt),
            send_lock: Mutex::new(()),
            wake: Condvar::new(),
            app,
            executor,
        });
        let s = shared.clone();
        thread::Builder::new()
            .name("padkey-long-press".into())
            .spawn(move || s.timer_loop())
            .expect("failed to start the long-press timer");
        shared
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Runtime> {
        // A panic while holding the lock must not stop the input from working.
        self.rt.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Called for every note-on / note-off from any port.
    pub fn on_note(&self, port_name: &str, channel: u8, note: u8, on: bool) {
        // When a control is pressed and app-specific profiles are configured, check the frontmost app outside the lock.
        let front_app = if on && self.lock().has_app_profiles() {
            menus::frontmost_app()
        } else {
            None
        };
        let mut rt = self.lock();
        if on {
            rt.profile = rt.resolve_profile_for_app(front_app.as_deref());
        }
        let Some(hit) = rt.index.find(port_name, channel, note) else {
            return;
        };
        let key = hit.binding_key();
        let ((effects, fired), fired_profile, from_common) = if on {
            let prof = rt.profile.clone();
            let long_ms = rt.config.long_press_ms;
            let resolved = rt.binding_with_source(&key);
            let from_common = resolved
                .as_ref()
                .map_or(prof == COMMON_PROFILE, |(_, c)| *c);
            let binding = resolved.map(|(b, _)| b);
            let out = rt
                .engine
                .press(&key, binding.as_ref(), hit.is_knob, Instant::now(), long_ms);
            if !hit.is_knob && binding.is_some() {
                rt.pressed_profiles
                    .insert(key.clone(), (prof.clone(), from_common));
            }
            (out, prof, from_common)
        } else {
            let (prof, from_common) = rt
                .pressed_profiles
                .remove(&key)
                .unwrap_or_else(|| (rt.profile.clone(), rt.profile == COMMON_PROFILE));
            (rt.engine.release(&key), prof, from_common)
        };
        let held = rt.engine.held_modifiers();
        let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
        drop(rt);
        modtap::set_held(&held);
        if on {
            self.wake.notify_all(); // a long press may have started
        }
        self.send(&key, &fired_profile, from_common, effects, &held, fired);
    }

    /// Hotkeys are posted here and now; other actions go to the executor thread.
    fn send(
        &self,
        key: &str,
        profile: &str,
        from_common: bool,
        effects: Vec<Effect>,
        held: &[crate::keymap::Modifier],
        fired: Option<Fired>,
    ) {
        if effects.is_empty() && fired.is_none() {
            return;
        }
        let mut error = None;
        let dedup_key = if matches!(fired, Some(Fired::LongPress)) {
            format!("{key}#long")
        } else {
            key.to_string()
        };
        let mut iter = effects.into_iter().peekable();
        while let Some(effect) = iter.next() {
            match effect {
                Effect::Keys(events) => {
                    if let Err(e) = sender::post(&events, held) {
                        error = Some(e);
                    }
                }
                Effect::Run(action) => {
                    let mut repeat = 1usize;
                    while let Some(Effect::Run(next_action)) = iter.peek() {
                        if next_action == &action {
                            repeat += 1;
                            iter.next();
                        } else {
                            break;
                        }
                    }
                    self.executor.submit_with_repeat(
                        key,
                        &dedup_key,
                        action,
                        repeat,
                        RunContext::for_current_os(from_common, None),
                    );
                }
            }
        }
        if let Some(e) = &error {
            eprintln!("PadKey: {e}");
        }
        if let Some(f) = fired {
            let what = match f {
                Fired::Press => "press",
                Fired::LongPress => "longPress",
                Fired::HoldStart => "holdStart",
                Fired::HoldEnd => "holdEnd",
            };
            let _ = self.app.emit(
                "fired",
                FiredEvent {
                    binding_key: key.to_string(),
                    profile: profile.to_string(),
                    what,
                    error,
                },
            );
        }
    }

    fn timer_loop(&self) {
        let mut rt = self.lock();
        loop {
            let wait = match rt.engine.next_deadline() {
                Some(t) => t.saturating_duration_since(Instant::now()),
                None => Duration::from_secs(3600),
            };
            if !wait.is_zero() {
                rt = self
                    .wake
                    .wait_timeout(rt, wait)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
            let due = rt.engine.tick(Instant::now());
            if due.is_empty() {
                continue;
            }
            let due_with_profiles: Vec<(String, String, bool, Effect)> = due
                .into_iter()
                .map(|(key, effect)| {
                    let (prof, from_common) = rt
                        .pressed_profiles
                        .remove(&key)
                        .unwrap_or_else(|| (rt.profile.clone(), rt.profile == COMMON_PROFILE));
                    (key, prof, from_common, effect)
                })
                .collect();
            let held = rt.engine.held_modifiers();
            let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
            drop(rt);
            modtap::set_held(&held);
            for (key, prof, from_common, effect) in due_with_profiles {
                self.send(
                    &key,
                    &prof,
                    from_common,
                    vec![effect],
                    &held,
                    Some(Fired::LongPress),
                );
            }
            drop(_send_guard);
            rt = self.lock();
        }
    }

    pub fn set_binding(
        &self,
        profile: Option<String>,
        key: String,
        binding: Option<Binding>,
    ) -> Result<Config, String> {
        if let Some(b) = &binding {
            config::validate_binding(&key, b)?;
        }
        let mut rt = self.lock();
        let mut next = rt.config.clone();
        let target_profile = profile.unwrap_or_else(|| COMMON_PROFILE.into());
        let bindings = &mut next
            .profile_mut(&target_profile)
            .ok_or("プロファイルが見つかりません")?
            .bindings;
        match binding.filter(|b| !b.is_empty()) {
            Some(b) => {
                bindings.insert(key, b);
            }
            None => {
                bindings.remove(&key);
            }
        }
        rt.commit(next)?;
        let released = rt.release_all_keys();
        let held = rt.engine.held_modifiers();
        let out = rt.config.clone();
        let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
        drop(rt);
        modtap::set_held(&held);
        let _ = sender::post(&released, &held);
        Ok(out)
    }

    pub fn set_profiles(&self, profiles: Vec<Profile>) -> Result<Config, String> {
        let mut rt = self.lock();
        let mut next = rt.config.clone();
        next.profiles = profiles;
        next.validate()?;
        rt.commit(next)?;
        if rt.config.profile(&rt.profile).is_none() {
            rt.profile = COMMON_PROFILE.into();
        }
        let released = rt.release_all_keys();
        let out = rt.config.clone();
        let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
        drop(rt);
        modtap::set_held(&[]);
        let _ = sender::post(&released, &[]);
        Ok(out)
    }

    /// Atomically backs up `config.json` (to `config.json.bak`), merges `incoming` profiles, and saves.
    pub fn import_profiles(&self, incoming: Vec<Profile>) -> Result<Config, String> {
        let mut rt = self.lock();
        rt.backup_current_config()?;
        let mut next = rt.config.clone();
        next.profiles = config::merge_profiles(&rt.config.profiles, incoming);
        next.validate()?;
        rt.commit(next)?;
        if rt.config.profile(&rt.profile).is_none() {
            rt.profile = COMMON_PROFILE.into();
        }
        let released = rt.release_all_keys();
        let out = rt.config.clone();
        let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
        drop(rt);
        modtap::set_held(&[]);
        let _ = sender::post(&released, &[]);
        Ok(out)
    }

    pub fn set_devices(&self, devices: Vec<Instance>) -> Result<Config, String> {
        let mut rt = self.lock();
        let mut next = rt.config.clone();
        next.devices = devices;
        next.validate()?;
        rt.commit(next)?;
        let released = rt.release_all_keys();
        let out = rt.config.clone();
        let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
        drop(rt);
        modtap::set_held(&[]);
        let _ = sender::post(&released, &[]);
        Ok(out)
    }

    pub fn replace_config(&self, next: Config) -> Result<Config, String> {
        let mut rt = self.lock();
        let released = rt.replace_config(next)?;
        let out = rt.config.clone();
        let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
        drop(rt);
        modtap::set_held(&[]);
        let _ = sender::post(&released, &[]);
        Ok(out)
    }

    #[cfg(target_os = "macos")]
    pub fn set_show_in_dock(&self, on: bool) -> Result<Config, String> {
        let mut rt = self.lock();
        let mut next = rt.config.clone();
        next.show_in_dock = on;
        rt.commit(next)?;
        Ok(rt.config.clone())
    }

    /// Marks the first-close notice as shown. Returns true only the first time (the caller shows it then).
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn take_close_hint(&self) -> Result<bool, String> {
        self.lock().take_close_hint()
    }

    pub fn set_long_press_ms(&self, ms: u32) -> Result<Config, String> {
        let mut rt = self.lock();
        let mut next = rt.config.clone();
        next.long_press_ms = ms;
        next.validate()?;
        rt.commit(next)?;
        Ok(rt.config.clone())
    }

    /// Releases any keys currently held down by hold actions (called before the app exits).
    pub fn release_all_keys(&self) {
        let mut rt = self.lock();
        let released = rt.release_all_keys();
        let _send_guard = self.send_lock.lock().unwrap_or_else(|p| p.into_inner());
        drop(rt);
        modtap::set_held(&[]);
        if !released.is_empty() {
            let _ = sender::post(&released, &[]);
        }
    }
}

impl Runtime {
    pub fn backup_current_config(&self) -> Result<(), String> {
        let bak_path = self.path.with_extension("json.bak");
        if self.path.exists() {
            if let Some(dir) = bak_path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| {
                    format!("設定フォルダを作れませんでした ({}): {e}", dir.display())
                })?;
            }
            std::fs::copy(&self.path, &bak_path).map_err(|e| {
                format!(
                    "今の設定をバックアップできませんでした ({}): {e}",
                    bak_path.display()
                )
            })?;
        } else {
            config::save(&bak_path, &self.config).map_err(|e| {
                format!(
                    "今の設定をバックアップできませんでした ({}): {e}",
                    bak_path.display()
                )
            })?;
        }
        Ok(())
    }
    pub fn replace_config(&mut self, next: Config) -> Result<Vec<KeyEvent>, String> {
        next.validate()?;
        self.commit(next)?;
        Ok(self.release_all_keys())
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn take_close_hint(&mut self) -> Result<bool, String> {
        if self.load_failed || self.config.close_hint_shown {
            return Ok(false);
        }
        let mut next = self.config.clone();
        next.close_hint_shown = true;
        self.commit(next)?;
        Ok(true)
    }

    pub fn release_all_keys(&mut self) -> Vec<KeyEvent> {
        self.pressed_profiles.clear();
        self.engine.release_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Action;
    use crate::keymap::Modifier;
    use std::fs;

    #[test]
    fn commit_invalid_config_leaves_runtime_and_disk_unchanged() {
        let dir = std::env::temp_dir().join(format!("padkey-rt-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let mut initial = Config::default();
        initial
            .profile_mut(COMMON_PROFILE)
            .unwrap()
            .bindings
            .insert(
                "fm1/btn.FX".into(),
                Binding {
                    label: Some("元の設定".into()),
                    press: Some(Action::Key {
                        key: "KeyZ".into(),
                        mods: vec![Modifier::Cmd],
                        hold: false,
                    }),
                    ..Default::default()
                },
            );
        config::save(&path, &initial).unwrap();

        let (mut rt, problem) = Runtime::load(path.clone());
        assert!(problem.is_none());

        let mut bad = initial.clone();
        bad.format = "not-padkey".into();
        assert!(rt.replace_config(bad).is_err());
        assert_eq!(rt.config, initial);
        assert_eq!(config::load(&path).unwrap(), initial);

        let mut bad_ver = initial.clone();
        bad_ver.version = 2;
        assert!(rt.replace_config(bad_ver).is_err());
        assert_eq!(rt.config, initial);
        assert_eq!(config::load(&path).unwrap(), initial);

        let mut bad_key = initial.clone();
        bad_key
            .profile_mut(COMMON_PROFILE)
            .unwrap()
            .bindings
            .insert(
                "fm1/btn.SEL".into(),
                Binding {
                    press: Some(Action::Key {
                        key: "UnknownKey".into(),
                        mods: vec![],
                        hold: false,
                    }),
                    ..Default::default()
                },
            );
        assert!(rt.replace_config(bad_key).is_err());
        assert_eq!(rt.config, initial);
        assert_eq!(config::load(&path).unwrap(), initial);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn release_all_keys_drains_held_keys() {
        let dir =
            std::env::temp_dir().join(format!("padkey-rt-release-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let (mut rt, _) = Runtime::load(path);
        let hold_binding = Binding {
            press: Some(Action::Key {
                key: "AltLeft".into(),
                mods: vec![],
                hold: true,
            }),
            ..Default::default()
        };
        let _ = rt.engine.press(
            "fm1/btn.FX",
            Some(&hold_binding),
            false,
            Instant::now(),
            300,
        );
        assert_eq!(rt.engine.held_modifiers(), vec![Modifier::Alt]);

        let released = rt.release_all_keys();
        assert_eq!(released.len(), 1);
        assert!(!released[0].down);
        assert!(rt.engine.held_modifiers().is_empty());
        assert!(rt.release_all_keys().is_empty());

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn switching_profile_while_key_is_held_keeps_original_action_until_release() {
        let dir =
            std::env::temp_dir().join(format!("padkey-rt-hold-switch-{}", std::process::id()));
        let (mut rt, _) = Runtime::load(dir.join("config.json"));

        // Common profile: btn.FX holds AltLeft, btn.SEL has a long press (tap KeyA, long KeyB).
        rt.config
            .profile_mut(COMMON_PROFILE)
            .unwrap()
            .bindings
            .insert(
                "fm1/btn.FX".into(),
                Binding {
                    press: Some(Action::Key {
                        key: "AltLeft".into(),
                        mods: vec![],
                        hold: true,
                    }),
                    ..Default::default()
                },
            );
        rt.config
            .profile_mut(COMMON_PROFILE)
            .unwrap()
            .bindings
            .insert(
                "fm1/btn.SEL".into(),
                Binding {
                    press: Some(Action::Key {
                        key: "KeyA".into(),
                        mods: vec![],
                        hold: false,
                    }),
                    long_press: Some(Action::Key {
                        key: "KeyB".into(),
                        mods: vec![],
                        hold: false,
                    }),
                    ..Default::default()
                },
            );

        // App profile ("CLIP STUDIO PAINT"): overrides btn.FX to hold ShiftLeft, btn.SEL to KeyZ, and btn.HOME to KeyP.
        let mut app_bindings = std::collections::BTreeMap::new();
        app_bindings.insert(
            "fm1/btn.FX".into(),
            Binding {
                press: Some(Action::Key {
                    key: "ShiftLeft".into(),
                    mods: vec![],
                    hold: true,
                }),
                ..Default::default()
            },
        );
        app_bindings.insert(
            "fm1/btn.SEL".into(),
            Binding {
                press: Some(Action::Key {
                    key: "KeyZ".into(),
                    mods: vec![],
                    hold: false,
                }),
                ..Default::default()
            },
        );
        app_bindings.insert(
            "fm1/btn.HOME".into(),
            Binding {
                press: Some(Action::Key {
                    key: "KeyP".into(),
                    mods: vec![],
                    hold: false,
                }),
                ..Default::default()
            },
        );
        rt.config.profiles.push(Profile {
            id: "app:csp".into(),
            name: "CLIP STUDIO PAINT".into(),
            app: Some("CLIP STUDIO PAINT".into()),
            bindings: app_bindings,
        });

        let t0 = Instant::now();
        // 1. Press btn.FX (hold AltLeft) and btn.SEL (pending long press) while in the common profile.
        rt.profile = rt.resolve_profile_for_app(Some("Finder"));
        assert_eq!(rt.profile, COMMON_PROFILE);
        let (b_fx, fx_from_common) = rt.binding_with_source("fm1/btn.FX").unwrap();
        let (_, fired_fx) = rt.engine.press("fm1/btn.FX", Some(&b_fx), false, t0, 300);
        rt.pressed_profiles
            .insert("fm1/btn.FX".into(), (rt.profile.clone(), fx_from_common));
        assert_eq!(fired_fx, Some(Fired::HoldStart));
        assert_eq!(rt.engine.held_modifiers(), vec![Modifier::Alt]);

        let (b_sel, sel_from_common) = rt.binding_with_source("fm1/btn.SEL").unwrap();
        let (eff_sel, fired_sel) = rt.engine.press("fm1/btn.SEL", Some(&b_sel), false, t0, 300);
        rt.pressed_profiles
            .insert("fm1/btn.SEL".into(), (rt.profile.clone(), sel_from_common));
        assert!(eff_sel.is_empty() && fired_sel.is_none());

        // 2. While both keys are still held down, the user switches to CLIP STUDIO PAINT and presses btn.HOME.
        rt.profile = rt.resolve_profile_for_app(Some("CLIP STUDIO PAINT"));
        assert_eq!(rt.profile, "app:csp");
        let (b_home, home_from_common) = rt.binding_with_source("fm1/btn.HOME").unwrap();
        assert!(!home_from_common);
        let (eff_home, fired_home) = rt.engine.press(
            "fm1/btn.HOME",
            Some(&b_home),
            false,
            t0 + Duration::from_millis(50),
            300,
        );
        assert_eq!(fired_home, Some(Fired::Press));
        assert_eq!(eff_home.len(), 1);

        // 3. Releasing btn.FX and btn.SEL in the new app still releases AltLeft and fires KeyA from the original profile.
        let (orig_fx_prof, orig_fx_common) = rt.pressed_profiles.remove("fm1/btn.FX").unwrap();
        assert_eq!(orig_fx_prof, COMMON_PROFILE);
        assert!(orig_fx_common);
        let (rel_fx, fired_rel_fx) = rt.engine.release("fm1/btn.FX");
        assert_eq!(fired_rel_fx, Some(Fired::HoldEnd));
        assert_eq!(
            rel_fx,
            vec![Effect::Keys(vec![KeyEvent {
                code: crate::keymap::mac_code("AltLeft").unwrap(),
                down: false,
                mods: vec![],
                modifier_key: true,
            }])]
        );
        assert!(rt.engine.held_modifiers().is_empty());

        let (orig_sel_prof, orig_sel_common) = rt.pressed_profiles.remove("fm1/btn.SEL").unwrap();
        assert_eq!(orig_sel_prof, COMMON_PROFILE);
        assert!(orig_sel_common);
        let (rel_sel, fired_rel_sel) = rt.engine.release("fm1/btn.SEL");
        assert_eq!(fired_rel_sel, Some(Fired::Press));
        let key_a = crate::keymap::mac_code("KeyA").unwrap();
        assert_eq!(
            rel_sel,
            vec![Effect::Keys(vec![
                KeyEvent {
                    code: key_a,
                    down: true,
                    mods: vec![],
                    modifier_key: false
                },
                KeyEvent {
                    code: key_a,
                    down: false,
                    mods: vec![],
                    modifier_key: false
                },
            ])]
        );

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn take_close_hint_does_not_overwrite_corrupt_config_file() {
        let dir =
            std::env::temp_dir().join(format!("padkey-corrupt-hint-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let broken = "{ not valid json";
        fs::write(&path, broken).unwrap();

        let (mut rt, problem) = Runtime::load(path.clone());
        assert!(problem.is_some());
        assert!(rt.load_failed);
        // Closing the window while in broken-config fallback must not overwrite the user's file.
        assert_eq!(rt.take_close_hint(), Ok(false));
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);

        // First explicit save backs up the broken file to `config.json.broken.bak` before overwriting.
        rt.commit(Config::default()).unwrap();
        assert!(!rt.load_failed);
        assert_eq!(
            fs::read_to_string(path.with_extension("json.broken.bak")).unwrap(),
            broken
        );

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn replace_config_failure_keeps_held_keys_intact() {
        let dir = std::env::temp_dir().join(format!("padkey-hold-err-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let (mut rt, problem) = Runtime::load(path.clone());
        assert!(problem.is_none());

        let hold_binding = Binding {
            press: Some(Action::Key {
                key: "AltLeft".into(),
                mods: vec![],
                hold: true,
            }),
            ..Default::default()
        };
        let t0 = Instant::now();
        rt.engine
            .press("fm1/btn.FX", Some(&hold_binding), false, t0, 300);
        assert_eq!(rt.engine.held_modifiers(), vec![Modifier::Alt]);

        // An invalid config fails validation before releasing held keys.
        let bad = Config {
            version: 999,
            ..Default::default()
        };
        assert!(rt.replace_config(bad).is_err());
        assert_eq!(rt.engine.held_modifiers(), vec![Modifier::Alt]);

        // A valid config succeeds and returns the key-up events.
        let released = rt.replace_config(Config::default()).unwrap();
        assert!(!released.is_empty());
        assert!(rt.engine.held_modifiers().is_empty());

        fs::remove_dir_all(&dir).ok();
    }
}
