mod actions;
mod adb;
mod agent;
mod background;
mod deck;
mod icons;
mod library;
mod media;
mod music;
mod pages;
mod permissions;
mod system;
mod updates;
mod wifi;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use qrcode::{QrCode, render::svg};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{broadcast, watch};

use agent::{Agent, DeckInfo, Link};
use pages::{Page, Pages};
use system::Muted;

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
    /// Downloading Google's adb, for a computer that has none.
    adb_fetching: bool,
    /// USB uses the adb PocketDeck downloaded (shown with Google's terms).
    adb_downloaded: bool,
    server_error: Option<String>,
    /// Recent failed Actions, newest last.
    errors: Vec<ActionError>,
    /// Per connected Deck: its Media library and Ambient selection, as it last reported them.
    ambient: std::collections::BTreeMap<String, media::DeckAmbient>,
    updates: updates::Updates,
    permissions: permissions::Permissions,
}

impl Status {
    pub fn set_ambient(&mut self, deck: &str, report: Option<media::DeckAmbient>) {
        match report {
            Some(r) => self.ambient.insert(deck.to_string(), r),
            None => self.ambient.remove(deck),
        };
    }
}

/// What Deck `deck_id` last reported about its library and selection, if it's connected.
pub fn deck_ambient(app: &AppHandle, deck_id: &str) -> Option<media::DeckAmbient> {
    app.state::<Mutex<Status>>()
        .lock()
        .unwrap()
        .ambient
        .get(deck_id)
        .cloned()
}

#[derive(Clone, PartialEq, Serialize)]
pub struct ActionError {
    /// Seconds since 1970.
    at: u64,
    key: String,
    error: String,
}

pub fn log_error(app: &AppHandle, key: String, error: String) {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    update(app, |s| {
        s.errors.push(ActionError { at, key, error });
        if s.errors.len() > 10 {
            s.errors.remove(0);
        }
    });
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
fn get_pages(pages: tauri::State<Arc<Pages>>) -> Vec<Page> {
    pages.all()
}

/// Saves the whole layout and sends it to every connected Deck.
#[tauri::command]
fn save_pages(
    pages: tauri::State<Arc<Pages>>,
    saved: tauri::State<broadcast::Sender<()>>,
    new: Vec<Page>,
) -> Result<(), String> {
    pages.save(new)?;
    let _ = saved.send(()); // no Decks connected is fine
    Ok(())
}

/// Re-reads mic and speaker mute and tells connected Decks if it changed.
pub async fn refresh_muted(app: &AppHandle) {
    let now = tauri::async_runtime::spawn_blocking(system::read)
        .await
        .ok()
        .flatten();
    app.state::<watch::Sender<Option<Muted>>>()
        .send_if_modified(|old| {
            let changed = *old != now;
            *old = now;
            changed
        });
}

/// Mute can change from the keyboard or another app, so check about once a second while
/// any Deck is connected (each check is one short osascript run).
async fn watch_muted(app: AppHandle) {
    loop {
        if !app
            .state::<Mutex<Status>>()
            .lock()
            .unwrap()
            .connected
            .is_empty()
        {
            refresh_muted(&app).await;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[tauri::command]
async fn app_icon(app: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || icons::app_icon(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn site_icon(url: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || icons::site_icon(&url))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn library_items(library: tauri::State<Arc<library::Library>>) -> Vec<library::Item> {
    library.items()
}

/// Copies pictures and videos into the Media library (skipping ones already there).
#[tauri::command]
async fn library_add(app: AppHandle, paths: Vec<String>) -> Result<library::AddReport, String> {
    let library = app.state::<Arc<library::Library>>().inner().clone();
    let paths: Vec<std::path::PathBuf> = paths.into_iter().map(Into::into).collect();
    tauri::async_runtime::spawn_blocking(move || {
        // Each picked file's copy progress, for the ring on its tile while it's added.
        let report = library.add_with_progress(&paths, |index, percent| {
            let _ = app.emit(
                "addProgress",
                serde_json::json!({ "index": index, "percent": percent }),
            );
        });
        library.make_thumbs();
        report
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn library_delete(
    library: tauri::State<Arc<library::Library>>,
    name: String,
) -> Result<(), String> {
    library.delete(&name)
}

/// Sets what a phone's Ambient shows, from items in the PC library and/or the phone's own,
/// sending only the files it lacks. Returns how many were sent.
#[tauri::command]
async fn set_ambient(app: AppHandle, deck_id: String, names: Vec<String>) -> Result<usize, String> {
    media::set_ambient(&app, &deck_id, names).await
}

/// This desktop app's version (from Cargo.toml, shared with the phone app).
#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Stops the send to a phone; nothing half-sent is kept there.
#[tauri::command]
fn cancel_send(app: AppHandle, deck_id: String) {
    media::cancel(&app, &deck_id);
}

/// Changes a phone's Ambient settings; the phone keeps only values it offers.
#[tauri::command]
async fn set_ambient_settings(
    app: AppHandle,
    deck_id: String,
    settings: media::AmbientSettings,
) -> Result<(), String> {
    media::set_settings(&app, &deck_id, settings).await
}

#[tauri::command]
fn forget(app: AppHandle, agent: tauri::State<Arc<Agent>>, deck_id: String) {
    agent.forget(&deck_id); // its open connection closes at its next ping
    update(&app, |s| s.paired = agent.paired());
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must stay the first plugin. A second launch (Dock, login item, double-click) can't get
        // the ports, so it quits and shows this copy's window instead.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            background::login_flag(app, args);
            background::show(app)
        }))
        .plugin(background::autostart_plugin())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Mutex::new(Status::default()))
        .manage(Mutex::new(None::<wifi::Running>))
        .manage(broadcast::channel::<()>(4).0)
        .manage(watch::channel(None::<Muted>).0)
        .manage(media::Links::default())
        .manage(media::Pending::default())
        .manage(media::Cancels::default())
        .manage(watch::channel(music::Playing::default()).0)
        .manage(media::Retries::default())
        .manage(updates::Found::default())
        .manage(updates::Phones::default())
        .manage(adb::CheckNow::default())
        .manage(permissions::Dismissed::default())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let agent = Arc::new(Agent::load(dir.clone()));
            let library = Arc::new(library::Library::new(dir.join("library")));
            // Thumbnails for videos added before the PC made them (shown from the next visit).
            let thumbs = library.clone();
            std::thread::spawn(move || thumbs.make_thumbs());
            app.manage(library);
            app.manage(Arc::new(Pages::load(dir)));
            app.manage(agent.clone());
            let handle = app.handle().clone();
            background::setup(&handle, &app.path().app_data_dir()?)?;
            let auto = updates::auto_on(&handle);
            update(&handle, |s| {
                s.paired = agent.paired();
                s.updates.auto = auto;
            });
            tauri::async_runtime::spawn(deck::serve_usb(handle.clone()));
            tauri::async_runtime::spawn(watch_muted(handle.clone()));
            // Permissions first: they decide whether the music check may ask macOS yet.
            permissions::startup(&handle);
            tauri::async_runtime::spawn(music::watch(handle.clone()));
            tauri::async_runtime::spawn(updates::watch(handle.clone()));
            tauri::async_runtime::spawn(adb::watch(handle.clone(), agent.clone()));
            if agent.wifi_enabled() {
                tauri::async_runtime::spawn(async move {
                    let _ = wifi::set(&handle, true).await; // errors show in the window
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            status,
            set_wifi,
            wifi_pairing_qr,
            forget,
            get_pages,
            save_pages,
            app_icon,
            site_icon,
            set_ambient,
            cancel_send,
            app_version,
            set_ambient_settings,
            library_items,
            library_add,
            library_delete,
            background::start_at_login,
            background::set_start_at_login,
            background::menu_bar_icon,
            background::set_menu_bar_icon,
            updates::check_for_updates,
            updates::install_update,
            updates::set_auto_update,
            updates::update_phones_now,
            updates::install_phone_app,
            adb::check_devices,
            permissions::start_over_permissions,
            permissions::dismiss_permission,
            permissions::close_permission_guide,
            permissions::relaunch
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // macOS: clicking the Dock icon with the window hidden.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                background::show(app);
            }
            let _ = (app, event);
        });
}
