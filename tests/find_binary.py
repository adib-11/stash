"""Keep the tested Rust executable for installed-engine checks after Tauri repackages."""
import json
from pathlib import Path
import shutil
import subprocess
import sys


def test_binary(output):
    with open(output, encoding="utf-8") as stream:
        for line in stream:
            if not line.startswith("{"):
                continue
            record = json.loads(line)
            if (record.get("reason") == "compiler-artifact"
                    and record["target"]["name"] == "stash"
                    and record["profile"]["test"] and record["executable"]):
                return Path(record["executable"])
    raise RuntimeError("Missing Stash test executable")


if __name__ == "__main__":
    binary = test_binary(sys.argv[1])
    if sys.argv[2:3] == ["--stage"]:
        shutil.copyfile(binary, sys.argv[3])
        sys.exit(0)
    # A missing filter would otherwise succeed with zero tests.
    tests = subprocess.check_output([binary, "--ignored", "--list"], text=True)
    if "ai::tests::setup_end_to_end: test" not in tests.splitlines():
        raise RuntimeError("Installed-engine test missing")
    print(f"TEST_BINARY={binary.as_posix()}")
