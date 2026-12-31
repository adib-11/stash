"""Check upgrade and rollback with packaged Stash executables and disposable libraries."""
import argparse
import base64
from contextlib import closing, contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import sqlite3
import struct
import subprocess
import sys
import tempfile
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
BASELINE = "v0.6.0"
RELEASES = f"https://github.com/adib-11/stash/releases/download/{BASELINE}"
MAX_PACKAGE_BYTES = 32 * 1024 * 1024
PACKAGES = {
    ("Darwin", "arm64"): ("Stash-Mac-Apple-Silicon.dmg",
                           "7c71a00c276e426f1182fd17d156b6ab64ecab2df141c540249a74ffd6dde625"),
    ("Darwin", "x86_64"): ("Stash-Mac-Intel.dmg",
                            "93a404ddec6adf777124a49c0374d5f6815755cf9c3b76e01e907fb84d089db4"),
    ("Linux", "x86_64"): ("Stash-Linux.deb",
                           "840768dcd82078d41ab24b317c57d0fce827ee9af38e77b6385538125d9e99d5"),
}
HOST = "local.adib.stash"
ORIGIN = "chrome-extension://" + (ROOT / "extension-id").read_text().strip() + "/"
PAGE = "https://example.org/upgrade-fixture"
COLLECTION = "Upgrade test"
TITLE = "Synthetic bookmark"
EXTRA = "https://example.org/new-after-upgrade"
SETTINGS = {"offline": b"paused", "ai-paused": b"", "preview-limit": b"2",
            "research.gguf": b"synthetic model fixture; do not load"}


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verified_package(directory, filename, expected, local_package=None):
    package = local_package or directory / filename
    if local_package is None:
        with urlopen(f"{RELEASES}/{filename}", timeout=45) as response:
            content = response.read(MAX_PACKAGE_BYTES + 1)
        if len(content) > MAX_PACKAGE_BYTES:
            raise ValueError(f"{filename} exceeds the baseline package size limit")
        package.write_bytes(content)
    if sha256(package) != expected:
        raise ValueError(f"{filename} does not match the pinned {BASELINE} checksum")
    return package


@contextmanager
def released_binary(directory, local_package):
    filename, expected = PACKAGES[(platform.system(), platform.machine())]
    package = verified_package(directory, filename, expected, local_package)
    extracted = directory / "baseline"
    extracted.mkdir()
    if sys.platform == "darwin":
        subprocess.run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", str(extracted),
                        str(package)], check=True, timeout=60)
        try:
            yield extracted / "Stash.app/Contents/MacOS/stash"
        finally:
            subprocess.run(["hdiutil", "detach", str(extracted)], check=True, timeout=60)
    else:
        subprocess.run(["dpkg-deb", "-x", package, extracted], check=True, timeout=60)
        yield extracted / "usr/bin/stash"


class Data:
    def __init__(self, root, env=None):
        self.root = root
        self.env = env

    @classmethod
    def isolated_home(cls, home):
        home.mkdir()
        data = home / "data"
        env = os.environ | {
            "HOME": str(home),
            "XDG_DATA_HOME": str(data),
            "XDG_CONFIG_HOME": str(home / "config"),
            "XDG_CACHE_HOME": str(home / "cache"),
        }
        # The previous release resolves Unix HOME on both platforms.
        base = home / "Library/Application Support" if sys.platform == "darwin" else data
        return cls(base / HOST, env)

    def host(self, binary, **message):
        body = json.dumps(message).encode()
        output = subprocess.check_output([binary, ORIGIN], input=struct.pack("=I", len(body)) + body,
                                         env=self.env, timeout=25)
        assert len(output) >= 4 and struct.unpack("=I", output[:4])[0] == len(output) - 4
        reply = json.loads(output[4:])
        assert not reply.get("error"), reply
        return reply

    def cli(self, binary, *args):
        return json.loads(subprocess.check_output([binary, "--cli", *args], env=self.env, timeout=25))

    def contents(self):
        database = self.root / "library.sqlite"
        with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)) as conn:
            data, preview = conn.execute("SELECT data,thumb FROM links WHERE url=?", (PAGE,)).fetchone()
            notes = conn.execute("SELECT body FROM reader_versions ORDER BY id").fetchall()
        if preview.startswith("pic:"):
            content = self.root / "library.pictures" / (preview[4:] + ".jpgpack")
            raw = content.read_bytes()
            assert sha256(content) == preview[4:]
            preview = "data:image/jpeg;base64," + base64.b64encode(raw[8:int.from_bytes(raw[:4], "little")]).decode()
        row = json.loads(data)
        return (row["url"], row["title"], row["collection"], row["notes"], preview, notes)


def moved_copy(binary, directory):
    directory.mkdir()
    bundle = next((parent for parent in binary.parents if parent.suffix == ".app"), None)
    if sys.platform == "darwin" and bundle:
        destination = directory / bundle.name
        shutil.copytree(bundle, destination, symlinks=True)
        return destination / binary.relative_to(bundle)
    destination = directory / binary.name
    shutil.copy2(binary, destination)
    return destination


def seed_fixture(fixture, previous):
    assert not fixture.root.exists()
    capture = "data:image/png;base64," + base64.b64encode((ROOT / "extension/icon.png").read_bytes()).decode()
    assert fixture.host(previous, url=PAGE, title=TITLE, collection=COLLECTION, capture=capture) == {"error": None}
    assert fixture.host(previous, url=PAGE, title=TITLE, collection=COLLECTION, reader="Synthetic kestrel archive",
                        notes="Kept after upgrade") == {"error": None}
    contents = fixture.contents()
    assert contents[:4] == (PAGE, TITLE, COLLECTION, "Kept after upgrade"), contents[:4]
    assert contents[4].startswith("data:image/jpeg;base64,") and contents[5] == [("Synthetic kestrel archive",)]
    for name, contents_bytes in SETTINGS.items():
        (fixture.root / name).write_bytes(contents_bytes)
    return contents, fixture.cli(previous, "list")["items"]


def verify_fixture(fixture, binary, expected):
    contents, items = expected
    assert fixture.host(binary, lookup=[PAGE]) == {"saved": [COLLECTION], "collections": [COLLECTION]}
    assert fixture.contents() == contents
    found = fixture.host(binary, search="reader:kestrel")
    assert [row["url"] for row in found["items"]] == [PAGE], found
    assert fixture.cli(binary, "list")["items"] == items
    for name, contents_bytes in SETTINGS.items():
        assert (fixture.root / name).read_bytes() == contents_bytes, name


def add_after_upgrade(fixture, binary):
    fixture.host(binary, url=EXTRA, title="After upgrade")
    assert fixture.host(binary, lookup=[PAGE, EXTRA])["saved"] == [COLLECTION, ""]


def verify_rollback(fixture, binary, expected):
    assert fixture.host(binary, lookup=[PAGE, EXTRA])["saved"] == [COLLECTION, None]
    verify_fixture(fixture, binary, expected)


def exercise(previous, candidate, directory):
    assert previous.is_file() and candidate.is_file() and not previous.samefile(candidate)
    fixture = Data.isolated_home(directory / "upgraded home")
    expected = seed_fixture(fixture, previous)
    restored = Data.isolated_home(directory / "rollback home")
    shutil.copytree(fixture.root, restored.root)

    moved = moved_copy(candidate, directory / "Moved Stash")
    verify_fixture(fixture, moved, expected)
    add_after_upgrade(fixture, moved)
    verify_rollback(restored, previous, expected)
    print("Packaged upgrade and rollback kept the bookmark, preview, archived text, preferences and model fixture.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path, help="Installed candidate executable")
    baseline = parser.add_mutually_exclusive_group(required=True)
    baseline.add_argument("--previous", type=Path, help="Installed prior executable")
    baseline.add_argument("--released-baseline", action="store_true",
                          help=f"Download and verify the pinned {BASELINE} package for this platform")
    baseline.add_argument("--previous-package", type=Path, help=f"Use a local copy of the pinned {BASELINE} package")
    args = parser.parse_args()
    if (platform.system(), platform.machine()) not in PACKAGES:
        parser.error("This test currently supports macOS (arm64/x64) and Linux (x64)")
    with tempfile.TemporaryDirectory(prefix="stash-upgrade-") as path:
        directory = Path(path).resolve()
        if args.previous:
            exercise(args.previous.resolve(strict=True), args.candidate.resolve(strict=True), directory)
        else:
            with released_binary(directory, args.previous_package) as previous:
                exercise(previous, args.candidate.resolve(strict=True), directory)


if __name__ == "__main__":
    main()
