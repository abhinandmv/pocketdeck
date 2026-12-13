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
    let mut muted = parse(&settings);
    #[cfg(target_os = "macos")]
    {
        muted.mic |= mac::mic_switch() == Some(true);
    }
    Some(muted)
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
        // A mic without a mute switch is muted by setting its level to 0 (see `toggle_mic`).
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

/// The mic's own mute switch where it has one (Windows; on macOS, mics that offer one), so a
/// mute button on the mic itself undoes a mute from a Key and the other way round. A Mac mic
/// without one is muted by saving its level in `dir` and setting it to 0; unmuting puts it back.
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
    #[cfg(target_os = "macos")]
    let switch = mac::mic_switch();
    #[cfg(not(target_os = "macos"))]
    let switch = None;
    let step = mic_step(switch, level);
    if step.save_level {
        let _ = fs::write(&saved, level.to_string()); // lost on failure: unmute then uses the default
    }
    #[cfg(target_os = "macos")]
    if let Some(on) = step.switch {
        mac::set_mic_switch(on)?;
    }
    match step.level {
        Some(Level::Zero) => osascript("set volume input volume 0").map(|_| ()),
        Some(Level::Restore) => {
            let restore = fs::read_to_string(&saved)
                .ok()
                .and_then(|s| s.trim().parse::<u8>().ok())
                .filter(|l| (1..=100).contains(l))
                .unwrap_or(DEFAULT_MIC_LEVEL);
            osascript(&format!("set volume input volume {restore}")).map(|_| ())
        }
        None => Ok(()),
    }
}

#[derive(Debug, PartialEq)]
enum Level {
    Zero,
    Restore,
}

#[derive(Debug, PartialEq)]
struct MicStep {
    /// Set the mic's mute switch to this.
    switch: Option<bool>,
    level: Option<Level>,
    save_level: bool,
}

/// What a Mic Key press does on a Mac, from the mic's mute switch (None: it has none) and its
/// level. A level of 0 counts as muted either way: that's how versions before 0.2.2 muted, and
/// how a mic without a switch is muted, so unmuting puts the level back too.
fn mic_step(switch: Option<bool>, level: u8) -> MicStep {
    let muted = switch == Some(true) || level == 0;
    match (muted, switch) {
        (true, _) => MicStep {
            switch: switch.map(|_| false),
            level: (level == 0).then_some(Level::Restore),
            save_level: false,
        },
        (false, Some(_)) => MicStep { switch: Some(true), level: None, save_level: false },
        (false, None) => MicStep { switch: None, level: Some(Level::Zero), save_level: true },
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

/// The selected input mic's mute switch, through Core Audio: the one a mute button on the mic flips.
#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }

    const fn code(s: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*s)
    }
    const SYSTEM_OBJECT: u32 = 1;
    const DEFAULT_INPUT: Address = Address { selector: code(b"dIn "), scope: code(b"glob"), element: 0 };
    const INPUT_MUTE: Address = Address { selector: code(b"mute"), scope: code(b"inpt"), element: 0 };

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectHasProperty(id: u32, address: *const Address) -> u8;
        fn AudioObjectIsPropertySettable(id: u32, address: *const Address, settable: *mut u8) -> i32;
        fn AudioObjectGetPropertyData(
            id: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
            data: *mut c_void,
        ) -> i32;
        fn AudioObjectSetPropertyData(
            id: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: u32,
            data: *const c_void,
        ) -> i32;
    }

    fn get_u32(id: u32, address: &Address) -> Option<u32> {
        let (mut value, mut size) = (0u32, 4u32);
        // SAFETY: a 4-byte out value for a property that is a UInt32 (an object id, or mute 0/1).
        let status = unsafe {
            AudioObjectGetPropertyData(id, address, 0, std::ptr::null(), &mut size, (&raw mut value).cast())
        };
        (status == 0).then_some(value)
    }

    /// The selected input mic, if it has a mute switch that can be set. Looked up on every call:
    /// the selected mic changes when one is plugged in or picked in System Settings.
    fn mic() -> Option<u32> {
        let id = get_u32(SYSTEM_OBJECT, &DEFAULT_INPUT).filter(|&id| id != 0)?;
        let mut settable = 0u8;
        // SAFETY: plain Core Audio queries with a valid address and out pointer.
        let ok = unsafe {
            AudioObjectHasProperty(id, &INPUT_MUTE) != 0
                && AudioObjectIsPropertySettable(id, &INPUT_MUTE, &mut settable) == 0
                && settable != 0
        };
        ok.then_some(id)
    }

    /// Whether the selected mic's switch is on; None when it has no switch.
    pub fn mic_switch() -> Option<bool> {
        let id = mic()?;
        get_u32(id, &INPUT_MUTE).map(|v| v != 0)
    }

    pub fn set_mic_switch(on: bool) -> Result<(), String> {
        let id = mic().ok_or("The microphone has no mute switch any more.")?;
        let value = u32::from(on);
        // SAFETY: writes the 4-byte UInt32 the mute property takes.
        let status = unsafe { AudioObjectSetPropertyData(id, &INPUT_MUTE, 0, std::ptr::null(), 4, (&raw const value).cast()) };
        if status == 0 { Ok(()) } else { Err(format!("macOS refused to mute the microphone ({status}).")) }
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
    fn mic_keys_use_the_mics_own_switch_when_it_has_one() {
        // A mic with a switch: the Key flips the switch and leaves the level alone.
        assert_eq!(mic_step(Some(false), 46), MicStep { switch: Some(true), level: None, save_level: false });
        assert_eq!(mic_step(Some(true), 46), MicStep { switch: Some(false), level: None, save_level: false });
        // Muted by an older PocketDeck (level 0, switch off): unmuting puts the level back.
        assert_eq!(mic_step(Some(false), 0), MicStep { switch: Some(false), level: Some(Level::Restore), save_level: false });
        // No switch: the level goes to 0 and back, as before.
        assert_eq!(mic_step(None, 46), MicStep { switch: None, level: Some(Level::Zero), save_level: true });
        assert_eq!(mic_step(None, 0), MicStep { switch: None, level: Some(Level::Restore), save_level: false });
    }

    /// Flips the selected mic's real mute switch twice (macOS, a mic with a switch):
    /// `cargo test -- --ignored mutes_the_real_mic`.
    #[test]
    #[ignore]
    #[cfg(target_os = "macos")]
    fn mutes_the_real_mic() {
        let dir = std::env::temp_dir();
        let before = read().unwrap().mic;
        assert!(mac::mic_switch().is_some(), "the selected mic has no mute switch");
        toggle_mic(&dir).unwrap();
        assert_eq!(read().unwrap().mic, !before);
        assert_eq!(mac::mic_switch(), Some(!before));
        toggle_mic(&dir).unwrap();
        assert_eq!(read().unwrap().mic, before);
    }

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
