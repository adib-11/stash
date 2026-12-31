"""Build or verify Stash's unsigned Chromium extension without installing it."""
import argparse
import base64
import hashlib
import io
import json
import re
from pathlib import Path
from tempfile import NamedTemporaryFile
from zipfile import ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
FILES = ("icon.png", "manifest.json", "region.js", "review.html", "review.js", "save.js", "tabs.js")
PERMISSIONS = ["activeTab", "scripting", "contextMenus", "storage", "nativeMessaging"]


def extension_id(key):
    # Chromium maps each nibble of the first 128 SHA-256 bits to a-p.
    digest = hashlib.sha256(base64.b64decode(key, validate=True)).hexdigest()
    return digest[:32].translate(str.maketrans("0123456789abcdef", "abcdefghijklmnop"))


def build(root):
    source = root / "extension"
    if source.is_symlink() or not source.is_dir():
        raise ValueError("Expected a real extension directory")
    files = {}
    for name in FILES:
        path = source / name
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Expected a regular file: {name}")
        files[name] = path.read_bytes()
        if not files[name]:
            raise ValueError(f'Empty extension file: {name}')

    manifest = json.loads(files["manifest.json"])
    version = manifest["version"]
    if (not re.fullmatch(r"(0|[1-9][0-9]{0,4})(\.(0|[1-9][0-9]{0,4})){0,3}", version)
            or not 1 <= max(map(int, version.split("."))) <= 65535):
        raise ValueError("Invalid Chromium extension version")
    if (manifest["manifest_version"] != 3 or manifest["name"] != "Save to Stash"
            or manifest["background"] != {"service_worker": "save.js", "type": "module"}
            or manifest["icons"] != {"128": "icon.png"}):
        raise ValueError("Unexpected Chromium manifest or entry points")
    if (sorted(manifest["permissions"]) != sorted(PERMISSIONS)
            or manifest.get("optional_permissions") != ["tabs", "tabGroups"]
            or any(k in manifest for k in ("host_permissions", "optional_host_permissions", "content_scripts"))):
        raise ValueError("Review Chromium permission changes before packaging")
    if extension_id(manifest["key"]) != (root / "extension-id").read_text().strip():
        raise ValueError("Manifest key does not match native host extension-id")

    output = io.BytesIO()
    with ZipFile(output, "w") as archive:
        for name, data in files.items():
            # ZipInfo defaults to 1980-01-01 and STORE (no zlib version drift).
            info = ZipInfo(name)
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data)
    return output.getvalue()


def package(root, check):
    expected = build(root)
    target = root / "stash-chromium.zip"
    if check:
        if target.read_bytes() != expected:
            raise ValueError("ZIP differs from the checked-out extension; rebuild it")
    else:
        with NamedTemporaryFile(dir=root, delete=False) as temp:
            temp.write(expected)
        Path(temp.name).replace(target)
    return hashlib.sha256(expected).hexdigest()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify existing ZIP without writing")
    try:
        print(package(ROOT, parser.parse_args().check), " stash-chromium.zip")
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(str(error))
