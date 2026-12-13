//! Sending Ambient media to one Deck. The files go as 256 KiB binary pieces, in order, framed by
//! `mediaBegin` (names nothing on the phone: just each file's type, size and SHA-256) and
//! `mediaEnd`; the Deck answers `mediaDone`. See docs/protocol.md.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use tokio::{
    io::AsyncReadExt,
    sync::{mpsc, oneshot},
    time::timeout,
};
use tokio_tungstenite::tungstenite::Message;

use crate::{agent::random_hex, library};

/// The same cap the phone applies to media picked on the phone.
pub const MAX_FILE_BYTES: u64 = 500 * 1024 * 1024;
pub const MAX_FILES: usize = 50;
const CHUNK: usize = 256 * 1024;
const IMAGES: [&str; 8] = ["jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp"];
const VIDEOS: [&str; 6] = ["mp4", "webm", "mkv", "3gp", "mov", "m4v"];

/// A picture or video extension the phone can show (lower-case).
pub fn is_supported(ext: &str) -> bool {
    IMAGES.contains(&ext) || VIDEOS.contains(&ext)
}

pub fn is_video(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| VIDEOS.contains(&ext.to_lowercase().as_str()))
}

/// Where to queue messages for each connected Deck's socket (by Deck ID). Kept by deck.rs.
pub type Links = Mutex<HashMap<String, mpsc::Sender<Message>>>;
/// Transfers waiting for the Deck's `mediaDone`, by transfer ID.
pub type Pending = Mutex<HashMap<String, oneshot::Sender<Result<(), String>>>>;
/// Decks whose send was cancelled from the window: the send stops at its next piece.
pub type Cancels = Mutex<HashSet<String>>;
/// What a Deck should show once it's back, by Deck ID: set when a send was cut off by the Link
/// dropping, tried again on its next report (see [retry]).
pub type Retries = Mutex<HashMap<String, Vec<String>>>;

const GONE: &str = "The phone disconnected during the transfer.";
const CANCELLED: &str = "Cancelled. Nothing changed on the phone.";

/// Asks the send to Deck `deck_id` (if any) to stop. Nothing half-sent is kept on the phone.
pub fn cancel(app: &AppHandle, deck_id: &str) {
    app.state::<Cancels>()
        .lock()
        .unwrap()
        .insert(deck_id.to_string());
}

/// Tells the window how a send to `deck_id` is going: file `file` of `files`, `percent` of all
/// the bytes; or that it's over (`done`).
fn progress(app: &AppHandle, deck_id: &str, file: usize, files: usize, percent: u64, done: bool) {
    let _ = app.emit(
        "sendProgress",
        json!({ "deck": deck_id, "file": file, "files": files, "percent": percent, "done": done }),
    );
}

/// Whole percent of `total` done, 0–100 (nothing to do counts as done).
fn percent(done: u64, total: u64) -> u64 {
    (done.min(total) * 100).checked_div(total).unwrap_or(100)
}

#[derive(Debug, Serialize)]
pub struct MediaFile {
    #[serde(skip)]
    path: PathBuf,
    /// Lower-case extension; the phone names files itself and only takes known extensions.
    pub ext: String,
    pub size: u64,
    pub sha256: String,
}

/// Checks the picked files and works out their checksums (reads every byte: run off the runtime).
pub fn plan(paths: &[PathBuf]) -> Result<Vec<MediaFile>, String> {
    if paths.is_empty() {
        return Err("Choose at least one picture or video.".into());
    }
    if paths.len() > MAX_FILES {
        return Err(format!("Send at most {MAX_FILES} files at a time."));
    }
    paths.iter().map(|p| describe(p)).collect()
}

fn describe(path: &Path) -> Result<MediaFile, String> {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !is_supported(&ext) {
        return Err(format!(
            "\"{name}\" isn't a picture or video the phone can show."
        ));
    }
    let size = std::fs::metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .ok_or_else(|| format!("Couldn't read \"{name}\"."))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(format!("\"{name}\" is bigger than 500 MB."));
    }
    let mut file = File::open(path).map_err(|e| format!("Couldn't read \"{name}\": {e}"))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Couldn't read \"{name}\": {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(MediaFile {
        path: path.to_path_buf(),
        ext,
        size,
        sha256: hex::encode(hash.finalize()),
    })
}

/// Sends `paths` into Deck `deck_id`'s Media library. Resolves once the phone has checked and
/// kept them (it doesn't change what Ambient shows: see [set_ambient]).
pub async fn send(app: &AppHandle, deck_id: &str, paths: Vec<PathBuf>) -> Result<usize, String> {
    let files = tauri::async_runtime::spawn_blocking(move || plan(&paths))
        .await
        .map_err(|e| e.to_string())??;
    let link = app.state::<Links>().lock().unwrap().get(deck_id).cloned();
    let link = link.ok_or("That phone isn't connected.")?;
    let transfer = random_hex(8);
    let (done_tx, done_rx) = oneshot::channel();
    app.state::<Pending>()
        .lock()
        .unwrap()
        .insert(transfer.clone(), done_tx);

    let gone = |_| GONE.to_string();
    let total: u64 = files.iter().map(|f| f.size).sum();
    let count = files.len();
    app.state::<Cancels>().lock().unwrap().remove(deck_id);
    let cancelled = || app.state::<Cancels>().lock().unwrap().remove(deck_id);
    let mut stopped = false;
    progress(app, deck_id, 1, count, 0, false);
    let result = async {
        let begin = json!({ "type": "mediaBegin", "transfer": transfer, "files": files });
        link.send(Message::text(begin.to_string()))
            .await
            .map_err(gone)?;
        let mut buf = vec![0u8; CHUNK];
        let (mut sent, mut shown) = (0u64, 0u64);
        'files: for (i, f) in files.iter().enumerate() {
            let mut file = tokio::fs::File::open(&f.path)
                .await
                .map_err(|e| e.to_string())?;
            loop {
                // Cancelled: end the transfer early. The phone finds files missing and keeps
                // none of them, so its library and selection stay as they were.
                if cancelled() {
                    stopped = true;
                    break 'files;
                }
                let n = file.read(&mut buf).await.map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                // The channel is short, so this waits for the socket: one file never sits in memory.
                link.send(Message::binary(buf[..n].to_vec()))
                    .await
                    .map_err(gone)?;
                sent += n as u64;
                let now = percent(sent, total);
                if now != shown {
                    shown = now;
                    progress(app, deck_id, i + 1, count, now, false);
                }
            }
        }
        let end = json!({ "type": "mediaEnd", "transfer": transfer });
        link.send(Message::text(end.to_string()))
            .await
            .map_err(gone)?;
        match timeout(Duration::from_secs(60), done_rx).await {
            Ok(Ok(done)) => done,
            Ok(Err(_)) => Err(GONE.into()),
            Err(_) => Err("The phone didn't confirm the media.".into()),
        }
    }
    .await;
    app.state::<Pending>().lock().unwrap().remove(&transfer);
    app.state::<Cancels>().lock().unwrap().remove(deck_id);
    progress(app, deck_id, count, count, 100, true);
    if stopped {
        return Err(CANCELLED.into());
    }
    result.map(|()| files.len())
}

/// What a Deck last reported about its Media library: the item names it has (`<sha256>.<ext>`),
/// its Ambient selection and its Ambient settings. The Deck owns all of it; the Agent only shows
/// and changes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DeckAmbient {
    pub have: Vec<String>,
    pub selected: Vec<String>,
    /// None from a Deck too old to report them.
    pub settings: Option<AmbientSettings>,
    /// The Deck's app version (e.g. "0.2.0"); None from one too old to report it.
    pub app_version: Option<String>,
    /// The phone's screen, landscape, in dp: [width, height]. For previewing Ambient at its real size.
    pub screen: Option<[u32; 2]>,
}

/// A Deck's Ambient settings, as in its report and the `settings` message. The Deck checks the
/// values itself (it only takes ones it offers) and reports what it really has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AmbientSettings {
    /// "auto", "keysOnly" or "ambientOnly".
    pub mode: String,
    pub idle_minutes: u32,
    pub rotate_seconds: u32,
    pub clock: bool,
    /// "thin", "bold", "condensed", "serif" or "mono". Absent from older phones: thin.
    #[serde(default = "thin")]
    pub clock_style: String,
    /// The now-playing card on Ambient. With `clock`, it makes the Show choice: Clock, Music,
    /// Both (one row) or Nothing. Absent from older phones: off.
    #[serde(default)]
    pub music: bool,
    /// Where the clock and the now-playing card sit: "topLeft", "top", "topRight", "left",
    /// "center", "right", "bottomLeft", "bottom" or "bottomRight". None from phones that can't
    /// place them (and then not sent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music_at: Option<String>,
    /// Their sizes in percent, 50 to 200 in steps of 10. None from phones that can't size them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_scale: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music_scale: Option<u32>,
    /// The music card's buttons. None from phones that can't hide them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music_controls: Option<bool>,
}

fn thin() -> String {
    "thin".into()
}

/// Sends a Deck new Ambient settings. Its next report shows what it took.
pub async fn set_settings(
    app: &AppHandle,
    deck_id: &str,
    settings: AmbientSettings,
) -> Result<(), String> {
    let link = app.state::<Links>().lock().unwrap().get(deck_id).cloned();
    let link = link.ok_or("That phone isn't connected.")?;
    let mut msg = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    msg["type"] = json!("settings");
    link.send(Message::text(msg.to_string()))
        .await
        .map_err(|_| "The phone disconnected.".to_string())
}

/// Reads a Deck's `library {items, selected}` report. Anything that isn't a library name is dropped.
// shortcut: the report has to fit the 64 KiB Deck message limit (about 800 items); page it if
// libraries ever get that big.
pub fn parse_report(msg: &serde_json::Value) -> DeckAmbient {
    let names = |key: &str| -> Vec<String> {
        msg[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .filter(|n| library::is_library_name(n))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    DeckAmbient {
        have: names("items"),
        selected: names("selected"),
        settings: serde_json::from_value(msg["settings"].clone()).ok(),
        // Shown in the window: only something that looks like a version.
        app_version: msg["appVersion"]
            .as_str()
            .filter(|v| {
                !v.is_empty()
                    && v.len() <= 32
                    && v.chars()
                        .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c))
            })
            .map(String::from),
        screen: [&msg["screen"]["w"], &msg["screen"]["h"]]
            .map(|v| v.as_u64().filter(|n| (100..=5000).contains(n)).map(|n| n as u32))
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .map(|v| [v[0], v[1]]),
    }
}

/// The PC library files to send so the Deck has everything in `wanted`. Wanted items the Deck
/// already has go nowhere; ones neither side has are skipped.
pub fn missing(library: &[library::Item], have: &[String], wanted: &[String]) -> Vec<PathBuf> {
    wanted
        .iter()
        .filter(|w| !have.contains(w))
        .filter_map(|w| {
            library
                .iter()
                .find(|i| &i.name == w)
                .map(|i| i.path.clone())
        })
        .collect()
}

/// Makes `wanted` the Deck's Ambient selection: sends the files it lacks from the PC library
/// (added to its library only), then tells it what to show. Returns how many files were sent.
pub async fn set_ambient(
    app: &AppHandle,
    deck_id: &str,
    wanted: Vec<String>,
) -> Result<usize, String> {
    let wanted: Vec<String> = wanted
        .into_iter()
        .filter(|n| library::is_library_name(n))
        .collect();
    let have = crate::deck_ambient(app, deck_id)
        .ok_or("That phone hasn't reported its library yet.")?
        .have;
    let items = app.state::<std::sync::Arc<library::Library>>().items();
    let to_send = missing(&items, &have, &wanted);
    // A new choice replaces any waiting to be tried again.
    app.state::<Retries>().lock().unwrap().remove(deck_id);
    let sent = if to_send.is_empty() {
        0
    } else {
        match send(app, deck_id, to_send).await {
            Ok(n) => n,
            Err(e) => {
                if e == GONE {
                    app.state::<Retries>()
                        .lock()
                        .unwrap()
                        .insert(deck_id.to_string(), wanted);
                    return Err("The phone disconnected. The rest goes when it's back.".into());
                }
                return Err(e);
            }
        }
    };
    let link = app.state::<Links>().lock().unwrap().get(deck_id).cloned();
    let link = link.ok_or("That phone isn't connected.")?;
    let select = json!({ "type": "select", "names": wanted });
    link.send(Message::text(select.to_string()))
        .await
        .map_err(|_| "The phone disconnected.".to_string())?;
    Ok(sent)
}

/// A Deck reported in: if a send to it was cut off, try that choice again (in the background).
pub fn retry(app: &AppHandle, deck_id: &str) {
    let Some(wanted) = app.state::<Retries>().lock().unwrap().remove(deck_id) else {
        return;
    };
    let (app, deck_id) = (app.clone(), deck_id.to_string());
    tauri::async_runtime::spawn(async move {
        let _ = set_ambient(&app, &deck_id, wanted).await;
    });
}

/// Handles a Deck's `mediaDone {transfer, ok, error?}`; anything else is ignored.
pub fn done(app: &AppHandle, msg: &serde_json::Value) {
    let Some(transfer) = msg["transfer"].as_str() else {
        return;
    };
    let Some(waiting) = app.state::<Pending>().lock().unwrap().remove(transfer) else {
        return;
    };
    let result = if msg["ok"].as_bool() == Some(true) {
        Ok(())
    } else {
        // Shown in the Agent window only; trimmed because it comes from the phone.
        let error = msg["error"]
            .as_str()
            .unwrap_or("The phone refused the media.");
        Err(error
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect())
    };
    let _ = waiting.send(result);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pocketdeck-media-{}", random_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn plans_pictures_and_videos_with_checksums() {
        let files = plan(&[temp("a.PNG", b"abc"), temp("b.mp4", b"")]).unwrap();
        assert_eq!(files[0].ext, "png");
        assert_eq!(files[0].size, 3);
        // SHA-256 of "abc"
        assert_eq!(
            files[0].sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(files[1].ext, "mp4");
        let json = serde_json::to_value(&files[0]).unwrap();
        assert!(
            json.get("path").is_none(),
            "paths on this computer never go to the phone"
        );
    }

    #[test]
    fn sends_only_what_the_phone_lacks() {
        let sha = |c: char| c.to_string().repeat(64);
        let item = |c: char, ext: &str| library::Item {
            name: format!("{}.{ext}", sha(c)),
            path: PathBuf::from(format!("/lib/{c}.{ext}")),
            size: 1,
            video: false,
            thumb: None,
        };
        let library = vec![item('a', "png"), item('b', "mp4"), item('c', "gif")];
        let have = vec![library[0].name.clone(), format!("{}.jpg", sha('d'))]; // d: phone-only
        let wanted = vec![
            library[0].name.clone(),
            library[1].name.clone(),
            have[1].clone(),
            format!("{}.png", sha('e')),
        ];
        // a: phone has it; b: send; d: phone-only, nothing to send; e: neither side has it.
        assert_eq!(
            missing(&library, &have, &wanted),
            vec![PathBuf::from("/lib/b.mp4")]
        );
        assert!(missing(&library, &have, &[]).is_empty());
    }

    #[test]
    fn reads_only_library_names_from_reports() {
        let good = format!("{}.png", "a".repeat(64));
        let report = json!({
            "type": "library",
            "items": [good, "../../etc/passwd", 5, "notes.txt"],
            "selected": [good, "x.png"],
        });
        let r = parse_report(&report);
        assert_eq!(r.have, vec![good.clone()]);
        assert_eq!(r.selected, vec![good]);
        assert_eq!(
            parse_report(&json!({ "type": "library" })),
            DeckAmbient::default()
        );
    }

    #[test]
    fn reads_the_decks_settings_and_drops_malformed_ones() {
        let report = parse_report(&json!({
            "type": "library",
            "settings": { "mode": "ambientOnly", "idleMinutes": 10, "rotateSeconds": 0, "clock": false }
        }));
        assert_eq!(
            report.settings,
            Some(AmbientSettings {
                mode: "ambientOnly".into(),
                idle_minutes: 10,
                rotate_seconds: 0,
                clock: false,
                clock_style: "thin".into(),
                music: false,
                clock_at: None,
                music_at: None,
                clock_scale: None,
                music_scale: None,
                music_controls: None,
            })
        );
        // A phone from before clock styles: still read, as the thin clock it shows.
        let older = json!({ "settings": { "mode": "auto", "idleMinutes": 5, "rotateSeconds": 60, "clock": true } });
        assert_eq!(parse_report(&older).settings.unwrap().clock_style, "thin");
        // A phone that places the clock and card reports where.
        let placed = json!({ "settings": { "mode": "auto", "idleMinutes": 5, "rotateSeconds": 60, "clock": true, "clockAt": "topRight", "musicAt": "bottom", "clockScale": 150, "musicScale": 80 } });
        let placed = parse_report(&placed).settings.unwrap();
        assert_eq!((placed.clock_at.as_deref(), placed.music_at.as_deref()), (Some("topRight"), Some("bottom")));
        assert_eq!((placed.clock_scale, placed.music_scale), (Some(150), Some(80)));
        assert_eq!(parse_report(&json!({ "screen": { "w": 851, "h": 393 } })).screen, Some([851, 393]));
        assert_eq!(parse_report(&json!({ "screen": { "w": 851, "h": 0 } })).screen, None);
        let bad = json!({ "settings": { "mode": "auto", "idleMinutes": "five" } });
        assert_eq!(parse_report(&bad).settings, None);
        // What goes to the Deck: the same fields, plus the message type.
        let mut msg = serde_json::to_value(report.settings.unwrap()).unwrap();
        msg["type"] = json!("settings");
        assert_eq!(msg["idleMinutes"], 10);
        assert!(msg.get("clockAt").is_none(), "nothing about spots goes to a phone that has none");
        assert_eq!(msg["type"], "settings");
    }

    #[test]
    fn reads_the_decks_app_version() {
        assert_eq!(
            parse_report(&json!({ "appVersion": "0.2.0" }))
                .app_version
                .as_deref(),
            Some("0.2.0")
        );
        assert_eq!(
            parse_report(&json!({})).app_version,
            None,
            "older phones don't report it"
        );
        assert_eq!(
            parse_report(&json!({ "appVersion": "<script>" })).app_version,
            None
        );
    }

    #[test]
    fn percent_stays_between_0_and_100() {
        assert_eq!(percent(0, 1000), 0);
        assert_eq!(percent(256 * 1024, 1024 * 1024), 25);
        assert_eq!(percent(2000, 1000), 100);
        assert_eq!(percent(0, 0), 100);
    }

    #[test]
    fn refuses_what_the_phone_cant_show() {
        assert!(plan(&[]).is_err());
        assert!(
            plan(&[temp("notes.txt", b"hi")])
                .unwrap_err()
                .contains("isn't a picture")
        );
        assert!(plan(&[temp("noext", b"hi")]).is_err());
        assert!(
            plan(&[PathBuf::from("/nope/missing.png")])
                .unwrap_err()
                .contains("Couldn't read")
        );
        let many: Vec<PathBuf> = (0..=MAX_FILES)
            .map(|i| PathBuf::from(format!("{i}.png")))
            .collect();
        assert!(plan(&many).unwrap_err().contains("at most"));
    }
}
