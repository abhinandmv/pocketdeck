mod adb;
mod agent;
mod deck;
mod wifi;

use std::sync::{Arc, Mutex};

use qrcode::{render::svg, QrCode};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use agent::{Agent, DeckInfo, Link};

/// What the window shows. Sent to it as a `status` event whenever it changes.
/// Holds no secrets: tokens and codes never reach the window except the QR being shown.
#[derive(Clone, Default, PartialEq, Serialize)]
pub struct Status {
    paired: Vec<DeckInfo>,
    connected: Vec<Conn>,
    phones: Vec<String>,
    wifi_on: bool,
    wifi_error: Option<String>,
    adb_error: Option<String>,
    server_error: Option<String>,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct Conn {
    deck: String,
    link: Link,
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

pub fn wifi_on(app: &AppHandle) -> bool {
    app.state::<Mutex<Status>>().lock().unwrap().wifi_on
}

#[tauri::command]
fn status(state: tauri::State<Mutex<Status>>) -> Status {
    state.lock().unwrap().clone()
}

#[tauri::command]
async fn set_wifi(app: AppHandle, on: bool) -> Result<(), String> {
    wifi::set(&app, on).await
}

/// An SVG QR code with a fresh one-time Wi-Fi pairing code. See docs/protocol.md.
#[tauri::command]
fn wifi_pairing_qr(app: AppHandle, agent: tauri::State<Arc<Agent>>) -> Result<String, String> {
    if !wifi_on(&app) {
        return Err("Turn Wi-Fi on first.".into());
    }
    let host = deck::lan_ip().ok_or("This computer has no network address. Is it on Wi-Fi?")?;
    let uri = format!(
        "pocketdeck://pair?v=1&a={}&h={}&p={}&f={}&c={}",
        agent.id,
        host,
        deck::WIFI_PORT,
        agent.fingerprint,
        agent.issue_code(Link::Wifi)
    );
    let qr = QrCode::new(uri).map_err(|e| e.to_string())?;
    Ok(qr.render::<svg::Color>().min_dimensions(240, 240).build())
}

#[tauri::command]
fn forget(app: AppHandle, agent: tauri::State<Arc<Agent>>, deck_id: String) {
    agent.forget(&deck_id); // its open connection closes at its next ping
    update(&app, |s| s.paired = agent.paired());
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Mutex::new(Status::default()))
        .manage(Mutex::new(None::<wifi::Running>))
        .setup(|app| {
            let agent = Arc::new(Agent::load(app.path().app_data_dir()?));
            app.manage(agent.clone());
            let handle = app.handle().clone();
            update(&handle, |s| s.paired = agent.paired());
            tauri::async_runtime::spawn(deck::serve_usb(handle.clone()));
            tauri::async_runtime::spawn(adb::watch(handle.clone(), agent.clone()));
            if agent.wifi_enabled() {
                tauri::async_runtime::spawn(async move {
                    let _ = wifi::set(&handle, true).await; // errors show in the window
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![status, set_wifi, wifi_pairing_qr, forget])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
