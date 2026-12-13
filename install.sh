#!/usr/bin/env bash
# PocketDeck installer for macOS (Linux too, once its build is switched back on):
#
#   curl -fsSL https://raw.githubusercontent.com/abhinandmv/pocketdeck/main/install.sh | bash
#
# Downloads the latest release, checks every file against the release's SHA256SUMS.txt, installs
# the desktop app, and installs the phone app over USB if a phone is plugged in. Running it again
# updates or repairs PocketDeck; settings, pairings, Pages and the Media library are kept (they
# live in the app's data folder, which this never touches). After that the apps update themselves.
#
# Optional settings (environment variables):
#   POCKETDECK_INSTALL_DIR     where the app goes (macOS: /Applications, Linux: ~/.local/bin)
#   POCKETDECK_START_AT_LOGIN  yes or no, instead of being asked
#   GITHUB_TOKEN               a token for GitHub's API (only sent to api.github.com)

set -euo pipefail

REPO="abhinandmv/pocketdeck"
API="https://api.github.com/repos/$REPO/releases/latest"

say() { printf '\033[1m%s\033[0m\n' "$*"; }
fail() { printf '\033[31mError: %s\033[0m\n' "$*" >&2; exit 1; }

# GitHub API request; the token (if any) goes to api.github.com only: curl drops it on the redirect
# to GitHub's file storage.
api() {
  local accept="$1" url="$2"
  shift 2
  if [ -n "${GITHUB_TOKEN:-}" ]; then
    curl -fsSL -H "Accept: $accept" -H "Authorization: Bearer $GITHUB_TOKEN" "$@" "$url"
  else
    curl -fsSL -H "Accept: $accept" "$@" "$url"
  fi
}

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

# Downloads release file $1 into the work folder and stops if it doesn't match SHA256SUMS.txt.
fetch() {
  local name="$1" url expected actual
  url=$(awk -F'\t' -v n="$name" '$1 == n { print $2 }' "$WORK/assets")
  [ -n "$url" ] || fail "The latest release has no $name."
  api application/octet-stream "$url" -o "$WORK/$name" || fail "Couldn't download $name."
  expected=$(awk -v n="$name" '$2 == n || $2 == "*"n { print $1 }' "$WORK/SHA256SUMS.txt")
  actual=$(sha256 "$WORK/$name")
  [ -n "$expected" ] || fail "$name isn't listed in SHA256SUMS.txt."
  [ "$expected" = "$actual" ] || fail "$name doesn't match its checksum (expected $expected, got $actual). Nothing was installed. Try again; if it keeps happening, please open an issue."
}

ask_start_at_login() {
  local answer="${POCKETDECK_START_AT_LOGIN:-}"
  if [ -z "$answer" ] && [ -r /dev/tty ]; then
    printf 'Start PocketDeck when you log in, so your phones connect by themselves? [Y/n] '
    read -r answer < /dev/tty || answer=""
  fi
  case "$answer" in [nN]*) echo "--no-start-at-login" ;; *) echo "--start-at-login" ;; esac
}

find_adb() {
  local sdk
  for sdk in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Library/Android/sdk" "$HOME/Android/Sdk"; do
    if [ -n "$sdk" ] && [ -x "$sdk/platform-tools/adb" ]; then echo "$sdk/platform-tools/adb"; return; fi
  done
  command -v adb || true
}

install_macos() {
  local arch file dir
  case "$(uname -m)" in
    arm64) arch=aarch64 ;;
    x86_64) arch=x64 ;;
    *) fail "This Mac's processor ($(uname -m)) isn't supported." ;;
  esac
  file="PocketDeck_$arch.app.tar.gz"
  fetch "$file"
  dir="${POCKETDECK_INSTALL_DIR:-/Applications}"
  [ -w "$dir" ] || dir="$HOME/Applications"
  mkdir -p "$dir"
  say "Installing PocketDeck in $dir…"
  # Quit a running copy first, so it's replaced cleanly (it starts again below).
  osascript -e 'quit app "PocketDeck"' >/dev/null 2>&1 || true
  for _ in 1 2 3 4 5 6 7 8 9 10; do pgrep -qf "PocketDeck.app/Contents/MacOS" || break; sleep 0.5; done
  mkdir "$WORK/app"
  tar -xzf "$WORK/$file" -C "$WORK/app"
  rm -rf "$dir/PocketDeck.app"
  mv "$WORK/app/PocketDeck.app" "$dir/PocketDeck.app"
  # Downloaded by curl, so macOS hasn't marked it as "from the internet"; cleared anyway in case.
  xattr -dr com.apple.quarantine "$dir/PocketDeck.app" 2>/dev/null || true
  open "$dir/PocketDeck.app" --args "$LOGIN"
}

install_linux() {
  local file dir
  [ "$(uname -m)" = "x86_64" ] || fail "Only 64-bit Intel/AMD Linux is supported for now."
  file="PocketDeck_${VERSION}_amd64.AppImage"
  fetch "$file"
  dir="${POCKETDECK_INSTALL_DIR:-$HOME/.local/bin}"
  mkdir -p "$dir" "$HOME/.local/share/applications"
  say "Installing PocketDeck in $dir…"
  pkill -x pocketdeck 2>/dev/null || true
  install -m 755 "$WORK/$file" "$dir/pocketdeck"
  cat > "$HOME/.local/share/applications/pocketdeck.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=PocketDeck
Comment=Use your Android phone as a Stream Deck-style key panel
Exec=$dir/pocketdeck
Terminal=false
Categories=Utility;
EOF
  nohup "$dir/pocketdeck" "$LOGIN" >/dev/null 2>&1 &
}

install_phone() {
  local adb serials apk="PocketDeck-$VERSION.apk" serial
  adb=$(find_adb)
  if [ -z "$adb" ]; then
    # PocketDeck downloads Google's adb by itself, then offers to install the phone app.
    echo "To put the app on your phone: plug it in with USB debugging on, and click Install in PocketDeck's"
    echo "Settings. Or download $apk on the phone from https://github.com/$REPO/releases/latest"
    return
  fi
  serials=$("$adb" devices | awk 'NR > 1 && $2 == "device" { print $1 }')
  if [ -z "$serials" ]; then
    echo "No phone plugged in with USB debugging on. Plug one in and run this again, or download"
    echo "$apk on the phone from https://github.com/$REPO/releases/latest"
    return
  fi
  fetch "$apk"
  for serial in $serials; do
    say "Installing the phone app on $serial…"
    # -r keeps the app's data (pairing, settings, media). Never uninstalls: if Android refuses
    # (a build made from source, signed with another key), the phone keeps the app it has.
    if ! "$adb" -s "$serial" install -r "$WORK/$apk"; then
      echo "Android refused to install it on $serial (see above). If it says INSTALL_FAILED_UPDATE_INCOMPATIBLE,"
      echo "the phone has a PocketDeck app built from source: uninstall it on the phone, then run this again."
    fi
  done
}

# Each file's name and API download address, one "name<TAB>url" per line. GitHub lists "url"
# before "name" in every asset, and may send the JSON on one line (#31), so split it into keys first.
list_assets() {
  tr ',{' '\n\n' < "$1" \
    | awk -F'"' '/^[[:space:]]*"url": *".*\/releases\/assets\// { url = $4 } /^[[:space:]]*"name": *"/ && url != "" { print $4 "\t" url; url = "" }'
}

main() {
  local os
  os=$(uname -s)
  [ "$os" = Linux ] && fail "There's no Linux version of PocketDeck yet (it isn't built until it's been tested)."
  [ "$os" = Darwin ] || fail "This installer is for macOS. On Windows, use install.ps1 (see the README)."
  command -v curl >/dev/null || fail "curl is needed."

  WORK=$(mktemp -d)
  trap 'rm -rf "$WORK"' EXIT

  say "Finding the latest PocketDeck…"
  api application/vnd.github+json "$API" -o "$WORK/release.json" \
    || fail "Couldn't reach GitHub's release list. (While the repository is private, set GITHUB_TOKEN.)"
  VERSION=$(sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' "$WORK/release.json" | head -1)
  [ -n "$VERSION" ] || fail "Couldn't read the latest version."
  list_assets "$WORK/release.json" > "$WORK/assets"
  local sums
  sums=$(awk -F'\t' '$1 == "SHA256SUMS.txt" { print $2 }' "$WORK/assets")
  [ -n "$sums" ] || fail "The latest release has no SHA256SUMS.txt."
  api application/octet-stream "$sums" -o "$WORK/SHA256SUMS.txt" || fail "Couldn't download SHA256SUMS.txt."
  say "PocketDeck $VERSION"

  LOGIN=$(ask_start_at_login)
  if [ "$os" = Darwin ]; then install_macos; else install_linux; fi
  install_phone

  say "Done. PocketDeck is running; plug in your phone (with USB debugging on) to connect it."
}

[ -n "${POCKETDECK_TEST:-}" ] || main "$@" # the test loads the functions only
