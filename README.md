# PocketDeck

Turn an old Android phone into a Stream Deck–style panel of programmable keys for your computer, over USB or Wi-Fi. When you don't need the keys, the phone can show an ambient display (video loops, GIFs or images) instead.

> **Status: early skeleton.** Both apps build and launch, but none of the features below exist yet. This README tracks the plan; the [protocol](docs/protocol.md) is a draft.

## How it works

- **Agent**: a desktop app (Rust + [Tauri](https://tauri.app), Svelte UI) that lives in the tray. You set up Pages and Keys in its window, and it runs a Key's Action when the phone asks.
- **Deck**: an Android app (Kotlin + Jetpack Compose, Android 7+) that shows the Keys full-screen and sends key presses to the Agent.

Planned for v1:

- Actions: send a hotkey, launch an app, open a URL, run a shell command
- Pages of Keys (3×5 by default), each Key with a label, emoji or image and colour; swipe between Pages
- USB through `adb reverse`, Wi-Fi through QR-code pairing; reconnects automatically when the PC boots
- Display modes: Deck only, Ambient only or Auto (switches to Ambient when idle or when the PC is away)
- A Deck can only press Keys you created; it never sends commands ([why](docs/adr/0002-deck-sends-only-key-ids.md))

Words like Deck, Agent, Page, Key and Link have exact meanings, listed in [CONTEXT.md](CONTEXT.md).

## Repository layout

```
desktop/   Agent: Tauri app (Rust in src-tauri/, Svelte in src/)
android/   Deck: Android app (Kotlin, Gradle)
docs/      protocol.md and architecture decision records (adr/)
```

## Running it

### What you need

| For | Install |
|---|---|
| Desktop app | [Rust](https://rustup.rs) (stable), [Node.js](https://nodejs.org) 20+, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS (on macOS: Xcode Command Line Tools) |
| Android app | JDK 17–21 (Android Studio's bundled JDK works) and the Android SDK with platform 37 (API 37, from Android Studio → SDK Manager). Installing [Android Studio](https://developer.android.com/studio) gives you both |
| Phone | Android 7 or newer. For USB: enable **Developer options → USB debugging** |

### Desktop app (Agent)

```bash
cd desktop
npm install
npm run tauri dev
```

The first run compiles all the Rust dependencies and takes a few minutes. To build an installer instead: `npm run tauri build`.

### Android app (Deck)

**Option A: Android Studio.** Open the `android/` folder, wait for Gradle sync, plug in the phone and press Run.

**Option B: command line.** Tell Gradle where the SDK is (once), then build and install:

```bash
cd android
echo "sdk.dir=$HOME/Library/Android/sdk" > local.properties   # macOS default SDK path
./gradlew installDebug
```

If Gradle complains about the Java version, point `JAVA_HOME` at a JDK 17–21, for example Android Studio's:
`export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"`.

`adb` lives in the SDK's `platform-tools/` folder (`~/Library/Android/sdk/platform-tools/adb` on macOS). Add it to your `PATH` to run commands like `adb devices`.

## Contributing

Read [CONTEXT.md](CONTEXT.md) for the vocabulary and [docs/adr/](docs/adr/) for decisions that shouldn't be undone without discussion. Open an issue before large changes.

## License

[MIT](LICENSE)
