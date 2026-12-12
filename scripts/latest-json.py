#!/usr/bin/env python3
"""Writes latest.json, which installed copies update from, out of a Release's downloaded files.

The release workflow runs this once, in the publish job, after every desktop job has uploaded.
The desktop jobs used to each rewrite latest.json at the same time, and one could drop another's
platforms (0.1.9 lost Apple silicon). Fails if a platform that's built is missing.

    latest-json.py <version> <folder with the Release's files> > latest.json
"""
import datetime
import json
import pathlib
import sys

REPO = "abhinandmv/pocketdeck"
# Every platform the release workflow builds must be here, or publishing stops.
REQUIRED = ["darwin-aarch64", "darwin-x86_64", "windows-x86_64-nsis"]


def platforms_for(name: str) -> list[str]:
    """The updater platform keys a signed file serves (the names Tauri's updater looks up)."""
    if name == "PocketDeck_aarch64.app.tar.gz":
        return ["darwin-aarch64", "darwin-aarch64-app"]
    if name == "PocketDeck_x64.app.tar.gz":
        return ["darwin-x86_64", "darwin-x86_64-app"]
    if name.endswith("_x64_en-US.msi"):
        return ["windows-x86_64", "windows-x86_64-msi"]
    if name.endswith("_x64-setup.exe"):
        return ["windows-x86_64-nsis"]
    if name.endswith("_amd64.AppImage"):
        return ["linux-x86_64", "linux-x86_64-appimage"]
    if name.endswith("_amd64.deb"):
        return ["linux-x86_64-deb"]
    if name.endswith(".x86_64.rpm"):
        return ["linux-x86_64-rpm"]
    return []


def latest_json(version: str, folder: pathlib.Path) -> dict:
    platforms = {}
    for sig in sorted(folder.glob("*.sig")):
        name = sig.name.removesuffix(".sig")
        if not (folder / name).exists():
            sys.exit(f"{sig.name} has no {name} next to it")
        entry = {
            "signature": sig.read_text().strip(),
            "url": f"https://github.com/{REPO}/releases/latest/download/{name}",
        }
        for key in platforms_for(name):
            platforms[key] = dict(entry)
    missing = [p for p in REQUIRED if p not in platforms]
    if missing:
        sys.exit(f"latest.json would miss {', '.join(missing)}: not publishing")
    now = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")
    return {"version": version, "notes": "", "pub_date": now.replace("+00:00", "Z"), "platforms": platforms}


if __name__ == "__main__":
    version, folder = sys.argv[1].removeprefix("v"), pathlib.Path(sys.argv[2])
    print(json.dumps(latest_json(version, folder), indent=2))
