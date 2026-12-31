import base64
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from scripts.release_assets import stage


class ReleaseAssetsTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.source, self.out = root / "in", root / "out"
        self.assets = {
            "Stash-Mac-Apple-Silicon.dmg": "Stash-macOS-ARM64/Stash_0.7.0_aarch64.dmg",
            "Stash-Mac-Intel.dmg": "Stash-macOS-X64/dmg/Stash_0.7.0_x64.dmg",
            "Stash-Linux.deb": "Stash-Linux-X64/deb/Stash_0.7.0_amd64.deb",
            "Stash-Linux.AppImage": "Stash-Linux-X64/appimage/Stash_0.7.0_amd64.AppImage",
            "Stash-Windows-Setup.exe": "Stash-Windows-X64/nsis/Stash_0.7.0_x64-setup.exe",
            "Stash-Chromium.zip": "Stash-Chromium/stash-chromium.zip",
        }
        for name, path in self.assets.items():
            self.write(path, name.encode())

    def write(self, path, contents):
        file = self.source / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(contents)
        return file

    def write_update_artifacts(self):
        self.assets.update({
            "Stash-Mac-Apple-Silicon.app.tar.gz": "Stash-macOS-ARM64/macos/Stash.app.tar.gz",
            "Stash-Mac-Intel.app.tar.gz": "Stash-macOS-X64/macos/Stash.app.tar.gz",
        })
        update_artifacts = {
            "darwin-aarch64": "Stash-Mac-Apple-Silicon.app.tar.gz",
            "darwin-x86_64": "Stash-Mac-Intel.app.tar.gz",
            "linux-x86_64": "Stash-Linux.AppImage",
            "windows-x86_64": "Stash-Windows-Setup.exe",
        }
        expected = {}
        for platform, name in update_artifacts.items():
            self.write(self.assets[name], name.encode())
            signature = base64.b64encode(
                f"untrusted comment: fixture for {platform}\n"
                f"trusted comment: timestamp:1\tfile:{name}\tversion:0.7.0\n".encode()
            )
            self.write(self.assets[name] + ".sig", signature + b"\n")
            expected[platform] = {
                "url": f"https://github.com/adib-11/stash/releases/download/v0.7.0/{name}",
                "signature": signature.decode(),
            }
        return expected

    def assert_checksums(self, expected_files):
        sums = (self.out / "SHA256SUMS.txt").read_text().splitlines()
        self.assertEqual(
            sums,
            [f"{hashlib.sha256((self.out / name).read_bytes()).hexdigest()}  {name}"
             for name in sorted(expected_files)],
        )
        self.assertEqual({path.name for path in self.out.iterdir()}, expected_files | {"SHA256SUMS.txt"})

    def test_unsigned_release_keeps_the_existing_asset_set(self):
        self.write(self.assets["Stash-Linux.AppImage"] + ".sig", b"ignored")
        stage(self.source, self.out)
        self.assert_checksums(set(self.assets))
        for name, path in self.assets.items():
            self.assertEqual((self.out / name).read_bytes(), (self.source / path).read_bytes())

    def test_signed_release_preserves_each_platform_pair(self):
        expected = self.write_update_artifacts()
        stage(self.source, self.out, signed_version="0.7.0", notes="Upgrade notes")
        manifest = json.loads((self.out / "latest.json").read_text())
        self.assertEqual(manifest, {"version": "0.7.0", "notes": "Upgrade notes", "platforms": expected})
        expected_files = set(self.assets) | {"latest.json"}
        for entry in expected.values():
            name = entry["url"].rsplit("/", 1)[1]
            self.assertEqual((self.out / name).read_bytes(), (self.source / self.assets[name]).read_bytes())
            sidecar = name + ".sig"
            expected_files.add(sidecar)
            self.assertEqual((self.out / sidecar).read_text().strip(), entry["signature"])
        self.assert_checksums(expected_files)

    def test_missing_or_malformed_signatures_fail_before_staging(self):
        self.write_update_artifacts()
        path = self.source / (self.assets["Stash-Linux.AppImage"] + ".sig")
        path.unlink()
        with self.assertRaisesRegex(ValueError, "Missing Tauri signature for Stash-Linux.AppImage"):
            stage(self.source, self.out, signed_version="0.7.0")
        path.write_bytes(b"invalid!")
        with self.assertRaisesRegex(ValueError, "Invalid Tauri signature encoding for Stash-Linux.AppImage"):
            stage(self.source, self.out, signed_version="0.7.0")
        self.assertFalse(self.out.exists())

    def test_wrong_signed_version_is_rejected(self):
        self.write_update_artifacts()
        with self.assertRaisesRegex(ValueError, "must name release version 0.7.1"):
            stage(self.source, self.out, signed_version="0.7.1")
        self.assertFalse(self.out.exists())

    def test_ambiguous_installer_is_rejected(self):
        self.write("Stash-macOS-X64/extra.dmg", b"duplicate")
        with self.assertRaisesRegex(ValueError, "Expected one nonempty file for Stash-macOS-X64"):
            stage(self.source, self.out)
        self.assertFalse(self.out.exists())

    def test_prerelease_version_is_rejected(self):
        self.write_update_artifacts()
        with self.assertRaisesRegex(ValueError, "Expected a stable release version"):
            stage(self.source, self.out, signed_version="0.7.0-rc.1")
        self.assertFalse(self.out.exists())
