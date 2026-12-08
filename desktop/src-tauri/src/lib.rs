mod adb;
mod deck;

use std::{fs, io::Write, sync::Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

/// What the window shows. Sent to it as a `status` event whenever it changes.
#[derive(Clone, Default, PartialEq, Serialize)]
pub struct Status {
    decks: usize,
    phones: Vec<String>,
    adb_error: Option<String>,
    server_error: Option<String>,
}

pub fn update(app: &AppHandle, change: impl FnOnce(&mut Status)) {
    let state = app.state::<Mutex<Status>>();
    let mut status = state.lock().unwrap();
    let before = status.clone();
    change(&mut status);
    if *status != before {
        let _ = app.emit("status", status.clone());
    }
}

#[tauri::command]
fn status(state: tauri::State<Mutex<Status>>) -> Status {
    state.lock().unwrap().clone()
}

/// The secret every Deck must present. Kept across restarts so paired Decks stay paired.
fn load_token(app: &AppHandle) -> String {
    let dir = app.path().app_data_dir().expect("no app data folder");
    let path = dir.join("token");
    if let Ok(t) = fs::read_to_string(&path) {
        if t.len() == 64 {
            return t;
        }
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS random source unavailable");
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();

    let mut file = fs::OpenOptions::new();
    file.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600); // owner-only
    let saved = fs::create_dir_all(&dir).and_then(|_| file.open(&path)?.write_all(token.as_bytes()));
    if let Err(e) = saved {
        // Still works this session; USB re-pairs Decks with a new token next launch.
        eprintln!("could not save token to {}: {e}", path.display());
    }
    token
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Mutex::new(Status::default()))
        .setup(|app| {
            let token = load_token(app.handle());
            tauri::async_runtime::spawn(deck::serve(app.handle().clone(), token.clone()));
            tauri::async_runtime::spawn(adb::watch(app.handle().clone(), token));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![status])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
