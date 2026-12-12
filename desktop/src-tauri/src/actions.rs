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
    // `start` always starts another copy: bring a running one's window forward instead, as on macOS.
    #[cfg(windows)]
    if win::bring_forward(app) {
        return Ok(());
    }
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

/// The exe names (lower case, no extension) a running copy of `app` can have: its own ("Spotify",
/// `…\brave.exe`, `Discord.lnk`) and, for a shortcut, its target's (`Brave Browser.lnk` → brave).
#[cfg_attr(not(windows), allow(dead_code))]
fn exe_names(app: &str, shortcut_target: Option<&str>) -> Vec<String> {
    [Some(app), shortcut_target]
        .into_iter()
        .flatten()
        .filter_map(|p| std::path::Path::new(p).file_stem()?.to_str().map(str::to_lowercase))
        .collect()
}

/// Windows: finds a running app's window and brings it forward, restoring it if minimised.
#[cfg(windows)]
mod win {
    use std::path::Path;

    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    use windows::{
        core::{BOOL, HSTRING, Interface, PWSTR},
        Win32::{
            Foundation::{CloseHandle, HWND, LPARAM},
            Storage::FileSystem::WIN32_FIND_DATAW,
            System::{
                Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM_READ},
                Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
            },
            UI::{
                Shell::{IShellLinkW, ShellLink},
                WindowsAndMessaging::{
                    EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
                    IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
                },
            },
        },
    };

    /// False when no window of the app is open (not running, or only in the tray): then it's started.
    pub fn bring_forward(app: &str) -> bool {
        let names = super::exe_names(app, shortcut_target(app).as_deref());
        let Some(window) = window_of(&names) else { return false };
        // SAFETY: plain window calls on a handle EnumWindows just gave; a stale one only fails them.
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            if !SetForegroundWindow(window).as_bool() {
                // Windows lets only the app in front take focus, unless this app just had input: a tap of Alt.
                if let Ok(mut enigo) = Enigo::new(&Settings::default()) {
                    let _ = enigo.key(Key::Alt, Direction::Click);
                }
                let _ = SetForegroundWindow(window);
            }
        }
        true
    }

    /// The program a `.lnk` shortcut starts.
    fn shortcut_target(app: &str) -> Option<String> {
        if !app.to_lowercase().ends_with(".lnk") {
            return None;
        }
        let mut path = [0u16; 1024];
        // SAFETY: COM calls on live interfaces; GetPath writes at most path.len() characters.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // as in system.rs: a no-op when already done
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(app), STGM_READ).ok()?;
            link.GetPath(&mut path, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 0).ok()?;
        }
        let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        Some(String::from_utf16_lossy(&path[..len])).filter(|p| !p.is_empty())
    }

    /// The front-most visible top-level window whose process is one of `names` (minimised counts).
    pub(super) fn window_of(names: &[String]) -> Option<HWND> {
        struct Search<'a> {
            names: &'a [String],
            found: Option<HWND>,
        }
        unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
            // SAFETY: `search` is the &mut Search passed below, alive for the whole EnumWindows call.
            let search = unsafe { &mut *(search.0 as *mut Search) };
            // SAFETY: plain queries on a window handle EnumWindows gave.
            let app_window = unsafe {
                IsWindowVisible(window).as_bool()
                    && GetWindow(window, GW_OWNER).is_err() // not a dialog or tool window of another
                    && GetWindowTextLengthW(window) > 0
            };
            if app_window && exe_name(window).is_some_and(|n| search.names.contains(&n)) {
                search.found = Some(window);
                return false.into(); // stop: windows come front to back
            }
            true.into()
        }
        let mut search = Search { names, found: None };
        // SAFETY: the callback only reads `search` through the pointer, during this call.
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut search as isize)) };
        search.found
    }

    /// The window's process's exe name, lower case without `.exe`.
    fn exe_name(window: HWND) -> Option<String> {
        let mut pid = 0;
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        // SAFETY: the process handle is closed on every path; len bounds what's written to path.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut pid));
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok();
            let _ = CloseHandle(process);
            ok.then_some(())?;
        }
        let path = String::from_utf16_lossy(&path[..len as usize]);
        Path::new(&path).file_stem()?.to_str().map(str::to_lowercase)
    }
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

    /// Opens and closes Character Map: `cargo test -- --ignored brings_a_running_app_forward`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn brings_a_running_app_forward() {
        use windows::Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, PostMessageW, SW_MINIMIZE, ShowWindow, WM_CLOSE},
        };
        let copies = || {
            let out = Command::new("tasklist").args(["/FI", "IMAGENAME eq charmap.exe", "/NH"]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).matches("charmap.exe").count()
        };
        assert_eq!(copies(), 0, "close Character Map first");
        launch("charmap").unwrap();
        thread::sleep(Duration::from_secs(2));
        let window = win::window_of(&["charmap".into()]).expect("Character Map's window");
        // SAFETY: window calls on a live handle.
        unsafe {
            let _ = ShowWindow(window, SW_MINIMIZE);
            thread::sleep(Duration::from_millis(500));
            launch("charmap").unwrap();
            thread::sleep(Duration::from_millis(500));
            let (minimised, front, running) = (IsIconic(window).as_bool(), GetForegroundWindow() == window, copies());
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            assert!(!minimised, "still minimised");
            assert!(front, "not brought to the front");
            assert_eq!(running, 1, "started a second copy");
        }
    }

    #[test]
    fn exe_names_of_an_app() {
        assert_eq!(exe_names("Spotify", None), ["spotify"]);
        assert_eq!(exe_names("C:/Program Files/BraveSoftware/brave.exe", None), ["brave"]);
        // A shortcut: its own name and its target's (Discord's starts Update.exe, Brave's brave.exe).
        assert_eq!(
            exe_names("C:/Start Menu/Brave Browser.lnk", Some("C:/Brave/Application/brave.exe")),
            ["brave browser", "brave"]
        );
    }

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

