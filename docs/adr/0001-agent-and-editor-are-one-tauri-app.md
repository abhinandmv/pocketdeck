# Agent and editor are a single Tauri app

The Agent (which runs Actions and talks to Decks) and the editor (where Pages and Keys are set up) ship as one Tauri desktop app: a Rust backend with a Svelte window, living in the tray. We chose this over a headless Agent serving a browser editor at `http://127.0.0.1:<port>` (the PhoneBox approach) so there is one thing to install, no editor HTTP port for other local processes or browser tabs to reach, and native tray, start-at-login and installers come from Tauri.

## Considered Options

- **Headless Agent + browser editor on localhost**: no window toolkit, but exposes an HTTP editor that must be guarded, and users have to find a URL.
- **Editing on the Deck**: cramped for typing shell commands, app paths and recording hotkeys; may be added later alongside the desktop editor, not instead of it.

## Consequences

- Closing the window must not stop the Agent; only "Quit" from the tray does, because Decks depend on it.
- macOS builds need signing and notarisation before strangers can open them without Gatekeeper warnings.
