"""Test silent Windows upgrades using a fresh GitHub-hosted Windows runner."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from upgrade import (
    BASELINE,
    HOST,
    Data,
    add_after_upgrade,
    seed_fixture,
    sha256,
    verified_package,
    verify_fixture,
    verify_rollback,
)

BASELINE_FILE = "Stash-Windows-Setup.exe"
BASELINE_SHA256 = "b7c072327117f31a1cd4c9e33effd46bbf1c61b7a3905dc2549c58ca26111d32"


def clean_runner_paths():
    if not (
        sys.platform == "win32"
        and os.environ.get("GITHUB_ACTIONS") == "true"
        and os.environ.get("STASH_RUNNER_ENVIRONMENT") == "github-hosted"
        and os.environ.get("RUNNER_OS") == "Windows"
    ):
        raise RuntimeError("Run this test only in a fresh GitHub-hosted Windows job")

    local = Path(os.environ["LOCALAPPDATA"]).resolve(strict=True)
    installation = local / "Stash"
    if installation.exists() or installation.is_symlink() or any(local.glob(f"{HOST}*")):
        raise RuntimeError("The Windows runner already has a Stash installation or library")
    return local, installation / "stash.exe"


def install(installer, binary):
    subprocess.run([installer, "/S"], check=True, timeout=180)
    if not binary.is_file():
        raise RuntimeError(f"The installer did not create {binary}")
    return sha256(binary)


def exercise(candidate, binary, fixture, directory):
    previous = verified_package(directory, BASELINE_FILE, BASELINE_SHA256)
    if sha256(candidate) == BASELINE_SHA256:
        raise ValueError(f"Select a candidate built after {BASELINE}")

    previous_digest = install(previous, binary)
    expected = seed_fixture(fixture, binary)
    backup = directory / "pre-upgrade library"
    shutil.copytree(fixture.root, backup)
    print(f"Installed {BASELINE} and saved the test library", flush=True)

    if install(candidate, binary) == previous_digest:
        raise RuntimeError("The candidate installer did not replace the old executable")
    verify_fixture(fixture, binary, expected)
    add_after_upgrade(fixture, binary)
    print("Upgraded in place and verified the existing library", flush=True)

    if install(previous, binary) != previous_digest:
        raise RuntimeError(f"Reinstalling {BASELINE} did not restore the original executable")
    fixture.root.rename(directory / "upgraded library")
    shutil.copytree(backup, fixture.root)
    verify_rollback(fixture, binary, expected)
    print("Reinstalled the previous version and verified the restored library")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifacts", type=Path, help="Directory containing the verified main-build artifact")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Python assertions must be enabled")
    local, binary = clean_runner_paths()
    installers = list(args.artifacts.rglob("*-setup.exe"))
    if len(installers) != 1:
        parser.error(f"Expected one Windows installer, found {len(installers)}")
    fixture = Data(local / HOST)
    # Use the same volume for the saved library and the path the installer uses.
    with tempfile.TemporaryDirectory(prefix="stash-upgrade-", dir=local) as tmp:
        exercise(installers[0].resolve(strict=True), binary, fixture, Path(tmp))


if __name__ == "__main__":
    main()
