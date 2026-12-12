//! Watches for phones on USB and connects them: `adb reverse` for the socket, then opens the Deck app.

use std::{
    collections::BTreeSet,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};

use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

/// **Check for devices**: wakes the watcher now and treats every phone as just plugged in.
#[derive(Default)]
pub struct CheckNow(Notify);

#[tauri::command]
pub fn check_devices(app: AppHandle) {
    app.state::<CheckNow>().0.notify_one();
}

use crate::{
    agent::{Agent, Link},
    deck::USB_PORT,
};

const DECK_ACTIVITY: &str = "dev.abhinandmv.pocketdeck/.MainActivity";
const DECK_PROVIDER: &str = "dev.abhinandmv.pocketdeck.usb";

pub async fn watch(app: AppHandle, agent: Arc<Agent>) {
    let adb = find_adb();
    let mut ready = BTreeSet::new();
    let check = app.state::<CheckNow>();
    loop {
        let (adb, agent, prev) = (adb.clone(), agent.clone(), ready.clone());
        // adb calls block, so they run off the async runtime.
        match tauri::async_runtime::spawn_blocking(move || tick(&adb, &agent, prev)).await {
            Ok(Ok(now)) => {
                // A phone plugged in or out: which ones lack the app, and an older app may need updating.
                if now != ready {
                    tauri::async_runtime::spawn(crate::updates::phone_plugged_in(app.clone()));
                }
                ready = now;
                crate::update(&app, |s| {
                    s.adb_error = None;
                    s.phones = ready.iter().cloned().collect();
                });
            }
            Ok(Err(e)) => crate::update(&app, |s| s.adb_error = Some(e)),
            Err(_) => {}
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
            // Forgetting them opens PocketDeck on each phone again, which reconnects (or pairs) it.
            () = check.0.notified() => ready.clear(),
        }
    }
}

/// Returns the serials that are set up. The Deck app is opened once per appearance, so
/// replugging the phone (or restarting the Agent) brings it to the front again.
fn tick(adb: &Path, agent: &Agent, prev: BTreeSet<String>) -> Result<BTreeSet<String>, String> {
    let out = hidden(adb).arg("devices").output().map_err(|e| {
        format!("adb not found ({e}). Install Android SDK platform-tools or set ANDROID_HOME.")
    })?;
    let mut now = BTreeSet::new();
    let port = format!("tcp:{USB_PORT}");
    for serial in parse_devices(&String::from_utf8_lossy(&out.stdout)) {
        // Checked every tick: an adb server restart drops the mapping while the phone stays listed.
        let mapped = hidden(adb)
            .args(["-s", serial, "reverse", "--list"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&port));
        let reversed = mapped
            || hidden(adb)
                .args(["-s", serial, "reverse", &port, &port])
                .status()
                .is_ok_and(|s| s.success());
        if !reversed {
            continue; // try again next tick
        }
        if !prev.contains(serial) {
            // Brings the Deck app to the front with a one-time USB pairing code.
            open_deck(adb, serial, &agent.issue_code(Link::Usb), &agent.fingerprint);
        }
        now.insert(serial.to_string());
    }
    Ok(now)
}

/// The code goes in on stdin, not as an argument: other accounts on this computer can read
/// any process's command line. (On the phone, apps can't see other processes' arguments.)
/// The code and this computer's fingerprint go through the app's adb-only provider, so the phone
/// knows which certificate to trust; the intent's `code` extra is for phone apps from before it.
pub fn open_deck(adb: &Path, serial: &str, code: &str, fingerprint: &str) {
    let script = format!(
        r#"read -r c; read -r f; content insert --uri content://{DECK_PROVIDER}/code --bind code:s:"$c" --bind fp:s:"$f"; am start -n {DECK_ACTIVITY} --es code "$c""#
    );
    let child = hidden(adb)
        .args(["-s", serial, "shell", &script])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = child {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "{code}\n{fingerprint}");
        } // stdin closes here, so `read` returns
        let _ = child.wait();
    }
}

/// Serials of phones that are authorized and online (skips `unauthorized`, `offline` and header lines).
fn parse_devices(out: &str) -> Vec<&str> {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            (parts.next() == Some("device")).then_some(serial)
        })
        .collect()
}

/// A Finder-launched app doesn't get the shell's PATH, so look in the usual SDK folders first.
// shortcut: needs Android platform-tools installed; bundle adb with the Agent before a public release.
/// A command that opens no console window: on Windows each call would flash one.
pub(crate) fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

pub fn find_adb() -> PathBuf {
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let candidates = [
        std::env::var_os("ANDROID_HOME").map(PathBuf::from),
        std::env::var_os("ANDROID_SDK_ROOT").map(PathBuf::from),
        home.as_ref().map(|h| h.join("Library/Android/sdk")), // macOS
        home.as_ref().map(|h| h.join("Android/Sdk")),         // Linux
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Android/Sdk")), // Windows
    ];
    // `winget install Google.PlatformTools` unpacks here; its PATH entry only reaches apps after a new sign-in.
    let winget = std::env::var_os("LOCALAPPDATA")
        .and_then(|d| std::fs::read_dir(PathBuf::from(d).join("Microsoft/WinGet/Packages")).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("Google.PlatformTools"))
        .map(|e| Some(e.path()));
    candidates
        .into_iter()
        .chain(winget)
        .flatten()
        .map(|sdk| sdk.join("platform-tools").join(exe))
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(exe)) // fall back to PATH
}

/// The PocketDeck app version installed on phone `serial`, if it has one.
pub fn installed_version(adb: &Path, serial: &str) -> Option<String> {
    let out = hidden(adb)
        .args(["-s", serial, "shell", "dumpsys", "package", "dev.abhinandmv.pocketdeck"])
        .output()
        .ok()?;
    version_name(&String::from_utf8_lossy(&out.stdout))
}

fn version_name(dumpsys: &str) -> Option<String> {
    dumpsys
        .lines()
        .find_map(|l| l.trim().strip_prefix("versionName="))
        .map(|v| v.trim().to_string())
}

/// The phone's model name ("Redmi K20 Pro"), for messages.
pub fn model(adb: &Path, serial: &str) -> String {
    hidden(adb)
        .args(["-s", serial, "shell", "getprop", "ro.product.model"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| serial.to_string())
}

/// Installs `apk` over the phone's app (`-r`: keeps its data, so pairing, settings and media stay).
/// Never uninstalls: if Android refuses, the phone keeps the app it has.
pub fn install(adb: &Path, serial: &str, apk: &Path) -> Result<(), String> {
    let out = hidden(adb)
        .args(["-s", serial, "install", "-r"])
        .arg(apk)
        .output()
        .map_err(|e| e.to_string())?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() && text.contains("Success") {
        Ok(())
    } else {
        Err(install_error(&text))
    }
}

fn install_error(output: &str) -> String {
    let code = output
        .split(|c: char| !(c.is_ascii_uppercase() || c == '_'))
        .find(|w| w.starts_with("INSTALL_"));
    match code {
        Some("INSTALL_FAILED_UPDATE_INCOMPATIBLE") => "its PocketDeck app is signed with a different key (a build made from source). \
            To switch to the released app, uninstall PocketDeck on the phone, then plug it in again."
            .into(),
        Some("INSTALL_FAILED_VERSION_DOWNGRADE") => "it already has a newer PocketDeck app.".into(),
        Some("INSTALL_FAILED_INSUFFICIENT_STORAGE") => "it's out of storage space.".into(),
        // The phone asked "Install?" and nobody tapped it in time, or said no, or it doesn't allow
        // installing over USB at all (Xiaomi: Developer options → Install via USB).
        Some("INSTALL_FAILED_USER_RESTRICTED" | "INSTALL_FAILED_ABORTED") => {
            "the phone didn't allow it. If it asks, tap Install on the phone; on Xiaomi phones, also turn on \
             Developer options → Install via USB."
                .into()
        }
        Some(code) => format!("Android refused it ({code})."),
        None => format!("adb failed: {}", output.trim()),
    }
}

#[cfg(test)]
mod tests {
    use super::{install_error, parse_devices, version_name};

    #[test]
    fn reads_the_installed_version() {
        let out = "Packages:\n  Package [dev.abhinandmv.pocketdeck] (abc):\n    versionCode=100 minSdk=24\n    versionName=0.1.0\n";
        assert_eq!(version_name(out).as_deref(), Some("0.1.0"));
        assert_eq!(version_name("Unable to find package"), None);
    }

    #[test]
    fn explains_a_refused_install() {
        let out = "Performing Streamed Install\nadb: failed to install x.apk: Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Existing package signatures do not match]";
        assert!(install_error(out).contains("signed with a different key"));
        assert!(install_error("Failure [INSTALL_FAILED_OOPS]").contains("INSTALL_FAILED_OOPS"));
        // Nobody tapped Install on the phone (or Xiaomi's Install via USB is off).
        let blocked = "adb: failed to install x.apk: Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]";
        assert!(install_error(blocked).contains("tap Install on the phone"));
    }

    #[test]
    fn only_ready_phones_are_listed() {
        let out = "* daemon not running; starting now at tcp:5037\n\
                   * daemon started successfully\n\
                   List of devices attached\n\
                   e893fa83               device usb:1048576X product:raphaelin model:Redmi_K20_Pro\n\
                   ABC123\tunauthorized\n\
                   XYZ789\toffline\n\
                   emulator-5554\tdevice\n\
                   \n";
        assert_eq!(parse_devices(out), ["e893fa83", "emulator-5554"]);
    }
}
