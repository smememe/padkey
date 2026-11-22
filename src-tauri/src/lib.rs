mod actions;
mod config;
mod engine;
mod keymap;
mod layouts;
mod midi;
mod runtime;
mod sender;

use std::sync::Arc;

use tauri::{Manager, State};

use config::{Binding, Config, Instance};
use runtime::{Runtime, Shared};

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
    ConfigView { config: rt.config.clone(), path: rt.path().display().to_string(), problem: problem.0.clone() }
}

#[tauri::command]
fn set_binding(shared: State<'_, Arc<Shared>>, key: String, binding: Option<Binding>) -> Result<Config, String> {
    shared.set_binding(key, binding)
}

#[tauri::command]
fn set_devices(shared: State<'_, Arc<Shared>>, devices: Vec<Instance>) -> Result<Config, String> {
    shared.set_devices(devices)
}

/// Lets the user choose an application or file for an "open" action. None when cancelled.
#[tauri::command]
async fn pick_path(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let dir = if cfg!(target_os = "macos") { "/Applications" } else { "" };
    let mut dialog = app.dialog().file().set_title("開くアプリかファイルを選ぶ");
    if !dir.is_empty() {
        dialog = dialog.set_directory(dir);
    }
    dialog.blocking_pick_file().and_then(|p| p.into_path().ok()).map(|p| p.display().to_string())
}

/// The pointer position, for recording where a mouse action clicks.
#[tauri::command]
fn mouse_position() -> Result<(f64, f64), String> {
    sender::mouse_position()
}

/// Runs an action once (the "試す" button), after `delay_ms` so the user can switch apps.
#[tauri::command]
async fn try_action(action: config::Action, delay_ms: u64) -> Result<(), String> {
    config::validate_action(&action, false)?;
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(delay_ms.min(10_000)));
        actions::run(&action)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn accessibility(prompt: bool) -> bool {
    if prompt { sender::request_trust() } else { sender::is_trusted() }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_config_dir().map_err(|e| format!("設定フォルダが見つかりません: {e}"))?;
            let (rt, problem) = Runtime::load(dir.join("config.json"));
            if let Some(p) = &problem {
                eprintln!("PadKey: {p}");
            }
            let shared = Shared::new(app.handle().clone(), rt);
            app.manage(shared.clone());
            app.manage(LoadProblem(problem));

            let midi_state = Arc::new(midi::MidiState::default());
            app.manage(midi_state.clone());
            let handler: midi::Handler = Arc::new(move |port, message| match message {
                midi::MidiMessage::NoteOn { channel, note, .. } => shared.on_note(&port.name, *channel, *note, true),
                midi::MidiMessage::NoteOff { channel, note, .. } => shared.on_note(&port.name, *channel, *note, false),
                _ => {}
            });
            midi::start(app.handle().clone(), midi_state, handler);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![midi_ports, get_config, set_binding, set_devices, accessibility, mouse_position, try_action, pick_path])
        .run(tauri::generate_context!())
        .expect("error while running PadKey");
}
