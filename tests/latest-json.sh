#!/usr/bin/env bash
# Checks scripts/latest-json.py: every built platform in, and no publishing with one missing.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
for f in PocketDeck_aarch64.app.tar.gz PocketDeck_x64.app.tar.gz PocketDeck_1.2.3_x64_en-US.msi PocketDeck_1.2.3_x64-setup.exe; do
  : > "$work/$f"; echo "sig-of-$f" > "$work/$f.sig"
done
out=$(python3 "$here/../scripts/latest-json.py" v1.2.3 "$work")
python3 - "$out" <<'PY'
import json, sys
d = json.loads(sys.argv[1])
assert d["version"] == "1.2.3", d["version"]
p = d["platforms"]
assert sorted(p) == ["darwin-aarch64", "darwin-aarch64-app", "darwin-x86_64", "darwin-x86_64-app",
                     "windows-x86_64", "windows-x86_64-msi", "windows-x86_64-nsis"], sorted(p)
assert p["darwin-aarch64"]["signature"] == "sig-of-PocketDeck_aarch64.app.tar.gz"
assert p["windows-x86_64-nsis"]["url"].endswith("/releases/latest/download/PocketDeck_1.2.3_x64-setup.exe")
PY
rm "$work/PocketDeck_aarch64.app.tar.gz.sig"
if python3 "$here/../scripts/latest-json.py" v1.2.3 "$work" > /dev/null 2>&1; then
  echo "FAIL: published without Apple silicon"; exit 1
fi
echo "ok: latest.json has every platform, and a missing one stops publishing"
