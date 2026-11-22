mod midi;

use std::sync::Arc;

use tauri::{Manager, State};

/// The current list of MIDI input ports (the window also receives `ports` events on change).
#[tauri::command]
fn midi_ports(state: State<'_, Arc<midi::MidiState>>) -> Vec<midi::PortInfo> {
    state.ports()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let state = Arc::new(midi::MidiState::default());
            app.manage(state.clone());
            midi::start(app.handle().clone(), state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![midi_ports])
        .run(tauri::generate_context!())
        .expect("error while running PadKey");
}
