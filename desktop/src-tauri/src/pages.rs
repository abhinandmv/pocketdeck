//! Pages and Keys: the Agent's configuration, stored as `pages.json` in its app data folder.

use std::{collections::HashSet, fs, path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub rows: u8,
    pub cols: u8,
    pub keys: Vec<Key>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub id: String,
    pub row: u8,
    pub col: u8,
    pub label: String,
    /// An emoji (or any short text) shown large on the Key.
    pub icon: String,
    /// `#rrggbb`
    pub color: String,
    /// A 128×128 PNG as a `data:` URL, drawn instead of `icon` when set. The editor makes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    OpenUrl {
        url: String,
    },
    LaunchApp {
        app: String,
    },
    Shell {
        command: String,
    },
    /// `modifiers` from `MODIFIERS`; `key` is one character or a name from `NAMED_KEYS`.
    Hotkey {
        modifiers: Vec<String>,
        key: String,
    },
    /// Handled on the Deck; the only Action a Deck ever learns about.
    GoToPage {
        page: String,
    },
    /// Live toggles: the Deck is told which one (to draw its state), never how it's done.
    MuteMic,
    MuteSpeaker,
}

pub const MODIFIERS: [&str; 4] = ["cmd", "ctrl", "alt", "shift"];

/// Keys that aren't a single character. `actions::key_of` maps each of these.
pub const NAMED_KEYS: [&str; 41] = [
    "enter",
    "escape",
    "tab",
    "space",
    "backspace",
    "delete",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "f13",
    "f14",
    "f15",
    "f16",
    "f17",
    "f18",
    "f19",
    "f20",
    "playpause",
    "next",
    "previous",
    "volumeup",
    "volumedown",
    "mute",
    "capslock",
];

/// About 64 KiB of PNG once decoded: plenty for 128×128, and keeps the layout small.
const MAX_IMAGE_CHARS: usize = 90_000;

pub struct Pages {
    path: PathBuf,
    pages: Mutex<Vec<Page>>,
}

impl Pages {
    /// Loads `pages.json`, or the starter Page on a fresh install.
    pub fn load(dir: PathBuf) -> Pages {
        let path = dir.join("pages.json");
        let pages = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Page>>(&b).ok())
            .filter(|p| validate(p).is_ok())
            .unwrap_or_else(starter);
        Pages {
            path,
            pages: Mutex::new(pages),
        }
    }

    pub fn all(&self) -> Vec<Page> {
        self.pages.lock().unwrap().clone()
    }

    pub fn save(&self, pages: Vec<Page>) -> Result<(), String> {
        validate(&pages)?;
        let json = serde_json::to_vec_pretty(&pages).expect("pages serialize");
        fs::write(&self.path, json).map_err(|e| format!("Couldn't save Pages: {e}"))?;
        *self.pages.lock().unwrap() = pages;
        Ok(())
    }

    /// The Key with this ID, if it still exists (the Deck may be showing an older layout).
    pub fn key(&self, id: &str) -> Option<Key> {
        let pages = self.pages.lock().unwrap();
        pages
            .iter()
            .flat_map(|p| &p.keys)
            .find(|k| k.id == id)
            .cloned()
    }

    /// The `pages` message for Decks: what to draw, never what a Key does (ADR 0002).
    pub fn deck_message(&self) -> String {
        let pages = self.pages.lock().unwrap();
        deck_view(&pages).to_string()
    }
}

fn deck_view(pages: &[Page]) -> Value {
    let pages: Vec<Value> = pages
        .iter()
        .map(|p| {
            let keys: Vec<Value> = p
                .keys
                .iter()
                .map(|k| {
                    let mut key = json!({
                        "id": k.id, "row": k.row, "col": k.col,
                        "label": k.label, "icon": k.icon, "color": k.color,
                    });
                    if let Some(image) = &k.image {
                        key["image"] = json!(image);
                    }
                    match &k.action {
                        Action::GoToPage { page } => key["goToPage"] = json!(page),
                        Action::MuteMic => key["toggle"] = json!("mic"),
                        Action::MuteSpeaker => key["toggle"] = json!("speaker"),
                        // The plain media key: drawn ▶ / ⏸ from what's playing (Ambient's card).
                        Action::Hotkey { modifiers, key: k }
                            if modifiers.is_empty() && k == "playpause" =>
                        {
                            key["toggle"] = json!("playpause")
                        }
                        _ => {}
                    }
                    key
                })
                .collect();
            json!({ "id": p.id, "name": p.name, "rows": p.rows, "cols": p.cols, "keys": keys })
        })
        .collect();
    json!({ "type": "pages", "pages": pages })
}

/// The editor is trusted, but `pages.json` is a file anyone with the folder can edit, and the
/// Deck draws whatever this allows, so keep it within what the Deck can show.
pub fn validate(pages: &[Page]) -> Result<(), String> {
    if pages.is_empty() || pages.len() > 20 {
        return Err("There must be between 1 and 20 Pages.".into());
    }
    let page_ids: HashSet<&str> = pages.iter().map(|p| p.id.as_str()).collect();
    let mut key_ids = HashSet::new();
    if page_ids.len() != pages.len() {
        return Err("Two Pages have the same ID.".into());
    }
    for page in pages {
        if !valid_id(&page.id) || page.name.trim().is_empty() || page.name.chars().count() > 30 {
            return Err(format!(
                "Page \"{}\" needs a name of up to 30 characters.",
                page.name
            ));
        }
        if !(1..=6).contains(&page.rows) || !(1..=8).contains(&page.cols) {
            return Err(format!(
                "Page \"{}\": rows must be 1–6 and columns 1–8.",
                page.name
            ));
        }
        let mut cells = HashSet::new();
        for key in &page.keys {
            let name = if key.label.is_empty() {
                &key.icon
            } else {
                &key.label
            };
            if !valid_id(&key.id) || !key_ids.insert(key.id.as_str()) {
                return Err(format!("Key \"{name}\" has a missing or repeated ID."));
            }
            if key.row >= page.rows || key.col >= page.cols || !cells.insert((key.row, key.col)) {
                return Err(format!(
                    "Key \"{name}\" is outside the grid or on top of another Key."
                ));
            }
            if key.label.chars().count() > 30 || key.icon.chars().count() > 8 {
                return Err(format!(
                    "Key \"{name}\": label up to 30 characters, icon up to 8."
                ));
            }
            if !is_color(&key.color) {
                return Err(format!("Key \"{name}\": colour must look like #1f6feb."));
            }
            if let Some(image) = &key.image {
                let data = image.strip_prefix("data:image/png;base64,").unwrap_or("");
                let base64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
                if data.is_empty() || data.len() > MAX_IMAGE_CHARS || !data.chars().all(base64) {
                    return Err(format!("Key \"{name}\": the image must be a small PNG."));
                }
            }
            let target = match &key.action {
                Action::OpenUrl { url } => url,
                Action::Hotkey { modifiers, key: k } => {
                    let known = modifiers.iter().all(|m| MODIFIERS.contains(&m.as_str()));
                    let unique = modifiers.iter().collect::<HashSet<_>>().len() == modifiers.len();
                    let one_char = k.chars().count() == 1 && !k.chars().all(char::is_whitespace);
                    if !known || !unique || !(one_char || NAMED_KEYS.contains(&k.as_str())) {
                        return Err(format!(
                            "Key \"{name}\" has a hotkey PocketDeck can't press."
                        ));
                    }
                    k
                }
                Action::LaunchApp { app } => app,
                Action::Shell { command } => command,
                Action::MuteMic | Action::MuteSpeaker => continue, // nothing to fill in
                Action::GoToPage { page } => {
                    if !page_ids.contains(page.as_str()) {
                        return Err(format!("Key \"{name}\" goes to a Page that doesn't exist."));
                    }
                    page
                }
            };
            if target.trim().is_empty() || target.len() > 2000 {
                return Err(format!("Key \"{name}\" needs something to do."));
            }
        }
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

/// What a fresh install shows: a Home page of everyday Keys (the same ready-made ones the editor
/// offers), with a row left free for the user's own.
fn starter() -> Vec<Page> {
    let key = |row, col, label: &str, icon: &str, color: &str, action| Key {
        id: format!("home-{row}-{col}"),
        row,
        col,
        label: label.into(),
        icon: icon.into(),
        color: color.into(),
        image: None,
        action,
    };
    let hotkey = |modifiers: &[&str], key: &str| Action::Hotkey {
        modifiers: modifiers.iter().map(|m| m.to_string()).collect(),
        key: key.into(),
    };
    let media = "#30363d";
    let mut keys = vec![
        key(0, 0, "Mic", "🎙️", "#1f6feb", Action::MuteMic),
        key(0, 1, "Sound", "🔊", "#2d6a4f", Action::MuteSpeaker),
        key(0, 2, "Previous", "⏮️", media, hotkey(&[], "previous")),
        key(0, 3, "Play / Pause", "⏯️", media, hotkey(&[], "playpause")),
        key(0, 4, "Next", "⏭️", media, hotkey(&[], "next")),
        key(1, 0, "Volume down", "🔉", media, hotkey(&[], "volumedown")),
        key(1, 1, "Volume up", "🔊", media, hotkey(&[], "volumeup")),
        key(1, 4, "PocketDeck help", "❓", "#8250df", Action::OpenUrl {
            url: "https://github.com/abhinandmv/pocketdeck#readme".into(),
        }),
    ];
    // "cmd" is ⌘ on macOS and the Windows key on Windows.
    if cfg!(target_os = "macos") {
        keys.push(key(1, 2, "Screenshot", "📸", "#1f6feb", hotkey(&["cmd", "shift"], "4")));
        keys.push(key(1, 3, "Lock", "🔒", "#1f6feb", hotkey(&["ctrl", "cmd"], "q")));
    } else if cfg!(windows) {
        keys.push(key(1, 2, "Screenshot", "📸", "#1f6feb", hotkey(&["cmd", "shift"], "s")));
        keys.push(key(1, 3, "Lock", "🔒", "#1f6feb", hotkey(&["cmd"], "l")));
    }
    vec![Page {
        id: "home".into(),
        name: "Home".into(),
        rows: 3,
        cols: 5,
        keys,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_is_valid_and_decks_never_see_actions() {
        let pages = starter();
        validate(&pages).unwrap();
        let text = deck_view(&pages).to_string();
        assert!(text.contains("\"Play / Pause\""));
        for secret in ["github.com", "openUrl", "hotkey", "modifiers", "volumeup", "muteMic"] {
            assert!(!text.contains(secret), "Deck view leaks {secret}: {text}");
        }
    }

    #[test]
    fn bad_layouts_are_refused() {
        let ok = starter();
        let mut overlap = ok.clone();
        overlap[0].keys[1].col = 0;
        assert!(validate(&overlap).is_err());

        let mut outside = ok.clone();
        outside[0].keys[0].row = 3;
        assert!(validate(&outside).is_err());

        let mut dangling = ok.clone();
        dangling[0].keys[0].action = Action::GoToPage {
            page: "nope".into(),
        };
        assert!(validate(&dangling).is_err());

        let mut colour = ok.clone();
        colour[0].keys[0].color = "red".into();
        assert!(validate(&colour).is_err());

        let mut hotkey = ok.clone();
        hotkey[0].keys[0].action = Action::Hotkey {
            modifiers: vec!["cmd".into(), "cmd".into()],
            key: "c".into(),
        };
        assert!(validate(&hotkey).is_err(), "repeated modifier");
        hotkey[0].keys[0].action = Action::Hotkey {
            modifiers: vec!["hyper".into()],
            key: "c".into(),
        };
        assert!(validate(&hotkey).is_err(), "unknown modifier");
        hotkey[0].keys[0].action = Action::Hotkey {
            modifiers: vec![],
            key: "launchmissiles".into(),
        };
        assert!(validate(&hotkey).is_err(), "unknown key");
        hotkey[0].keys[0].action = Action::Hotkey {
            modifiers: vec!["cmd".into(), "shift".into()],
            key: "4".into(),
        };
        validate(&hotkey).unwrap();

        let mut image = ok.clone();
        image[0].keys[0].image = Some("data:image/png;base64,iVBORw0KGgo=".into());
        validate(&image).unwrap();
        image[0].keys[0].image = Some("https://example.com/x.png".into());
        assert!(validate(&image).is_err(), "not a data URL");
        image[0].keys[0].image = Some(format!(
            "data:image/png;base64,{}",
            "A".repeat(MAX_IMAGE_CHARS + 1)
        ));
        assert!(validate(&image).is_err(), "too big");

        let mut empty = ok.clone();
        empty[0].keys[0].action = Action::Shell {
            command: "  ".into(),
        };
        assert!(validate(&empty).is_err());

        assert!(validate(&[]).is_err());
    }

    #[test]
    fn go_to_page_reaches_the_deck() {
        let mut pages = starter();
        pages.push(Page {
            id: "two".into(),
            name: "Two".into(),
            rows: 3,
            cols: 5,
            keys: vec![],
        });
        pages[0].keys[0].action = Action::GoToPage { page: "two".into() };
        validate(&pages).unwrap();
        assert_eq!(deck_view(&pages)["pages"][0]["keys"][0]["goToPage"], "two");
        pages[0].keys[1].action = Action::MuteMic;
        validate(&pages).unwrap();
        assert_eq!(deck_view(&pages)["pages"][0]["keys"][1]["toggle"], "mic");
        // The Play / Pause media key shows live state; with a modifier it's a different shortcut.
        let playpause = |modifiers: Vec<String>| Action::Hotkey {
            modifiers,
            key: "playpause".into(),
        };
        pages[0].keys[1].action = playpause(vec![]);
        assert_eq!(
            deck_view(&pages)["pages"][0]["keys"][1]["toggle"],
            "playpause"
        );
        pages[0].keys[1].action = playpause(vec!["shift".into()]);
        assert!(
            deck_view(&pages)["pages"][0]["keys"][1]
                .get("toggle")
                .is_none()
        );
        assert_eq!(
            serde_json::to_value(&Action::MuteSpeaker).unwrap(),
            json!({ "type": "muteSpeaker" })
        );
    }
}
