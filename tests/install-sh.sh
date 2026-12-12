#!/usr/bin/env bash
# Checks install.sh's reading of GitHub's release JSON, one-line and pretty-printed (#31).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
POCKETDECK_TEST=1 source "$here/../install.sh"
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT

one='{"url":"https://api.github.com/repos/o/r/releases/1","tag_name":"v1.2.3","assets":[{"url":"https://api.github.com/repos/o/r/releases/assets/11","id":11,"name":"SHA256SUMS.txt","uploader":{"url":"https://api.github.com/users/bot","login":"bot"}},{"url":"https://api.github.com/repos/o/r/releases/assets/12","id":12,"name":"PocketDeck-1.2.3.apk"}]}'
printf '%s' "$one" > "$work/one.json"
python3 -m json.tool "$work/one.json" > "$work/pretty.json"

want=$'SHA256SUMS.txt\thttps://api.github.com/repos/o/r/releases/assets/11\nPocketDeck-1.2.3.apk\thttps://api.github.com/repos/o/r/releases/assets/12'
for f in one pretty; do
  got=$(list_assets "$work/$f.json")
  [ "$got" = "$want" ] || { echo "FAIL ($f.json):"; echo "$got"; exit 1; }
done
echo "ok: install.sh reads one-line and pretty release JSON"
