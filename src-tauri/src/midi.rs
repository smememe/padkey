//! MIDI input: watches the system's input ports, keeps a connection open to every port,
//! and forwards each message to the window as a `midi` event. The port list goes out as
//! a `ports` event whenever it changes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use midir::{Ignore, MidiInput, MidiInputConnection};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

const SCAN_INTERVAL: Duration = Duration::from_millis(500);
const OPEN_RETRY_BACKOFF: Duration = Duration::from_secs(5);
const SLEEP_DRIFT_THRESHOLD: Duration = Duration::from_secs(3);
const SLEEP_WALL_THRESHOLD: Duration = Duration::from_secs(4);
const CLIENT_NAME: &str = "PadKey";

/// Detects OS sleep/wake (wall-clock jumped ahead of monotonic clock or far past `SCAN_INTERVAL`).
fn is_sleep_wake(
    prev_wall: SystemTime,
    now_wall: SystemTime,
    prev_mono: Instant,
    now_mono: Instant,
) -> bool {
    let wall = now_wall.duration_since(prev_wall).unwrap_or(Duration::ZERO);
    let mono = now_mono.saturating_duration_since(prev_mono);
    wall > mono.saturating_add(SLEEP_DRIFT_THRESHOLD) || wall >= SLEEP_WALL_THRESHOLD
}

#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct PortInfo {
    /// Opaque id from the OS (CoreMIDI unique id on macOS). Two units of the same model
    /// share a name but have different ids.
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MidiMessage {
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    Other {
        bytes: Vec<u8>,
    },
}

#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
struct MidiEvent {
    port_id: String,
    port_name: String,
    message: MidiMessage,
}

/// Decodes one channel-voice message. Note-on with velocity 0 counts as note-off.
/// Channels are 1-16.
pub fn decode(bytes: &[u8]) -> MidiMessage {
    match bytes {
        [status, note, velocity, ..] if status & 0xF0 == 0x90 => {
            let channel = (status & 0x0F) + 1;
            if *velocity == 0 {
                MidiMessage::NoteOff {
                    channel,
                    note: *note,
                    velocity: 0,
                }
            } else {
                MidiMessage::NoteOn {
                    channel,
                    note: *note,
                    velocity: *velocity,
                }
            }
        }
        [status, note, velocity, ..] if status & 0xF0 == 0x80 => MidiMessage::NoteOff {
            channel: (status & 0x0F) + 1,
            note: *note,
            velocity: *velocity,
        },
        [status, controller, value, ..] if status & 0xF0 == 0xB0 => MidiMessage::ControlChange {
            channel: (status & 0x0F) + 1,
            controller: *controller,
            value: *value,
        },
        _ => MidiMessage::Other {
            bytes: bytes.to_vec(),
        },
    }
}

#[derive(Default)]
pub struct MidiState {
    ports: Mutex<Vec<PortInfo>>,
}

impl MidiState {
    pub fn ports(&self) -> Vec<PortInfo> {
        self.ports.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

/// Starts the background scanner. It never returns an error to the caller: problems are
/// logged and retried on the next scan.
/// Receives every decoded message with the port it came from.
pub type Handler = Arc<dyn Fn(&PortInfo, &MidiMessage) + Send + Sync>;
/// Called when one or more previously open MIDI ports disappear (unplugged / powered off).
pub type DisconnectHandler = Arc<dyn Fn() + Send + Sync>;

pub fn start(
    app: AppHandle,
    state: Arc<MidiState>,
    handler: Handler,
    on_disconnect: DisconnectHandler,
) {
    thread::Builder::new()
        .name("padkey-midi-scan".into())
        .spawn(move || scan_loop(app, state, handler, on_disconnect))
        .expect("failed to start the MIDI scan thread");
}

fn scan_loop(
    app: AppHandle,
    state: Arc<MidiState>,
    handler: Handler,
    on_disconnect: DisconnectHandler,
) {
    // Keyed by `(id, name)` because Windows WinMM can report the same USB device interface path
    // (`id`) for multiple ports on the same device (e.g. SMC-PAD Pocket's 3 MIDI ports).
    let mut connections: HashMap<(String, String), MidiInputConnection<()>> = HashMap::new();
    // Ports that failed to open (e.g. exclusively locked by a DAW on Windows): retry with backoff
    // and avoid spamming stderr every 500 ms.
    let mut failed_ports: HashMap<(String, String), Instant> = HashMap::new();
    // Reuse a single `MidiInput` client for port scanning instead of creating/disposing a
    // CoreMIDI/WinMM client every scan tick.
    let mut scanner: Option<MidiInput> = None;
    let mut prev_wall = SystemTime::now();
    let mut prev_mono = Instant::now();
    loop {
        let now_wall = SystemTime::now();
        let now_mono = Instant::now();
        if is_sleep_wake(prev_wall, now_wall, prev_mono, now_mono) {
            // Logged so a false detection (App Nap, heavy load) can be told apart from a real sleep.
            let wall = now_wall.duration_since(prev_wall).unwrap_or(Duration::ZERO);
            let mono = now_mono.saturating_duration_since(prev_mono);
            crate::diag_log(&format!(
                "sleep_wake wall={}ms mono={}ms ports={}",
                wall.as_millis(),
                mono.as_millis(),
                connections.len()
            ));
            if !connections.is_empty() {
                connections.clear();
                on_disconnect();
            }
            failed_ports.clear();
            scanner = None;
        }
        prev_wall = now_wall;
        prev_mono = now_mono;

        if scanner.is_none() {
            match MidiInput::new(CLIENT_NAME) {
                Ok(input) => scanner = Some(input),
                Err(e) => {
                    eprintln!("PadKey: could not initialize MIDI scanner: {e}");
                    wait_for_next_scan();
                    continue;
                }
            }
        }
        match list_ports_with(scanner.as_ref().expect("scanner initialized")) {
            Ok(found) => {
                // Close connections whose port has gone; release held keys / pending long presses if any disconnected.
                let before = connections.len();
                connections.retain(|(id, name), _| {
                    found.iter().any(|(p, _)| &p.id == id && &p.name == name)
                });
                failed_ports.retain(|(id, name), _| {
                    found.iter().any(|(p, _)| &p.id == id && &p.name == name)
                });
                if connections.len() < before {
                    on_disconnect();
                }
                let now = Instant::now();
                for (info, port) in &found {
                    let key = (info.id.clone(), info.name.clone());
                    if connections.contains_key(&key) {
                        continue;
                    }
                    if let Some(last_fail) = failed_ports.get(&key)
                        && now.saturating_duration_since(*last_fail) < OPEN_RETRY_BACKOFF
                    {
                        continue;
                    }
                    let first_failure = !failed_ports.contains_key(&key);
                    match connect(&app, info.clone(), port, handler.clone()) {
                        Ok(conn) => {
                            failed_ports.remove(&key);
                            connections.insert(key, conn);
                        }
                        Err(e) => {
                            failed_ports.insert(key, now);
                            if first_failure {
                                eprintln!("PadKey: could not open MIDI port {:?}: {e}", info.name);
                            }
                        }
                    }
                }
                // Only report ports that were actually opened, so a busy/exclusive port on Windows
                // is not falsely shown as connected in the UI.
                let infos: Vec<PortInfo> = found
                    .into_iter()
                    .filter(|(i, _)| connections.contains_key(&(i.id.clone(), i.name.clone())))
                    .map(|(i, _)| i)
                    .collect();
                let changed = {
                    let mut current = state.ports.lock().unwrap_or_else(|p| p.into_inner());
                    let changed = *current != infos;
                    *current = infos.clone();
                    changed
                };
                if changed && let Err(e) = app.emit("ports", &infos) {
                    eprintln!("PadKey: could not send the port list to the window: {e}");
                }
            }
            Err(e) => {
                eprintln!("PadKey: could not list MIDI ports: {e}");
                scanner = None;
            }
        }
        wait_for_next_scan();
    }
}

/// Waits until the next scan. On macOS the scan thread must run its CFRunLoop: CoreMIDI delivers
/// its "setup changed" notifications there, and without them the process keeps the endpoint list
/// it saw at launch (devices plugged in later never appear, unplugged ones linger).
#[cfg(target_os = "macos")]
fn wait_for_next_scan() {
    use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
    let deadline = std::time::Instant::now() + SCAN_INTERVAL;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            break;
        }
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, left, false);
    }
}

#[cfg(not(target_os = "macos"))]
fn wait_for_next_scan() {
    thread::sleep(SCAN_INTERVAL);
}

fn list_ports_with(input: &MidiInput) -> Result<Vec<(PortInfo, midir::MidiInputPort)>, String> {
    let mut out = Vec::new();
    for port in input.ports() {
        // A port that vanished (its name can no longer be read) is skipped quietly: it is not fatal
        // for the whole scan, and CoreMIDI may keep listing it for a while, so no log every second.
        if let Ok(name) = input.port_name(&port) {
            out.push((
                PortInfo {
                    id: port.id(),
                    name,
                },
                port,
            ));
        }
    }
    Ok(out)
}

fn connect(
    app: &AppHandle,
    info: PortInfo,
    port: &midir::MidiInputPort,
    handler: Handler,
) -> Result<MidiInputConnection<()>, String> {
    let mut input = MidiInput::new(CLIENT_NAME).map_err(|e| e.to_string())?;
    input.ignore(Ignore::All); // SysEx, timing and active sensing are not needed.
    let app = app.clone();
    let port_name = info.name.clone();
    input
        .connect(
            port,
            &format!("{CLIENT_NAME} in"),
            move |_stamp, bytes, _| {
                let message = decode(bytes);
                handler(&info, &message);
                let event = MidiEvent {
                    port_id: info.id.clone(),
                    port_name: info.name.clone(),
                    message,
                };
                if let Err(e) = app.emit("midi", &event) {
                    eprintln!("PadKey: could not forward a MIDI message: {e}");
                }
            },
            (),
        )
        .map_err(|e| format!("{e} ({port_name})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_on_and_off() {
        assert_eq!(
            decode(&[0x99, 36, 1]),
            MidiMessage::NoteOn {
                channel: 10,
                note: 36,
                velocity: 1
            }
        );
        assert_eq!(
            decode(&[0x80, 41, 100]),
            MidiMessage::NoteOff {
                channel: 1,
                note: 41,
                velocity: 100
            }
        );
    }

    #[test]
    fn note_on_with_zero_velocity_is_note_off() {
        assert_eq!(
            decode(&[0x90, 60, 0]),
            MidiMessage::NoteOff {
                channel: 1,
                note: 60,
                velocity: 0
            }
        );
    }

    #[test]
    fn control_change_and_other() {
        assert_eq!(
            decode(&[0xB2, 7, 64]),
            MidiMessage::ControlChange {
                channel: 3,
                controller: 7,
                value: 64
            }
        );
        assert_eq!(decode(&[0xF8]), MidiMessage::Other { bytes: vec![0xF8] });
    }

    #[test]
    fn sleep_wake_detection_catches_wall_jump_and_ignores_normal_ticks() {
        let w0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let m0 = Instant::now();
        // Normal 500 ms scan tick.
        assert!(!is_sleep_wake(
            w0,
            w0 + Duration::from_millis(500),
            m0,
            m0 + Duration::from_millis(500),
        ));
        // macOS sleep: monotonic paused at 500 ms while wall clock advanced by 10 seconds.
        assert!(is_sleep_wake(
            w0,
            w0 + Duration::from_secs(10),
            m0,
            m0 + Duration::from_millis(500),
        ));
        // Windows sleep: both clocks jumped by 10 seconds.
        assert!(is_sleep_wake(
            w0,
            w0 + Duration::from_secs(10),
            m0,
            m0 + Duration::from_secs(10),
        ));
    }
}
