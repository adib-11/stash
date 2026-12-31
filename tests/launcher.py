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
    if (cmd === 'page' && args.request.query === 'orhcids') {
      const request=args.request;
      window.searchCalls.push(request);
      if (request.semantic) await new Promise(resolve => {window.releaseMeaning=resolve});
      return {ids:request.semantic ? [2,1] : [1], total:request.semantic ? 2 : 1, loaded:1,
        changed:request.semantic ? [rows[1]] : [{...rows[0],evidence:'Title · Orchids'}],
        suggest:'orchids',combined:request.semantic,groups:[],size:shown.length,retry:0,cursor:null};
    }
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


def research(page):
    page.set_default_timeout(5000)
    page.add_init_script(MOCK.replace("ready:true,running:false", "ready:true,running:false,researchModel:true") + """
    const before = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd,args) => {
      if(cmd !== 'research') return before(cmd,args);
      window.question = args;
      return {sources:[{...rows[0], excerpt:'Cost 10.50.', field:'Notes'}],
              draft:{answer:'It cost 10.50.',sources:[1]}};
    };
    """)
    page.goto(f"http://127.0.0.1:{server.server_port}")
    button = lambda name: page.get_by_role("button", name=name, exact=True)
    button("Select").click()
    button("Select Item 1, example.org").click()
    button("Ask selected").click()
    page.get_by_label("Question", exact=True).fill("Cost?")
    mode = page.get_by_label("Answer mode")
    assert mode.input_value() == "none"
    mode.select_option("research")
    button("Find evidence").click()
    button("[1]").click()
    assert page.evaluate("window.question.custom && window.question.ids.join() === '1'")
    assert page.evaluate("document.activeElement.id") == "source-1"
    mode.select_option("none")
    assert not page.get_by_text("Generated answer").count()
    page.close()


def offline_reader(page):
    page.set_default_timeout(5000)
    page.add_init_script(MOCK + """
    rows[0].readerKey = "saved";
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === "network_mode") return true;
      if (cmd === "reader_page") {
        if (args.page > 2) throw Error("Page unavailable");
        return "data:image/jpeg;base64,/9j/2Q==";
      }
      if (cmd === "reader_view") return {used:100, mib:128, versions:[
        {id:1, captured:1, pinned:false, bytes:100, snapshot:"abc", images:[],
         text:'Archived <img src="https://example.org/missing" onerror="window.injected=true">'},
        {id:2, captured:2, pinned:true, bytes:150, snapshot:"pdf", images:[], text:"PDF", fileKind:"pdf"}]};
      return invoke(cmd,args);
    };
    """)
    page.goto(f"http://127.0.0.1:{server.server_port}")
    page.locator('[data-resource-id="1"]').hover()
    page.get_by_role("button", name="Open saved copy Item 1", exact=True).click()
    article = page.locator("dialog article")
    article.wait_for()
    assert "<img src=" in article.text_content()
    assert not article.locator("img").count()
    assert not page.evaluate("window.injected || calls.length")
    page.get_by_text("Remove version", exact=True).click()
    page.get_by_text("This frees 100 bytes", exact=False).wait_for()
    page.locator("dialog select").select_option(index=1)
    page.get_by_alt_text("Archived PDF page 1").wait_for()
    page.get_by_role("button", name="Next", exact=True).click()
    page.get_by_alt_text("Archived PDF page 2").wait_for()
    page.get_by_role("button", name="Next", exact=True).click()
    page.get_by_text("Page unavailable").wait_for()
    page.get_by_alt_text("Archived PDF page 2").wait_for()
    assert not page.locator("dialog iframe, dialog object, dialog embed").count()
    page.close()


def updates(page):
    page.set_default_timeout(5000)
    page.add_init_script(MOCK + """
    const baseInvoke = window.__TAURI_INTERNALS__.invoke;
    window.updateChecks = 0;
    window.releaseVersion = '0.7.1';
    window.installCount = 0;
    window.__TAURI_INTERNALS__.unregisterCallback = () => {};
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === 'network_mode') return window.offline ?? false;
      if (cmd === 'check_app_update') {
        ++updateChecks;
        if (window.updateFails) throw Error('Unavailable');
        if (window.updateCurrent) return {status:'current', version:'0.7.0'};
        return {status:'available', version:releaseVersion, bytes:9000000, installable: !!window.signedUpdate,
          notes:'<img src="https://example.org/must-not-load"> Release notes'};
      }
      if (cmd === 'restart_after_update') { window.restarted = true; return; }
      if (cmd === 'install_app_update') {
        ++installCount;
        if (args.version !== releaseVersion) throw Error('Wrong version');
        args.progress.id({index:0, message:{received:2500, total:9000000}});
        await new Promise((resolve, reject) => {
          window.finishInstall = ok => {
            args.progress.id({index:1, end:true});
            if (ok) resolve();
            else reject(Error('Invalid signature'));
          };
        });
        return;
      }
      if (cmd === 'open_app_release') { window.openedRelease = args.version; return; }
      return baseInvoke(cmd, args);
    };
    """)
    page.goto(f"http://127.0.0.1:{server.server_port}")
    button = lambda name: page.get_by_role("button", name=name, exact=True)
    badge = button("Desktop update available")
    badge.click()
    panel = page.get_by_role("dialog")
    panel.get_by_text("Installer size 9 MB.", exact=False).wait_for()
    panel.get_by_text("Release notes", exact=True).click()
    panel.get_by_text('<img src="https://example.org/must-not-load"> Release notes', exact=True).wait_for()
    assert not panel.locator("img").count()
    assert button("Download and install").count() == 0
    button("View release on GitHub").click()
    assert page.evaluate("openedRelease") == "0.7.1"
    button("Skip This Version").click()
    assert page.evaluate("localStorage.skippedUpdate") == "0.7.1"
    badge.wait_for(state="hidden")
    page.reload()
    page.wait_for_function("updateChecks === 1")
    badge.wait_for(state="hidden")
    button("Library settings").click()
    button("Check for Updates…").click()
    panel.get_by_text("Stash 0.7.1 is available.", exact=False).wait_for()
    button("Remind Me Later").click()
    assert page.evaluate("localStorage.getItem('skippedUpdate')") is None
    assert page.evaluate("Number(localStorage.updateReminderAt) > Date.now()")
    button("Library settings").click()
    page.evaluate("updateFails = true")
    button("Check for Updates…").click()
    panel.get_by_text("Could not check GitHub for updates.", exact=False).wait_for()
    page.evaluate("updateFails = false; updateCurrent = true")
    button("Check now").click()
    panel.get_by_text("Stash 0.7.0 is up to date.").wait_for()
    panel.get_by_label("Check for updates automatically").uncheck()
    page.reload()
    button("Library settings").wait_for()
    assert page.evaluate("updateChecks === 0")
    page.evaluate("signedUpdate = true")
    button("Library settings").click()
    button("Check for Updates…").click()
    install = button("Download and install")
    install.click()
    indicator = panel.get_by_role("progressbar", name="Update download progress")
    assert indicator.get_attribute("value") == "2500"
    assert install.is_disabled()
    page.evaluate("finishInstall(false)")
    panel.get_by_text("Could not install the verified update.", exact=False).wait_for()
    install.click()
    page.wait_for_function("installCount === 2")
    page.evaluate("finishInstall(true)")
    button("Restart Stash").click()
    page.wait_for_function("window.restarted")
    page.evaluate("localStorage.clear()")
    page.add_init_script("window.signedUpdate = true;")
    page.reload()
    prompt = page.get_by_role("region", name="Stash update")
    prompt.wait_for()
    assert not page.evaluate("document.activeElement.closest('.update-prompt') !== null")
    assert page.evaluate("installCount === 0")
    prompt.get_by_text("Remind me later").click()
    prompt.wait_for(state="hidden")
    page.reload()
    page.wait_for_function("updateChecks === 1")
    assert not prompt.count()
    page.evaluate("localStorage.removeItem('updateReminderAt')")
    page.reload()
    prompt.get_by_text("Download and install").click()
    page.wait_for_function("installCount === 1 && !!window.finishInstall")
    assert not page.evaluate("window.openedRelease")
    page.evaluate("finishInstall(true)")
    button("Restart Stash").wait_for()
    page.add_init_script("window.offline = true;")
    page.reload()
    button("Library settings").click()
    button("Check for Updates…").click()
    panel.get_by_text("Stash is offline.", exact=False).wait_for()
    assert page.evaluate("updateChecks === 0")
    page.close()


def private_collections(page):
    page.set_default_timeout(5000)
    page.add_init_script(MOCK + """
    const normal = window.__TAURI_INTERNALS__.invoke;
    window.leaks = [];
    let file;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === "private_status") return !!file;
      if (cmd === "private_open" || cmd === "private_save") {
        if (args.passphrase !== "confidential test") throw "Wrong passphrase.";
        if (cmd === "private_open") return file;
        if (args.revision !== (file?.revision ?? "")) throw "Conflict";
        file = {revision: String(Number(args.revision) + 1), items: args.items};
        return file.revision;
      }
      if (JSON.stringify(args ?? {}).includes("confidential")) leaks.push(cmd);
      return normal(cmd,args);
    };
    """)
    requests = []
    page.on("request", lambda req: requests.append(req.url))
    page.goto(f"http://127.0.0.1:{server.server_port}")
    button = lambda name: page.get_by_role("button", name=name, exact=True)
    field = lambda name: page.locator("dialog").get_by_label(name, exact=True)
    button("Library settings").click()
    button("Private collections").click()
    field("Passphrase (at least 12 characters)").fill("confidential test")
    field("Confirm passphrase").fill("confidential test")
    button("Create private collections").click()
    button("Add private link").click()
    field("Collection").fill("confidential collection")
    field("URL").fill("https://confidential.invalid")
    button("Save private link").click()
    button("Edit").click()
    field("Notes").fill("confidential note")
    button("Save private link").click()
    field("Search private links").fill("absent")
    page.get_by_text("No matching links.").wait_for()
    field("Search private links").fill("confidential note")
    button("Copy URL").click()
    assert page.evaluate("clip") == "https://confidential.invalid"
    button("Lock").click()
    assert "confidential" not in page.content()
    button("Library settings").click()
    button("Private collections").click()
    field("Passphrase").fill("confidential test")
    button("Unlock").click()
    page.get_by_text("confidential note", exact=True).wait_for()
    button("Remove").click()
    button("Cancel").click()
    button("Remove").click()
    button("Remove permanently").click()
    page.get_by_text("0 private links").wait_for()
    page.keyboard.press("Escape")
    assert not page.evaluate("leaks.length || JSON.stringify(localStorage).includes('confidential')")
    assert not any("confidential" in url for url in requests)
    page.close()


def protected_preferences(page):
    page.set_default_timeout(5000)
    page.add_init_script(MOCK + """
    window.isTauri = true;
    window.saved = {};
    localStorage.savedSearches = '[{"query":"profile","semantic":false}]';
    const normal = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === "lock_and_quit") { window.lockRequested = true; return; }
      if (cmd === "protected_preferences") {
        if (location.hash === "#unavailable") throw Error("Unavailable");
        return {};
      }
      if (cmd === "save_protected_preference") {
        saved[args.key] = args.value;
        return;
      }
      return normal(cmd,args);
    };
    """)
    page.goto(f"http://127.0.0.1:{server.server_port}")
    page.get_by_label("Search library", exact=True).fill("personal")
    page.get_by_role("button", name="Save query", exact=True).click()
    page.wait_for_function("saved.savedSearches")
    assert page.evaluate("JSON.parse(saved.savedSearches)") == [{"query":"personal","semantic":False}]
    assert page.evaluate("JSON.parse(localStorage.savedSearches)[0].query") == "profile"
    assert page.evaluate("registrations.length") == 0
    page.get_by_title("Library settings", exact=True).click()
    page.get_by_text("Lock and quit…", exact=True).click()
    page.get_by_text("Cancel", exact=True).click()
    assert not page.evaluate("window.lockRequested")
    page.get_by_text("Lock and quit…", exact=True).click()
    page.get_by_text("Lock volume and quit", exact=True).click()
    page.wait_for_function("window.lockRequested")
    page.evaluate('location.hash = "unavailable"')
    page.reload()
    page.get_by_role("alert").filter(has_text="could not load").wait_for()
    assert page.get_by_label("Search library", exact=True).count() == 0
    page.close()


def exercise(page):
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.set_default_timeout(4000)
    page.add_init_script(MOCK)
    page.goto(f"http://127.0.0.1:{server.server_port}")
    press = page.keyboard.press
    card = page.locator(".card").first
    card.focus()

    # Keyword results are usable before the model finishes. Reranking must
    # preserve the focused card even when a similar result comes first.
    page.evaluate("window.searchCalls=[]")
    page.get_by_title("Search by meaning",exact=True).click()
    search = page.get_by_label("Search library",exact=True)
    search.fill("orhcids")
    page.wait_for_function("!!window.releaseMeaning")
    page.get_by_text("Title · Orchids",exact=True).wait_for()
    focused = page.locator('[data-resource-id="1"] .card')
    focused.focus()
    assert page.evaluate("searchCalls.map(r=>[r.semantic,r.loaded])") == [[False,0],[True,1]]
    page.evaluate("releaseMeaning()")
    page.get_by_text("Keyword and meaning",exact=True).wait_for()
    assert focused.evaluate("e=>document.activeElement===e")
    assert card.evaluate("e=>e.closest('article').dataset.resourceId") == "2"
    page.get_by_role("button", name="Search for “orchids”").click()
    assert search.input_value()=="orchids"
    page.get_by_title("Return to keyword search",exact=True).click()
    page.get_by_title("Clear search",exact=True).click()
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


# A 400-card library, so paging and windowing are both in use.
LIBRARY = """
window.requests = []; window.on = {}; window.fail = {}; window.held = {}; window.empty = false;
window.projects = [["Design", 20], ["Design / References", 15], ["Design / Work", 5]];
const pixel = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
const rows = Array.from({length:400}, (_,i) => ({
  id:i+1, title:'Item '+(i+1)+(i%3 ? '' : ' with a title that needs more than one line'), url:'https://site'+i%2+'.org/'+(i+1),
  domain:'site'+i%2+'.org', kind:'Website', date:1770000000, stage:4, pictureRevision:i%2, favorite:false, revision:1,
  state:'', summary:'What this page says. '.repeat(i%5), collection:i%4 ? 'Design' : ''
}));
window.edit = (id, change) => { rows[id-1] = {...rows[id-1], ...change, revision:rows[id-1].revision+1}; on.changed(); };
window.__TAURI_INTERNALS__ = {
  transformCallback: callback => callback,
  async invoke(cmd, args={}) {
    if (cmd === 'plugin:event|listen') { on[args.event] = args.handler; return 1; }
    if (held[cmd]) await new Promise(done => held[cmd] = done);
    if (fail[cmd]) throw fail[cmd];
    if (cmd === 'ai_status') return {ready:true, running:false};
    if (cmd === 'network_mode') return false;
    if (cmd === 'collections') return {projects, smart: []};
    if (cmd === 'thumbnails') return args.keys.map((_,i) => [i, pixel]);
    if (cmd === 'icons') return args.domains.filter(x => x === 'site1.org').map(x => [x, pixel]);
    if (cmd === 'suggestions') return [];
    if (cmd === 'add') {
      rows.unshift({...rows[0], id:1000, title:'', url:args.input.url, domain:'new.org', pictureRevision:0, summary:'', state:'working'});
      return {saved:1, duplicates:0, rejected:[]};
    }
    if (cmd !== 'page') return 1;
    const {query, cursor, known, kind} = args.request, start = cursor?.[1] ?? 0;
    requests.push(args.request);
    const all = empty || query.includes('zzz') ? [] : rows.filter(x => (kind === 'All' || x.kind === kind) &&
      (!query.includes('no:collection') || !x.collection));
    const count = cursor ? 48 : Math.max(48, Math.ceil(known.length/48)*48), page = all.slice(start, start+count);
    return {ids:page.map(x => x.id), changed:page, total:all.length, size:empty ? 0 : 400, groups:[['Design',300],['Research',50],['Travel'.repeat(50),45],['Work',5]], retry:0,
      cursor:start+count < all.length ? ['', start+count] : null, selected:rows.find(x => x.id === args.request.selected)};
  }
};
"""


def contrast(target):
    """WCAG contrast against the nearest solid surface."""
    return target.evaluate("""e => {
      const light = color => { const [r,g,b] = color.match(/[\\d.]+/g).map(x => (x/=255) <= .04045 ? x/12.92 : ((x+.055)/1.055)**2.4);
        return .2126*r + .7152*g + .0722*b; };
      const surface = e.closest(".group, main") || document.body;
      const a = light(getComputedStyle(e).color), b = light(getComputedStyle(surface).backgroundColor);
      return (Math.max(a,b)+.05) / (Math.min(a,b)+.05); }""")


def layouts(browser, theme):
    errors = []
    context = browser.new_context(viewport={"width": 1340, "height": 860})

    def load(**stored):
        page = context.new_page()
        page.set_default_timeout(4000)
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.goto(f"http://127.0.0.1:{server.server_port}/assets/")
        page.evaluate("stored => { localStorage.clear(); Object.assign(localStorage, stored); }", {"theme": theme, **stored})
        page.add_init_script(LIBRARY)
        page.goto(f"http://127.0.0.1:{server.server_port}")
        page.wait_for_selector('[data-resource-id="1"]')
        return page

    def focused(page):
        return page.evaluate("Number(document.activeElement.closest('[data-resource-id]')?.dataset.resourceId)")

    def arrive(page, number):
        page.wait_for_function("id => Number(document.activeElement.closest('[data-resource-id]')?.dataset.resourceId) === id", arg=number)

    def windowed(page):
        assert page.locator(".windowed article").count() < 90, "Too many cards are in the page"

    # The library shows a bounded set of shortcuts. Search goes straight to results.
    page = load()
    assert page.locator(".overview .group").count() == 3
    assert page.locator(".windowed.list").is_visible()
    page.set_viewport_size({"width": 370, "height": 275})
    page.wait_for_function("document.documentElement.scrollWidth === innerWidth")
    for group in page.locator(".overview .group").all():
        assert contrast(group) >= 4.5
        assert group.evaluate("""e => e.querySelector("span").getBoundingClientRect().bottom <
          e.querySelector(".artwork").getBoundingClientRect().top""")
    page.locator(".overview .group").first.press("Enter")
    page.get_by_role("heading", name="Design", exact=True).wait_for()
    page.get_by_role("button", name="Library", exact=True).click()
    page.locator(".overview").wait_for()
    page.get_by_label("Search library").fill("Item")
    page.wait_for_function("requests.at(-1).query === 'Item' && !document.querySelector('.overview')")
    more = page.locator('[data-resource-id="1"] [aria-label^="More actions"]')
    more.press("Enter")
    page.wait_for_selector('dialog[aria-label="Link actions"]')
    page.keyboard.press("Escape")
    page.wait_for_selector('[data-resource-id="1"] [aria-label^="More actions"]:focus')
    page.close()

    heights = {}
    for view in ["grid", "list", "masonry"]:
        for density in ["comfortable", "compact"]:
            page = load(view=view, density=density)
            press = page.keyboard.press
            card = lambda number: page.locator(f'[data-resource-id="{number}"] .card')
            name = f"{view} {density} {theme}"
            assert page.evaluate("document.documentElement.classList.contains('dark')") == (theme == "dark")
            # Cards never overlap or cut off their text.
            boxes = page.locator(".windowed article").evaluate_all(
                "all => all.map(e => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]; })")
            for i, a in enumerate(boxes):
                for b in boxes[i + 1:]:
                    assert a[2] <= b[0] + 1 or b[2] <= a[0] + 1 or a[3] <= b[1] + 1 or b[3] <= a[1] + 1, (name, a, b)
            cut = page.locator(".windowed .body").evaluate_all("all => all.filter(e => e.scrollHeight > e.clientHeight + 1).length")
            assert not cut, f"{name}: {cut} cards cut off their text"
            heights[view, density] = boxes[0][3] - boxes[0][1]

            card(1).focus()
            press("ArrowRight")
            arrive(page, 2)
            press("ArrowLeft")
            left = card(1).bounding_box()["x"]
            press("ArrowDown")
            page.wait_for_function("!document.activeElement.closest('[data-resource-id=\"1\"]')")
            below = focused(page)
            assert below > 1 and abs(card(below).bounding_box()["x"] - left) < 1, (name, below)
            press("ArrowUp")
            arrive(page, 1)
            press("End")
            arrive(page, 48)
            press("ArrowRight")
            page.wait_for_function("document.activeElement.closest('[data-resource-id=\"49\"]')")
            windowed(page)
            box = page.evaluate("(() => { const r = document.activeElement.getBoundingClientRect(); return [r.top, r.bottom]; })()")
            assert box[1] > 0 and box[0] < 860, (name, box)
            for key in ["Enter", "Space"]:
                press(key)
                page.wait_for_selector('dialog[aria-label="Resource"]')
                press("Escape")
                page.wait_for_selector('[data-resource-id="49"] .card:focus')
                page.wait_for_timeout(50)  # The close event returns focus once more.
            press(tab)
            assert page.evaluate("document.activeElement.ariaLabel").startswith("Favorite Item 49"), name
            press("Shift+" + tab)
            press("Home")
            arrive(page, 1)
            page.close()
    for view in ["grid", "list"]:
        assert heights[view, "compact"] < heights[view, "comfortable"]

    # View options and the sidebar work from the keyboard and survive a restart.
    page = load()
    press = page.keyboard.press
    options = page.get_by_label("View options")
    options.focus()
    press("Enter")
    page.get_by_label("Grid").focus()
    press("ArrowDown")
    page.wait_for_selector(".windowed.list")
    press("ArrowDown")
    page.wait_for_selector(".windowed.masonry")
    page.get_by_label("Comfortable").focus()
    press("ArrowDown")
    page.wait_for_selector(".windowed.masonry.dense")
    page.get_by_label("Side inspector").focus()
    press("Space")
    press("Escape")
    assert options.evaluate("e => e === document.activeElement && !e.parentElement.open")
    splitter = page.get_by_role("separator", name="Sidebar width")
    splitter.focus()
    width = lambda: int(splitter.get_attribute("aria-valuenow"))
    before, room = width(), page.locator("main").bounding_box()["width"]
    press("ArrowRight")
    assert width() == before + 10 and page.locator("main").bounding_box()["width"] == room - 10
    press("End")
    assert width() == int(splitter.get_attribute("aria-valuemax"))
    press("Home")
    assert width() == int(splitter.get_attribute("aria-valuemin"))
    box = splitter.bounding_box()
    page.mouse.move(box["x"] + 4, box["y"] + 60)
    page.mouse.down()
    page.mouse.move(box["x"] + 64, box["y"] + 60)
    page.mouse.up()
    dragged = width()
    assert 200 <= dragged <= 230, dragged
    page.get_by_title("Collapse sidebar").focus()
    press("Enter")
    page.wait_for_selector('button:focus[title="Expand sidebar"][aria-expanded="false"]')
    assert page.get_by_role("button", name="Inbox", exact=True).is_visible()
    page.reload()
    page.wait_for_selector(".windowed.masonry.dense")
    page.get_by_title("Expand sidebar").click()
    assert width() == dragged

    # The inspector follows the cards. Only Enter moves focus into it.
    panel = page.get_by_role("region", name="Inspector")
    card = lambda number: page.locator(f'[data-resource-id="{number}"] .card')
    card(1).focus()
    press("Space")
    panel.get_by_role("heading", name="Item 1 with").wait_for()
    assert focused(page) == 1 and card(1).get_attribute("aria-current") == "true"
    press("ArrowRight")
    panel.get_by_role("heading", name="Item 2", exact=True).wait_for()
    arrive(page, 2)
    press("Enter")
    page.wait_for_function("document.activeElement.closest('.inspector')")
    press("Escape")
    page.wait_for_selector('[data-resource-id="2"] .card:focus')
    page.set_viewport_size({"width": 1000, "height": 860})
    page.wait_for_selector(".inspector", state="detached")
    card(2).click()
    page.wait_for_selector('dialog[aria-label="Resource"]')
    page.close()

    # Hover shows stored data, never opens by keyboard and never takes focus.
    page = load(hoverPreview="yes")
    page.locator('[data-resource-id="2"] .card').focus()
    page.wait_for_timeout(700)
    assert page.locator(".hover").count() == 0
    page.locator('[data-resource-id="1"] .card').hover()
    page.wait_for_selector('.hover[aria-hidden="true"]')
    assert focused(page) == 2
    page.keyboard.press("Shift")
    page.wait_for_selector(".hover", state="detached")
    page.close()

    # The place survives a restart in each layout. Only the cards needed to show it are requested.
    for view in ["grid", "list", "masonry"]:
        page = load(view=view)
        for count in [96, 144]:
            page.get_by_role("button", name="Show more").click()
            page.wait_for_selector(f'[aria-posinset="{count - 47}"] .card:focus')
        # The list can have only two extra rows mounted below the viewport.
        for number in range(98, 101):
            page.keyboard.press("ArrowRight")
            arrive(page, number)
        page.evaluate("document.activeElement.blur()")
        page.locator('[data-resource-id="100"]').evaluate(
            "e => window.scrollBy(0, e.getBoundingClientRect().top + 30)")
        first = """() => { const all = [...document.querySelectorAll('.windowed article')].map(e => [Number(e.dataset.resourceId), Math.round(e.getBoundingClientRect().top)]);
          return all.filter(x => x[1] <= 0).at(-1); }"""
        page.wait_for_timeout(500)
        place = page.evaluate(first)
        assert place[0] >= 90, place
        # A search is not stored and does not replace the place.
        page.get_by_label("Search library").fill("zzz")
        page.get_by_text("No matching resources").wait_for()
        page.wait_for_timeout(400)
        assert "zzz" not in page.evaluate("JSON.stringify(localStorage)")
        page.reload()
        page.wait_for_function("scrollY > 0")
        page.wait_for_timeout(200)
        restored = page.evaluate(first)
        assert restored[0] == place[0] and abs(restored[1] - place[1]) <= 2, (view, place, restored)
        assert page.evaluate("requests.length") <= 2 and page.evaluate("requests[0].known.length") <= 144
        assert page.evaluate("requests.every(x => !x.query)")
        windowed(page)
        page.close()
    page = load(place='{"tab":"Nowhere"}')
    assert page.evaluate("scrollY") == 0
    page.close()

    # A saved anchor can sit below the viewport edge when the previous row's gap is visible.
    page = load(view="list")
    page.evaluate("""localStorage.place = JSON.stringify({
      tab:'Library', filter:'', scope:null, kind:'All', seed:0, pick:'random', project:'',
      savedDay:'2026-01-01', y:1000, at:{id:49, offset:-6}, count:96
    })""")
    page.reload()
    page.wait_for_function("""() => {
      const row = document.querySelector('[data-resource-id="49"]');
      return row && Math.abs(row.getBoundingClientRect().top - 6) < 2;
    }""")
    page.close()

    # Returning from a nested project restores its expanded parent, scroll and focus.
    page = load()
    page.evaluate("for (let i = 0; i < 28; i++) projects.unshift(['Archive ' + i, 0])")
    page.get_by_role("button", name="Collections", exact=True).click()
    projects = page.get_by_role("region", name="Projects")
    projects.get_by_label("2 inside Design").click()
    nested = projects.locator('[data-collection-target="project:Design / References"]')
    nested.scroll_into_view_if_needed()
    top = nested.bounding_box()["y"]
    assert page.evaluate("scrollY") > 0
    nested.focus()
    page.keyboard.press("Enter")
    page.get_by_role("heading", name="Design / References", exact=True).wait_for()
    page.get_by_role("button", name="All collections", exact=True).focus()
    page.keyboard.press("Enter")
    projects.locator('[data-collection-target="project:Design / References"]:focus').wait_for()
    assert abs(nested.bounding_box()["y"] - top) < 3
    page.close()

    # A failed next page leaves the windowed results available and can be retried in place.
    page = load()
    button = page.get_by_role("button", name="Show more")
    button.focus()
    page.evaluate("fail.page = 'Disk is busy'")
    page.keyboard.press("Enter")
    page.get_by_text("Could not load more links. Disk is busy", exact=True).wait_for()
    retry = page.get_by_role("button", name="Retry loading more")
    assert retry.evaluate("e => document.activeElement === e")
    assert page.locator(".windowed article").count() > 0
    page.evaluate("delete fail.page")
    page.keyboard.press("Enter")
    arrive(page, 49)
    page.close()

    # Saving, loading, failure and empty states.
    page = load()
    press = page.keyboard.press
    icon = page.locator('[data-resource-id="2"] .favicon')
    icon.wait_for()
    assert page.locator('[data-resource-id="1"] .source svg').count() == 1
    assert page.locator('[data-resource-id="1"] .meta').inner_text().endswith("2026")
    assert page.locator('[data-resource-id="1"] .picture').evaluate("e => getComputedStyle(e).backgroundImage").startswith("linear-gradient")
    assert page.locator('[data-resource-id="1"] .excerpt').is_visible()
    press("Control+n")
    page.locator("dialog textarea").first.fill("https://new.org/a")
    page.evaluate("held.add = true")
    page.get_by_role("button", name="Save link", exact=True).click()
    page.get_by_role("button", name="Saving…").wait_for()
    page.evaluate("held.add()")
    page.locator('[data-resource-id="1000"]').get_by_text("Fetching preview…").first.wait_for()
    page.evaluate("held.page = true")
    page.emulate_media(reduced_motion="reduce")
    page.get_by_role("button", name="Inbox", exact=True).click()
    skeletons = page.locator(".skeletons")
    skeletons.wait_for()
    assert skeletons.get_attribute("aria-hidden") == "true"
    assert skeletons.evaluate("e => getComputedStyle(e).animationTimingFunction") == "steps(1)"
    assert skeletons.locator("article").first.evaluate("e => getComputedStyle(e).animationName") == "none"
    tone = skeletons.locator("i").first.evaluate("e => getComputedStyle(e).backgroundColor")
    assert tone != skeletons.locator("article").first.evaluate("e => getComputedStyle(e).backgroundColor")
    page.wait_for_function("typeof held.page === 'function'")
    page.evaluate("fail.page = 'The library is busy.'; held.page(); delete held.page")
    alert = page.get_by_role("alert")
    alert.get_by_text("The library is busy.").wait_for()
    assert contrast(alert.locator("strong")) >= 4.5
    page.evaluate("delete fail.page")
    page.get_by_role("button", name="Try again").focus()
    press("Enter")
    page.wait_for_selector('[data-resource-id="1"]')
    assert page.evaluate("requests.at(-1).query") == "no:collection"
    for name, query in [("Unread", "is:unread"), ("Recent", "after:20")]:
        page.get_by_role("button", name=name, exact=True).click()
        page.wait_for_function("query => requests.at(-1).query.startsWith(query)", arg=query)
    page.evaluate("empty = true")
    for name, text in [("Inbox", "Nothing left to file."), ("Recent", "Nothing saved in the last 30 days."),
                       ("Unread", "Nothing left to read."), ("Favorites", "Use the heart")]:
        page.get_by_role("button", name=name, exact=True).click()
        message = page.locator(".empty p").filter(has_text=text)
        message.wait_for()
        assert contrast(message) >= 4.5, (theme, name)
    page.get_by_role("button", name="Library", exact=True).click()
    page.get_by_text("Keep the good").wait_for()
    context.close()
    assert not errors, errors


dist = Path(__file__).resolve().parents[1] / "dist"
with ThreadingHTTPServer(("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=str(dist))) as server:
    tab = "Alt+Tab" if "webkit" in sys.argv else "Tab"
    Thread(target=server.serve_forever, daemon=True).start()
    with sync_playwright() as playback:
        browser = playback.webkit.launch() if "webkit" in sys.argv else playback.chromium.launch(channel="chrome", headless=True)
        private_collections(browser.new_page())
        protected_preferences(browser.new_page())
        research(browser.new_page())
        offline_reader(browser.new_page())
        updates(browser.new_page())
        exercise(browser.new_page())
        for theme in ["light", "dark"]:
            layouts(browser, theme)
        browser.close()
    server.shutdown()
print("Quick search actions, focus, paste, conflict, disable, preview controls, layouts and saved places passed")
