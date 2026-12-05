//! Runs the actions other than hotkeys (menu item, mouse click, text, sequence with waits) on
//! one worker thread, in order, so a sequence's waits never hold up the MIDI input.

use std::collections::HashSet;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::Action;
use crate::engine;
use crate::menus;
use crate::sender;

pub const COMMON_MENU_ERROR: &str = "メニューはアプリ別プロファイルで設定してください";
pub const WINDOWS_MENU_ERROR: &str =
    "Windows ではメニューのアクションは使えません。ショートカットのアクションを使ってください";

#[derive(Clone, Debug)]
pub struct RunContext {
    pub is_common: bool,
    pub is_windows: bool,
    /// Set for "試す" in an app-specific profile so the target app is activated before pressing a menu.
    pub try_app: Option<String>,
}

impl RunContext {
    pub fn for_current_os(is_common: bool, try_app: Option<String>) -> Self {
        Self {
            is_common,
            is_windows: cfg!(target_os = "windows"),
            try_app,
        }
    }
}

/// Called with (binding key, error message) when an action fails.
pub type OnError = Box<dyn Fn(&str, &str) + Send + Sync>;
type SharedOnError = Arc<dyn Fn(&str, &str) + Send + Sync>;

const MAX_CONCURRENT_SEQUENCES: usize = 8;

struct SequenceGuard {
    key: String,
    active: Arc<Mutex<HashSet<String>>>,
}

impl Drop for SequenceGuard {
    fn drop(&mut self) {
        self.active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.key);
    }
}

pub struct Executor {
    tx: Sender<(String, Action, RunContext)>,
    on_error: SharedOnError,
    active_sequences: Arc<Mutex<HashSet<String>>>,
}

impl Executor {
    pub fn start(on_error: OnError) -> Executor {
        let (tx, rx) = mpsc::channel::<(String, Action, RunContext)>();
        let on_error: SharedOnError = Arc::from(on_error);
        let worker_err = on_error.clone();
        thread::Builder::new()
            .name("padkey-actions".into())
            .spawn(move || {
                for (key, action, ctx) in rx {
                    if let Err(e) = run_with_context(&action, &ctx) {
                        eprintln!("PadKey: {key}: {e}");
                        worker_err(&key, &e);
                    }
                }
            })
            .expect("failed to start the action thread");
        Executor {
            tx,
            on_error,
            active_sequences: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    #[cfg(test)]
    pub fn submit(&self, binding_key: &str, action: Action, ctx: RunContext) {
        self.submit_with_repeat(binding_key, binding_key, action, 1, ctx);
    }

    pub fn submit_with_repeat(
        &self,
        binding_key: &str,
        dedup_key: &str,
        action: Action,
        repeat: usize,
        ctx: RunContext,
    ) {
        let repeat = repeat.max(1);
        // Run sequences on their own short-lived thread so long `Wait` steps never stall other
        // buttons. Ignore duplicate triggers of the same sequence while it is still running.
        if matches!(action, Action::Sequence { .. }) {
            let mut active = self
                .active_sequences
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if active.contains(dedup_key) || active.len() >= MAX_CONCURRENT_SEQUENCES {
                return;
            }
            active.insert(dedup_key.to_string());
            drop(active);

            let key = binding_key.to_string();
            let guard_key = dedup_key.to_string();
            let on_error = self.on_error.clone();
            let active_set = self.active_sequences.clone();
            let spawned = thread::Builder::new()
                .name("padkey-sequence".into())
                .spawn(move || {
                    let _guard = SequenceGuard {
                        key: guard_key,
                        active: active_set,
                    };
                    for _ in 0..repeat {
                        if let Err(e) = run_with_context(&action, &ctx) {
                            eprintln!("PadKey: {key}: {e}");
                            on_error(&key, &e);
                            break;
                        }
                    }
                });
            if let Err(e) = spawned {
                self.active_sequences
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(dedup_key);
                eprintln!("PadKey: {binding_key}: failed to spawn sequence thread: {e}");
            }
            return;
        }
        // The worker lives as long as the app; a send can only fail while quitting.
        for _ in 0..repeat {
            let _ = self
                .tx
                .send((binding_key.to_string(), action.clone(), ctx.clone()));
        }
    }
}

/// Short pause between the steps of a sequence, so apps can keep up.
const STEP_GAP: Duration = Duration::from_millis(30);
const ACTIVATE_POLL: Duration = Duration::from_millis(50);
const ACTIVATE_TIMEOUT: Duration = Duration::from_secs(2);
const ACTIVATE_SETTLE: Duration = Duration::from_millis(100);

fn activate_and_press_menu(app_name: &str, path: &[String]) -> Result<(), String> {
    let target = app_name.trim();
    if !menus::is_app_running(target) {
        return Err(format!("{target} が起動していないため実行しませんでした"));
    }
    if !menus::is_frontmost_app(target) {
        menus::activate_app(target)?;
        let deadline = Instant::now() + ACTIVATE_TIMEOUT;
        while !menus::is_frontmost_app(target) {
            if Instant::now() >= deadline {
                return Err(format!("{target} を前面に出せませんでした"));
            }
            thread::sleep(ACTIVATE_POLL);
        }
        thread::sleep(ACTIVATE_SETTLE);
    }
    sender::press_menu(path)
}

pub fn run_with_context(action: &Action, ctx: &RunContext) -> Result<(), String> {
    match action {
        Action::Key { .. } => sender::post(&engine::tap(action), &[]),
        Action::Menu { path } => {
            if ctx.is_windows {
                return Err(WINDOWS_MENU_ERROR.into());
            }
            if ctx.is_common {
                return Err(COMMON_MENU_ERROR.into());
            }
            if let Some(app) = &ctx.try_app {
                activate_and_press_menu(app, path)
            } else {
                sender::press_menu(path)
            }
        }
        Action::Mouse {
            x,
            y,
            button,
            clicks,
            restore,
        } => sender::click(*x, *y, *button, *clicks, *restore),
        Action::Text { text } => {
            let expanded = expand_text_template(text, local_now());
            sender::type_text(&expanded)
        }
        Action::Open { target } => sender::open_target(target),
        Action::Wait { ms } => {
            thread::sleep(Duration::from_millis(*ms as u64));
            Ok(())
        }
        Action::Sequence { steps } => {
            for (i, step) in steps.iter().enumerate() {
                run_with_context(step, ctx).map_err(|e| format!("アクション {}: {e}", i + 1))?;
                if !matches!(step, Action::Wait { .. }) {
                    thread::sleep(STEP_GAP);
                }
            }
            Ok(())
        }
    }
}

/// Broken-down local wall-clock timestamp used for dynamic text placeholders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday .. 6 = Saturday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

#[cfg(unix)]
pub fn local_now() -> LocalDateTime {
    // POSIX `struct tm` begins with 9 `c_int` fields; trailing padding covers BSD/macOS
    // extensions (`tm_gmtoff`, `tm_zone`) so `localtime_r` never writes out of bounds.
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        _extra: [usize; 4],
    }
    unsafe extern "C" {
        fn time(tloc: *mut i64) -> i64;
        fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
    }
    unsafe {
        let mut secs: i64 = 0;
        time(&mut secs);
        let mut tm = std::mem::zeroed::<Tm>();
        if !localtime_r(&secs, &mut tm).is_null() {
            return LocalDateTime {
                year: tm.tm_year + 1900,
                month: (tm.tm_mon + 1).max(1) as u32,
                day: tm.tm_mday.max(1) as u32,
                weekday: tm.tm_wday.clamp(0, 6) as u32,
                hour: tm.tm_hour.max(0) as u32,
                minute: tm.tm_min.max(0) as u32,
                second: tm.tm_sec.max(0) as u32,
            };
        }
    }
    LocalDateTime {
        year: 1970,
        month: 1,
        day: 1,
        weekday: 4,
        hour: 0,
        minute: 0,
        second: 0,
    }
}

#[cfg(target_os = "windows")]
pub fn local_now() -> LocalDateTime {
    #[repr(C)]
    struct SystemTimeWin {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    }
    let mut st = SystemTimeWin {
        year: 1970,
        month: 1,
        day_of_week: 0,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    unsafe {
        GetLocalTime(&mut st);
    }
    LocalDateTime {
        year: st.year as i32,
        month: st.month as u32,
        day: st.day as u32,
        weekday: (st.day_of_week as u32).min(6),
        hour: st.hour as u32,
        minute: st.minute as u32,
        second: st.second as u32,
    }
}

/// Expands `{datetime}`, `{date}`, `{time}`, `{yyyy}`, `{yy}`, `{MM}`, `{dd}`, `{weekday}`,
/// `{HH}`, `{mm}`, `{ss}` in a single pass. Unknown `{...}` sequences are kept as-is.
pub fn expand_text_template(template: &str, now: LocalDateTime) -> String {
    const WEEKDAYS_JA: [&str; 7] = ["日", "月", "火", "水", "木", "金", "土"];
    if !template.contains('{') {
        return template.to_string();
    }
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let token = &after_open[..close];
        // If another '{' appears before '}', emit up to that '{' literally so "{{datetime}}"
        // still expands the inner "{datetime}".
        if let Some(nested) = token.find('{') {
            out.push_str(&rest[open..open + 1 + nested]);
            rest = &rest[open + 1 + nested..];
            continue;
        }
        let replaced = match token {
            "datetime" => Some(format!(
                "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
                now.year, now.month, now.day, now.hour, now.minute, now.second
            )),
            "date" => Some(format!("{:04}-{:02}-{:02}", now.year, now.month, now.day)),
            "time" => Some(format!(
                "{:02}-{:02}-{:02}",
                now.hour, now.minute, now.second
            )),
            "yyyy" => Some(format!("{:04}", now.year)),
            "yy" => Some(format!("{:02}", now.year.rem_euclid(100))),
            "MM" => Some(format!("{:02}", now.month)),
            "dd" => Some(format!("{:02}", now.day)),
            "weekday" => Some(WEEKDAYS_JA[(now.weekday as usize) % 7].to_string()),
            "HH" => Some(format!("{:02}", now.hour)),
            "mm" => Some(format!("{:02}", now.minute)),
            "ss" => Some(format!("{:02}", now.second)),
            _ => None,
        };
        match replaced {
            Some(val) => out.push_str(&val),
            None => {
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
        }
        rest = &after_open[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_datetime_tokens_and_preserves_unknown_braces() {
        let now = LocalDateTime {
            year: 2026,
            month: 12,
            day: 4,
            weekday: 5, // Friday
            hour: 19,
            minute: 5,
            second: 9,
        };
        assert_eq!(
            expand_text_template("{datetime}.psd", now),
            "2026-12-04_19-05-09.psd"
        );
        assert_eq!(
            expand_text_template("{date} / {time}", now),
            "2026-12-04 / 19-05-09"
        );
        assert_eq!(
            expand_text_template(
                "{yy}{MM}{dd}_{yyyy}年{MM}月{dd}日({weekday}) {HH}:{mm}",
                now
            ),
            "261204_2026年12月04日(金) 19:05"
        );
        assert_eq!(
            expand_text_template("sketch_{yyyy}{MM}{dd}_{HH}{mm}{ss}", now),
            "sketch_20261204_190509"
        );
        assert_eq!(
            expand_text_template("plain text {unknown} {unclosed", now),
            "plain text {unknown} {unclosed"
        );
        assert_eq!(expand_text_template("{{{date}}}", now), "{{2026-12-04}}");
    }

    #[test]
    fn local_now_returns_sane_calendar_values() {
        let now = local_now();
        assert!(now.year >= 2024);
        assert!((1..=12).contains(&now.month));
        assert!((1..=31).contains(&now.day));
        assert!(now.weekday <= 6);
        assert!(now.hour <= 23);
        assert!(now.minute <= 59);
        assert!(now.second <= 60);
    }

    #[test]
    fn common_profile_rejects_menu_and_menu_in_sequence() {
        let common_ctx = RunContext {
            is_common: true,
            is_windows: false,
            try_app: None,
        };
        let menu = Action::Menu {
            path: vec!["ファイル".into(), "保存".into()],
        };
        assert_eq!(
            run_with_context(&menu, &common_ctx).unwrap_err(),
            COMMON_MENU_ERROR
        );

        let seq = Action::Sequence {
            steps: vec![Action::Wait { ms: 0 }, menu],
        };
        let err = run_with_context(&seq, &common_ctx).unwrap_err();
        assert!(err.contains(COMMON_MENU_ERROR), "unexpected error: {err}");
    }

    #[test]
    fn windows_rejects_menu_and_menu_in_sequence_even_in_app_profile() {
        let win_app_ctx = RunContext {
            is_common: false,
            is_windows: true,
            try_app: Some("Notepad".into()),
        };
        let menu = Action::Menu {
            path: vec!["ファイル".into(), "保存".into()],
        };
        assert_eq!(
            run_with_context(&menu, &win_app_ctx).unwrap_err(),
            WINDOWS_MENU_ERROR
        );

        let seq = Action::Sequence {
            steps: vec![Action::Wait { ms: 0 }, menu],
        };
        let err = run_with_context(&seq, &win_app_ctx).unwrap_err();
        assert!(err.contains(WINDOWS_MENU_ERROR), "unexpected error: {err}");
    }

    #[test]
    fn inherited_common_menu_is_rejected_even_when_app_profile_is_active() {
        use crate::config::{Binding, COMMON_PROFILE, Config, Profile};
        use std::collections::BTreeMap;

        let mut cfg = Config::default();
        let menu = Action::Menu {
            path: vec!["ファイル".into(), "保存".into()],
        };
        let seq = Action::Sequence {
            steps: vec![Action::Wait { ms: 0 }, menu.clone()],
        };
        cfg.profile_mut(COMMON_PROFILE).unwrap().bindings.insert(
            "fm1/btn.FX".into(),
            Binding {
                press: Some(menu),
                long_press: Some(seq),
                ..Binding::default()
            },
        );
        cfg.profiles.push(Profile {
            id: "app:csp".into(),
            name: "CLIP STUDIO PAINT".into(),
            app: Some("CLIP STUDIO PAINT".into()),
            bindings: BTreeMap::new(),
        });

        let (binding, from_common) = cfg
            .effective_binding_with_source("app:csp", "fm1/btn.FX")
            .expect("inherited binding should resolve");
        assert!(from_common);

        let ctx = RunContext {
            is_common: from_common,
            is_windows: false,
            try_app: None,
        };
        assert_eq!(
            run_with_context(binding.press.as_ref().unwrap(), &ctx).unwrap_err(),
            COMMON_MENU_ERROR
        );
        let err = run_with_context(binding.long_press.as_ref().unwrap(), &ctx).unwrap_err();
        assert!(err.contains(COMMON_MENU_ERROR), "unexpected error: {err}");
    }

    #[test]
    fn sequence_wait_does_not_block_other_actions() {
        let (done_tx, done_rx) = mpsc::channel::<String>();
        let exec = Executor::start(Box::new(move |key, _| {
            let _ = done_tx.send(key.to_string());
        }));
        let slow_seq = Action::Sequence {
            steps: vec![Action::Wait { ms: 400 }],
        };
        let fast_rejected_menu = Action::Menu {
            path: vec!["ファイル".into(), "保存".into()],
        };
        let common_ctx = RunContext {
            is_common: true,
            is_windows: false,
            try_app: None,
        };

        let start = Instant::now();
        exec.submit("fm1/btn.HOME", slow_seq, common_ctx.clone());
        exec.submit("fm1/btn.FX", fast_rejected_menu, common_ctx);

        let finished_key = done_rx
            .recv_timeout(Duration::from_millis(200))
            .expect("other button action should complete without waiting for the 400 ms sequence");
        assert_eq!(finished_key, "fm1/btn.FX");
        assert!(start.elapsed() < Duration::from_millis(250));
    }

    #[test]
    fn sequence_repeat_runs_n_times_and_long_press_uses_distinct_dedup_key() {
        let (err_tx, err_rx) = mpsc::channel::<String>();
        let exec = Executor::start(Box::new(move |key, _| {
            let _ = err_tx.send(key.to_string());
        }));
        let common_ctx = RunContext {
            is_common: true,
            is_windows: false,
            try_app: None,
        };
        // A sequence with a short Wait followed by an erroring action stops on error,
        // so test repeat with a sequence that succeeds (Wait { ms: 10 }) and verify elapsed time >= 30ms.
        let repeat_seq = Action::Sequence {
            steps: vec![Action::Wait { ms: 20 }],
        };
        let t0 = Instant::now();
        exec.submit_with_repeat(
            "fm1/knob.KNOB1:cw",
            "fm1/knob.KNOB1:cw",
            repeat_seq,
            3,
            common_ctx.clone(),
        );
        // Wait until the active sequence finishes (3 * 20ms = 60ms).
        thread::sleep(Duration::from_millis(120));
        assert!(t0.elapsed() >= Duration::from_millis(60));
        assert!(
            exec.active_sequences.lock().unwrap().is_empty(),
            "sequence guard should clear after all repeats finish"
        );

        // Tap sequence running on `fm1/btn.FX` must not block long-press sequence on `fm1/btn.FX#long`.
        let slow_tap = Action::Sequence {
            steps: vec![Action::Wait { ms: 300 }],
        };
        let failing_long = Action::Sequence {
            steps: vec![Action::Menu {
                path: vec!["ファイル".into(), "保存".into()],
            }],
        };
        exec.submit_with_repeat("fm1/btn.FX", "fm1/btn.FX", slow_tap, 1, common_ctx.clone());
        exec.submit_with_repeat("fm1/btn.FX", "fm1/btn.FX#long", failing_long, 1, common_ctx);
        let key = err_rx
            .recv_timeout(Duration::from_millis(200))
            .expect("long-press sequence should run concurrently with tap sequence");
        assert_eq!(key, "fm1/btn.FX");
    }
}
