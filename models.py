"""Optional model installer. Run with Python 3.10+."""
import hashlib
import os
import sys
import tempfile
from pathlib import Path
from urllib.request import urlopen

MODELS = [
    ("bge", "CompendiumLabs/bge-small-en-v1.5-gguf", "bge-small-en-v1.5-q8_0.gguf",
     "ec38e8da142596baa913124ae50550de284b6916bf59577ef2f0cb9660c2f514"),
    ("qwen", "unsloth/Qwen3-1.7B-GGUF", "Qwen3-1.7B-Q4_K_M.gguf",
     "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897"),
]


def data_dir():
    if sys.platform == "darwin":
        base = Path.home() / "Library/Application Support"
    elif sys.platform == "win32":
        base = Path(os.environ["LOCALAPPDATA"])
    else:
        base = Path(os.environ.get("XDG_DATA_HOME", ""))
        if not base.is_absolute():
            base = Path.home() / ".local/share"
    return base / "local.adib.stash"


def install(root, name, repo, filename, expected):
    dest = root / (name + ".gguf")
    if dest.exists():
        print("Keeping existing", dest)
        return
    url = f"https://huggingface.co/{repo}/resolve/main/{filename}"
    print("Downloading", filename, flush=True)
    digest = hashlib.sha256()
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        path = Path(tmp) / filename
        with urlopen(url, timeout=120) as response, path.open("wb") as out:
            while chunk := response.read(1024 * 1024):
                digest.update(chunk)
                out.write(chunk)
        if digest.hexdigest() != expected:
            raise ValueError(f"Checksum mismatch for {filename}")
        path.rename(dest)
    print("Verified", dest)


if __name__ == "__main__":
    directory = data_dir()
    directory.mkdir(exist_ok=True, parents=True)
    for model in MODELS:
        install(directory, *model)
