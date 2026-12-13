<div align="center">

<img src="desktop/src-tauri/icons/128x128@2x.png" width="112" alt="PocketDeck icon">

# PocketDeck

**Turn an old Android phone into a Stream Deck for your computer.**

Programmable keys over USB or Wi-Fi, and a live wallpaper with a clock and now playing when you're not using them.

[Download](https://github.com/abhinandmv/pocketdeck/releases/latest) · [How it works](#how-it-works) · [Build from source](#build-from-source)

<img src="docs/screenshots/phone-keys.png" width="640" alt="The phone showing a page of Keys: GitHub, Mic, Sound, Spotify, Discord, Brave Browser and media controls">

</div>

## Features

- **Keys that do things.** Open websites and apps, run shell commands, press hotkeys and media keys, switch Pages. Mic and sound Keys show whether they're muted, and the Play/Pause Key shows what's playing.
- **Icons without effort.** An emoji, your own picture, or the app's or website's own icon, fetched for you. Ready-made Keys for mute, media controls and common shortcuts.
- **USB or Wi-Fi.** Plug the phone in and it pairs and connects by itself. Over Wi-Fi, scan a QR code once. It moves between the two on its own, and Wi-Fi traffic is encrypted.
- **Ambient mode.** When the phone is idle, or the computer is away, it shows your pictures, GIFs and videos with a clock (five styles) and a now-playing card for Spotify or Apple Music, with working controls.
- **Everything set on the computer.** Keys, the Media library, what each phone shows: all in the desktop app. Several phones can each show something different.
- **Stays out of the way.** Runs in the menu bar or tray, can start at login, and updates itself (Settings → Updates).
- **Safe by design.** A phone can only press Keys you made; it never sends commands of its own ([why](docs/adr/0002-deck-sends-only-key-ids.md)).

## Install

Turn on **Developer options → USB debugging** on the phone ([how](https://developer.android.com/studio/debug/dev-options)), plug it in, then run one command.

**macOS** (Terminal):

```bash
curl -fsSL https://raw.githubusercontent.com/abhinandmv/pocketdeck/main/install.sh | bash
```

**Windows** (PowerShell):

```powershell
irm https://raw.githubusercontent.com/abhinandmv/pocketdeck/main/install.ps1 | iex
```

It downloads the latest release, checks every file against its published checksum, installs and opens PocketDeck, asks whether it should start when you log in, and installs the phone app over USB. Running it again updates or repairs PocketDeck and keeps your settings, phones, Keys and Media library. After that, both apps update themselves.

### Or let your AI assistant set it up

Paste this into an AI assistant that can run commands on your computer (Claude Code, Cursor, and the like):

```text
Help me install PocketDeck (https://github.com/abhinandmv/pocketdeck), an open-source app
that turns my old Android phone into a Stream Deck-style key panel for my computer.

1. Read the Install section of the README first: https://github.com/abhinandmv/pocketdeck#install
2. Check which operating system I'm on and run the official installer for it (install.sh on
   macOS, install.ps1 on Windows; there's no Linux version yet). Show me the command before running it.
3. Walk me through turning on Developer options and USB debugging on my phone (on Xiaomi
   phones also "Install via USB"), then plugging it in.
4. If the installer doesn't put the app on my phone, show me the Install button in PocketDeck's
   Settings (PocketDeck downloads adb itself), or how to install the PocketDeck .apk on the phone myself.
5. Finish by checking that PocketDeck is running on the computer and that the phone shows
   as connected in its Phones page.

Only download PocketDeck from github.com/abhinandmv/pocketdeck. Don't turn off any security
features, and ask me before changing system settings.
```

> **macOS, Windows and Android.** There's no Linux version for now: it isn't built until it's been tested on a real machine. If something doesn't work, please [open an issue](https://github.com/abhinandmv/pocketdeck/issues).

### Or download the files yourself

From the [Releases page](https://github.com/abhinandmv/pocketdeck/releases/latest):

| | File | |
|---|---|---|
| **macOS** (Apple silicon / Intel) | `PocketDeck_…_aarch64.dmg` / `…_x64.dmg` | Open the disk image and drag PocketDeck to Applications |
| **Windows** | `PocketDeck_…_x64-setup.exe` | Run the installer |
| **Android** 7+ | `PocketDeck-….apk` | Open it on the phone and allow installing from your browser or file manager |

`SHA256SUMS.txt` on the same page lets you check the downloads.

PocketDeck isn't signed with a paid Apple or Microsoft certificate, so a downloaded copy needs one extra click the first time (the install command avoids this):

- **macOS:** if it says PocketDeck can't be opened, go to **System Settings → Privacy & Security** and click **Open Anyway**.
- **Windows:** if SmartScreen appears, click **More info → Run anyway**.

For Wi-Fi, the phone has to reach PocketDeck on TCP port 47322. If the phone stays on the clock screen (Ambient) and never shows your Keys, it can't connect:

- **Windows:** the first time PocketDeck starts, Windows Firewall asks to let it through. Allow **Private networks**, and make sure your Wi-Fi is set to Private (Settings → Network & internet → Wi-Fi → your network).
- **USB needs adb.** PocketDeck uses the one on your computer if there is one (Android Studio, Homebrew, winget). If not, it downloads Google's Android Platform Tools once (about 16 MB), checked against a pinned checksum, under [Google's terms](https://developer.android.com/studio/terms).

### Get started

1. With USB debugging on, plug the phone in while PocketDeck runs on the computer. It opens PocketDeck on the phone, pairs and connects within a few seconds.
2. If the phone doesn't have the app yet (you downloaded the files yourself), install the `.apk` on it first.
3. Set up your Keys on the **Keys** page. Changes show up on the phone straight away.

To use it without the cable, turn on **Let phones connect over Wi-Fi** in **Settings**. A phone paired over USB then carries on over Wi-Fi when you unplug it. To pair a phone that has never been plugged in, click **Pair a phone over Wi-Fi** and scan the QR code from the phone.

On macOS, PocketDeck asks for two permissions the first time it needs them: **Accessibility**, to press hotkeys and media keys, and **Automation**, to see what Spotify or Music is playing.

## How it works

PocketDeck is two apps:

- **Agent**: the desktop app ([Tauri](https://tauri.app): Rust, with a Svelte window). It lives in the menu bar, holds your Pages, Keys and Media library, and runs a Key's Action when a phone asks.
- **Deck**: the Android app (Kotlin and Jetpack Compose). It shows the Keys full-screen, sends key presses, and shows Ambient mode.

Over USB they talk through `adb reverse`. Over Wi-Fi they use TLS, and the phone only trusts the computer it paired with. The messages are described in [docs/protocol.md](docs/protocol.md), and words like Deck, Agent, Page, Key and Link have exact meanings, listed in [CONTEXT.md](CONTEXT.md).

```
desktop/   Agent: Tauri app (Rust in src-tauri/, Svelte in src/)
android/   Deck: Android app (Kotlin, Gradle)
docs/      protocol.md and architecture decision records (adr/)
```

## Build from source

### What you need

| For | Install |
|---|---|
| Desktop app | [Rust](https://rustup.rs) (stable), [Node.js](https://nodejs.org) 20+, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system (on macOS: Xcode Command Line Tools) |
| Android app | JDK 17–21 and the Android SDK with platform 37. [Android Studio](https://developer.android.com/studio) gives you both |
| Phone | Android 7 or newer, with USB debugging on |

### Desktop app

```bash
cd desktop
npm install
npm run tauri dev
```

The first run compiles the Rust dependencies and takes a few minutes. `npm run tauri build` makes an installer instead.

macOS remembers permissions per *signed* app, so an unsigned build asks for them again after every rebuild. To avoid that, sign your test builds with your own certificate (any "Apple Development" one from Xcode), without putting it in the repo:

```bash
APPLE_SIGNING_IDENTITY="$(security find-identity -v -p codesigning | awk '/Apple Development/ {print $2; exit}')" npm run tauri build -- --debug --bundles app
```

### Android app

Open the `android/` folder in Android Studio and press Run, or from the command line:

```bash
cd android
echo "sdk.dir=$HOME/Library/Android/sdk" > local.properties   # once; macOS default SDK path
./gradlew installDebug
```

If Gradle complains about the Java version, point `JAVA_HOME` at a JDK 17–21, for example Android Studio's: `export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"`.

A phone with a release build installed has to uninstall it before installing a debug build (and the other way round): Android only updates an app signed with the same key.

### Troubleshooting

- **The phone isn't found over USB.** The desktop app looks for `adb` in `ANDROID_HOME`, `ANDROID_SDK_ROOT`, the default Android Studio SDK folder, winget's and Homebrew's folders and `PATH`, and downloads Google's when there's none. Check that `adb devices` lists the phone and that you accepted the "Allow USB debugging" prompt on it.
- **Hotkey Keys flash red on macOS.** Allow PocketDeck in **System Settings → Privacy & Security → Accessibility**.
- **Wi-Fi doesn't connect.** The phone and computer must be on the same network. Some shared networks (college, office, hotel) block devices from reaching each other; use USB there.
- **Something failed.** **Settings → Recent problems** lists what went wrong lately.

## Contributing

Contributions are welcome as pull requests:

1. Fork the repository and make your change on a branch in your fork.
2. Open a pull request against `main`, saying what it changes and how you tested it.
3. The maintainer reviews every pull request. Once it's approved, the maintainer merges it; pull requests aren't merged any other way.

Read [CONTEXT.md](CONTEXT.md) for the vocabulary and [docs/adr/](docs/adr/) for decisions that shouldn't be undone without discussion. Open an issue before large changes, so the approach can be agreed first.

### Publishing a version

1. Raise the version in `desktop/src-tauri/Cargo.toml` (the only place it's set; the phone app follows it) and commit.
2. Tag and push: `git tag v0.2.0 && git push origin v0.2.0`.

The [Release workflow](.github/workflows/release.yml) builds the phone app and the desktop app for macOS (Apple silicon and Intel) and Windows (Linux is switched off until it's tested), signs them, and publishes them as a GitHub Release with checksums. It needs these repository secrets: `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `MACOS_CERTIFICATE_BASE64`, `MACOS_CERTIFICATE_PASSWORD`. Keep a backup of the keys: installed copies only update to apps signed with the same keys.

## License

[MIT](LICENSE)
