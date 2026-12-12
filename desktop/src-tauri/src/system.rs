//! Mic and speaker mute: the two system toggles a Key can show live. macOS and Windows.

use std::{fs, path::Path, process::Command, sync::Mutex};

use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Muted {
    pub mic: bool,
    pub speaker: bool,
}

/// Toggles run one at a time: two `set volume` runs at once (Sound and Mic pressed together)
/// were seen to undo each other, presumably each writing back what it read.
static TOGGLING: Mutex<()> = Mutex::new(());

/// The mic level to put back on unmute when none was saved (e.g. muted from elsewhere).
const DEFAULT_MIC_LEVEL: u8 = 75;

/// Reads the current state, or None where this isn't supported.
pub fn read() -> Option<Muted> {
    #[cfg(windows)]
    return Some(Muted {
        // No microphone (or no speaker) reads as not muted, as on macOS.
        mic: win::muted(win::Device::Mic).unwrap_or(false),
        speaker: win::muted(win::Device::Speaker).unwrap_or(false),
    });
    #[allow(unreachable_code)]
    if !cfg!(target_os = "macos") {
        return None;
    }
    // e.g. "output volume:60, input volume:100, alert volume:100, output muted:false"
    let settings = osascript("get volume settings").ok()?;
    Some(parse(&settings))
}

fn parse(settings: &str) -> Muted {
    let field = |name: &str| {
        settings.split(", ").find_map(|part| {
            part.trim()
                .strip_prefix(name)?
                .strip_prefix(':')
                .map(str::to_string)
        })
    };
    Muted {
        // macOS has no mic mute switch; an input level of 0 is what "muted" means here.
        mic: field("input volume").is_some_and(|v| v == "0"),
        speaker: field("output muted").is_some_and(|v| v == "true"),
    }
}

pub fn toggle_speaker() -> Result<(), String> {
    supported()?;
    let _one_at_a_time = TOGGLING.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(windows)]
    return win::toggle(win::Device::Speaker);
    #[allow(unreachable_code)]
    osascript("set volume output muted not (output muted of (get volume settings))").map(|_| ())
}

/// Muting saves the current input level in `dir` and sets it to 0; unmuting puts it back.
/// On Windows the microphone has a real mute switch, so `dir` isn't used there.
pub fn toggle_mic(dir: &Path) -> Result<(), String> {
    supported()?;
    let _one_at_a_time = TOGGLING.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(windows)]
    return {
        let _ = dir;
        win::toggle(win::Device::Mic)
    };
    #[allow(unreachable_code)]
    let saved = dir.join("mic-level");
    let level: u8 = osascript("input volume of (get volume settings)")?
        .trim()
        .parse()
        .map_err(|_| "Couldn't read the microphone level.".to_string())?;
    if level > 0 {
        let _ = fs::write(&saved, level.to_string()); // lost on failure: unmute then uses the default
        osascript("set volume input volume 0").map(|_| ())
    } else {
        let restore = fs::read_to_string(&saved)
            .ok()
            .and_then(|s| s.trim().parse::<u8>().ok())
            .filter(|l| (1..=100).contains(l))
            .unwrap_or(DEFAULT_MIC_LEVEL);
        osascript(&format!("set volume input volume {restore}")).map(|_| ())
    }
}

fn supported() -> Result<(), String> {
    if cfg!(any(target_os = "macos", windows)) {
        Ok(())
    } else {
        Err("Mute Keys only work on macOS and Windows so far.".into())
    }
}

/// The default speaker and microphone's mute switches, through Core Audio.
#[cfg(windows)]
mod win {
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    #[derive(Clone, Copy)]
    pub enum Device {
        Speaker,
        Mic,
    }

    /// Looked up on every call: the default device changes when headphones or a headset come and go.
    fn volume(device: Device) -> windows::core::Result<IAudioEndpointVolume> {
        let flow = match device {
            Device::Speaker => eRender,
            Device::Mic => eCapture,
        };
        // SAFETY: plain COM calls. These run on blocking-pool threads, which nothing else initializes
        // COM on; joining the multithreaded apartment again is a no-op, and it is never left.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            devices.GetDefaultAudioEndpoint(flow, eConsole)?.Activate(CLSCTX_ALL, None)
        }
    }

    /// None when there's no such device.
    pub fn muted(device: Device) -> Option<bool> {
        let v = volume(device).ok()?;
        // SAFETY: a COM call on a live interface.
        unsafe { v.GetMute() }.ok().map(|m| m.as_bool())
    }

    pub fn toggle(device: Device) -> Result<(), String> {
        let what = match device {
            Device::Speaker => "speaker",
            Device::Mic => "microphone",
        };
        let v = volume(device).map_err(|e| format!("No {what} found ({e})."))?;
        // SAFETY: COM calls on a live interface; a null event context is allowed.
        unsafe {
            let muted = v.GetMute().map_err(|e| e.to_string())?.as_bool();
            v.SetMute(!muted, std::ptr::null()).map_err(|e| format!("Windows refused: {e}"))
        }
    }
}

/// Runs a fixed AppleScript (never one built from user text).
pub fn osascript(script: &str) -> Result<String, String> {
    let out = Command::new("osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| format!("Couldn't run osascript: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "macOS refused: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_volume_settings() {
        let on =
            parse("output volume:60, input volume:100, alert volume:100, output muted:false\n");
        assert_eq!(
            on,
            Muted {
                mic: false,
                speaker: false
            }
        );
        let off = parse("output volume:60, input volume:0, alert volume:100, output muted:true\n");
        assert_eq!(
            off,
            Muted {
                mic: true,
                speaker: true
            }
        );
        // "missing value" shows up when there's no input device: not muted, not a crash.
        let odd = parse(
            "output volume:missing value, input volume:missing value, output muted:missing value",
        );
        assert_eq!(odd, Muted::default());
    }
}
