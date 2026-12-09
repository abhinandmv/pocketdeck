//! The macOS privacy permissions PocketDeck needs: Accessibility (hotkey Keys) and Automation
//! (asking Spotify or Music what's playing). After an update macOS can keep a stale entry: System
//! Settings shows PocketDeck switched on, yet the new copy isn't allowed, and switching it on again
//! does nothing. **Start over** clears PocketDeck's entries so macOS asks afresh, with its own prompt.
//!
//! The popup offering it shows only in that case: a permission that worked in an older version
//! fails now. A file per permission in the app data folder holds the version it last worked in.
//! Anything else (never allowed yet) is left to macOS's own prompt.

use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use serde::Serialize;
use tauri::{AppHandle, Manager};

pub const ACCESSIBILITY: &str = "accessibility";
pub const AUTOMATION: &str = "automation";

/// What the window shows (part of `Status`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Permissions {
    /// The permission an update broke, until it works again or the popup is closed.
    pub problem: Option<String>,
    /// Whether Accessibility is allowed right now (None where there's no such thing).
    pub accessibility: Option<bool>,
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

/// `kind` just worked: remember the version, and close its popup.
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

/// **Start over**: removes PocketDeck's Accessibility and Automation entries (only its own; no
/// password needed), then asks again: macOS shows its own prompt, which leads to System Settings.
/// Automation asks by itself the next time PocketDeck checks what's playing.
#[tauri::command]
pub fn start_over_permissions(app: AppHandle) -> Result<(), String> {
    let id = app.config().identifier.clone();
    for service in ["Accessibility", "AppleEvents"] {
        let ok = Command::new("tccutil")
            .args(["reset", service, &id])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err(format!("macOS wouldn't reset the {service} permission."));
        }
    }
    for kind in [ACCESSIBILITY, AUTOMATION] {
        if let Some(m) = marker(&app, kind) {
            let _ = std::fs::remove_file(m);
        }
    }
    crate::update(&app, |s| {
        s.permissions.problem = None;
        s.permissions.accessibility = Some(false);
    });
    // A moment after the reset, so macOS has finished it before PocketDeck asks.
    let ask = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        // Creating the key presser is what asks macOS (its prompt, and PocketDeck in the list).
        let _ = ask.run_on_main_thread(|| {
            let _ = enigo::Enigo::new(&enigo::Settings::default());
        });
    });
    watch_accessibility(app);
    Ok(())
}

/// **Not now** on the popup.
#[tauri::command]
pub fn dismiss_permission(app: AppHandle) {
    app.state::<Dismissed>().0.store(true, Ordering::Relaxed);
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
