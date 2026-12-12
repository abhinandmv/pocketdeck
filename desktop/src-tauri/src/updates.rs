//! The desktop app updating itself, and phones over USB, from the project's GitHub Releases.
//!
//! Everything goes through api.github.com: the release (for its notes and files), then its
//! `latest.json` and update file as API downloads. That works anonymously once the repo is public;
//! while it's private, the GitHub CLI's token is added, and it only ever goes to api.github.com
//! (the download's redirect to GitHub's file storage drops it).

use std::{
    collections::BTreeSet,
    path::PathBuf,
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
    /// The phone app version in the latest release (phones running an older one can update).
    pub phone_app: Option<String>,
    /// "Updating Redmi K20 Pro…" while a phone is being updated over USB.
    pub phone_busy: Option<String>,
    /// Why phones couldn't be updated, from the last try.
    pub phone_errors: Vec<String>,
    /// Phones on USB with no PocketDeck app at all (their model names), for **Install on phones**.
    pub phones_without_app: Vec<String>,
}

/// The update found by the last check, ready to install.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

/// The phone app in the latest release: its version and where to download it.
#[derive(Clone)]
struct PhoneRelease {
    version: String,
    url: String,
    token: Option<String>,
}

#[derive(Default)]
pub struct Phones {
    latest: Mutex<Option<PhoneRelease>>,
    /// (serial, version) pairs Android refused: not tried again unless asked.
    refused: Mutex<BTreeSet<(String, String)>>,
    /// One round of phone updates at a time.
    running: tokio::sync::Mutex<()>,
}

pub fn auto_on(app: &AppHandle) -> bool {
    app.path().app_data_dir().is_ok_and(|d| !d.join(MANUAL).exists())
}

/// Checks a minute after start, then every 6 hours (sooner after a failure). With **Update
/// automatically** on, installs what it finds; never in a development build, which would otherwise
/// be swapped for the published one.
pub async fn watch(app: AppHandle) {
    // Soon after start: right after an update, phones still on the old app are found straight away.
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        let found = check(&app).await;
        if auto_on(&app) && !cfg!(debug_assertions) {
            if found {
                let _ = install(&app, false).await; // updates the phones first; errors show in Settings
            } else {
                update_phones(&app, false, false).await;
            }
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
    let found = matches!(result, Ok((Some(_), _)));
    let phone = result.as_ref().ok().and_then(|(_, p)| p.clone());
    let phone_version = phone.as_ref().map(|p| p.version.clone());
    if phone.is_some() {
        *app.state::<Phones>().latest.lock().unwrap() = phone;
    }
    crate::update(app, |s| {
        let u = &mut s.updates;
        u.busy = None;
        u.checked_at = Some(now);
        match &result {
            Ok((update, _)) => {
                u.error = None;
                u.phone_app = phone_version.clone();
                u.available = update.as_ref().map(|x| x.version.clone());
                u.notes = update.as_ref().and_then(|x| x.body.clone());
            }
            Err(e) => u.error = Some(format!("Couldn't check for updates: {e}")),
        }
    });
    *app.state::<Found>().0.lock().unwrap() = result.ok().and_then(|(u, _)| u);
    if let Some(version) = phone_version {
        tell_phones(app, &version);
    }
    found
}

/// Brings the phones on USB up to the new phone app, then downloads and installs the desktop update
/// found last and restarts into it. Phones first: the restart would cut a phone install short.
/// `retry_refused`: also try phones Android refused before (when the user clicked Update now).
pub async fn install(app: &AppHandle, retry_refused: bool) -> Result<(), String> {
    let update = app.state::<Found>().0.lock().unwrap().clone();
    let Some(update) = update else {
        return Err("There's no update to install. Check for updates first.".into());
    };
    crate::update(app, |s| s.updates.busy = Some("Updating the phone app first…".into()));
    update_phones(app, retry_refused, false).await;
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

/// The desktop update (if newer than this app) and the phone app, from the latest release.
async fn find(app: &AppHandle) -> Result<(Option<Update>, Option<PhoneRelease>), String> {
    let (release, token) = tauri::async_runtime::spawn_blocking(latest_release)
        .await
        .map_err(|e| e.to_string())??;
    let phone = phone_release(&release, token.clone());
    Ok((desktop_update(app, &release, &token).await?, phone))
}

fn phone_release(release: &Value, token: Option<String>) -> Option<PhoneRelease> {
    let version = release["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let url = asset_url(release, &format!("PocketDeck-{version}.apk"))?;
    Some(PhoneRelease { version, url, token })
}

async fn desktop_update(app: &AppHandle, release: &Value, token: &Option<String>) -> Result<Option<Update>, String> {
    let manifest = asset_url(release, "latest.json").ok_or("the latest release has no latest.json")?;
    let mut builder = app
        .updater_builder()
        .endpoints(vec![Url::parse(&manifest).map_err(|e| e.to_string())?])
        .and_then(|b| b.header("Accept", "application/octet-stream"))
        .map_err(|e| e.to_string())?;
    if let Some(token) = token {
        builder = builder.header("Authorization", format!("Bearer {token}")).map_err(|e| e.to_string())?;
    }
    let updater = builder.build().map_err(|e| e.to_string())?;
    let Some(mut update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    // latest.json names the file by its github.com link; fetch the same file through the API.
    let file = file_name(&update.download_url).unwrap_or_default();
    let url = asset_url(release, &file).ok_or(format!("the latest release has no {file}"))?;
    update.download_url = Url::parse(&url).map_err(|e| e.to_string())?;
    update.body = release["body"].as_str().filter(|b| !b.trim().is_empty()).map(str::to_string);
    Ok(Some(update))
}

/// Tells every connected phone the latest phone app version (its ⚙ sheet compares it with its own).
fn tell_phones(app: &AppHandle, version: &str) {
    let msg = app_update_message(version);
    for link in app.state::<crate::media::Links>().lock().unwrap().values() {
        let _ = link.try_send(tokio_tungstenite::tungstenite::Message::text(msg.clone()));
    }
}

pub fn app_update_message(version: &str) -> String {
    serde_json::json!({ "type": "appUpdate", "version": version }).to_string()
}

/// A phone was plugged in: note whether it has the app, and with **Update automatically** on,
/// bring an older one up to date.
pub async fn phone_plugged_in(app: AppHandle) {
    find_phones_without_app(&app).await;
    if auto_on(&app) && !cfg!(debug_assertions) {
        update_phones(&app, false, false).await;
    }
}

/// Which phones on USB have no PocketDeck app (shown in Settings with an Install button).
async fn find_phones_without_app(app: &AppHandle) {
    let serials = app.state::<Mutex<crate::Status>>().lock().unwrap().phones.clone();
    let adb = crate::adb::find_adb();
    let missing = tauri::async_runtime::spawn_blocking(move || {
        serials
            .iter()
            .filter(|s| crate::adb::installed_version(&adb, s).is_none())
            .map(|s| crate::adb::model(&adb, s))
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    crate::update(app, |s| s.updates.phones_without_app = missing);
}

/// Installs the latest phone app on every phone on USB that runs an older one (and, with
/// `install_missing`, on phones that have none), one at a time, then opens it, which pairs or
/// reconnects it. One phone failing doesn't stop the others. `retry_refused`: also try phones
/// Android refused before.
async fn update_phones(app: &AppHandle, retry_refused: bool, install_missing: bool) {
    let phones = app.state::<Phones>();
    let Ok(_running) = phones.running.try_lock() else { return };
    let Some(latest) = phones.latest.lock().unwrap().clone() else { return };
    let serials = app.state::<Mutex<crate::Status>>().lock().unwrap().phones.clone();
    let adb = crate::adb::find_adb();
    let mut errors = Vec::new();
    let mut apk: Option<PathBuf> = None;
    for serial in serials {
        let key = (serial.clone(), latest.version.clone());
        if !retry_refused && phones.refused.lock().unwrap().contains(&key) {
            continue;
        }
        let (a, s) = (adb.clone(), serial.clone());
        let (installed, model) = tauri::async_runtime::spawn_blocking(move || {
            (crate::adb::installed_version(&a, &s), crate::adb::model(&a, &s))
        })
        .await
        .unwrap_or((None, serial.clone()));
        // A phone without the app is only installed on when asked; one we can't read is left alone.
        let fresh = installed.is_none();
        let wanted = match &installed {
            Some(v) => newer(&latest.version, v),
            None => install_missing,
        };
        if !wanted {
            continue;
        }
        let doing = if fresh { "Installing PocketDeck on" } else { "Updating" };
        crate::update(app, |s| s.updates.phone_busy = Some(format!("{doing} {model}…")));
        if apk.is_none() {
            match download_apk(app, &latest).await {
                Ok(path) => apk = Some(path),
                Err(e) => {
                    errors.push(format!("Couldn't download the phone app: {e}"));
                    break;
                }
            }
        }
        let (a, s, path) = (adb.clone(), serial.clone(), apk.clone().unwrap());
        let agent = app.state::<std::sync::Arc<crate::agent::Agent>>().inner().clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let result = crate::adb::install(&a, &s, &path);
            // The install closed the app: open it again (it reconnects by itself).
            crate::adb::open_deck(&a, &s, &agent.issue_code(crate::agent::Link::Usb), &agent.fingerprint);
            result
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        if let Err(e) = result {
            let what = if fresh { "installed on" } else { "updated" };
            errors.push(if fresh { format!("PocketDeck couldn't be {what} {model}: {e}") } else { format!("{model} couldn't be {what}: {e}") });
            phones.refused.lock().unwrap().insert(key);
        }
    }
    crate::update(app, |s| {
        s.updates.phone_busy = None;
        s.updates.phone_errors = errors;
    });
    find_phones_without_app(app).await;
}

/// Downloads the phone app into the cache folder (once per version). Android checks the APK's
/// signature when installing, so a damaged or swapped file is refused there.
async fn download_apk(app: &AppHandle, latest: &PhoneRelease) -> Result<PathBuf, String> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("PocketDeck-{}.apk", latest.version));
    if path.exists() {
        return Ok(path);
    }
    let (latest, target) = (latest.clone(), path.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let mut request = crate::icons::client_with_timeout(false, Duration::from_secs(600))
            .get(&latest.url)
            .header("Accept", "application/octet-stream")
            .header("User-Agent", "PocketDeck");
        if let Some(token) = &latest.token {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        let mut response = request.call().map_err(|e| e.to_string())?;
        let partial = target.with_extension("part");
        let mut file = std::fs::File::create(&partial).map_err(|e| e.to_string())?;
        let mut body = response.body_mut().with_config().limit(200 * 1024 * 1024).reader();
        std::io::copy(&mut body, &mut file).map_err(|e| e.to_string())?;
        std::fs::rename(&partial, &target).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(path)
}

/// Whether version `a` is newer than `b` ("0.2.0" > "0.1.9"). Anything unreadable counts as not newer,
/// so nothing gets installed on a guess.
pub fn newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Option<Vec<u64>> {
        let parts: Vec<u64> = v.split('-').next()?.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        (parts.len() == 3).then_some(parts)
    };
    matches!((parse(a), parse(b)), (Some(a), Some(b)) if a > b)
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
    install(&app, true).await
}

/// **Update now** on a phone's page: every phone on USB with an older app, including ones refused before.
#[tauri::command]
pub async fn update_phones_now(app: AppHandle) {
    if app.state::<Phones>().latest.lock().unwrap().is_none() {
        check(&app).await;
    }
    update_phones(&app, true, false).await;
}

/// **Install on phones** in Settings: the phone app on every phone on USB that doesn't have it.
#[tauri::command]
pub async fn install_phone_app(app: AppHandle) {
    if app.state::<Phones>().latest.lock().unwrap().is_none() {
        check(&app).await;
    }
    if app.state::<Phones>().latest.lock().unwrap().is_none() {
        let error = "Couldn't find the phone app in the latest release (see Updates).".to_string();
        crate::update(&app, |s| s.updates.phone_errors = vec![error]);
        return;
    }
    update_phones(&app, true, true).await;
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
    fn compares_versions() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("1.0.0", "0.9.9"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        assert!(!newer("0.2.0", "garbage"));
        assert!(!newer("0.2", "0.1.0"));
    }

    #[test]
    fn finds_the_phone_app_of_the_release() {
        let release = serde_json::json!({"tag_name": "v0.2.0", "assets": [
            {"name": "PocketDeck-0.2.0.apk", "url": "https://api.github.com/repos/o/r/releases/assets/3"},
        ]});
        let phone = phone_release(&release, None).unwrap();
        assert_eq!((phone.version.as_str(), phone.url.as_str()), ("0.2.0", "https://api.github.com/repos/o/r/releases/assets/3"));
        assert!(phone_release(&serde_json::json!({"tag_name": "v0.2.0", "assets": []}), None).is_none());
    }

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
