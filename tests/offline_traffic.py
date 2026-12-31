"""Check in the OS socket table that offline mode and website rules stop Stash's own traffic.

python3 tests/offline_traffic.py path/to/stash

Runs two real app instances against a temporary home, without administrator rights. Build the
app with --features tauri/custom-protocol after npm run build. Linux needs lsof, and Xvfb on a
headless Linux machine. Close other copies of Stash first. The online phases load example.com, example.org, iana.org
and iana.com, which redirects to iana.org.

Limits: sockets are sampled about every 0.1 s, so the online phases prove that this app's requests
are visible. DNS lookups made by a system service are not visible. Offline mode is switched the way
network.rs does it, not by clicking. Model downloads need a click, so a test in ai.rs covers them with a local server.
"""
import ctypes
import fcntl
import json
import os
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

MAC = sys.platform == "darwin"
ROOT = Path(__file__).resolve().parents[1]
binary = str(Path(sys.argv[1]).resolve())


def processes():
    rows = subprocess.check_output(["ps", "-axo", "pid=,ppid=,comm="], text=True).splitlines()
    return {int(p): (int(parent), name) for p, parent, name in (r.split(None, 2) for r in rows if len(r.split(None, 2)) == 3)}


def responsible(pid):
    return ctypes.CDLL(None).responsibility_get_pid_responsible_for_pid(pid)


def owned():
    """Both apps, their children and, on macOS, WebKit processes that launchd started for them."""
    table = processes()
    pids = {a.pid for a in apps}
    while True:
        more = {p for p, (parent, _) in table.items() if parent in pids} - pids
        if not more:
            break
        pids |= more
    if MAC:
        owners = {responsible(a.pid) for a in apps}
        # An unrelated Playwright WebKit can share the test runner's responsible PID.
        # Stash loads the system framework, never Playwright's Development build.
        pids |= {
            p for p, (_, name) in table.items()
            if "com.apple.WebKit" in name and not name.endswith(".Development")
            and p not in before and responsible(p) in owners
        }
    return {p: Path(table[p][1]).name for p in pids if p in table}


def sockets(pids):
    """Remote ends of open sockets. lsof misses WebKit on macOS, which uses no socket descriptors."""
    pid = 0
    if MAC:
        for line in subprocess.check_output(["nettop", "-nx", "-L1", "-Jstate"], text=True).splitlines():
            name = line.split(",")[0]
            if "<->" in name:
                if pid in pids:
                    yield pid, name.split("<->")[1]
            elif name:
                pid = int(name.rsplit(".", 1)[1])
        return
    out = subprocess.run(["lsof", "-nP", "-a", "-i", "-Fpn", "-p", ",".join(map(str, pids))], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True).stdout
    for line in out.splitlines():
        if line[0] == "p":
            pid = int(line[1:])
        elif "->" in line:
            yield pid, line.split("->")[1]


def watch(seconds, until=lambda: False):
    """Every non-loopback socket seen, and every child process seen."""
    seen, names, samples = set(), set(), 0
    end = time.time() + seconds
    while time.time() < end and not until():
        pids = owned()
        names |= set(pids.values())
        seen |= {(pids[p], remote) for p, remote in sockets(pids) if not remote.startswith(("127.", "[::1]", "::1", "*"))}
        samples += 1
        time.sleep(0.05)
    assert all(a.poll() is None for a in apps), "Stash exited"
    print(f"  {samples} samples, processes {sorted(names)}, sockets {sorted(seen)}")
    return seen, names


def switch(offline):
    with open(data / "network.lock", "w") as lock:
        if offline:
            (data / "offline").write_text("paused")
        fcntl.flock(lock, fcntl.LOCK_EX)  # Waits for running requests, and for renders to stop.
        if not offline:
            (data / "offline").unlink()


def add(url):
    """Import through the browser connection."""
    body = json.dumps({"url": url}).encode()
    origin = "chrome-extension://" + (ROOT / "extension-id").read_text().strip() + "/"
    raw = subprocess.check_output([binary, origin], input=struct.pack("=I", len(body)) + body, timeout=20, env=env)
    assert json.loads(raw[4:]) == {"error": None}


def sql(query, *args):
    with sqlite3.connect(str(data / "library.sqlite"), timeout=20) as c:
        return c.execute(query, args).fetchall()


def interrupt_render(action):
    """Runs the action once a render has started. The render must end early and leave nothing behind."""
    end = time.time() + 120
    while True:
        while rendering():  # The other instance can still be rendering a link that is already done.
            assert time.time() < end, "An earlier render did not end"
            time.sleep(0.05)
        time.sleep(1)
        idle = set(owned())
        sql(owed)
        while not rendering():
            assert time.time() < end, "No render started"
            time.sleep(0.05)
        time.sleep(1.5)  # Let the page load. A finished page is kept open for at least 2.5 s.
        # Try again if the other instance was about to render and has finished a link since.
        if rendering() and all(attempt is None for attempt, *_ in sql(attempts)):
            break
    start = time.time()
    action()
    while rendering():
        assert time.time() - start < 2, "The render kept running"
        time.sleep(0.05)
    took = time.time() - start
    while left := {p: n for p, n in owned().items() if p not in idle}:
        assert time.time() - start < 10, f"Left running: {left}"
        time.sleep(0.1)
    print(f"  render ended after {took:.1f} s, all of its processes after {time.time() - start:.1f} s")


def stage(host):
    return sql("SELECT stage,note FROM links WHERE url LIKE ?", f"https://{host}%")[0]


with tempfile.TemporaryDirectory() as home:
    home = os.path.realpath(home)
    # CFFIXED_USER_HOME moves WebKit's and other system framework files as well.
    env = {**os.environ, "HOME": home, "CFFIXED_USER_HOME": home, "XDG_DATA_HOME": home + "/data", "XDG_CONFIG_HOME": home + "/config", "XDG_CACHE_HOME": home + "/cache"}
    data = Path(home, "Library/Application Support" if MAC else "data", "local.adib.stash")
    data.mkdir(parents=True)
    (data / "offline").write_text("paused")
    apps = []
    add("https://example.com/")
    assert (data / "library.sqlite").exists(), "The temporary home was not used"
    before = set(processes())
    try:
        apps += [subprocess.Popen([binary], env=env) for _ in range(2)]
        print("Startup of two instances with offline mode kept from the last run")
        assert not watch(20)[0]
        print("Import and retry while offline")
        add("https://example.org/")
        sql("UPDATE links SET stage=0,due=0,tries=0")
        assert not watch(12)[0]
        assert stage("example.com") == stage("example.org") == (0, "")

        print("Back online: the queue drains, which proves the sampling sees requests")
        switch(False)
        seen, _ = watch(60, lambda: stage("example.com")[0] and stage("example.org")[0])
        assert seen, "No request was observed, so the quiet phases prove nothing"
        assert stage("example.com")[0] and stage("example.org")[0]

        print("A page render")
        owed = "UPDATE links SET due=-1,tries=0,thumb='',data=json_remove(data,'$.previewAttempt') WHERE stage>0"
        renderer = "stash-preview" if MAC else "chrom"
        rendering = lambda: any(n.startswith(renderer) for n in owned().values())
        sql(owed)
        seen, _ = watch(40, lambda: not sql("SELECT 1 FROM links WHERE json_extract(data,'$.previewAttempt') IS NULL"))
        web = "com.apple.WebKit.Networking" if MAC else "chrom"
        assert any(n.startswith(web) for n, _ in seen), "The page's own requests were not visible"

        attempts = "SELECT json_extract(data,'$.previewAttempt'),tries,due FROM links"
        print("A website rule during a page render")
        interrupt_render(lambda: sql("INSERT INTO enrichment_rules VALUES('*',1)"))
        time.sleep(3)
        assert sql(attempts) == [(2, 0, 0)] * 2, f"Not withheld by the rule: {sql(attempts)}"
        sql("DELETE FROM enrichment_rules")

        print("Offline during a page render")
        interrupt_render(lambda: switch(True))
        assert sql(attempts) == [(None, 0, -1)] * 2, f"The cancelled render is not queued as before: {sql(attempts)}"
        sql(owed)
        sql("UPDATE links SET stage=0,due=0,tries=0 WHERE url LIKE '%example.org%'")
        time.sleep(2)  # Connections that just closed stay listed for a moment.
        seen, names = watch(12)
        assert not seen and not any(n.startswith(renderer) for n in names)

        print("Online with a website rule")
        add("https://www.iana.org/")
        sql("DELETE FROM links WHERE url NOT LIKE '%iana.org%'")
        sql("INSERT INTO enrichment_rules VALUES('iana.org',2)")
        switch(False)
        assert not watch(12)[0]
        assert stage("www.iana.org")[1] == "rule"
        print("A link that redirects to the limited site")
        add("http://iana.com/")
        watch(30, lambda: sql("SELECT 1 FROM links WHERE url LIKE '%iana.com%' AND stage>0"))
        assert sql("SELECT note,json_extract(data,'$.title') FROM links WHERE url LIKE '%iana.com%'") == [("rule", "")]
        if MAC:
            # The page renderer refuses the redirect by itself too.
            helper = [str(Path(binary).with_name("stash-preview")), "http://iana.com/"]
            for level, limited in ((1, True), (0, False)):
                out = subprocess.check_output(helper, env={**env, "STASH_RULES": json.dumps({"iana.org": level, "*": 0})}, text=True, timeout=90)
                assert (out.strip() == "limited") == limited
        sql("DELETE FROM links WHERE url LIKE '%iana.com%'")
        sql("DELETE FROM enrichment_rules")
        sql("UPDATE links SET stage=0,note='',data=json_remove(data,'$.previewAttempt')")
        print("The same link without the rule")
        assert watch(30, lambda: stage("www.iana.org")[0] > 0)[0]
    finally:
        for app in apps:
            app.kill()
            app.wait()
print("Offline mode and website rules stopped the app's own traffic")
