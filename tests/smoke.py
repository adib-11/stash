"""Exercise native messaging, deduplication and persistence in a disposable CI account."""
import base64
import json
import os
import sqlite3
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if sys.platform == "darwin":
    base = Path.home() / "Library/Application Support"
elif sys.platform == "win32":
    base = Path(os.environ["LOCALAPPDATA"])
else:
    base = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")

binary = Path(sys.argv[1]).resolve()
origin = "chrome-extension://" + (ROOT / "extension-id").read_text().strip() + "/"
db = base / "local.adib.stash/library.sqlite"
if db.exists():
    raise RuntimeError("Use a fresh CI account or an isolated home directory")
icon = base64.b64encode((ROOT / "extension/icon.png").read_bytes()).decode()


def send(message):
    body = json.dumps(message).encode()
    raw = subprocess.check_output([binary, origin], input=struct.pack("=I", len(body)) + body, timeout=20)
    assert struct.unpack("=I", raw[:4])[0] == len(raw) - 4
    return json.loads(raw[4:])


for url in ["https://example.org", "https://example.org/?utm_source=demo", "https://example.com"]:
    assert send({"url": url, "capture": "data:image/png;base64," + icon}) == {"error": None}
with sqlite3.connect(db) as conn:
    assert conn.execute("SELECT count(*) FROM links WHERE length(thumb)>100").fetchone() == (2,)
    assert conn.execute("SELECT count(*) FROM links").fetchone() == (2,)
print("Two unique links and their images persisted")


batch = {
    "collection": "Design",
    "notes": "বাংলা",
    "tabs": [{"url": "https://example.org"}, {"url": "https://example.com/design", "title": "Design"}],
}
assert send(batch) == {"saved": 1, "duplicates": 1}
assert send(batch) == {"saved": 0, "duplicates": 2}
with sqlite3.connect(db) as conn:
    row = conn.execute("SELECT data FROM links WHERE url=?", ("https://example.com/design",)).fetchone()
    data = json.loads(row[0])
    assert data["collection"] == "Design" and data["notes"] == "বাংলা"
    assert conn.execute("SELECT count(*) FROM links").fetchone() == (3,)
print("Reviewed tabs saved together without overwriting an existing link")


found = send({"search": "site:example.com design"})
assert [item["url"] for item in found["items"]] == ["https://example.com/design"]
lookup = send({"lookup": ["https://example.com/design", "https://example.net/"]})
assert lookup == {"saved": ["Design", None], "collections": ["Design"]}
print("The library answers the extension with the app closed")
