import io
import json
import os
from pathlib import Path
import re
import shutil
import tempfile
import unittest
from zipfile import ZipFile

from scripts.chromium import ROOT, build, package


class ChromiumTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.source = self.root / "extension"
        self.source.mkdir()
        for name in ("icon.png", "manifest.json", "region.js", "review.html", "review.js", "save.js", "tabs.js"):
            shutil.copyfile(ROOT / "extension" / name, self.source / name)
        shutil.copyfile(ROOT / "extension-id", self.root / "extension-id")

    def test_exact_desktop_payload(self):
        platform = (ROOT / "src-tauri/src/platform.rs").read_text()
        exports = re.findall(r'"([^"]+)",\s*include_bytes!\("\.\./\.\./extension/([^"]+)"\)', platform)
        with ZipFile(io.BytesIO(build(self.root))) as archive:
            self.assertIsNone(archive.testzip())
            self.assertCountEqual(exports, [(name, name) for name in archive.namelist()])
            for name in archive.namelist():
                self.assertEqual(archive.read(name), (self.source / name).read_bytes())
            for name in ("save.js", "review.js"):
                self.assertIn(b'sendNativeMessage("local.adib.stash"', archive.read(name))
            self.assertIn('const HOST: &str = "local.adib.stash";', platform)
            self.assertIn('include_str!("../../extension-id")', platform)

    def test_reproducible_and_ignores_extras(self):
        first = build(self.root)
        (self.source / "private.pem").write_text("synthetic")
        (self.source / "nested").mkdir()
        (self.source / "nested/notes").write_text("synthetic")
        os.utime(self.source / "save.js", (1, 1))
        self.assertEqual(first, build(self.root))

    def test_read_only_check(self):
        target = self.root / "stash-chromium.zip"
        with self.assertRaises(FileNotFoundError):
            package(self.root, True)
        self.assertEqual(package(self.root, False), package(self.root, True))
        target.write_bytes(b"unexpected")
        with self.assertRaisesRegex(ValueError, "ZIP differs"):
            package(self.root, True)
        self.assertEqual(target.read_bytes(), b"unexpected")

    def test_manifest_drift(self):
        path = self.source / "manifest.json"
        original = json.loads(path.read_bytes())
        for change in ({"version": "1.65536"}, {"key": "YQ=="}, {"host_permissions": ["<all_urls>"]},
                       {"permissions": ["tabs"]}, {"background": {"service_worker": "missing.js"}}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                path.write_text(json.dumps({**original, **change}))
                build(self.root)

    def test_missing_file(self):
        (self.source / "tabs.js").unlink()
        with self.assertRaisesRegex(ValueError, "tabs.js"):
            build(self.root)

    @unittest.skipIf(os.name == "nt", "Windows symlinks require special privileges")
    def test_symlink(self):
        path = self.source / "save.js"
        path.unlink()
        path.symlink_to(self.source / "review.js")
        with self.assertRaisesRegex(ValueError, "save.js"):
            build(self.root)
