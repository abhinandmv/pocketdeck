//! Keeping the Agent running for the phones (ADR 0001): a tray icon, closing the window only
//! hides it, and Start at login (which starts with no window).

use std::path::Path;

use tauri::{
    AppHandle, Manager, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
#[cfg(target_os = "macos")]
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_autostart::ManagerExt;

/// Passed when started at login: run quietly, with no window.
const HIDDEN: &str = "--hidden";
/// In the app data folder while the menu-bar (tray) icon is switched off.
const NO_TRAY: &str = "tray-hidden";

pub fn autostart_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    let builder = tauri_plugin_autostart::Builder::new().arg(HIDDEN);
    // A LaunchAgent, not a Login Item: it needs no permission prompt. (macOS only; Windows and
    // Linux have one way each.)
    #[cfg(target_os = "macos")]
    let builder = builder.macos_launcher(MacosLauncher::LaunchAgent);
    builder.build()
}

/// Shows (and focuses) the main window.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Tray icon, close-hides, the window unless started at login, and Start at login on after the
/// first run.
pub fn setup(app: &AppHandle, data_dir: &Path) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open PocketDeck", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit PocketDeck", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("PocketDeck")
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        // Windows: a left click opens the window (the menu is on the right click).
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && !cfg!(target_os = "macos")
            {
                show(tray.app_handle());
            }
        });
    // shortcut: the full-colour app icon in the menu bar; a monochrome template icon would match macOS better.
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?
        .set_visible(!data_dir.join(NO_TRAY).exists())?;

    if let Some(window) = app.get_webview_window("main") {
        let hide = window.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Phones stay connected; Quit is in the tray.
                api.prevent_close();
                let _ = hide.hide();
            }
        });
        if !std::env::args().any(|a| a == HIDDEN) {
            let _ = window.show();
        }
    }

    // On by default, once: after that it's whatever Settings says. Not for development builds,
    // which would register target/debug as a login item.
    let asked = data_dir.join("autostart-set");
    if !cfg!(debug_assertions) && !asked.exists() {
        let _ = app.autolaunch().enable();
        let _ = std::fs::write(asked, b"");
    }
    Ok(())
}

#[tauri::command]
pub fn start_at_login(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_start_at_login(app: AppHandle, on: bool) -> Result<(), String> {
    let launch = app.autolaunch();
    if on {
        launch.enable()
    } else {
        launch.disable()
    }
    .map_err(|e| format!("Couldn't change Start at login: {e}"))
}

#[tauri::command]
pub fn menu_bar_icon(app: AppHandle) -> Result<bool, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(!dir.join(NO_TRAY).exists())
}

/// Hidden, PocketDeck still runs; opening the app again (Dock, Spotlight) shows the window.
#[tauri::command]
pub fn set_menu_bar_icon(app: AppHandle, on: bool) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let marker = dir.join(NO_TRAY);
    if on {
        std::fs::remove_file(&marker).or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(e)
            }
        })
    } else {
        std::fs::write(&marker, b"")
    }
    .map_err(|e| format!("Couldn't save that: {e}"))?;
    if let Some(tray) = app.tray_by_id("main") {
        tray.set_visible(on).map_err(|e| e.to_string())?;
    }
    Ok(())
}
