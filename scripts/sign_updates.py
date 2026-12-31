"""Sign the tested main artifacts under the exact filenames expected by Stash."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from scripts.release_assets import ROOT, INSTALLERS, MAC_UPDATES, UPDATE_ASSETS, find_asset, stage

CLI = ROOT / "node_modules/.bin/tauri"
CHECK = ROOT / "src-tauri/update-check/target/debug/examples/verify"


def sign(source, destination, version, notes):
    public = os.environ["STASH_UPDATER_PUBLIC_KEY"].strip()
    if not public or not os.environ.get("TAURI_SIGNING_PRIVATE_KEY", "").strip():
        raise ValueError("Both updater keys are required for a signed build")
    patterns = INSTALLERS | MAC_UPDATES
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        for name in UPDATE_ASSETS.values():
            original = find_asset(source, *patterns[name])
            shutil.copyfile(original, work / name)
            subprocess.run([CLI, "signer", "sign", "--app-version", version, name],
                           cwd=work, check=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
            shutil.copyfile(work / (name + ".sig"), original.with_name(original.name + ".sig"))
        subprocess.run([CHECK, version, *UPDATE_ASSETS.values()], cwd=work, check=True,
                       env={"STASH_UPDATER_PUBLIC_KEY": public})
        stage(source, destination, signed_version=version, notes=notes)


if __name__ == "__main__":
    config = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    sign(Path("in"), Path("out"), config["version"],
         (ROOT / "docs/release-notes.md").read_text(encoding="utf-8"))
