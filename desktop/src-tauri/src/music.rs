//! What Spotify or Apple Music is playing on this computer, for the now-playing card on Ambient
//! (asked through AppleScript about once a second), and the card's controls.
//! Only apps already running are asked: AppleScript would otherwise launch them, or ask where
//! a missing one is.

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
