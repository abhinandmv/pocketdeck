//! The macOS privacy permissions PocketDeck needs: Accessibility (hotkey Keys) and Automation
//! (asking Spotify or Music what's playing).
//!
//! The entry macOS keeps is bound to the app's code signature, so after an update signed
//! differently PocketDeck finds the switch on and the permission gone; nothing short of removing the
//! entry makes macOS ask afresh. **Start over** does that with `tccutil` (for this app's own entry,
//! no password) and asks again; a small floating guide card then keeps the user company on the trip
//! to System Settings and notices the grant by itself.
//!
//! The popup offering Start over shows only when a permission that worked in an older version fails
//! now: a file per permission in the app data folder holds the version it last worked in. Anything
//! else (never allowed yet) is left to macOS's own prompt.

use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const ACCESSIBILITY: &str = "accessibility";
pub const AUTOMATION: &str = "automation";
/// The floating guide card's window.
const GUIDE: &str = "guide";

/// What the window shows (part of `Status`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Permissions {
    /// The permission an update broke, until it works again or the popup is closed.
    pub problem: Option<String>,
    /// Whether Accessibility is allowed right now (None where there's no such thing).
    pub accessibility: Option<bool>,
}

/// While the Allow Accessibility again popup or the guide card is up: the music check waits, so
/// macOS's Automation prompt doesn't pop up over them (an update can make it forget that too).
static ASKING: AtomicBool = AtomicBool::new(false);

pub fn automation_on_hold() -> bool {
    ASKING.load(Ordering::Relaxed)
}

/// Whether macOS lets PocketDeck press keys. Doesn't ask.
pub fn accessibility_ok() -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn AXIsProcessTrusted() -> bool;
        }
        unsafe { AXIsProcessTrusted() }
    }
    #[cfg(not(target_os = "macos"))]
    true
}

/// Shows macOS's Accessibility prompt (once per reset), which lists PocketDeck in System Settings.
/// Creating the key presser is what asks (Apple's AXIsProcessTrustedWithOptions, with the prompt).
fn ask_for_accessibility(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        let _ = enigo::Enigo::new(&enigo::Settings::default());
    });
}

fn marker(app: &AppHandle, kind: &str) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(format!("permission-{kind}-worked")))
}

/// Whether `kind` last worked in an older version of PocketDeck (so an update broke it).
fn broken_by_update(app: &AppHandle, kind: &str) -> bool {
    let current = app.package_info().version.to_string();
    older(marker(app, kind).and_then(|m| std::fs::read_to_string(m).ok()).as_deref(), &current)
}

/// It worked in some version, and that isn't this one. Never worked: not an update's doing.
fn older(worked_in: Option<&str>, current: &str) -> bool {
    worked_in.is_some_and(|v| v.trim() != current)
}

/// At start: Accessibility that worked before the update and doesn't now gets the popup.
pub fn startup(app: &AppHandle) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let ok = accessibility_ok();
    crate::update(app, |s| s.permissions.accessibility = Some(ok));
    if ok {
        worked(app, ACCESSIBILITY);
    } else {
        failed(app, ACCESSIBILITY);
    }
}

/// `kind` just worked: remember the version, and close its popup and guide card.
pub fn worked(app: &AppHandle, kind: &str) {
    let version = app.package_info().version.to_string();
    if let Some(m) = marker(app, kind) {
        if std::fs::read_to_string(&m).ok().as_deref() != Some(version.as_str()) {
            let _ = std::fs::write(m, &version);
        }
    }
    crate::update(app, |s| {
        let p = &mut s.permissions;
        if kind == ACCESSIBILITY {
            p.accessibility = Some(true);
        }
        if p.problem.as_deref() == Some(kind) {
            p.problem = None;
        }
    });
    if kind == ACCESSIBILITY && ASKING.swap(false, Ordering::Relaxed) {
        close_guide(app);
    }
}

/// `kind` was refused. Only when an update broke it does the popup show (once per run, until it
/// works or is closed); otherwise macOS's own prompt is enough.
pub fn failed(app: &AppHandle, kind: &str) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let show = broken_by_update(app, kind) && !app.state::<Dismissed>().0.load(Ordering::Relaxed);
    crate::update(app, |s| {
        let p = &mut s.permissions;
        if kind == ACCESSIBILITY {
            p.accessibility = Some(false);
        }
        if show && p.problem.is_none() {
            p.problem = Some(kind.to_string());
            if kind == ACCESSIBILITY {
                ASKING.store(true, Ordering::Relaxed);
            }
        }
    });
    if kind == ACCESSIBILITY {
        watch_accessibility(app.clone());
    }
}

/// The popup was closed: don't show it again until the app restarts.
#[derive(Default)]
pub struct Dismissed(AtomicBool);

/// Notices Accessibility being switched on (macOS sends no event for it).
fn watch_accessibility(app: AppHandle) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::Relaxed) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // Long enough to walk over to System Settings and back.
        for _ in 0..300 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if accessibility_ok() {
                worked(&app, ACCESSIBILITY);
                break;
            }
        }
        WATCHING.store(false, Ordering::Relaxed);
    });
}

/// **Start over**: removes PocketDeck's Accessibility entry (only its own; no password needed),
/// then asks again, from the running app: macOS shows its prompt and lists PocketDeck, and the
/// guide card floats above System Settings until it's switched on. Only Accessibility is reset, so
/// no other prompt (Automation) joins in.
#[tauri::command]
pub async fn start_over_permissions(app: AppHandle) -> Result<(), String> {
    ASKING.store(true, Ordering::Relaxed);
    let id = app.config().identifier.clone();
    // Off the main thread: a stuck tccutil mustn't hang the window.
    let reset = tauri::async_runtime::spawn_blocking(move || {
        Command::new("tccutil").args(["reset", "Accessibility", &id]).status()
    })
    .await
    .map_err(|e| e.to_string())?;
    if !reset.is_ok_and(|s| s.success()) {
        ASKING.store(false, Ordering::Relaxed);
        return Err("macOS wouldn't reset the Accessibility permission.".into());
    }
    if let Some(m) = marker(&app, ACCESSIBILITY) {
        let _ = std::fs::remove_file(m);
    }
    crate::update(&app, |s| {
        s.permissions.problem = None;
        s.permissions.accessibility = Some(false);
    });
    ask_for_accessibility(&app);
    show_guide(&app);
    watch_accessibility(app);
    Ok(())
}

/// The guide card: a small window floating at the top right, above System Settings, on every
/// desktop. It doesn't take focus, so System Settings keeps it.
fn show_guide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(GUIDE) {
        let _ = window.show();
        return;
    }
    let (w, h) = (340.0, 230.0);
    let mut builder = WebviewWindowBuilder::new(app, GUIDE, WebviewUrl::App("index.html".into()))
        .title("PocketDeck")
        .inner_size(w, h)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .focused(false);
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let scale = monitor.scale_factor();
        let size = monitor.size().to_logical::<f64>(scale);
        let origin = monitor.position().to_logical::<f64>(scale);
        builder = builder.position(origin.x + size.width - w - 20.0, origin.y + 40.0);
    }
    let _ = builder.build();
}

fn close_guide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(GUIDE) {
        let _ = window.close();
    }
}

/// The guide card's close button.
#[tauri::command]
pub fn close_permission_guide(app: AppHandle) {
    ASKING.store(false, Ordering::Relaxed);
    close_guide(&app);
}

/// The guide card's **Relaunch to apply**: some macOS versions apply the switch only to a fresh
/// launch.
#[tauri::command]
pub fn relaunch(app: AppHandle) {
    app.request_restart();
}

/// **Not now** on the popup.
#[tauri::command]
pub fn dismiss_permission(app: AppHandle) {
    app.state::<Dismissed>().0.store(true, Ordering::Relaxed);
    ASKING.store(false, Ordering::Relaxed);
    crate::update(&app, |s| s.permissions.problem = None);
}

#[cfg(test)]
mod tests {
    use super::older;

    #[test]
    fn only_an_update_counts() {
        assert!(older(Some("0.1.3"), "0.1.4"), "worked in the previous version");
        assert!(!older(Some("0.1.4\n"), "0.1.4"), "worked in this version");
        assert!(!older(None, "0.1.4"), "never worked: macOS's own prompt handles it");
    }
}
