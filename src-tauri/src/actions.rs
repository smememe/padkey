//! Runs the actions other than hotkeys (menu item, mouse click, text, sequence with waits) on
//! one worker thread, in order, so a sequence's waits never hold up the MIDI input.

use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use crate::config::Action;
use crate::engine;
use crate::sender;

/// Called with (binding key, error message) when an action fails.
pub type OnError = Box<dyn Fn(&str, &str) + Send>;

pub struct Executor {
    tx: Sender<(String, Action)>,
}

impl Executor {
    pub fn start(on_error: OnError) -> Executor {
        let (tx, rx) = mpsc::channel::<(String, Action)>();
        thread::Builder::new()
            .name("padkey-actions".into())
            .spawn(move || {
                for (key, action) in rx {
                    if let Err(e) = run(&action) {
                        eprintln!("PadKey: {key}: {e}");
                        on_error(&key, &e);
                    }
                }
            })
            .expect("failed to start the action thread");
        Executor { tx }
    }

    pub fn submit(&self, binding_key: &str, action: Action) {
        // The worker lives as long as the app; a send can only fail while quitting.
        let _ = self.tx.send((binding_key.to_string(), action));
    }
}

/// Short pause between the steps of a sequence, so apps can keep up.
const STEP_GAP: Duration = Duration::from_millis(30);

pub fn run(action: &Action) -> Result<(), String> {
    match action {
        Action::Key { .. } => sender::post(&engine::tap(action), &[]),
        Action::Menu { path } => sender::press_menu(path),
        Action::Mouse {
            x,
            y,
            button,
            clicks,
            restore,
        } => sender::click(*x, *y, *button, *clicks, *restore),
        Action::Text { text } => sender::type_text(text),
        Action::Open { target } => sender::open_target(target),
        Action::Wait { ms } => {
            thread::sleep(Duration::from_millis(*ms as u64));
            Ok(())
        }
        Action::Sequence { steps } => {
            for (i, step) in steps.iter().enumerate() {
                run(step).map_err(|e| format!("アクション {}: {e}", i + 1))?;
                if !matches!(step, Action::Wait { .. }) {
                    thread::sleep(STEP_GAP);
                }
            }
            Ok(())
        }
    }
}
