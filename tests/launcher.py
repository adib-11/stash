"""Run after npm run build with Python Playwright and Chrome. No real IPC or clipboard.

Pass webkit to use Playwright WebKit, the engine family of the macOS and Linux apps."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sys
from threading import Thread

from playwright.sync_api import sync_playwright


MOCK = """
window.calls = [];
window.registrations = [];
if (localStorage.getItem("launchKey") === null) localStorage.launchKey = "J";

window.clip = 'https://example.org/clipboard';
Object.defineProperty(navigator, 'clipboard', {value: {
  async readText() {
    if (window.denyClipboard) throw Error("Clipboard permission denied");
    if (window.deferClipboard) return new Promise(resolve => window.finishPaste = resolve);
    return clip;
  },
  async writeText(value) { window.clip = value; }
}});
const rows = Array.from({length:48}, (_,i) => ({
  id:i+1, title:'Item '+(i+1), url:'https://example.org/'+(i+1),
  domain:'example.org', kind:'Website', date:1770000000, stage:4,
  pictureRevision:0, favorite:false, revision:1, state:"",
  facts:['Stars · 90597', 'License · MIT License', 'README · '+'words '.repeat(20), 'Language · Rust', 'By Ada']
}));
let shown = rows;
window.queue = {limit:4, maximum:12, metadata:3, renders:1, total:10,
  paused:false, offline:false, onBattery:false, batteryPause:false};
window.__TAURI_INTERNALS__ = {
  transformCallback(callback){ return callback; },
  async invoke(cmd,args) {
    if (cmd === 'plugin:event|listen' && args.event === 'quick-search') window.summon = args.handler;
    if (cmd === 'ai_status') return {ready:true,running:false};
    if (cmd === 'network_mode') return false;
    if (cmd === 'enrichment_rules') return [];
    if (cmd === 'site_limit') return 0;
    if (cmd === 'preview_queue') {
      if (args.value === 7) throw Error('Settings are read-only');
      if (args.value) queue.limit = args.value;
      if ('paused' in args) queue.paused = args.paused;
      if ('battery' in args) queue.batteryPause = args.battery;
      return {...queue};
    }
    if (cmd === 'quick_search') return shown.slice(0,8);
    if (cmd === 'page') return {
      ids:shown.map(x => x.id), total:shown.length, groups:[['Design',1]], size:shown.length,
      retry:0, cursor:null, changed:shown
    };
    if (cmd === 'organize') {
      calls.push(args);
      if (args.action === 'trash') shown = rows.filter(x => !args.ids.includes(x.id));
      if (args.action === 'undo') shown = rows;
    }
    if (cmd === 'visit') calls.push(args);
    if (cmd === 'launcher_key') {
      registrations.push(args.key);
      if (args.key === 'U') throw Error('Shortcut unavailable');
      if (window.failOff && !args.key) throw Error('Cannot release shortcut');
    }
    if (cmd === 'suggestions') return [];
    return 1;
  }
};
"""


def exercise(page):
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.set_default_timeout(4000)
    page.add_init_script(MOCK)
    page.goto(f"http://127.0.0.1:{server.server_port}")
    press = page.keyboard.press
    card = page.locator(".card").first
    card.focus()

    def launch():
        press("Control+Shift+p")
        page.wait_for_selector("#quick-0")
        page.wait_for_selector('input[role="combobox"]:focus')

    def choose(label):
        for _ in range(12):
            press("Tab")
            if page.evaluate("document.activeElement.textContent.trim()") == label:
                press("Enter")
                return
        raise AssertionError(f"Cannot reach {label} by keyboard")

    def restored():
        page.wait_for_selector('[data-resource-id="1"] .card:focus')

    # Short facts share one line, because every row has the same fixed height.
    source = card.locator(".source span")
    assert source.inner_text() == "example.org · Stars · 90597 · License · MIT License · Language · Rust"
    assert source.bounding_box()["height"] < 24
    assert page.evaluate("registrations") == ["J"]
    page.evaluate("window.summon({payload:'L'})")
    assert not page.locator('dialog').is_visible()
    page.evaluate("window.summon({payload:'J'})")
    page.wait_for_selector("#quick-0")
    page.evaluate("window.scrollTo(0, document.body.scrollHeight)")
    page.wait_for_selector('[data-resource-id="48"]')
    assert card.get_attribute("aria-label").startswith("Inspect Item 1,")
    press("Escape")
    restored()
    page.evaluate("window.scrollTo(0, 0)")

    launch()
    press("ArrowUp")
    press("Control+Enter")
    assert page.evaluate("calls.at(-1).id") == 8
    press("ArrowDown")
    press("ArrowDown")
    press("Enter")
    page.wait_for_selector('dialog[aria-label="Resource"]')
    press("Escape")
    restored()

    for label, expected in [("Copy URL", "https://example.org/2"),
                            ("Copy Markdown", "[Item 2](<https://example.org/2>)")]:
        launch()
        press("ArrowDown")
        choose(label)
        restored()
        assert page.evaluate("clip") == expected

    for label, action, value in [("Add tags", "tags", "design, বাংলা"),
                                 ("Collection", "collection", "New project"),
                                 ("Favorite", "favorite", "true")]:
        launch()
        press("ArrowDown")
        choose(label)
        if action != "favorite":
            page.wait_for_selector("dialog input:focus")
            page.keyboard.type(value)
            press("Enter")
        restored()
        assert page.evaluate("calls.at(-1)") == {"action": action, "value": value, "ids": [2]}

    launch()
    choose("Edit")
    page.wait_for_selector('dialog[aria-label="Edit resource"] input:focus')
    page.keyboard.insert_text("Untouched draft")
    page.evaluate("window.summon({payload:'J'})")
    assert "Untouched draft" in page.locator("dialog input:focus").input_value()
    press("Escape")
    restored()
    launch()
    choose("Move to Trash")
    assert page.evaluate("calls.at(-1).action") == "favorite"
    choose("Move to Trash")
    page.wait_for_selector('[aria-label="Search library"]:focus')
    assert page.evaluate("calls.at(-1).action") == "trash"
    launch()
    choose("Undo")
    page.wait_for_selector('[data-resource-id="1"] .card')
    assert page.evaluate("calls.at(-1).action") == "undo"

    launch()
    press("Control+n")
    page.wait_for_selector("dialog textarea:focus")
    press("Escape")
    launch()
    press("Control+k")
    page.wait_for_selector('[aria-label="Search library"]:focus')
    launch()
    page.evaluate("window.clip='https://example.org/pasted'")
    choose("Paste links")
    assert page.locator("dialog textarea:focus").input_value() == "https://example.org/pasted"
    press("Escape")
    # A late clipboard response must never populate a different launcher session.
    launch()
    page.evaluate("window.deferClipboard = true")
    choose("Paste links")
    page.wait_for_function("window.finishPaste !== undefined")
    press("Escape")
    launch()
    page.evaluate("window.finishPaste('https://example.org/stale')")
    page.wait_for_selector('input[role="combobox"]:focus')
    assert page.locator('dialog').get_attribute('aria-label') == 'Quick search'
    page.evaluate("window.denyClipboard = true")
    choose("Paste links")
    page.get_by_role("alert").wait_for()
    assert page.locator("dialog textarea:focus").input_value() == ""
    press("Escape")
    page.get_by_title("Library settings").click()
    page.get_by_text("Shortcuts and saved searches").click()
    for key in ["J", "U"]:
        page.locator("dialog button").filter(has_text="Shift+" + key).click()
    page.get_by_role("alert").wait_for()
    assert page.evaluate("localStorage.launchKey") == "J"
    off = page.get_by_text("Off", exact=True)
    page.evaluate("window.failOff = true")
    off.click()
    page.get_by_text("Cannot release shortcut", exact=False).wait_for()
    assert page.evaluate("localStorage.launchKey") == "J"
    page.evaluate("window.failOff = false")
    off.click()
    page.wait_for_function("localStorage.launchKey === ''")
    press("Escape")
    page.evaluate("window.summon({payload:'J'})")
    assert not page.locator("dialog").is_visible()
    page.reload()
    page.wait_for_function("!!window.summon")
    card.focus()
    assert page.evaluate("registrations") == []
    page.evaluate("window.summon({payload:'J'})")
    assert not page.locator("dialog").is_visible()
    launch()
    press("Escape")
    restored()

    page.get_by_title("Library settings").click()
    page.get_by_text("Network access ·").click()
    previews = page.get_by_role("region", name="Background previews")
    says = lambda text: previews.get_by_role("status").filter(has_text=text).wait_for()
    says("Getting previews.")
    bar = previews.get_by_role("progressbar", name="Finished previews")
    assert bar.evaluate("p => [p.value, p.max]") == [6, 10]
    toggle = previews.get_by_role("button", name="Pause previews")
    toggle.focus()
    press("Enter")
    says("Previews are paused.")
    page.wait_for_selector("button:focus >> text=Resume previews")
    press("Enter")
    says("Getting previews.")
    pages = previews.get_by_label("Simultaneous page downloads")
    pages.select_option("8")
    page.wait_for_function("queue.limit === 8 && !queue.paused")
    page.evaluate("queue.onBattery = true")
    says("pages load one at a time")
    previews.get_by_label("Pause on battery power").check()
    says("paused on battery power")
    page.evaluate("Object.assign(queue, {onBattery:false, offline:true})")
    says("wait until network access resumes")
    page.evaluate("Object.assign(queue, {offline:false, metadata:0, renders:0})")
    says("All previews are finished.")
    assert bar.count() == 0
    pages.select_option("7")
    previews.get_by_role("alert").filter(has_text="read-only").wait_for()
    assert pages.input_value() == "8"
    assert not errors, errors


dist = Path(__file__).resolve().parents[1] / "dist"
with ThreadingHTTPServer(("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=str(dist))) as server:
    Thread(target=server.serve_forever, daemon=True).start()
    with sync_playwright() as playback:
        browser = playback.webkit.launch() if "webkit" in sys.argv else playback.chromium.launch(channel="chrome", headless=True)
        exercise(browser.new_page())
        browser.close()
    server.shutdown()
print("Quick search actions, focus, paste, conflict, disable and preview controls passed")
