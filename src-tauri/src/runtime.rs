//! The running part: settings, note lookup and the engine behind one lock, plus the timer
//! thread that fires long presses. MIDI comes in on midir's threads; key events go out from here.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::config::{self, Binding, Config, Instance, Profile, COMMON_PROFILE};
use crate::actions::Executor;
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
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FiredEvent {
    binding_key: String,
    what: &'static str,
    error: Option<String>,
}

pub struct Shared {
    pub rt: Mutex<Runtime>,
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
        let index = Index::new(layouts::built_in(), &config.devices);
        (Runtime { config, path, index, engine: Engine::default(), profile: COMMON_PROFILE.into() }, problem)
    }

    fn binding(&self, key: &str) -> Option<Binding> {
        self.config.effective_binding(&self.profile, key)
    }

    fn has_app_profiles(&self) -> bool {
        self.config.profiles.iter().any(|p| p.id != COMMON_PROFILE)
    }

    fn resolve_profile_for_app(&self, front_app: Option<&str>) -> String {
        if let Some(app_name) = front_app {
            if let Some(p) = self.config.profile_for_app(app_name) {
                return p.id.clone();
            }
        }
        COMMON_PROFILE.into()
    }

    fn commit(&mut self, next: Config) -> Result<(), String> {
        config::save(&self.path, &next)?;
        self.config = next;
        self.index = Index::new(layouts::built_in(), &self.config.devices);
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
            let _ = err_app.emit("fired", FiredEvent { binding_key: key.to_string(), what: "error", error: Some(e.to_string()) });
        }));
        let shared = Arc::new(Shared { rt: Mutex::new(rt), wake: Condvar::new(), app, executor });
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
        let Some(hit) = rt.index.find(port_name, channel, note) else { return };
        let key = hit.binding_key();
        let long_ms = rt.config.long_press_ms;
        let binding = rt.binding(&key);
        let (effects, fired) = if on {
            rt.engine.press(&key, binding.as_ref(), hit.is_knob, Instant::now(), long_ms)
        } else {
            rt.engine.release(&key)
        };
        let held = rt.engine.held_modifiers();
        drop(rt);
        modtap::set_held(&held);
        if on {
            self.wake.notify_all(); // a long press may have started
        }
        self.send(&key, effects, &held, fired);
    }

    /// Hotkeys are posted here and now; other actions go to the executor thread.
    fn send(&self, key: &str, effects: Vec<Effect>, held: &[crate::keymap::Modifier], fired: Option<Fired>) {
        if effects.is_empty() && fired.is_none() {
            return;
        }
        let mut error = None;
        for effect in effects {
            match effect {
                Effect::Keys(events) => {
                    if let Err(e) = sender::post(&events, held) {
                        error = Some(e);
                    }
                }
                Effect::Run(action) => self.executor.submit(key, action),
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
            let _ = self.app.emit("fired", FiredEvent { binding_key: key.to_string(), what, error });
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
                rt = self.wake.wait_timeout(rt, wait).unwrap_or_else(|p| p.into_inner()).0;
            }
            let due = rt.engine.tick(Instant::now());
            if due.is_empty() {
                continue;
            }
            let held = rt.engine.held_modifiers();
            drop(rt);
            modtap::set_held(&held);
            for (key, effect) in due {
                self.send(&key, vec![effect], &held, Some(Fired::LongPress));
            }
            rt = self.lock();
        }
    }

    pub fn set_binding(&self, profile: Option<String>, key: String, binding: Option<Binding>) -> Result<Config, String> {
        if let Some(b) = &binding {
            config::validate_binding(&key, b)?;
        }
        let mut rt = self.lock();
        let released = rt.engine.release_all();
        let held = rt.engine.held_modifiers();
        let mut next = rt.config.clone();
        let target_profile = profile.unwrap_or_else(|| COMMON_PROFILE.into());
        let bindings = &mut next.profile_mut(&target_profile).ok_or("プロファイルが見つかりません")?.bindings;
        match binding.filter(|b| !b.is_empty()) {
            Some(b) => {
                bindings.insert(key, b);
            }
            None => {
                bindings.remove(&key);
            }
        }
        rt.commit(next)?;
        let out = rt.config.clone();
        drop(rt);
        modtap::set_held(&held);
        let _ = sender::post(&released, &held);
        Ok(out)
    }

    pub fn set_profiles(&self, profiles: Vec<Profile>) -> Result<Config, String> {
        let mut rt = self.lock();
        let released = rt.engine.release_all();
        let mut next = rt.config.clone();
        next.profiles = profiles;
        next.validate()?;
        if next.profile(&rt.profile).is_none() {
            rt.profile = COMMON_PROFILE.into();
        }
        rt.commit(next)?;
        let out = rt.config.clone();
        drop(rt);
        modtap::set_held(&[]);
        let _ = sender::post(&released, &[]);
        Ok(out)
    }

    pub fn set_devices(&self, devices: Vec<Instance>) -> Result<Config, String> {
        let mut rt = self.lock();
        let released = rt.engine.release_all();
        let mut next = rt.config.clone();
        next.devices = devices;
        rt.commit(next)?;
        let out = rt.config.clone();
        drop(rt);
        modtap::set_held(&[]);
        let _ = sender::post(&released, &[]);
        Ok(out)
    }

    pub fn replace_config(&self, next: Config) -> Result<Config, String> {
        let mut rt = self.lock();
        let released = rt.replace_config(next)?;
        let out = rt.config.clone();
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

    /// Releases any keys currently held down by hold actions (called before the app exits).
    pub fn release_all_keys(&self) {
        let released = self.lock().release_all_keys();
        modtap::set_held(&[]);
        if !released.is_empty() {
            let _ = sender::post(&released, &[]);
        }
    }
}

impl Runtime {
    pub fn replace_config(&mut self, next: Config) -> Result<Vec<KeyEvent>, String> {
        next.validate()?;
        let released = self.engine.release_all();
        self.commit(next)?;
        Ok(released)
    }

    pub fn release_all_keys(&mut self) -> Vec<KeyEvent> {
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
        initial.profile_mut(COMMON_PROFILE).unwrap().bindings.insert(
            "fm1/btn.FX".into(),
            Binding {
                label: Some("元の設定".into()),
                press: Some(Action::Key { key: "KeyZ".into(), mods: vec![Modifier::Cmd], hold: false }),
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
        bad_key.profile_mut(COMMON_PROFILE).unwrap().bindings.insert(
            "fm1/btn.SEL".into(),
            Binding {
                press: Some(Action::Key { key: "UnknownKey".into(), mods: vec![], hold: false }),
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
        let dir = std::env::temp_dir().join(format!("padkey-rt-release-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let (mut rt, _) = Runtime::load(path);
        let hold_binding = Binding {
            press: Some(Action::Key { key: "AltLeft".into(), mods: vec![], hold: true }),
            ..Default::default()
        };
        let _ = rt.engine.press("fm1/btn.FX", Some(&hold_binding), false, Instant::now(), 300);
        assert_eq!(rt.engine.held_modifiers(), vec![Modifier::Alt]);

        let released = rt.release_all_keys();
        assert_eq!(released.len(), 1);
        assert!(!released[0].down);
        assert!(rt.engine.held_modifiers().is_empty());
        assert!(rt.release_all_keys().is_empty());

        fs::remove_dir_all(&dir).ok();
    }
}
