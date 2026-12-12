//! Running a Key's Action on this computer. Called off the async runtime: these block.

use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use tauri::{AppHandle, Manager};

use crate::{pages::Action, system};

/// A shell command that's still running after this counts as started fine (a server, say).
const SHELL_WAIT: Duration = Duration::from_secs(10);

pub fn run(app: &AppHandle, action: &Action) -> Result<(), String> {
    match action {
        Action::Hotkey { modifiers, key } => {
            // macOS wants keyboard simulation on the main thread (it reads the keyboard layout).
            let (modifiers, key) = (modifiers.clone(), key.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            app.run_on_main_thread(move || {
                let _ = tx.send(hotkey(&modifiers, &key));
            })
            .map_err(|e| e.to_string())?;
            let result = rx.recv().unwrap_or_else(|_| Err("The hotkey didn't run.".into()));
            // Refused for lack of Accessibility: the window offers to fix it (Start over).
            if result.is_ok() {
                crate::permissions::worked(app, crate::permissions::ACCESSIBILITY);
            } else if !crate::permissions::accessibility_ok() {
                crate::permissions::failed(app, crate::permissions::ACCESSIBILITY);
            }
            result
        }
        Action::OpenUrl { url } => tauri_plugin_opener::open_url(url, None::<&str>)
            .map_err(|e| format!("Couldn't open {url}: {e}")),
        Action::LaunchApp { app } => launch(app),
        Action::Shell { command } => shell(command),
        Action::GoToPage { .. } => Ok(()), // the Deck does this itself
        Action::MuteSpeaker => system::toggle_speaker(),
        Action::MuteMic => {
            system::toggle_mic(&app.path().app_data_dir().map_err(|e| e.to_string())?)
        }
    }
}

/// `app` is a name ("Spotify") or a picked file's full path; `open -a` and `start` take both.
fn launch(app: &str) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.args(["-a", app]);
        c
    } else if cfg!(windows) {
        let mut c = crate::adb::hidden("cmd");
        c.args(["/C", "start", "", app]);
        c
    } else {
        Command::new(app)
    };
    // `open -a` and `start` return quickly; their exit code says whether the app was found.
    let status = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Couldn't launch {app}: {e}"))?;
    if !status.success() {
        return Err(format!("Couldn't find the app \"{app}\"."));
    }
    if cfg!(target_os = "macos") {
        bring_forward(app);
    }
    Ok(())
}

/// macOS ignores `open -a` from an app that isn't in front (PocketDeck never is), so ask the app
/// itself, like a Dock click: `reopen` shows a closed window, `activate` brings it forward.
/// Some apps (Discord) ignore `reopen` while minimised, so un-minimise their windows first.
fn bring_forward(app: &str) {
    #[cfg(target_os = "macos")]
    unminimise(app);
    let _ = Command::new("osascript")
        .args([
            "-e", "on run argv",
            "-e", "try",
            "-e", "tell application (item 1 of argv) to reopen",
            "-e", "end try",
            "-e", "tell application (item 1 of argv) to activate",
            "-e", "end run",
            app,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn shell(command: &str) -> Result<(), String> {
    let mut child = shell_command(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start the command: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(match status.code() {
                    Some(code) => format!("\"{command}\" exited with code {code}."),
                    None => format!("\"{command}\" was stopped."),
                });
            }
            Ok(None) if started.elapsed() < SHELL_WAIT => thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                // Still running: leave it be, and reap it whenever it ends.
                thread::spawn(move || child.wait());
                return Ok(());
            }
            Err(e) => return Err(format!("Lost track of the command: {e}")),
        }
    }
}

fn hotkey(modifiers: &[String], key: &str) -> Result<(), String> {
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| match e {
        enigo::NewConError::NoPermission => {
            "PocketDeck needs permission to press keys: System Settings → Privacy & Security → \
             Accessibility, then switch PocketDeck on."
                .to_string()
        }
        other => format!("Couldn't press keys: {other}"),
    })?;
    let main = key_of(key).ok_or_else(|| format!("Unknown key \"{key}\"."))?;
    let held: Vec<Key> = modifiers.iter().filter_map(|m| modifier_of(m)).collect();
    let press = |enigo: &mut Enigo| -> enigo::InputResult<()> {
        for m in &held {
            enigo.key(*m, Direction::Press)?;
        }
        enigo.key(main, Direction::Click)?;
        Ok(())
    };
    let pressed = press(&mut enigo);
    // Always let go of the modifiers, even if the click failed, so none stays stuck down.
    for m in held.iter().rev() {
        let _ = enigo.key(*m, Direction::Release);
    }
    pressed.map_err(|e| format!("Couldn't press the hotkey: {e}"))
}

fn modifier_of(name: &str) -> Option<Key> {
    Some(match name {
        "cmd" => Key::Meta, // ⌘ on macOS, the Windows key elsewhere
        "ctrl" => Key::Control,
        "alt" => Key::Alt, // ⌥ on macOS
        "shift" => Key::Shift,
        _ => return None,
    })
}

/// Every name in `pages::NAMED_KEYS`, or a single character.
fn key_of(name: &str) -> Option<Key> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(Key::Unicode(c.to_lowercase().next().unwrap_or(c)));
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        const F: [Key; 20] = [
            Key::F1,
            Key::F2,
            Key::F3,
            Key::F4,
            Key::F5,
            Key::F6,
            Key::F7,
            Key::F8,
            Key::F9,
            Key::F10,
            Key::F11,
            Key::F12,
            Key::F13,
            Key::F14,
            Key::F15,
            Key::F16,
            Key::F17,
            Key::F18,
            Key::F19,
            Key::F20,
        ];
        return F.get(usize::from(n).checked_sub(1)?).copied();
    }
    Some(match name {
        "enter" => Key::Return,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "playpause" => Key::MediaPlayPause,
        "next" => Key::MediaNextTrack,
        "previous" => Key::MediaPrevTrack,
        "volumeup" => Key::VolumeUp,
        "volumedown" => Key::VolumeDown,
        "mute" => Key::VolumeMute,
        "capslock" => Key::CapsLock,
        _ => return None,
    })
}

#[cfg(unix)]
fn shell_command(command: &str) -> Command {
    // A login shell, because an app started from the Dock or at login doesn't get the PATH the
    // user's terminal has (Homebrew tools would be "not found").
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let mut c = Command::new(shell);
    c.args(["-lc", command]);
    c
}

#[cfg(windows)]
fn shell_command(command: &str) -> Command {
    let mut c = crate::adb::hidden("cmd");
    c.args(["/C", command]);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn shell_results() {
        assert!(shell("true").is_ok());
        let err = shell("exit 3").unwrap_err();
        assert!(err.contains("code 3"), "{err}");
    }

    #[test]
    fn every_allowed_key_can_be_pressed() {
        for name in crate::pages::NAMED_KEYS {
            assert!(key_of(name).is_some(), "no key for {name}");
        }
        for name in crate::pages::MODIFIERS {
            assert!(modifier_of(name).is_some(), "no modifier for {name}");
        }
        assert!(key_of("A").is_some() && key_of("/").is_some());
        assert!(key_of("f21").is_none() && key_of("f0").is_none());
    }
}

/// Un-minimises every window of the running app `app` (a name or an .app path) through
/// Accessibility, which PocketDeck already has for key presses. Does nothing without it.
#[cfg(target_os = "macos")]
fn unminimise(app: &str) {
    use core_foundation::{
        array::CFArray,
        base::{CFType, CFTypeRef, TCFType},
        boolean::CFBoolean,
        string::{CFString, CFStringRef},
    };
    use objc2_app_kit::NSWorkspace;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        fn AXUIElementCopyAttributeValue(el: CFTypeRef, attr: CFStringRef, out: *mut CFTypeRef) -> i32;
        fn AXUIElementSetAttributeValue(el: CFTypeRef, attr: CFStringRef, value: CFTypeRef) -> i32;
    }

    let wanted = app.trim_end_matches('/');
    let pid = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .find(|a| {
            let path = a.bundleURL().and_then(|u| u.path()).map(|p| p.to_string());
            let name = a.localizedName().map(|n| n.to_string());
            path.as_deref() == Some(wanted)
                || name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(wanted))
                || path.as_deref().and_then(|p| p.rsplit('/').next()).is_some_and(|f| {
                    f.trim_end_matches(".app").eq_ignore_ascii_case(wanted.trim_end_matches(".app"))
                })
        })
        .map(|a| a.processIdentifier());
    let Some(pid) = pid else { return };

    unsafe {
        let el = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid));
        let mut out: CFTypeRef = std::ptr::null();
        let attr = CFString::from_static_string("AXWindows");
        if AXUIElementCopyAttributeValue(el.as_CFTypeRef(), attr.as_concrete_TypeRef(), &mut out) != 0
            || out.is_null()
        {
            return;
        }
        let windows: CFArray<CFType> = CFArray::wrap_under_create_rule(out as _);
        let minimized = CFString::from_static_string("AXMinimized");
        for w in windows.iter() {
            AXUIElementSetAttributeValue(
                w.as_CFTypeRef(),
                minimized.as_concrete_TypeRef(),
                CFBoolean::false_value().as_CFTypeRef(),
            );
        }
    }
}

