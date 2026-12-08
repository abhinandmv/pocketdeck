//! Pages and Keys: the Agent's configuration, stored as `pages.json` in its app data folder.

use std::{collections::HashSet, fs, path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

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
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    OpenUrl { url: String },
    LaunchApp { app: String },
    Shell { command: String },
    /// Handled on the Deck; the only Action a Deck ever learns about.
    GoToPage { page: String },
}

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
        Pages { path, pages: Mutex::new(pages) }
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
        pages.iter().flat_map(|p| &p.keys).find(|k| k.id == id).cloned()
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
                    if let Action::GoToPage { page } = &k.action {
                        key["goToPage"] = json!(page);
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
            return Err(format!("Page \"{}\" needs a name of up to 30 characters.", page.name));
        }
        if !(1..=6).contains(&page.rows) || !(1..=8).contains(&page.cols) {
            return Err(format!("Page \"{}\": rows must be 1–6 and columns 1–8.", page.name));
        }
        let mut cells = HashSet::new();
        for key in &page.keys {
            let name = if key.label.is_empty() { &key.icon } else { &key.label };
            if !valid_id(&key.id) || !key_ids.insert(key.id.as_str()) {
                return Err(format!("Key \"{name}\" has a missing or repeated ID."));
            }
            if key.row >= page.rows || key.col >= page.cols || !cells.insert((key.row, key.col)) {
                return Err(format!("Key \"{name}\" is outside the grid or on top of another Key."));
            }
            if key.label.chars().count() > 30 || key.icon.chars().count() > 8 {
                return Err(format!("Key \"{name}\": label up to 30 characters, icon up to 8."));
            }
            if !is_color(&key.color) {
                return Err(format!("Key \"{name}\": colour must look like #1f6feb."));
            }
            let target = match &key.action {
                Action::OpenUrl { url } => url,
                Action::LaunchApp { app } => app,
                Action::Shell { command } => command,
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

/// What a fresh install shows, so there's something to press straight away.
fn starter() -> Vec<Page> {
    let (terminal, hello) = if cfg!(target_os = "macos") {
        ("Terminal", "say hi")
    } else if cfg!(windows) {
        ("cmd", "msg * Hi from PocketDeck")
    } else {
        ("gnome-terminal", "notify-send 'Hi from PocketDeck'")
    };
    let key = |id: &str, col, label: &str, icon: &str, color: &str, action| Key {
        id: id.into(),
        row: 0,
        col,
        label: label.into(),
        icon: icon.into(),
        color: color.into(),
        action,
    };
    vec![Page {
        id: "home".into(),
        name: "Home".into(),
        rows: 3,
        cols: 5,
        keys: vec![
            key("github", 0, "GitHub", "🐙", "#24292f", Action::OpenUrl { url: "https://github.com".into() }),
            key("terminal", 1, "Terminal", "💻", "#1f6feb", Action::LaunchApp { app: terminal.into() }),
            key("hello", 2, "Say hi", "👋", "#8250df", Action::Shell { command: hello.into() }),
        ],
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
        assert!(text.contains("\"GitHub\""));
        for secret in ["github.com", "say hi", "openUrl", "shell", "launchApp", "Terminal\"}"] {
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
        dangling[0].keys[0].action = Action::GoToPage { page: "nope".into() };
        assert!(validate(&dangling).is_err());

        let mut colour = ok.clone();
        colour[0].keys[0].color = "red".into();
        assert!(validate(&colour).is_err());

        let mut empty = ok.clone();
        empty[0].keys[0].action = Action::Shell { command: "  ".into() };
        assert!(validate(&empty).is_err());

        assert!(validate(&[]).is_err());
    }

    #[test]
    fn go_to_page_reaches_the_deck() {
        let mut pages = starter();
        pages.push(Page { id: "two".into(), name: "Two".into(), rows: 3, cols: 5, keys: vec![] });
        pages[0].keys[0].action = Action::GoToPage { page: "two".into() };
        validate(&pages).unwrap();
        assert_eq!(deck_view(&pages)["pages"][0]["keys"][0]["goToPage"], "two");
    }
}
