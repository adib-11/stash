"""Stage Stash release assets from verified desktop workflow artifacts."""

import argparse
import base64
import hashlib
import json
from pathlib import Path
import re
import shutil

ROOT = Path(__file__).resolve().parents[1]
RELEASES = "https://github.com/adib-11/stash/releases/download"
APPLE_SILICON = "Stash-macOS-ARM64"
INTEL_MAC = "Stash-macOS-X64"
LINUX = "Stash-Linux-X64"
WINDOWS = "Stash-Windows-X64"
INSTALLERS = {
    "Stash-Mac-Apple-Silicon.dmg": (APPLE_SILICON, "**/*.dmg"),
    "Stash-Mac-Intel.dmg": (INTEL_MAC, "**/*.dmg"),
    "Stash-Linux.deb": (LINUX, "**/*.deb"),
    "Stash-Linux.AppImage": (LINUX, "**/*.AppImage"),
    "Stash-Windows-Setup.exe": (WINDOWS, "**/*-setup.exe"),
    "Stash-Chromium.zip": ("Stash-Chromium", "stash-chromium.zip"),
}
MAC_UPDATES = {
    "Stash-Mac-Apple-Silicon.app.tar.gz": (APPLE_SILICON, "**/*.app.tar.gz"),
    "Stash-Mac-Intel.app.tar.gz": (INTEL_MAC, "**/*.app.tar.gz"),
}
UPDATE_ASSETS = {
    "darwin-aarch64": "Stash-Mac-Apple-Silicon.app.tar.gz",
    "darwin-x86_64": "Stash-Mac-Intel.app.tar.gz",
    "linux-x86_64": "Stash-Linux.AppImage",
    "windows-x86_64": "Stash-Windows-Setup.exe",
}


def regular_file(path):
    return not path.is_symlink() and path.is_file() and path.stat().st_size > 0


def find_asset(source, artifact, pattern):
    files = list((source / artifact).glob(pattern))
    if len(files) != 1 or not regular_file(files[0]):
        raise ValueError(f"Expected one nonempty file for {artifact}/{pattern}")
    return files[0]


def update_manifest(assets, version, notes):
    component = r"(?:0|[1-9][0-9]*)"
    if not re.fullmatch(rf"{component}\.{component}\.{component}", version):
        raise ValueError("Expected a stable release version such as 0.7.0")

    platforms = {}
    for platform, name in UPDATE_ASSETS.items():
        bundle = assets[name]
        sidecar = bundle.with_name(bundle.name + ".sig")
        if not regular_file(sidecar):
            raise ValueError(f"Missing Tauri signature for {name}")
        try:
            signature = sidecar.read_text(encoding="ascii").strip()
            envelope = base64.b64decode(signature, validate=True).decode("utf-8")
        except ValueError as error:
            raise ValueError(f"Invalid Tauri signature encoding for {name}") from error
        # This is a staging sanity check. Tauri verifies the signature and comment on the client.
        comment_prefix = "trusted comment: "
        comments = [line.removeprefix(comment_prefix) for line in envelope.splitlines()
                    if line.startswith(comment_prefix)]
        versions = [field for comment in comments for field in comment.split("\t")
                    if field.startswith("version:")]
        if versions != [f"version:{version}"]:
            raise ValueError(f"Tauri signature for {name} must name release version {version}")
        assets[name + ".sig"] = sidecar
        platforms[platform] = {
            "signature": signature,
            "url": f"{RELEASES}/v{version}/{name}",
        }
    return {"version": version, "notes": notes, "platforms": platforms}


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def stage(source, destination, *, signed_version=None, notes=""):
    patterns = INSTALLERS if signed_version is None else INSTALLERS | MAC_UPDATES
    assets = {name: find_asset(source, *pattern) for name, pattern in patterns.items()}
    manifest = None if signed_version is None else update_manifest(assets, signed_version, notes)

    destination.mkdir()
    for name, source_file in assets.items():
        shutil.copyfile(source_file, destination / name)
    if manifest is not None:
        (destination / "latest.json").write_text(
            json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
        )
    checksums = "".join(f"{sha256(path)}  {path.name}\n" for path in sorted(destination.iterdir()))
    (destination / "SHA256SUMS.txt").write_text(checksums, encoding="ascii")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="directory containing the downloaded Stash-* artifacts")
    parser.add_argument("destination", type=Path, help="new directory for the staged release")
    parser.add_argument("--signed-updates", action="store_true", help="require all four Tauri update signatures")
    args = parser.parse_args()

    try:
        version, notes = None, ""
        if args.signed_updates:
            config = json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
            version = config["version"]
            notes = (ROOT / "docs" / "release-notes.md").read_text(encoding="utf-8")
        stage(args.source, args.destination, signed_version=version, notes=notes)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
