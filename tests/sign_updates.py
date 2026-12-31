"""Round-trip the pinned Tauri signer with throwaway keys and synthetic bundles."""
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from unittest.mock import patch

from scripts.sign_updates import CLI, CHECK, sign, UPDATE_ASSETS
from test_release_assets import ReleaseAssetsTests


def exercise(root, fixture):
    fixture.write_update_artifacts()
    key = root / "test-key"
    subprocess.run([CLI, "signer", "generate", "--ci", "-w", key], check=True,
                   stdout=subprocess.DEVNULL)
    public = key.with_suffix(".pub").read_text().strip()
    with patch.dict(os.environ, STASH_UPDATER_PUBLIC_KEY=public,
                    TAURI_SIGNING_PRIVATE_KEY=key.read_text().strip(),
                    TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""):
        sign(fixture.source, fixture.out, "0.7.0", "Test release")

    def verify(name, version="0.7.0", valid=False):
        result = subprocess.run([CHECK, version, name], cwd=fixture.out,
                                env={"STASH_UPDATER_PUBLIC_KEY": public}, capture_output=True)
        if (result.returncode == 0) != valid:
            raise AssertionError(f"Unexpected signature result for {name} {version}")

    for name in UPDATE_ASSETS.values():
        verify(name, valid=True)
        verify(name, "0.7.1")
    arm = UPDATE_ASSETS["darwin-aarch64"]
    intel = UPDATE_ASSETS["darwin-x86_64"]
    for suffix in ("", ".sig"):
        (fixture.out / (arm + suffix)).write_bytes((fixture.out / (intel + suffix)).read_bytes())
    verify(arm)
    (fixture.out / intel).write_bytes(b"interrupted")
    verify(intel)


if __name__ == "__main__":
    case = ReleaseAssetsTests()
    try:
        case.setUp()
        with TemporaryDirectory() as temp:
            exercise(Path(temp), case)
    finally:
        case.doCleanups()
