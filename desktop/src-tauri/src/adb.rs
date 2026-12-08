//! Watches for phones on USB and connects them: `adb reverse` for the socket, then opens the Deck app.

use std::{
    collections::BTreeSet,
    sync::Arc,
    path::{Path, PathBuf},
    io::Write,
    process::{Command, Stdio},
    time::Duration,
};

use tauri::AppHandle;

use crate::{
    agent::{Agent, Link},
    deck::USB_PORT,
};

const DECK_ACTIVITY: &str = "dev.abhinandmv.pocketdeck/.MainActivity";

pub async fn watch(app: AppHandle, agent: Arc<Agent>) {
    let adb = find_adb();
    let mut ready = BTreeSet::new();
    loop {
        let (adb, agent, prev) = (adb.clone(), agent.clone(), ready.clone());
        // adb calls block, so they run off the async runtime.
        match tauri::async_runtime::spawn_blocking(move || tick(&adb, &agent, prev)).await {
            Ok(Ok(now)) => {
                ready = now;
                crate::update(&app, |s| {
                    s.adb_error = None;
                    s.phones = ready.iter().cloned().collect();
                });
            }
            Ok(Err(e)) => crate::update(&app, |s| s.adb_error = Some(e)),
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Returns the serials that are set up. The Deck app is opened once per appearance, so
/// replugging the phone (or restarting the Agent) brings it to the front again.
fn tick(adb: &Path, agent: &Agent, prev: BTreeSet<String>) -> Result<BTreeSet<String>, String> {
    // shortcut: on Windows each adb call flashes a console window; add CREATE_NO_WINDOW when Windows lands.
    let out = Command::new(adb).arg("devices").output().map_err(|e| {
        format!("adb not found ({e}). Install Android SDK platform-tools or set ANDROID_HOME.")
    })?;
    let mut now = BTreeSet::new();
    let port = format!("tcp:{USB_PORT}");
    for serial in parse_devices(&String::from_utf8_lossy(&out.stdout)) {
        // Checked every tick: an adb server restart drops the mapping while the phone stays listed.
        let mapped = Command::new(adb)
            .args(["-s", serial, "reverse", "--list"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&port));
        let reversed = mapped
            || Command::new(adb)
                .args(["-s", serial, "reverse", &port, &port])
                .status()
                .is_ok_and(|s| s.success());
        if !reversed {
            continue; // try again next tick
        }
        if !prev.contains(serial) {
            // Brings the Deck app to the front with a one-time USB pairing code.
            open_deck(adb, serial, &agent.issue_code(Link::Usb));
        }
        now.insert(serial.to_string());
    }
    Ok(now)
}

/// The code goes in on stdin, not as an argument: other accounts on this computer can read
/// any process's command line. (On the phone, apps can't see other processes' arguments.)
fn open_deck(adb: &Path, serial: &str, code: &str) {
    let script = format!(r#"read -r c; am start -n {DECK_ACTIVITY} --es code "$c""#);
    let child = Command::new(adb)
        .args(["-s", serial, "shell", &script])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = child {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "{code}");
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
fn find_adb() -> PathBuf {
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let candidates = [
        std::env::var_os("ANDROID_HOME").map(PathBuf::from),
        std::env::var_os("ANDROID_SDK_ROOT").map(PathBuf::from),
        home.as_ref().map(|h| h.join("Library/Android/sdk")), // macOS
        home.as_ref().map(|h| h.join("Android/Sdk")),         // Linux
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Android/Sdk")), // Windows
    ];
    candidates
        .into_iter()
        .flatten()
        .map(|sdk| sdk.join("platform-tools").join(exe))
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(exe)) // fall back to PATH
}

#[cfg(test)]
mod tests {
    use super::parse_devices;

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
