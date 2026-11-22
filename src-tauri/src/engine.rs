//! Turns "control pressed / released" into key events, following the bindings. Pure state
//! machine (time is passed in), so tap, hold and long press can be tested without a keyboard.
//!
//! - press only, tap: fire on press (knobs fire once per detent).
//! - press only, hold: key down on press, key up on release.
//! - with a long press: nothing on press. Released before the threshold -> the press action;
//!   still held at the threshold -> the long-press action (and nothing on release).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::config::{Action, Binding};
use crate::keymap::{self, Modifier};

#[derive(Clone, Debug, PartialEq)]
pub struct KeyEvent {
    pub code: u16,
    pub down: bool,
    /// Modifiers active for this event.
    pub mods: Vec<Modifier>,
    /// ⇧⌃⌥⌘ themselves: posted as a flags change, not a key press.
    pub modifier_key: bool,
}

/// What a press did, for the window's log.
#[derive(Clone, Debug, PartialEq)]
pub enum Fired {
    Press,
    LongPress,
    HoldStart,
    HoldEnd,
}

#[derive(Default)]
pub struct Engine {
    /// Bindings whose key is held down (hold actions), by binding key.
    held: HashMap<String, Action>,
    /// Controls waiting to see if they become a long press: binding key -> (deadline, binding).
    pending: HashMap<String, (Instant, Binding)>,
}

pub type Output = (Vec<KeyEvent>, Option<Fired>);

impl Engine {
    pub fn press(&mut self, key: &str, binding: Option<&Binding>, is_knob: bool, now: Instant, long_ms: u32) -> Output {
        let Some(b) = binding else { return (vec![], None) };
        if self.held.contains_key(key) || self.pending.contains_key(key) {
            return (vec![], None); // repeated note-on without note-off
        }
        if b.long_press.is_some() && !is_knob {
            self.pending.insert(key.to_string(), (now + Duration::from_millis(long_ms as u64), b.clone()));
            return (vec![], None);
        }
        match &b.press {
            Some(a @ Action::Key { hold: true, .. }) if !is_knob => {
                self.held.insert(key.to_string(), a.clone());
                (key_down(a), Some(Fired::HoldStart))
            }
            Some(a) => (tap(a), Some(Fired::Press)),
            None => (vec![], None),
        }
    }

    pub fn release(&mut self, key: &str) -> Output {
        if let Some((_, b)) = self.pending.remove(key) {
            // Released before the threshold: a short press.
            return match &b.press {
                Some(a) => (tap(a), Some(Fired::Press)),
                None => (vec![], None),
            };
        }
        match self.held.remove(key) {
            Some(a) => (key_up(&a), Some(Fired::HoldEnd)),
            None => (vec![], None),
        }
    }

    /// Fires long presses whose time has come. Returns (binding key, events) for each.
    pub fn tick(&mut self, now: Instant) -> Vec<(String, Vec<KeyEvent>)> {
        let due: Vec<String> = self.pending.iter().filter(|(_, (t, _))| *t <= now).map(|(k, _)| k.clone()).collect();
        due.into_iter()
            .filter_map(|k| {
                let (_, b) = self.pending.remove(&k)?;
                b.long_press.as_ref().map(|a| (k, tap(a)))
            })
            .collect()
    }

    /// The earliest long-press deadline, so the caller knows when to call `tick`.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.pending.values().map(|(t, _)| *t).min()
    }

    /// Releases everything held (device unplugged, bindings replaced, quitting).
    pub fn release_all(&mut self) -> Vec<KeyEvent> {
        self.pending.clear();
        let held: Vec<Action> = self.held.drain().map(|(_, a)| a).collect();
        held.iter().flat_map(key_up).collect()
    }

    /// Modifiers currently held by hold actions (their own modifiers and modifier keys held alone).
    pub fn held_modifiers(&self) -> Vec<Modifier> {
        let mut out: Vec<Modifier> = Vec::new();
        for Action::Key { key, mods, .. } in self.held.values() {
            out.extend(mods.iter().copied());
            out.extend(keymap::modifier_of(key));
        }
        out.sort();
        out.dedup();
        out
    }
}

fn sorted_mods(mods: &[Modifier]) -> Vec<Modifier> {
    Modifier::ALL.into_iter().filter(|m| mods.contains(m)).collect()
}

/// Modifiers go down first and come up last, like a person would.
fn key_down(a: &Action) -> Vec<KeyEvent> {
    let Action::Key { key, mods, .. } = a;
    let mut active = Vec::new();
    let mut out = Vec::new();
    for m in sorted_mods(mods) {
        active.push(m);
        out.push(KeyEvent { code: m.mac_code(), down: true, mods: active.clone(), modifier_key: true });
    }
    let code = keymap::mac_code(key).unwrap_or(0);
    match keymap::modifier_of(key) {
        Some(m) => {
            active.push(m);
            out.push(KeyEvent { code, down: true, mods: active, modifier_key: true });
        }
        None => out.push(KeyEvent { code, down: true, mods: active, modifier_key: false }),
    }
    out
}

fn key_up(a: &Action) -> Vec<KeyEvent> {
    let Action::Key { key, mods, .. } = a;
    let mut active = sorted_mods(mods);
    let code = keymap::mac_code(key).unwrap_or(0);
    let mut out = vec![KeyEvent { code, down: false, mods: active.clone(), modifier_key: keymap::modifier_of(key).is_some() }];
    for m in sorted_mods(mods).into_iter().rev() {
        active.retain(|x| *x != m);
        out.push(KeyEvent { code: m.mac_code(), down: false, mods: active.clone(), modifier_key: true });
    }
    out
}

fn tap(a: &Action) -> Vec<KeyEvent> {
    let mut e = key_down(a);
    e.extend(key_up(a));
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: &str, mods: &[Modifier], hold: bool) -> Action {
        Action::Key { key: k.into(), mods: mods.to_vec(), hold }
    }

    #[test]
    fn tap_sends_modifiers_around_the_key() {
        let b = Binding { press: Some(key("KeyZ", &[Modifier::Shift, Modifier::Cmd], false)), ..Default::default() };
        let mut e = Engine::default();
        let (ev, fired) = e.press("fm1/btn.FX", Some(&b), false, Instant::now(), 300);
        assert_eq!(fired, Some(Fired::Press));
        let codes: Vec<(u16, bool)> = ev.iter().map(|k| (k.code, k.down)).collect();
        assert_eq!(codes, vec![(0x38, true), (0x37, true), (0x06, true), (0x06, false), (0x37, false), (0x38, false)]);
        assert_eq!(ev[2].mods, vec![Modifier::Shift, Modifier::Cmd]);
        assert_eq!(e.release("fm1/btn.FX"), (vec![], None));
    }

    #[test]
    fn hold_presses_until_release() {
        let b = Binding { press: Some(key("AltLeft", &[], true)), ..Default::default() };
        let mut e = Engine::default();
        let (down, _) = e.press("k", Some(&b), false, Instant::now(), 300);
        assert_eq!(down.len(), 1);
        assert!(down[0].down && down[0].modifier_key);
        assert_eq!(e.held_modifiers(), vec![Modifier::Alt]);
        let (up, fired) = e.release("k");
        assert_eq!(fired, Some(Fired::HoldEnd));
        assert!(!up[0].down);
        assert!(e.held_modifiers().is_empty());
    }

    #[test]
    fn long_press_waits_for_the_threshold() {
        let b = Binding { press: Some(key("KeyA", &[], false)), long_press: Some(key("KeyB", &[], false)), ..Default::default() };
        let t0 = Instant::now();
        let mut e = Engine::default();
        // Short press: nothing on press, the press action on release.
        assert_eq!(e.press("k", Some(&b), false, t0, 300).0.len(), 0);
        let (ev, fired) = e.release("k");
        assert_eq!((ev[0].code, fired), (0x00, Some(Fired::Press)));
        // Long press: fires at the deadline, nothing on release.
        e.press("k", Some(&b), false, t0, 300);
        assert!(e.tick(t0 + Duration::from_millis(299)).is_empty());
        assert_eq!(e.next_deadline(), Some(t0 + Duration::from_millis(300)));
        let fired = e.tick(t0 + Duration::from_millis(300));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].1[0].code, 0x0B);
        assert_eq!(e.release("k"), (vec![], None));
    }

    #[test]
    fn knobs_fire_at_once_even_with_a_long_press() {
        let b = Binding { press: Some(key("KeyA", &[], false)), long_press: Some(key("KeyB", &[], false)), ..Default::default() };
        let mut e = Engine::default();
        let (ev, _) = e.press("fm1/knob.KNOB1:cw", Some(&b), true, Instant::now(), 300);
        assert_eq!(ev.len(), 2);
    }

    #[test]
    fn release_all_lets_go_of_held_keys() {
        let b = Binding { press: Some(key("Space", &[Modifier::Cmd], true)), ..Default::default() };
        let mut e = Engine::default();
        e.press("k", Some(&b), false, Instant::now(), 300);
        let up = e.release_all();
        assert_eq!(up.iter().filter(|k| !k.down).count(), 2);
        assert!(e.held_modifiers().is_empty());
    }
}
