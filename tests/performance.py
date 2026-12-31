"""Measure storage, the built frontend and, on macOS, app launches with synthetic libraries.

Needs Python Playwright and Chrome. See docs/performance.md. Results are reference
observations: nothing here enforces a threshold.
"""
import argparse
import contextlib
import ctypes
import functools
import http.server
import json
import math
import os
import platform
import shutil
import subprocess
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ["--manifest-path", str(ROOT / "src-tauri/Cargo.toml"), "--locked", "--release",
            "--features", "tauri/custom-protocol"]
APP = "local.adib.stash"


def summary(samples):
    """Median and nearest-rank p95, as in bench.rs."""
    s = sorted(samples)
    rank = lambda p: round(s[math.ceil(p * len(s)) - 1], 3)
    return {"p50": rank(.5), "p95": rank(.95), "max": round(s[-1], 3), "samples": len(s)}


def output(*cmd):
    return subprocess.run(cmd, capture_output=True, text=True).stdout.strip()


def machine():
    mac = platform.system() == "Darwin"
    return {
        "hardware": output("sysctl", "-n", "machdep.cpu.brand_string") if mac else platform.processor(),
        "cpus": os.cpu_count(),
        "memory_bytes": os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES"),
        "os": f"macOS {output('sw_vers', '-productVersion')} ({output('sw_vers', '-buildVersion')})" if mac else platform.platform(),
        "revision": output("git", "-C", str(ROOT), "rev-parse", "HEAD"),
        "modified": bool(output("git", "-C", str(ROOT), "status", "--porcelain", "-uno")),
        "cache": "warm; the OS file cache is never purged",
        "model": None,
        "load_start": os.getloadavg(),
    }


def storage(binary, size, folder):
    env = {**os.environ, "STASH_BENCH_DIR": str(folder), "STASH_BENCH_SIZE": str(size)}
    load = os.getloadavg()
    with open(folder / "bench.log", "w") as log:
        child = subprocess.Popen([binary, "--exact", "bench::library_scale", "--ignored", "--nocapture"],
                                 env=env, stdout=log, stderr=log)
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
    if child.returncode:
        raise RuntimeError((folder / "bench.log").read_text())
    result = json.loads((folder / "storage.json").read_text())
    # Darwin reports bytes, Linux reports KiB.
    result["peak_rss_bytes"] = usage.ru_maxrss * (1 if platform.system() == "Darwin" else 1024)
    result["load"] = load
    return result


# IPC is replaced with a JSON round trip and no storage delay.
MOCK = """
const make = id => ({id, url:'https://example.org/'+id, domain:'example.org', kind:'Website', title:'Title '+id,
  description:'A short synthetic description of the page', summary:'Indexed example', category:'', tags:'other',
  notes:'', collection:'Project '+id%25, favorite:false, date:1700000000000+id, stage:4, state:'ready',
  pictureRevision:1, revision:2});
const rows = Array.from({length:SIZE}, (_,i) => make(SIZE-i));
const picture = seed => {
  const c = document.createElement('canvas'); c.width = 720; c.height = 500;
  const g = c.getContext('2d'); g.fillStyle = `hsl(${seed*45},40%,80%)`; g.fillRect(0,0,720,500);
  g.fillStyle = '#222'; g.font = '13px monospace';
  for (let y=20; y<500; y+=20) g.fillText(Array.from({length:85}, (_,i) => String.fromCharCode(97+(i*seed+y*i)%26)).join(''), 10, y);
  return c.toDataURL('image/jpeg', .8);
};
const pictures = Array.from({length:8}, (_,i) => picture(i+1));
window.fetched = 0;
const answer = (cmd, p) => {
  if (cmd === 'page') {
    const {known, cursor, kind} = p.request;
    const matching = kind === 'Video' ? rows.filter(x => x.id % 10 === 0) : rows;
    const from = cursor ? matching.findIndex(x => x.id === cursor[1]) + 1 : 0;
    const count = cursor ? 48 : Math.max(LOADED, Math.ceil(known.length/48)*48);
    const hits = matching.slice(from, from+count), seen = new Map(known);
    return {ids:hits.map(x => x.id), changed:hits.filter(x => seen.get(x.id) !== x.revision), suggest:null,
      combined:false, selected:null, total:matching.length, size:SIZE, retry:0,
      groups:Array.from({length:25}, (_,i) => ['Project '+i, SIZE/25]),
      cursor:from+hits.length < matching.length ? ['0', hits.at(-1).id] : null};
  }
  if (cmd === 'thumbnails') { fetched += p.keys.length; return p.keys.map(([id], i) => [i, pictures[id%8]]); }
  if (cmd === 'edit') { const x = rows[SIZE-p.id]; Object.assign(x, p.input); x.revision += 2; return null; }
  if (cmd === 'network_mode') return false;
  if (cmd === 'ai_status') return {ready:false, running:false, done:0, total:0, error:''};
  if (cmd.startsWith('plugin:event|')) return 1;
  throw Error(cmd);
};
window.__TAURI_INTERNALS__ = {transformCallback: () => 1,
  invoke: async (cmd, p) => JSON.parse(JSON.stringify(answer(cmd, JSON.parse(JSON.stringify(p ?? {})))))};
"""

SCROLL = """async () => {
  const frame = () => new Promise(requestAnimationFrame), times = [];
  let step = 40, last = await frame();
  const start = scrollY; let furthest = 0;
  for (let i=0; i<600; i++) {
    const before = scrollY;
    scrollBy(0, step);
    if (scrollY === before) step = -step;
    furthest = Math.max(furthest, scrollY - start);
    const now = await frame(); times.push(now-last); last = now;
  }
  return {times, furthest};
}"""

FAVORITE = """async () => {
  const frame = () => new Promise(requestAnimationFrame);
  // A task queued from an animation frame runs after that frame is produced.
  const painted = async () => { await frame(); await new Promise(r => { const c = new MessageChannel(); c.port1.onmessage = r; c.port2.postMessage(0); }); };
  const dom = [], paint = [], settled = [];
  for (let i=0; i<22; i++) {
    const b = document.querySelectorAll('.tools button[aria-pressed]')[i%4];
    // Clicks arrive at any point of a frame.
    await frame(); await new Promise(r => setTimeout(r, i*7%16));
    const old = b.getAttribute('aria-pressed'), start = performance.now();
    const changed = new Promise(r => new MutationObserver((_, o) => { if (b.getAttribute('aria-pressed') !== old) { o.disconnect(); r(performance.now()); } }).observe(b, {attributes:true}));
    b.click();
    const at = await changed; await painted();
    const shown = performance.now();
    while (b.getAttribute('aria-disabled') === 'true') await new Promise(r => setTimeout(r));
    if (b.getAttribute('aria-pressed') === old) throw Error('Favorite was not kept');
    if (i) { dom.push(at-start); paint.push(shown-start); settled.push(performance.now()-start); }
  }
  return {dom, paint, settled};
}"""

PREVIEWS = """async () => {
  const shown = async () => { for (;;) {
    await new Promise(requestAnimationFrame);
    const cards = [...document.querySelectorAll('.windowed .picture')].filter(x => { const r = x.getBoundingClientRect(); return r.bottom > 0 && r.top < innerHeight; });
    if (cards.length && cards.every(x => x.querySelector('img')?.complete)) return;
  } };
  const away = Math.min(document.documentElement.scrollHeight-innerHeight, 3000), times = [];
  scrollTo(0, away); await shown(); scrollTo(0, 0); await shown();
  const before = fetched;
  for (let i=0; i<21; i++) { const start = performance.now(); scrollTo(0, i%2 ? 0 : away); await shown(); times.push(performance.now()-start); }
  return {times, fetched: fetched-before};
}"""

FILTERS = """async size => {
  const frame = () => new Promise(requestAnimationFrame);
  const controls = [...document.querySelectorAll('.filters button')];
  const apply = [], clear = [];
  const measure = async (name, expected) => {
    await frame();
    const start = performance.now();
    controls.find(button => button.textContent.trim() === name).click();
    for (let i = 0; i < 120; i++) {
      await frame();
      if (document.querySelector('.title small')?.textContent === String(expected) &&
          (!expected || document.querySelector('.windowed article'))) return performance.now() - start;
    }
    throw Error('Filter never settled: ' + name);
  };
  scrollTo(0, 0);
  for (let i = 0; i < 12; i++) {
    const filtered = await measure('Videos', Math.floor(size / 10));
    const reset = await measure('All', size);
    if (i >= 2) {
      apply.push(filtered);
      clear.push(reset);
    }
  }
  return {apply, clear};
}"""


def frontend(size):
    from playwright.sync_api import sync_playwright

    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(
        ("127.0.0.1", 0), functools.partial(Quiet, directory=str(ROOT / "dist")))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    result = {}
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="chrome", headless=True)
        result["browser"] = "Chrome " + browser.version + " headless"
        # The app loads 48 cards at a time. "all_loaded" is the state after Show more was used to the end.
        for name, loaded in [("first_page", 48), ("all_loaded", size)]:
            page = browser.new_page(viewport={"width": 1340, "height": 860})
            page.set_default_timeout(120000)
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.add_init_script(MOCK.replace("SIZE", str(size)).replace("LOADED", str(loaded)))
            load = os.getloadavg()
            page.goto(f"http://127.0.0.1:{server.server_port}")
            page.locator(".windowed article").first.wait_for()
            previews = page.evaluate(PREVIEWS)
            favorite = page.evaluate(FAVORITE)
            scroll = page.evaluate(SCROLL)
            filters = page.evaluate(FILTERS, size)
            if errors:
                raise RuntimeError(errors)
            result[name] = {
                "load": load,
                "scroll_frame_ms": summary(scroll["times"]),
                "scroll_frames_over_25ms": sum(t > 25 for t in scroll["times"]),
                "scroll_distance_px": scroll["furthest"],
                "favorite_dom_ms": summary(favorite["dom"]),
                "favorite_painted_ms": summary(favorite["paint"]),
                "favorite_settled_ms": summary(favorite["settled"]),
                "cached_previews_ms": summary(previews["times"]),
                "cached_previews_fetched": previews["fetched"],
                "apply_kind_filter_ms": summary(filters["apply"]),
                "clear_kind_filter_ms": summary(filters["clear"]),
            }
            page.close()
        browser.close()
    server.shutdown()
    return result


def webkit():
    rows = [x.split(None, 1) for x in output("ps", "-axo", "pid=,comm=").splitlines()]
    return {int(pid): Path(name).name for pid, name in rows if "com.apple.WebKit." in name}


def cpu_seconds(pids):
    total = 0
    for t in output("ps", "-o", "time=", "-p", ",".join(map(str, pids))).split():
        parts = t.replace("-", ":").split(":")
        total += sum(float(x) * 60 ** i for i, x in enumerate(reversed(parts)))
    return total


def footprint(pid):
    """What Activity Monitor calls memory. Unlike RSS it leaves out shared pages."""
    text = output("/usr/bin/top", "-l", "1", "-stats", "mem", "-pid", str(pid)).splitlines()[-1].strip("+- ")
    return int(text[:-1]) * 1024 ** " KMG".index(text[-1])


@contextlib.contextmanager
def clean_preferences():
    """cfprefsd ignores the temporary home. WebKit records one key under the binary's name,
    not the installed app's identifier. Remove that domain unless it already existed."""
    file = Path.home() / "Library/Preferences/stash.plist"
    existed = file.exists()
    try:
        yield
    finally:
        if not existed:
            output("defaults", "delete", "stash")
            time.sleep(1)
            file.unlink(missing_ok=True)


@clean_preferences()
def launch(binary, library, runs, idle):
    """Start the app with a temporary home. macOS only.

    platform::root() follows HOME. As a second guard the sandbox denies the real
    library, so a mistake fails the run instead of touching it.
    """
    real = Path.home() / "Library"
    denied = [real / "Application Support" / APP, real / "WebKit" / APP, real / "Caches" / APP]
    profile = "(version 1)(allow default)(deny file* " + " ".join(f'(subpath "{x}")' for x in denied) + ")"
    times, result = [], {}
    with tempfile.TemporaryDirectory() as home:
        home = os.path.realpath(home)
        data = Path(home) / "Library/Application Support" / APP
        data.mkdir(parents=True)
        shutil.copyfile(library, data / "library.sqlite")
        marker = data / "offline"  # No network, and rewritten once the mounted UI reaches the backend.
        env = {"HOME": home, "CFFIXED_USER_HOME": home, "PATH": "/usr/bin:/bin", "TMPDIR": tempfile.gettempdir()}
        for run in range(runs + 1):
            marker.write_text("paused")
            os.utime(marker, (1, 1))
            before = webkit()
            load = os.getloadavg()
            start = time.perf_counter()
            app = subprocess.Popen(["/usr/bin/sandbox-exec", "-p", profile, str(binary)], env=env,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            try:
                while marker.stat().st_mtime == 1:
                    if app.poll() is not None or time.perf_counter() - start > 60:
                        raise RuntimeError(f"The app did not start: {app.returncode}")
                    time.sleep(.001)
                times.append((time.perf_counter() - start) * 1000)
                if run == runs:
                    time.sleep(15)
                    helpers = {k: v for k, v in webkit().items() if k not in before}
                    pids = [app.pid, *helpers]
                    used, at = cpu_seconds(pids), time.perf_counter()
                    time.sleep(idle)
                    elapsed = time.perf_counter() - at
                    result["idle_cpu_percent"] = round((cpu_seconds(pids) - used) / elapsed * 100, 3)
                    result["idle_seconds"] = round(elapsed, 1)
                    rss = [int(x) * 1024 for x in output("ps", "-o", "rss=", "-p", ",".join(map(str, pids))).split()]
                    result["rss_bytes"] = {"app": rss[0], "total_with_webkit": sum(rss)}
                    result["footprint_bytes"] = {"app": footprint(app.pid), "total_with_webkit": sum(map(footprint, pids))}
                    result["webkit_processes"] = sorted(helpers.values())
                else:
                    time.sleep(1)
            finally:
                app.kill()
                app.wait()
            time.sleep(1)
        result.update(load=load, first_launch_ms=round(times[0], 1), warm_launch_ms=summary(times[1:]))
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--sizes", type=int, nargs="+", default=[100, 1000, 10_000, 50_000, 100_000])
    parser.add_argument("--app", type=Path, help="release binary to launch with temporary libraries (macOS)")
    parser.add_argument("--app-sizes", type=int, nargs="+", default=[10_000, 100_000])
    args = parser.parse_args()
    assert summary(range(1, 22)) == {"p50": 11, "p95": 20, "max": 21, "samples": 21}
    if args.app and platform.system() != "Darwin":
        parser.error("--app needs macOS")

    build = subprocess.run(["cargo", "test", "-j", "4", *MANIFEST, "--no-run", "--message-format=json"],
                           stdout=subprocess.PIPE, text=True, check=True).stdout
    binary = [m["executable"] for m in map(json.loads, build.splitlines()) if m.get("executable")][-1]
    report = {"machine": machine(), "sizes": {}}
    for size in args.sizes:
        with tempfile.TemporaryDirectory() as folder:
            entry = report["sizes"][size] = {"storage": storage(binary, size, Path(folder))}
            if args.app and size in args.app_sizes:
                entry["app"] = launch(args.app.resolve(), Path(folder) / "library.sqlite", 10, 30)
        entry["frontend"] = frontend(size)
        print(size, json.dumps(entry), flush=True)
        report["machine"]["load_end"] = os.getloadavg()
        args.output.write_text(json.dumps(report, indent=1) + "\n")
