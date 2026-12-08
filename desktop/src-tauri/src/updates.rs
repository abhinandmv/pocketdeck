//! The desktop app updating itself from the project's GitHub Releases.
//!
//! Everything goes through api.github.com: the release (for its notes and files), then its
//! `latest.json` and update file as API downloads. That works anonymously once the repo is public;
//! while it's private, the GitHub CLI's token is added, and it only ever goes to api.github.com
//! (the download's redirect to GitHub's file storage drops it).

use std::{
    process::Command,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

const RELEASE: &str = "https://api.github.com/repos/abhinandmv/pocketdeck/releases/latest";
const EVERY: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(30 * 60);
/// In the app data folder while **Update automatically** is off.
const MANUAL: &str = "updates-manual";

/// What the window shows about updates (part of `Status`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Updates {
    /// A newer version that can be installed.
    pub available: Option<String>,
    /// Its release notes.
    pub notes: Option<String>,
    /// When the last check finished (seconds since 1970).
    pub checked_at: Option<u64>,
    pub error: Option<String>,
    /// "Checking…", "Downloading 40 %", "Restarting…" while something is happening.
    pub busy: Option<String>,
    pub auto: bool,
}

/// The update found by the last check, ready to install.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

pub fn auto_on(app: &AppHandle) -> bool {
    app.path().app_data_dir().is_ok_and(|d| !d.join(MANUAL).exists())
}

/// Checks a minute after start, then every 6 hours (sooner after a failure). With **Update
/// automatically** on, installs what it finds; never in a development build, which would otherwise
/// be swapped for the published one.
pub async fn watch(app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(60)).await;
    loop {
        let found = check(&app).await;
        if found && auto_on(&app) && !cfg!(debug_assertions) {
            let _ = install(&app).await; // errors show in Settings
        }
        let failed = app.state::<Mutex<crate::Status>>().lock().unwrap().updates.error.is_some();
        tokio::time::sleep(if failed { RETRY } else { EVERY }).await;
    }
}

/// Looks for a newer version and shows the result. Returns whether there is one.
pub async fn check(app: &AppHandle) -> bool {
    crate::update(app, |s| s.updates.busy = Some("Checking…".into()));
    let result = find(app).await;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let found = matches!(result, Ok(Some(_)));
    crate::update(app, |s| {
        let u = &mut s.updates;
        u.busy = None;
        u.checked_at = Some(now);
        match &result {
            Ok(update) => {
                u.error = None;
                u.available = update.as_ref().map(|x| x.version.clone());
                u.notes = update.as_ref().and_then(|x| x.body.clone());
            }
            Err(e) => u.error = Some(format!("Couldn't check for updates: {e}")),
        }
    });
    *app.state::<Found>().0.lock().unwrap() = result.ok().flatten();
    found
}

/// Downloads and installs the update found last, then restarts into it.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let update = app.state::<Found>().0.lock().unwrap().clone();
    let Some(update) = update else {
        return Err("There's no update to install. Check for updates first.".into());
    };
    crate::update(app, |s| {
        s.updates.error = None;
        s.updates.busy = Some("Downloading…".into());
    });
    let (mut got, progress) = (0usize, app.clone());
    let result = update
        .download_and_install(
            |chunk, total| {
                got += chunk;
                if let Some(total) = total.filter(|t| *t > 0) {
                    let percent = (got as u64 * 100 / total).min(100);
                    crate::update(&progress, |s| s.updates.busy = Some(format!("Downloading {percent} %")));
                }
            },
            || {},
        )
        .await;
    match result {
        Ok(()) => {
            crate::update(app, |s| s.updates.busy = Some("Restarting…".into()));
            // Exits cleanly first (the single-instance lock and the ports are freed), then starts
            // the new version. On Windows the installer has already closed the app.
            app.request_restart();
            Ok(())
        }
        Err(e) => {
            let error = format!("Couldn't install the update: {e}");
            crate::update(app, |s| {
                s.updates.busy = None;
                s.updates.error = Some(error.clone());
            });
            Err(error)
        }
    }
}

async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    let (release, token) = tauri::async_runtime::spawn_blocking(latest_release)
        .await
        .map_err(|e| e.to_string())??;
    let manifest = asset_url(&release, "latest.json").ok_or("the latest release has no latest.json")?;
    let mut builder = app
        .updater_builder()
        .endpoints(vec![Url::parse(&manifest).map_err(|e| e.to_string())?])
        .and_then(|b| b.header("Accept", "application/octet-stream"))
        .map_err(|e| e.to_string())?;
    if let Some(token) = &token {
        builder = builder.header("Authorization", format!("Bearer {token}")).map_err(|e| e.to_string())?;
    }
    let updater = builder.build().map_err(|e| e.to_string())?;
    let Some(mut update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    // latest.json names the file by its github.com link; fetch the same file through the API.
    let file = file_name(&update.download_url).unwrap_or_default();
    let url = asset_url(&release, &file).ok_or(format!("the latest release has no {file}"))?;
    update.download_url = Url::parse(&url).map_err(|e| e.to_string())?;
    update.body = release["body"].as_str().filter(|b| !b.trim().is_empty()).map(str::to_string);
    Ok(Some(update))
}

/// The latest release as the API describes it, and the token it took (none while the repo is public).
fn latest_release() -> Result<(Value, Option<String>), String> {
    match get(None) {
        Ok(release) => Ok((release, None)),
        // GitHub answers 404 for a private repo without a token.
        Err(Fetch::NotFound) => {
            let token = gh_token().ok_or("the repository isn't public yet; sign in with `gh auth login` to update from it")?;
            match get(Some(&token)) {
                Ok(release) => Ok((release, Some(token))),
                Err(Fetch::NotFound) => Err("no release found".into()),
                Err(Fetch::Failed(e)) => Err(e),
            }
        }
        Err(Fetch::Failed(e)) => Err(e),
    }
}

enum Fetch {
    NotFound,
    Failed(String),
}

fn get(token: Option<&str>) -> Result<Value, Fetch> {
    let mut request = crate::icons::client(false)
        .get(RELEASE)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "PocketDeck");
    if let Some(token) = token {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    match request.call() {
        Ok(mut response) => {
            let text = response.body_mut().read_to_string().map_err(|e| Fetch::Failed(e.to_string()))?;
            serde_json::from_str(&text).map_err(|e| Fetch::Failed(e.to_string()))
        }
        Err(ureq::Error::StatusCode(404)) => Err(Fetch::NotFound),
        Err(e) => Err(Fetch::Failed(e.to_string())),
    }
}

/// The GitHub CLI's token, if it's installed and signed in. An app opened from Finder doesn't get
/// the shell's PATH, so the usual install folders are tried first.
fn gh_token() -> Option<String> {
    ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "gh"].iter().find_map(|gh| {
        let out = Command::new(gh).args(["auth", "token"]).output().ok()?;
        let token = String::from_utf8(out.stdout).ok()?.trim().to_string();
        (out.status.success() && !token.is_empty()).then_some(token)
    })
}

/// The API download address of the release file called `name`.
fn asset_url(release: &Value, name: &str) -> Option<String> {
    release["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == name)?["url"]
        .as_str()
        .map(str::to_string)
}

fn file_name(url: &Url) -> Option<String> {
    url.path_segments()?.next_back().map(str::to_string)
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) {
    check(&app).await;
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    install(&app).await
}

#[tauri::command]
pub fn set_auto_update(app: AppHandle, on: bool) -> Result<(), String> {
    let marker = app.path().app_data_dir().map_err(|e| e.to_string())?.join(MANUAL);
    if on {
        let _ = std::fs::remove_file(&marker);
    } else {
        std::fs::write(&marker, b"").map_err(|e| e.to_string())?;
    }
    crate::update(&app, |s| s.updates.auto = on);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_api_address_of_the_file_latest_json_names() {
        let release = serde_json::json!({"assets": [
            {"name": "latest.json", "url": "https://api.github.com/repos/o/r/releases/assets/1"},
            {"name": "PocketDeck_aarch64.app.tar.gz", "url": "https://api.github.com/repos/o/r/releases/assets/2"},
        ]});
        let named = Url::parse("https://github.com/o/r/releases/download/v0.2.0/PocketDeck_aarch64.app.tar.gz").unwrap();
        let file = file_name(&named).unwrap();
        assert_eq!(asset_url(&release, &file).as_deref(), Some("https://api.github.com/repos/o/r/releases/assets/2"));
        assert_eq!(asset_url(&release, "missing.exe"), None);
        assert_eq!(asset_url(&serde_json::json!({}), "latest.json"), None);
    }
}
