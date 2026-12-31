"""Exercise Stash with an encrypted APFS volume inside a disposable Mac disk image."""
from contextlib import contextmanager
from pathlib import Path
import errno
import fcntl
import plistlib
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

from upgrade import Data, PAGE, COLLECTION, seed_fixture, verify_fixture


def output(*args, password=None):
    return subprocess.check_output(args, input=password, timeout=60)


def info(device):
    return plistlib.loads(output("/usr/sbin/diskutil", "info", "-plist", device))


def apfs(*args, password=None):
    return output("/usr/sbin/diskutil", "apfs", *args, password=password)


def detach_image(device):
    # macOS can briefly keep the image busy after locking the APFS volume.
    for delay in (0.5, 1, 2, 4):
        try:
            output("hdiutil", "detach", device)
            return
        except subprocess.CalledProcessError as error:
            if error.returncode != errno.EBUSY:
                raise
            time.sleep(delay)
    output("hdiutil", "detach", device)


@contextmanager
def encrypted_image(directory):
    image = directory / "fixture.dmg"
    name = "StashQA" + secrets.token_hex(6)
    password = secrets.token_hex(32).encode() + b"\n"
    output("hdiutil", "create", "-size", "2g", "-fs", "APFS", "-volname", name, image)
    devices = plistlib.loads(output("hdiutil", "attach", "-plist", "-nobrowse", image))["system-entities"]
    try:
        base, = [info(d["dev-entry"]) for d in devices if "mount-point" in d]
        container = base["APFSContainerReference"]
        if (base["BusProtocol"] != "Disk Image" or base["VolumeName"] != name or
                "/dev/" + container not in {d["dev-entry"] for d in devices}):
            raise RuntimeError("Unexpected image device")
        protected = name + "Private"
        apfs("addVolume", container, "APFS", protected, "-stdinpassphrase", password=password)
        mount = Path("/Volumes") / protected
        volume = info(mount)
        if (volume["APFSContainerReference"] != container or volume["VolumeName"] != protected
                or volume["BusProtocol"] != "Disk Image"):
            raise RuntimeError("Unexpected volume")
        yield mount, volume["VolumeUUID"], password
    finally:
        detach_image(devices[0]["dev-entry"])


def exercise(binary, directory):
    first = Data.isolated_home(directory / "first")
    expected = seed_fixture(first, binary)
    with encrypted_image(directory) as (mount, volume, password):
        library = mount / "Stash"
        partial = mount / "Partial"
        partial.mkdir()
        (partial / "library.sqlite").write_bytes(b"incomplete")
        result = subprocess.run([binary, "--cli", "library-location", "--write", "--protected", partial],
                                env=first.env, capture_output=True, timeout=15)
        assert result.returncode == 1 and not first.cli(binary, "library-location")["portable"]
        verify_fixture(first, binary, expected)
        shutil.copytree(first.root, library)
        select = ["library-location", "--write", "--protected", library]
        assert first.cli(binary, *select)["protected"]
        verify_fixture(Data(library, first.env), binary, expected)
        # An open Stash session prevents the CLI from locking the library.
        with (first.root.parent / "local.adib.stash-location.lock").open("rb") as guard:
            fcntl.flock(guard, fcntl.LOCK_SH)
            busy = subprocess.run([binary, "--cli", "lock-volume", "--write"],
                                  env=first.env, capture_output=True, timeout=15)
            assert busy.returncode == 1 and b"Close Stash" in busy.stderr
        assert first.cli(binary, "lock-volume", "--write") == {"locked": True}
        assert not library.exists()
        assert not first.cli(binary, "library-location")["available"]
        for args in [["list"], ["search", "Synthetic"], ["mcp", COLLECTION], ["read", COLLECTION, "Synthetic"]]:
            result = subprocess.run([binary, "--cli", *args], env=first.env, capture_output=True, timeout=15)
            assert result.returncode == 1 and b"Unlock" in result.stderr and not result.stdout, result
        try:
            first.host(binary, lookup=[PAGE])
        except AssertionError as error:
            assert "Unlock" in str(error), error
        else:
            raise AssertionError("Native host opened a locked library")
        apfs("unlockVolume", volume, "-stdinpassphrase", password=password)
        verify_fixture(Data(library, first.env), binary, expected)
        second = Data.isolated_home(directory / "second")
        assert second.cli(binary, *select)["available"]
        verify_fixture(Data(library, second.env), binary, expected)
        # Run the same helper used by the desktop after the app exits.
        subprocess.run([binary, "--lock-after-quit", volume], env=second.env, check=True, timeout=30)
        assert not library.exists()
        print("APFS lock blocked CLI, MCP and native host. Unlock and fresh-profile recovery passed.")


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise RuntimeError("Requires macOS with Python assertions enabled")
    with tempfile.TemporaryDirectory(prefix="stash-apfs-") as tmp:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(tmp).resolve())
