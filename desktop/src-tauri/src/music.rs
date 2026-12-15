//! What's playing on this computer, for the now-playing card on Ambient (asked about once a
//! second), and the card's controls. macOS: Spotify or Apple Music, through AppleScript; only apps
//! already running are asked, as AppleScript would otherwise launch them, or ask where a missing
//! one is. Windows: whichever app Windows' media controls show (Spotify, a browser, Media Player…).

use std::{process::Command, sync::Arc, time::Duration};

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Manager};
use tokio::sync::watch;

use crate::{icons, system};

/// The controls the card has. A Deck can only name one of these (see ADR 0002).
pub const CONTROLS: [&str; 5] = ["playpause", "next", "previous", "shuffle", "repeat"];

/// What's playing, as the Deck shows it. Nothing here comes from the Deck.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    /// "spotify" or "music".
    pub app: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub playing: bool,
    pub shuffle: bool,
    /// "off", "all" or "one".
    pub repeat: String,
    /// The app's ID for the track: new cover art goes with a new ID.
    pub id: String,
    #[serde(skip)]
    pub artwork_url: Option<String>,
}

/// The latest state for the Decks: the track (None: nothing playing) and its cover art as a
/// `data:` URL, sent to a Deck once per track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    pub track: Option<Track>,
    pub artwork: Option<Arc<String>>,
}

pub type Watch = watch::Sender<Playing>;

/// The `nowPlaying` message for a Deck; the cover art only when `with_artwork`.
pub fn message(playing: &Playing, with_artwork: bool) -> String {
    let mut msg = json!({ "type": "nowPlaying", "track": playing.track });
    if let (true, Some(art)) = (with_artwork, &playing.artwork) {
        msg["artwork"] = json!(art.as_str());
    }
    msg.to_string()
}

/// Asks about once a second while any Deck is connected; Decks hear only changes.
pub async fn watch(app: AppHandle) {
    loop {
        if !app
            .state::<std::sync::Mutex<crate::Status>>()
            .lock()
            .unwrap()
            .connected
            .is_empty()
        {
            // Right after Start over, Accessibility is asked for first; one prompt at a time.
            if crate::permissions::automation_on_hold() {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            let before = app.state::<Watch>().borrow().clone();
            let now = tauri::async_runtime::spawn_blocking(move || {
                let (track, allowed) = read();
                // Cover art only when the track changes: it's the slow part.
                let same = matches!((&track, &before.track), (Some(a), Some(b)) if a.id == b.id && a.app == b.app);
                let artwork = if same {
                    before.artwork.clone()
                } else {
                    track.as_ref().and_then(artwork).map(Arc::new)
                };
                (Playing { track, artwork }, allowed)
            })
            .await
            .unwrap_or_default();
            // macOS answered for Spotify or Music: Automation works, or was refused.
            match now.1 {
                Some(true) => crate::permissions::worked(&app, crate::permissions::AUTOMATION),
                Some(false) => crate::permissions::failed(&app, crate::permissions::AUTOMATION),
                None => {}
            }
            let now = now.0;
            app.state::<Watch>().send_if_modified(|p| {
                let changed = *p != now;
                if changed {
                    *p = now;
                }
                changed
            });
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Runs one of [CONTROLS] in the app that's showing on the card. Blocking.
pub fn control(app_name: &str, control: &str) -> Result<(), String> {
    #[cfg(windows)]
    return win::control(app_name, control);
    #[allow(unreachable_code)]
    let script = match (app_name, control) {
        ("spotify", "playpause") => r#"tell application "Spotify" to playpause"#,
        ("spotify", "next") => r#"tell application "Spotify" to next track"#,
        ("spotify", "previous") => r#"tell application "Spotify" to previous track"#,
        ("spotify", "shuffle") => r#"tell application "Spotify" to set shuffling to not shuffling"#,
        ("spotify", "repeat") => r#"tell application "Spotify" to set repeating to not repeating"#,
        ("music", "playpause") => r#"tell application "Music" to playpause"#,
        ("music", "next") => r#"tell application "Music" to next track"#,
        ("music", "previous") => r#"tell application "Music" to previous track"#,
        ("music", "shuffle") => {
            r#"tell application "Music" to set shuffle enabled to not shuffle enabled"#
        }
        // Off → all → one → off, like the app's own button.
        ("music", "repeat") => {
            r#"tell application "Music"
                if song repeat is off then
                    set song repeat to all
                else if song repeat is all then
                    set song repeat to one
                else
                    set song repeat to off
                end if
            end tell"#
        }
        _ => return Err("Nothing is playing to control.".into()),
    };
    system::osascript(script).map(|_| ())
}

/// What's playing now: a playing app first, else a paused one; None if neither has a track. Also
/// whether macOS let PocketDeck ask (None: no music app was running to ask).
fn read() -> (Option<Track>, Option<bool>) {
    #[cfg(windows)]
    return (win::read(), None);
    #[allow(unreachable_code)]
    let mut allowed = None;
    let tracks: Vec<Track> = [("spotify", "Spotify", SPOTIFY), ("music", "Music", MUSIC)]
        .into_iter()
        .filter(|(_, process, _)| running(process))
        .filter_map(|(app, _, script)| match system::osascript(script) {
            Ok(out) => {
                allowed = Some(true);
                parse(app, &out)
            }
            Err(e) => {
                // -1743: "Not authorized to send Apple events" (Automation is off for PocketDeck).
                if e.contains("-1743") && allowed.is_none() {
                    allowed = Some(false);
                }
                None
            }
        })
        .collect();
    let track = tracks.iter().find(|t| t.playing).or(tracks.first()).cloned();
    (track, allowed)
}

fn running(process: &str) -> bool {
    Command::new("pgrep")
        .args(["-x", process])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Fields joined by character 30 (no title contains it): state, title, artist, duration,
/// position, shuffle, repeat, artwork URL, ID.
const SPOTIFY: &str = r#"tell application "Spotify"
    if player state is stopped then return ""
    set t to current track
    set s to character id 30
    return (player state as text) & s & (name of t) & s & (artist of t) & s & (duration of t) & s & (player position) & s & shuffling & s & repeating & s & (artwork url of t) & s & (id of t)
end tell"#;

const MUSIC: &str = r#"tell application "Music"
    if player state is stopped then return ""
    set t to current track
    set s to character id 30
    return (player state as text) & s & (name of t) & s & (artist of t) & s & (duration of t) & s & (player position) & s & shuffle enabled & s & (song repeat as text) & s & "" & s & (persistent ID of t)
end tell"#;

/// Reads a script's answer. Spotify gives the duration in milliseconds, Music in seconds;
/// positions are seconds, written with the computer's decimal separator.
fn parse(app: &str, out: &str) -> Option<Track> {
    let f: Vec<&str> = out.trim_end_matches(['\n', '\r']).split('\u{1e}').collect();
    let [
        state,
        title,
        artist,
        duration,
        position,
        shuffle,
        repeat,
        artwork,
        id,
    ] = f[..]
    else {
        return None;
    };
    let seconds = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok();
    let duration_ms = if app == "spotify" {
        duration.trim().parse::<u64>().ok()?
    } else {
        (seconds(duration)? * 1000.0) as u64
    };
    let repeat = match (app, repeat.trim()) {
        ("spotify", "true") => "all",
        ("music", "all") => "all",
        ("music", "one") => "one",
        _ => "off",
    };
    Some(Track {
        app: app.into(),
        title: title.into(),
        artist: artist.into(),
        duration_ms,
        position_ms: (seconds(position).unwrap_or(0.0) * 1000.0) as u64,
        playing: state == "playing",
        shuffle: shuffle.trim() == "true",
        repeat: repeat.into(),
        id: id.trim().into(),
        artwork_url: Some(artwork.trim())
            .filter(|u| !u.is_empty())
            .map(String::from),
    })
}

/// The track's cover as a `data:` URL: Spotify's from its web address, Music's from the app.
fn artwork(track: &Track) -> Option<String> {
    if let Some(url) = &track.artwork_url {
        return icons::image_data_url(url).ok();
    }
    #[cfg(windows)]
    return win::artwork();
    #[allow(unreachable_code)]
    if track.app != "music" {
        return None;
    }
    let file = std::env::temp_dir().join("pocketdeck-cover");
    let script = format!(
        r#"tell application "Music" to set d to raw data of artwork 1 of current track
set f to open for access (POSIX file "{}") with write permission
set eof f to 0
write d to f
close access f"#,
        file.display()
    );
    system::osascript(&script).ok()?;
    let bytes = std::fs::read(&file).ok()?;
    let _ = std::fs::remove_file(&file);
    let kind = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else {
        "image/jpeg"
    };
    Some(format!("data:{kind};base64,{}", icons::base64(&bytes)))
}

/// The card's `app` for a Windows media session's app ID: `Spotify.exe` → `spotify`; a Store
/// app's `Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic` → `microsoft.zunemusic_8wekyb3d8bbwe`.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_app(app_id: &str) -> String {
    let id = app_id.split('!').next().unwrap_or(app_id).to_lowercase();
    id.strip_suffix(".exe").unwrap_or(&id).to_string()
}

/// How far a Windows position has moved since Windows last updated it, while playing: it only
/// updates now and then. Times are 100 ns ticks; the result is clamped to the track's length.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_position_ms(position_ms: u64, duration_ms: u64, updated_ticks: i64, now_ticks: i64) -> u64 {
    let moved = (now_ticks - updated_ticks).max(0) as u64 / 10_000;
    let at = position_ms + moved;
    if duration_ms > 0 { at.min(duration_ms) } else { at }
}

/// Windows: the media session Windows shows in its own media controls.
#[cfg(windows)]
mod win {
    use windows::{
        Foundation::TimeSpan,
        Media::{
            Control::{
                GlobalSystemMediaTransportControlsSession as Session,
                GlobalSystemMediaTransportControlsSessionManager as Sessions,
                GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
            },
            MediaPlaybackAutoRepeatMode as Repeat,
        },
        Storage::Streams::DataReader,
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };

    use super::Track;

    /// 100 ns ticks from 1601 to 1970, for Windows' UniversalTime.
    const TICKS_TO_UNIX: i64 = 116_444_736_000_000_000;
    const MAX_COVER: u32 = 2 * 1024 * 1024;

    fn session() -> Option<Session> {
        // SAFETY: joins this blocking-pool thread to the multithreaded apartment (see system.rs).
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Sessions::RequestAsync().ok()?.join().ok()?.GetCurrentSession().ok()
    }

    fn app_of(s: &Session) -> String {
        s.SourceAppUserModelId().map(|a| super::windows_app(&a.to_string())).unwrap_or_default()
    }

    pub fn read() -> Option<Track> {
        let s = session()?;
        let info = s.GetPlaybackInfo().ok()?;
        let playing = match info.PlaybackStatus().ok()? {
            Status::Playing => true,
            Status::Paused => false,
            _ => return None, // stopped, opening, closed: no card
        };
        let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = props.Title().ok()?.to_string();
        if title.is_empty() {
            return None;
        }
        let artist = props.Artist().map(|a| a.to_string()).unwrap_or_default();
        let time = s.GetTimelineProperties().ok()?;
        let ms = |t: TimeSpan| (t.Duration.max(0) / 10_000) as u64;
        let duration_ms = ms(time.EndTime().ok()?).saturating_sub(ms(time.StartTime().ok()?));
        let mut position_ms = ms(time.Position().ok()?);
        if duration_ms == 0 {
            // No length (browsers often give none): the card shows no time, so don't send a moving one.
            position_ms = 0;
        } else if playing {
            if let Ok(updated) = time.LastUpdatedTime() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| (d.as_nanos() / 100) as i64);
                position_ms = super::windows_position_ms(position_ms, duration_ms, updated.UniversalTime, now + TICKS_TO_UNIX);
            }
        }
        let shuffle = info.IsShuffleActive().and_then(|b| b.Value()).unwrap_or(false);
        let repeat = match info.AutoRepeatMode().and_then(|r| r.Value()) {
            Ok(Repeat::List) => "all",
            Ok(Repeat::Track) => "one",
            _ => "off",
        };
        Some(Track {
            app: app_of(&s),
            // Windows gives no track ID: the title and artist stand in, so new cover art goes with a new song.
            id: format!("{title}\u{1e}{artist}"),
            title,
            artist,
            duration_ms,
            position_ms,
            playing,
            shuffle,
            repeat: repeat.into(),
            artwork_url: None,
        })
    }

    /// The current session's cover, as a `data:` URL.
    pub fn artwork() -> Option<String> {
        let thumbnail = session()?.TryGetMediaPropertiesAsync().ok()?.join().ok()?.Thumbnail().ok()?;
        let stream = thumbnail.OpenReadAsync().ok()?.join().ok()?;
        let size = u32::try_from(stream.Size().ok()?).ok().filter(|n| (1..=MAX_COVER).contains(n))?;
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        reader.LoadAsync(size).ok()?.join().ok()?;
        let mut bytes = vec![0u8; size as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        let kind = if bytes.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
        Some(format!("data:{kind};base64,{}", super::icons::base64(&bytes)))
    }

    /// One of the card's controls, for the app the card shows (and only that one).
    pub fn control(app: &str, control: &str) -> Result<(), String> {
        let none = || "Nothing is playing to control.".to_string();
        if !super::CONTROLS.contains(&control) {
            return Err(none());
        }
        let s = session().filter(|s| app_of(s) == app).ok_or_else(none)?;
        let done = match control {
            "playpause" => s.TryTogglePlayPauseAsync(),
            "next" => s.TrySkipNextAsync(),
            "previous" => s.TrySkipPreviousAsync(),
            "shuffle" => {
                let on = s.GetPlaybackInfo().and_then(|i| i.IsShuffleActive()).and_then(|b| b.Value()).unwrap_or(false);
                s.TryChangeShuffleActiveAsync(!on)
            }
            // Off → all → one → off, like the apps' own button.
            _ => {
                let next = match s.GetPlaybackInfo().and_then(|i| i.AutoRepeatMode()).and_then(|r| r.Value()) {
                    Ok(Repeat::List) => Repeat::Track,
                    Ok(Repeat::Track) => Repeat::None,
                    _ => Repeat::List,
                };
                s.TryChangeAutoRepeatModeAsync(next)
            }
        }
        .and_then(|op| op.join())
        .map_err(|e| e.to_string())?;
        if done { Ok(()) } else { Err("The music app didn't take that.".into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "\u{1e}";

    #[test]
    fn reads_spotify() {
        let out = [
            "playing",
            "Perfect",
            "Ed Sheeran",
            "263400",
            "115,5",
            "true",
            "false",
            "https://i.scdn.co/image/ab",
            "spotify:track:1",
        ]
        .join(S);
        let t = parse("spotify", &format!("{out}\n")).unwrap();
        assert_eq!(
            (t.title.as_str(), t.artist.as_str()),
            ("Perfect", "Ed Sheeran")
        );
        assert_eq!((t.duration_ms, t.position_ms), (263_400, 115_500));
        assert!(t.playing && t.shuffle);
        assert_eq!(t.repeat, "off");
        assert_eq!(t.artwork_url.as_deref(), Some("https://i.scdn.co/image/ab"));
    }

    #[test]
    fn reads_music() {
        let out = [
            "paused", "Song", "Artist", "200.5", "10", "false", "one", "", "ABC",
        ]
        .join(S);
        let t = parse("music", &out).unwrap();
        assert_eq!(t.duration_ms, 200_500);
        assert!(!t.playing);
        assert_eq!(t.repeat, "one");
        assert_eq!(t.artwork_url, None);
        // Stopped (the script returns nothing) or anything malformed: no track.
        assert!(parse("music", "").is_none());
        assert!(parse("spotify", &["playing", "x"].join(S)).is_none());
    }

    /// Prints what Windows says is playing: `cargo test -- --ignored --nocapture live_windows_now_playing`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_windows_now_playing() {
        let track = win::read().expect("play something first");
        println!("{track:?}");
        let art = win::artwork().expect("a cover");
        println!("cover: {} ({} chars)", &art[..30], art.len());
    }

    /// Pauses and resumes what's playing: `cargo test -- --ignored live_windows_play_pause`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_windows_play_pause() {
        let before = win::read().expect("play something first");
        let flip = || {
            control(&before.app, "playpause").unwrap();
            std::thread::sleep(Duration::from_millis(800));
            win::read().unwrap().playing
        };
        assert_eq!(flip(), !before.playing, "first press didn't flip it");
        assert_eq!(flip(), before.playing, "second press didn't flip it back");
        assert!(control("not-this-app", "playpause").is_err(), "only the app on the card");
    }

    #[test]
    fn windows_sessions() {
        assert_eq!(windows_app("Spotify.exe"), "spotify");
        assert_eq!(windows_app("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "microsoft.zunemusic_8wekyb3d8bbwe");
        // Playing: 3 s since Windows last updated 10 s → 13 s, but never past the end.
        assert_eq!(windows_position_ms(10_000, 200_000, 0, 30_000_000), 13_000);
        assert_eq!(windows_position_ms(199_000, 200_000, 0, 30_000_000), 200_000);
        // A clock running behind Windows' doesn't move it backwards.
        assert_eq!(windows_position_ms(10_000, 200_000, 30_000_000, 0), 10_000);
    }

    #[test]
    fn controls_are_a_fixed_list() {
        assert!(control("spotify", "rm -rf").is_err());
        assert!(control("winamp", "playpause").is_err());
        assert_eq!(CONTROLS.len(), 5);
    }

    #[test]
    fn artwork_goes_only_when_asked() {
        let playing = Playing {
            track: None,
            artwork: Some(Arc::new("data:image/png;base64,AA".into())),
        };
        let without: serde_json::Value = serde_json::from_str(&message(&playing, false)).unwrap();
        assert!(without.get("artwork").is_none());
        assert_eq!(without["track"], serde_json::Value::Null);
        let with: serde_json::Value = serde_json::from_str(&message(&playing, true)).unwrap();
        assert_eq!(with["artwork"], "data:image/png;base64,AA");
    }
}
