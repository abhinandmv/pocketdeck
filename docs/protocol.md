# Deck ↔ Agent protocol (draft)

Status: **draft.** Both Links, Pairing, `pages`, `press`, `result`, `state`, Ambient media transfer and Ambient `settings` are implemented. Terms are defined in [CONTEXT.md](../CONTEXT.md).

## Link

One WebSocket per Deck, carrying JSON text messages (64 KiB max). The same messages run over both Links:

| Link | Agent listens on | Deck connects to |
|---|---|---|
| USB | `127.0.0.1:47321`, plain `ws`. Every 2 s the Agent lists phones with `adb devices` and keeps `adb reverse tcp:47321 tcp:47321` in place for each. | `ws://127.0.0.1:47321` |
| Wi-Fi | `0.0.0.0:47322`, TLS, only while Wi-Fi is switched on in the Agent (remembered across restarts). Announced over mDNS as `_pocketdeck._tcp`, instance `PocketDeck-<agentId>`. | `wss://<host>:47322`, trusting **only** the certificate whose SHA-256 it was given at Pairing |

The Deck tries USB, then Wi-Fi at its last known address, then looks the Agent up over mDNS; then it retries with backoff (up to 30 s). After a successful QR scan it tries Wi-Fi first. It pings every 5 s; the Agent drops a socket after 15 s of silence.

Both listeners refuse WebSocket requests that carry an `Origin` header (browsers always send one, Decks never do), and drop connections that don't finish the TLS and WebSocket handshakes within 5 s.

The Agent's TLS certificate is self-signed and kept in its app data folder. `agentId` is the first 16 hex characters of its SHA-256 fingerprint.

## Pairing

Pairing gives each Deck its own token. It always starts from a **pairing code**: 16 random bytes (hex), single-use, valid for 30 seconds (USB) or 2 minutes (QR), and redeemable only on the Link it was issued for.

- **USB**: each time a phone appears, the Agent writes the code and its certificate fingerprint to the Deck app's provider (`content insert --uri content://dev.abhinandmv.pocketdeck.usb/code --bind code:s:<code> --bind fp:s:<fingerprint>`), then opens the app with `am start`. Both go to `adb shell` on stdin so they never appear in a command line on the computer. The provider is guarded by `android.permission.DUMP`, which only the adb shell holds, so no app on the phone can hand the Deck a computer to trust. (`am start` also carries `--es code <code>` for Deck apps from before the provider; newer ones ignore it.)
- **Wi-Fi**: the Agent window shows a QR code with `pocketdeck://pair?v=1&a=<agentId>&h=<ip>&p=47322&f=<fingerprint>&c=<code>`, scanned by the Deck's own scanner. The Deck checks every field before using it.

A Deck keeps its existing token until a new Pairing succeeds, so a bad code can't unpair it. A Deck accepts `paired` only on the connection where it just sent `pair`, and only with the certificate fingerprint that came another way: over adb for USB, in the QR code for Wi-Fi.

A Deck remembers every computer it paired with. The one it paired with or connected to last is active (Wi-Fi uses it); the others keep their token, fingerprint, address and name. Plugging into a computer always makes it active: the Agent sends a fresh code over adb each time a phone appears, and the pairing that follows switches to it. The Deck never switches on what a challenge says, since anything can answer on the USB port while no cable is in. A scanned QR code is kept aside until its pairing succeeds, so a bad or expired code leaves the active computer alone. The Deck's ⚙ sheet lists the computers and switches between them over Wi-Fi. `paired` also carries `computer`, the computer's name for that list. "Forget" in the Agent deletes a Deck's token, then tells a connected Deck `{"type":"forgotten","agentId"}` and closes its connection at the next ping; a `hello` from a Deck it has no token for gets the same answer before the close. The Deck drops that computer's pairing only if it's the computer in use and it believes the message: over Wi-Fi the socket is pinned to that computer's certificate (and no QR code's computer is being tried); over USB, only if the fingerprint adb delivered starts with that `agentId`.

## Handshake

1. Agent → Deck: `{"type":"challenge","nonce":<hex>,"agentId":<id>}`
2. Deck → Agent, one of:
   - `{"type":"pair","deckId","name","code"}`: redeem a pairing code. The Agent answers `{"type":"paired","token","agentId","fingerprint","host","wifiPort"}`, so a Deck paired over USB can later use Wi-Fi without a QR code.
   - `{"type":"hello","deckId","proof"}` where `proof = hex(HMAC-SHA256(token, "pocketdeck/1|<link>|<nonce>"))` and `<link>` is `usb` or `wifi`. The token itself is never sent after Pairing, and because the Link is signed, a proof made for one Link is rejected on the other.
3. Anything else, or nothing within 5 s, closes the connection. ([ADR 0002](adr/0002-deck-sends-only-key-ids.md))

## Messages after the handshake

| Direction | Type | Meaning |
|---|---|---|
| Agent → Deck | `pages` | All Pages and Keys to display, sent after the handshake and on every save: `{pages: [{id, name, rows, cols, keys: [{id, row, col, label, icon, color, image?, goToPage?, toggle?}]}]}`. `image` is a 128×128 PNG `data:` URL drawn instead of `icon`. `toggle` is `mic` or `speaker` for a live mute Key, or `playpause` for the Play / Pause media key, drawn ▶ / ⏸ from `nowPlaying` (a Key with an `image` keeps it). Display data only, never Actions; `goToPage` is the one exception because the Deck handles it. The Deck keeps the last one to show (greyed out) while disconnected. |
| Deck → Agent | `press` | `{keyId}`. The main way a Deck asks for something to happen. The Agent looks the Action up itself. |
| Deck → Agent | `music` | `{control}`: a tap on Ambient's now-playing card; `control` is one of `playpause`, `next`, `previous`, `shuffle`, `repeat`. The Agent applies it to the app on the card and ignores anything else (ADR 0002). |
| Agent → Deck | `result` | `{keyId, ok}`. The Deck flashes the Key red when `ok` is false; the error itself stays in the Agent window, since its text can name the command or URL. A shell command fails if it exits non-zero within 10 s; one still running after 10 s counts as OK. |
| Agent → Deck | `state` | `{muted: {mic, speaker}}`. Sent after the handshake and whenever it changes; the Agent checks about once a second while a Deck is connected, so mutes made elsewhere show too. Toggle Keys draw from it (red, 🔇 / crossed-out 🎙️ when muted). |
| Agent → Deck | `nowPlaying` | `{track, artwork?}`: what Spotify or Apple Music is playing on the computer, for Ambient's card. `track` is `{app, title, artist, durationMs, positionMs, playing, shuffle, repeat, id}` (`repeat` is `off`, `all` or `one`), or `null` when nothing is. Sent after the handshake and on every change (the Agent checks about once a second). `artwork` (a `data:` image URL) comes with the first message about each track on a connection and is kept by the Deck until the track changes. |
| Agent → Deck | `appUpdate` | `{version}`: the phone app version in the latest release, after the handshake once the Agent has checked, and after each check. The Deck compares it with its own and, when it's newer, shows it on its ⚙ sheet; the Agent installs it over USB (`adb install -r`). Display only: nothing on the phone installs anything. Older Decks ignore it. |
| Agent → Deck | `mediaBegin` | `{transfer, files: [{ext, size, sha256}]}`. Ambient media for this Deck's Media library. It only adds (a file it already has is kept once); what Ambient shows is set separately with `select`. Up to 50 files, 500 MB each, pictures and videos only (by extension). Nothing on the computer (paths, names) is sent; the Deck names the files itself. |
| Agent → Deck | *(binary)* | The files' bytes, in order, in pieces of up to 256 KiB. Each file ends when its announced `size` is reached and must match its `sha256`. |
| Agent → Deck | `mediaEnd` | `{transfer}`. The Deck adds the files only if every one arrived intact, and refuses the set if it would leave the phone nearly full; otherwise its library and selection stay as they were. A Link that drops mid-transfer changes nothing either; the Agent sends the same choice again after the Deck's next `library` report. To cancel, the Agent sends `mediaEnd` early: the Deck finds files missing and keeps none of them. |
| Deck → Agent | `mediaDone` | `{transfer, ok, error?}`. The Agent shows `error` in its window only. |
| Deck → Agent | `library` | `{items: [name], selected: [name], settings: {mode, idleMinutes, rotateSeconds, clock, clockStyle, music, clockAt, musicAt, clockScale, musicScale, musicControls}, appVersion}`: `appVersion` is the Deck app's version (one version for both apps, set in `desktop/src-tauri/Cargo.toml`). the Deck's Media library, Ambient selection (as `<sha256>.<ext>` names) and Ambient settings (as in `settings`). Sent on connecting and after every change (media received, selection set, unshown media cleaned up, or settings changed on either side). At most 800 names, to stay inside the 64 KiB message limit. |
| Agent → Deck | `select` | `{names: [name]}`. Sets the Ambient selection. The Agent first sends (with `mediaBegin`…) any of these the Deck's report doesn't list; names the Deck still doesn't have are ignored. About 3 minutes later the Deck deletes media it no longer shows (keeping anything received in the last 2 minutes, which may be for a selection still on its way); the Agent sends it again if it's selected again. |
| Agent → Deck | `settings` | `{mode, idleMinutes, rotateSeconds, clock, clockStyle, music, clockAt, musicAt, clockScale, musicScale, musicControls}`: Ambient settings. `mode` is `auto`, `keysOnly` or `ambientOnly`; `idleMinutes` one of 1, 2, 5, 10, 30; `rotateSeconds` one of 0 (never), 30, 60, 300, 1800; `clockStyle` one of `thin`, `bold`, `condensed`, `serif`, `mono` (a Deck that doesn't send it shows `thin`); `clock` and `music` together say what Ambient shows: the clock, the now-playing card, both, or nothing. `clockAt` and `musicAt` say where each sits, one of `topLeft`, `top`, `topRight`, `left`, `center`, `right`, `bottomLeft`, `bottom`, `bottomRight` (defaults `bottomLeft` and `bottomRight`). The Agent never puts both at one spot (moving one onto the other swaps them); if a Deck is sent that anyway, they share one row, the clock first. `clockScale` and `musicScale` are their sizes in percent: 50 to 200 in steps of 10 (default 100). `musicControls` shows or hides the card's buttons (default shown). A Deck that doesn't report these four can't place or size them, and the Agent doesn't send them to it. The Deck takes only values it offers (others keep the current value), saves them and sends a fresh `library` report, so the Agent always shows the Deck's real settings. |

"Go to Page" Keys are handled on the Deck and never sent as `press`.

On macOS, "mic muted" means the input level is 0: muting saves the level and sets 0, unmuting restores it (75 if none was saved).
