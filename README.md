# PocketDeck

Turn an old Android phone into a Stream Deck–style panel of programmable keys for your computer, over USB or Wi-Fi. When you don't need the keys, the phone can show an ambient display (video loops, GIFs or images) instead.

> **Status: early.** Working so far: connecting and pairing. Over USB, plugging in a phone opens the Deck app, which pairs and connects by itself; over Wi-Fi, scan a QR code once. The phone switches between USB and Wi-Fi on its own. Pages of Keys work too: set them up in the desktop app and press them on the phone. Keys can open websites and apps, run shell commands, press hotkeys (including media keys), switch Pages, and mute the mic or sound with a Key that shows the live state. Icons can be an emoji, your own image, or the app's or website's own icon. Common Keys (mute, media controls, macOS shortcuts) can be added ready-made, and app Keys can point at the exact app file. Ambient mode turns the phone into a live wallpaper (your pictures, GIFs and videos, plus a clock) when idle, when the computer is away, or all the time. Choose what each phone shows in the desktop app's Media library (it keeps copies, so moving the originals doesn't matter); the phone keeps showing its last choice while the computer is away. Everything about how each phone looks (Keys or Ambient, the clock, now playing) is set in the desktop app too; the phone's ⚙ only shows its settings and pairs over Wi-Fi. The [protocol](docs/protocol.md) is a draft.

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

On macOS, PocketDeck needs Accessibility (to press media keys and shortcuts) and Automation (to ask Spotify or Music what's playing). macOS remembers those per *signed* app, and unsigned builds look new every time, so it asks again after each rebuild. To build an app bundle it keeps recognising, sign it with your own certificate (any "Apple Development" one from Xcode works), without putting it in the repo:

```bash
APPLE_SIGNING_IDENTITY="$(security find-identity -v -p codesigning | awk '/Apple Development/ {print $2; exit}')" npm run tauri build -- --debug --bundles app
```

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

### Connecting the phone

**Over USB**

1. Install the Deck app on the phone (above) and leave the phone plugged in.
2. Start the desktop app (`npm run tauri dev`).
3. Within a couple of seconds the desktop app runs `adb reverse`, opens the Deck app on the phone and pairs it, and both show it as connected over USB.

**Hotkeys on macOS** need the Accessibility permission: the first hotkey Key you press opens the prompt (System Settings → Privacy & Security → Accessibility). Until it's allowed, hotkey Keys flash red.

**Over Wi-Fi** (phone and computer on the same network)

1. In the desktop app, tick **Let phones connect over Wi-Fi**. macOS may ask to allow incoming connections: allow them.
2. Click **Pair a phone over Wi-Fi**, then on the phone tap **Pair over Wi-Fi** and scan the QR code.

A phone paired over USB also learns the Wi-Fi details, so once Wi-Fi is on you can simply unplug it and it carries on over Wi-Fi. Plug it back in and it moves to USB. To cut a phone off, use **Forget** in the desktop app. To move a phone to a different computer, pair it with that computer's QR code: once paired, a phone won't switch computers just by being plugged in.

Wi-Fi traffic is encrypted (TLS), and the phone only trusts the certificate it saw when it paired. Some shared networks (college, office, hotel) block phones from reaching other devices; then only USB works.

The desktop app looks for `adb` in `ANDROID_HOME`, `ANDROID_SDK_ROOT`, the default Android Studio SDK folder, then `PATH`.

`adb` lives in the SDK's `platform-tools/` folder (`~/Library/Android/sdk/platform-tools/adb` on macOS). Add it to your `PATH` to run commands like `adb devices`.

## Contributing

Read [CONTEXT.md](CONTEXT.md) for the vocabulary and [docs/adr/](docs/adr/) for decisions that shouldn't be undone without discussion. Open an issue before large changes.

## Publishing a version

1. Raise the version in `desktop/src-tauri/Cargo.toml` (the only place it's set; the phone app follows it) and commit.
2. Tag and push: `git tag v0.2.0 && git push origin v0.2.0`.

The [Release workflow](.github/workflows/release.yml) then builds the phone app and the desktop app for macOS (Apple silicon and Intel), Windows and Linux, signs them, and publishes them as a GitHub Release with checksums. It needs these repository secrets: `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `MACOS_CERTIFICATE_BASE64`, `MACOS_CERTIFICATE_PASSWORD`. Keep a backup of the keys: phones can only update to an app signed with the same Android key.

## License

[MIT](LICENSE)
