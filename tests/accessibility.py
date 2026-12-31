"""Run after npm run build with Python Playwright, Chrome and Playwright WebKit.

Checks focus, names, live-region updates and layout with mocked IPC. This is not a screen reader run.
"""
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import platform
import re
from threading import Thread

from playwright.sync_api import sync_playwright


MOCK = r"""
// Record changes a reader can receive: a region already present, visible and not inert, or a new alert.
window.said = [];
const known = new WeakSet();
new MutationObserver(changes => {
  const modal = document.querySelector('dialog:modal'), hit = new Set();
  for (const change of changes) {
    const region = (change.target.closest ? change.target : change.target.parentElement)?.closest('[role=status],[role=alert]');
    if (known.has(region)) hit.add(region);
    for (const node of change.addedNodes) if (node.matches?.('[role=alert]')) hit.add(node);
  }
  for (const region of hit) {
    const text = region.textContent.trim().replace(/\s+/g, ' ');
    if (text && region.isConnected && region.checkVisibility() && (!modal || modal.contains(region))) said.push(text);
  }
  document.querySelectorAll('[role=status],[role=alert]').forEach(region => known.add(region));
}).observe(document, {childList:true, subtree:true, characterData:true});

const rows = Array.from({length:96}, (_,i) => ({
  id:i+1, title:'Item '+(i+1), url:'https://example.org/'+(i+1), domain:'example.org', kind:'Website',
  date:1770000000, stage:4, pictureRevision:0, favorite:i<3, revision:1, state:'', tags:'design'
}));
const gone = new Set();
window.projects = [['Home',2], ['Work',3], ['Work / Reading',1]]; window.smart = []; window.asked = [];
window.on = {}; window.fail = {}; window.held = {}; window.edits = 0;
window.power = {paused:false, battery:false};
window.ai = {ready:true, running:false, done:0, total:2e9, error:''};
window.preview = state => { rows[0] = {...rows[0], state}; on.changed(); };
window.__TAURI_INTERNALS__ = {
  transformCallback: callback => callback,
  async invoke(cmd, args={}) {
    if (cmd === 'edit') window.edits++;
    await new Promise(done => setTimeout(done, 20));
    if (cmd === 'plugin:event|listen') on[args.event] = args.handler;
    if (fail[cmd]) throw fail[cmd];
    if (held[cmd]) await new Promise(done => held[cmd] = done);
    if (cmd === 'ai_power') return power = {...power, ...args};
    if (cmd === 'ai_status') return {...ai};
    if (cmd === 'network_mode') return false;
    if (cmd === 'enrichment_rules') return [];
    if (cmd === 'site_limit') return 0;
    if (cmd === 'page') {
      const {query, favorites, cursor} = window.request = args.request, start = cursor?.[1] ?? 0;
      const all = rows.filter(x => !gone.has(x.id) && (!favorites || x.favorite) && x.title.includes(query));
      const end = start + (cursor ? 48 : Math.max(48, Math.ceil((args.request.loaded ?? 0) / 48) * 48));
      const page = all.slice(start, end);
      return {ids:page.map(x => x.id), changed:page, total:all.length, size:96, groups:[['Design',96]], retry:0,
        cursor:end < all.length ? ['', end] : null, selected:null, suggest:null, combined:false};
    }
    if (cmd === 'collections') return {projects, smart};
    if (cmd === 'smart_count') { asked.push(args.rules); return 7; }
    if (cmd === 'smart_save') { smart = [{id:1, name:args.name, rules:args.rules, count:7}]; return; }
    if (cmd === 'smart_delete') { smart = []; return; }
    if (cmd === 'project_move') { projects = [projects[1], projects[2], projects[0]]; return; }
    if (cmd === 'project_edit') { projects = [...projects, [args.to,0]]; return; }
    if (cmd === 'edit') { rows[args.id-1] = {...rows[args.id-1], ...args.input}; return; }
    if (cmd === 'add') return args.input.url.includes('bad') ? {saved:0, duplicates:0, rejected:['bad']}
      : {saved:1, duplicates:0, rejected:[]};
    if (cmd === 'organize') {
      window.latest = args;
      if (args.action === 'trash') args.ids.forEach(id => gone.add(id));
      if (args.action === 'restore') args.ids.forEach(id => gone.delete(id));
      if (args.action === 'undo') gone.clear();
      return;
    }
    if (cmd === 'trash_state') return {count:gone.size,bytes:42,days:0,mark:'seen',due:gone.size,dueMark:'due'};
    if (cmd === 'select_matching') return {count:96,mark:'all'};
    if (cmd === 'organize_matching') { window.batch = args; return; }
    if (cmd === 'purge_trash' || cmd === 'trash_retention') {
      window.deletion = args;
      const deleted = gone.size;
      gone.clear();
      return {deleted,freed:0};
    }
    if (cmd === 'discarded') return [...gone].map(id => rows[id-1]);
    if (cmd === 'transfer') return 'Restored 5 links';
    if (cmd === 'quick_search') return rows.slice(0,8);
    return 1;
  }
};
"""
SETTLED = 300


def exercise(browser, engine, url):
    errors = []
    # Safari skips buttons with Tab unless Option is held or macOS keyboard navigation is on.
    tab = "Alt+Tab" if engine == "webkit" else "Tab"

    def load(setup="", **options):
        page = browser.new_page(**options)
        page.set_default_timeout(4000)
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.add_init_script(MOCK + setup)
        page.goto(url)
        page.wait_for_selector(".card")
        page.wait_for_timeout(SETTLED)
        page.evaluate("said.length = 0")
        return page

    page = load()

    def button(name):
        return page.get_by_role("button", name=name, exact=True)

    def card(number):
        return page.locator(f'[data-resource-id="{number}"] .card')

    def use(target, focus, *said, key="Enter"):
        """Activate by keyboard, then require the focused control and the exact announcements."""
        target.focus()
        page.keyboard.press(key)
        page.wait_for_timeout(SETTLED)
        found = page.evaluate("""() => { const e = document.activeElement;
          return e === document.body ? 'nothing' : e.ariaLabel || e.title || e.textContent.trim() || e.tagName; }""")
        assert re.fullmatch(focus, found), f"{target}: focus is on {found}, expected {focus}"
        heard = page.evaluate("said.splice(0)")
        assert heard == list(said), f"{target}: announced {heard}, expected {list(said)}"

    # Every control in the header, toolbar and first card is reachable in order.
    reached = []
    while "Open original Item 1" not in reached:
        assert len(reached) < 40, reached
        page.keyboard.press(tab)
        reached.append(page.evaluate("document.activeElement.ariaLabel || document.activeElement.title || document.activeElement.textContent.trim()"))
    order = ["Stash", "Search library", "Library settings", "Library", "Select", "Inspect Item 1, example.org",
             "Favorite Item 1", "Open original Item 1"]
    assert [name for name in reached if name in order] == order, reached

    # Save, with an invalid link first.
    page.keyboard.press("Control+n")
    links = page.locator("dialog textarea").first
    links.fill("bad")
    use(button("Save link"), "Save link", "0 saved · 0 duplicates. Fix the remaining invalid links below.")
    links.fill("https://example.org/new")
    page.evaluate("fail.add = 'Disk full'")
    use(button("Save link"), "Save link", "Disk full")
    assert links.input_value() == "https://example.org/new"
    page.evaluate("delete fail.add")
    use(button("Save link"), "Open original Item 1", "1 saved · 0 duplicates")

    # Search and paging.
    page.keyboard.press("Control+k")
    page.keyboard.insert_text("Item 9")
    page.wait_for_timeout(SETTLED)
    page.keyboard.insert_text("zz")
    use(page.get_by_label("Search library"), "Search library", "8 of 8 resources loaded", "No resources found", key="Shift")
    use(button("Clear search"), "Search library", "48 of 96 resources loaded")
    use(button("Show more"), "Inspect Item 49, .*", "96 of 96 resources loaded")
    use(card(49), "Inspect Item 1, .*", key="Home")

    # Inspect, failed edits and controls that disappear when used.
    use(card(1), "Close")
    use(button("Edit"), "INPUT")
    page.evaluate("fail.edit = 'Disk full'")
    use(button("Save changes"), "Save changes", "Disk full")
    use(button("Save changes"), "Inspect Item 1, .*", key="Escape")
    use(button("Favorite Item 4"), "Favorite Item 4", "Could not update favorite. Disk full")
    page.evaluate("delete fail.edit")
    favorite = button("Favorite Item 4")
    favorite.focus()
    page.evaluate("held.edit = true; edits = 0")
    page.keyboard.press("Enter")
    page.wait_for_function("typeof held.edit === 'function'")
    assert favorite.get_attribute("aria-pressed") == "false"
    assert favorite.get_attribute("aria-disabled") == "true"
    page.keyboard.press("Enter")
    assert page.evaluate("edits") == 1
    page.evaluate("const finishEdit = held.edit; delete held.edit; finishEdit()")
    page.wait_for_selector('[aria-label="Favorite Item 4"][aria-pressed="true"]')
    use(favorite, "Favorite Item 4")
    assert page.locator(".windowed article").first.get_attribute("aria-setsize") == "96"
    use(button("Favorites"), "Favorites", "3 of 3 resources loaded")
    use(button("Favorite Item 2"), "Inspect Item 3, .*", "2 of 2 resources loaded")
    use(button("Collections"), "Collections", "1 collections")
    use(button("Move Work up"), "Move Work up", "Work moved to 1 of 2")
    use(button("Move Work up"), "Move Work up")
    use(button("New project"), "Project path")
    page.evaluate("fail.project_edit = 'Taken'")
    page.keyboard.insert_text("Home / New")
    use(button("Save"), "Save", "Taken")
    page.evaluate("delete fail.project_edit")
    use(page.get_by_label("Project path"), "New project", "Project saved")
    use(page.locator("summary").first, "1 inside Work")
    use(button("Reading 1 saved"), "Work / Reading", "48 of 96 resources loaded")
    assert page.evaluate("[request.group, request.project]") == ["", "Work / Reading"]
    use(button("Collections"), "Collections", "1 collections")
    use(button("New smart collection"), "INPUT")
    page.keyboard.insert_text("Later")
    page.get_by_label("Value, rule 1 in group 1", exact=True).fill("rust")
    page.wait_for_timeout(900)
    assert "7 links match now" in page.evaluate("said.splice(0)")
    use(button("Add rule"), "Field, rule 2 in group 1", "Complete every rule to see matches.")
    page.get_by_label("Field, rule 2 in group 1").select_option("is")
    page.get_by_label("Value, rule 2 in group 1").select_option("is:unread")
    page.get_by_label("Match rules in group 1").select_option("any")
    page.wait_for_timeout(900)
    page.evaluate("said.length = 0")
    use(button("Remove rule 1 in group 1"), "Add rule")
    page.wait_for_timeout(900)
    assert page.evaluate("asked.at(-1)") == {"any": False, "groups": [{"any": True, "rules": ["is:unread"]}]}
    use(button("Save"), "New smart collection", "Smart collection saved")
    use(button("Later 7 matching"), "Later", "48 of 96 resources loaded")
    assert page.evaluate("[request.group, request.smart]") == ["", 1]
    use(button("Collections"), "Collections", "1 collections")
    use(button("Edit Later"), "INPUT")
    page.wait_for_timeout(900)
    page.evaluate("said.length = 0")
    use(button("Delete"), "Confirm delete")
    use(button("Confirm delete"), "New smart collection", "Smart collection deleted. Its links were kept.")
    use(page.locator(".group"), "Design", "48 of 96 resources loaded")
    use(button("Library"), "Library", "48 of 96 resources loaded")

    # Restore a backup.
    for result in ["Restored 5 links", "Not a Stash backup"]:
        use(button("Library settings"), "Close")
        use(page.locator("dialog").get_by_text("Import bookmarks"), "Close")
        page.evaluate("held.transfer = true")
        use(button("Choose file"), "Cancel transfer")
        page.evaluate("for (let n = 0; n <= 1000; n += 100) on['transfer-progress']({payload:[n,1000]})")
        page.wait_for_timeout(SETTLED)
        assert page.evaluate("said.splice(0)") == ["Transferring links…"]
        failed = result.startswith("Not")
        page.evaluate("text => { const done = held.transfer; held = {}; done(text && Promise.reject(text)); }", result if failed else "")
        page.wait_for_timeout(SETTLED)
        heard = page.evaluate("said.splice(0)")
        assert heard == ([result] if failed else [result, "48 of 96 resources loaded"]), heard
    use(button("Close"), "Library settings")

    # Bulk edit, Trash, undo and restore.
    use(button("Select"), "Done")
    use(button("Clear selection"), "Library")
    use(button("Select"), "Done")
    use(card(5), "Select Item 5, .*", "1 selected")
    use(button("Organize"), "INPUT")
    page.keyboard.insert_text("work")
    use(button("Add tags"), "Search library", "1 updated. Undo available.")
    use(button("Select"), "Done")
    use(card(5), "Select Item 5, .*", "1 selected")
    use(button("Organize"), "INPUT")
    use(button("Move to Trash"), "Close")
    use(button("Move to Trash"), "Search library", "1 moved to Trash. Undo available.", "48 of 95 resources loaded")
    page.evaluate("preview('working')")
    page.wait_for_timeout(SETTLED)
    page.evaluate("preview('')")
    page.wait_for_timeout(SETTLED)
    assert button("Undo").count() == 1, "Background completion replaced Undo"
    assert page.evaluate("said.splice(0)") == ["Finished processing links in this view"]
    use(button("Undo"), "Library", "Change undone", "48 of 96 resources loaded")
    use(card(6), "Close")
    use(button("Move to Trash"), "Close")
    use(button("Move to Trash"), "Search library", "1 moved to Trash. Undo available.", "48 of 95 resources loaded")
    use(button("Dismiss notification"), "Library")
    assert button("Undo").count() == 0
    use(button("Library settings"), "Close")
    assert button("Undo last organization change").is_visible()
    use(page.locator("dialog").get_by_text("Trash", exact=True), "Close")
    use(page.locator(".restore"), "Library settings", "Resource restored", "48 of 96 resources loaded")
    page.close()

    # Card gestures have keyboard equivalents. Inline edits only send the changed field.
    page = load()
    card(1).focus()
    page.keyboard.press("F2")
    field = page.get_by_label("Link title")
    field.fill("Renamed")
    page.keyboard.press("ArrowLeft")
    assert field.evaluate("e => e === document.activeElement")
    page.keyboard.press("Enter")
    page.wait_for_selector('.card[aria-label^="Inspect Renamed"]')
    card(1).click(button="right")
    page.wait_for_selector('dialog[aria-label="Link actions"]')
    page.keyboard.press("Escape")
    card(1).focus()
    page.keyboard.press("Shift+F10")
    page.get_by_role("button", name="Rename F2").click()
    field.wait_for()
    page.keyboard.press("Escape")
    page.wait_for_selector('[data-resource-id="1"] .card:focus')
    page.keyboard.press("m")
    page.get_by_label("New or existing collection").fill("Recipes")
    page.keyboard.press("Enter")
    page.wait_for_function("window.latest?.value === 'Recipes'")
    page.wait_for_selector("dialog",state="hidden")
    page.wait_for_timeout(SETTLED)  # Wait for the post-move refresh before starting a drag.
    box = card(2).bounding_box()
    page.mouse.move(box["x"]+20, box["y"]+30)
    page.mouse.down()
    page.mouse.move(box["x"]+40, box["y"]+30)
    drop = page.locator("[data-drop]").bounding_box()
    page.mouse.move(drop["x"]+10, drop["y"]+10)
    assert page.locator("[data-drop].over").is_visible()
    assert card(2).evaluate("e => e.classList.contains('dragged')")
    page.keyboard.press("Escape")
    page.mouse.up()
    assert not card(2).evaluate("e => e.classList.contains('dragged')")
    assert page.evaluate("latest.value === 'Recipes'")
    page.mouse.move(box["x"]+20, box["y"]+30)
    page.mouse.down()
    page.mouse.move(box["x"]+40, box["y"]+30)
    page.mouse.move(drop["x"]+10, drop["y"]+10)
    page.mouse.up()
    page.wait_for_function("latest.value === 'Design' && latest.ids[0] === 2")
    page.wait_for_timeout(SETTLED)
    button("Select").click()
    button("Select all results (96)").click()
    page.get_by_text("96 selected", exact=True).wait_for()
    card(2).click()
    button("Organize").click()
    button("Favorite").click()
    page.wait_for_function("window.batch?.selection.mark === 'all'")
    assert page.evaluate("batch.selection.without") == [2]
    page.wait_for_selector("dialog",state="hidden")
    page.wait_for_timeout(SETTLED)  # Organization finishes refreshing the cards after dialog close.
    card(3).focus()
    page.keyboard.press("Delete")
    button("Move to Trash").click()
    page.wait_for_selector("dialog",state="hidden")
    button("Library settings").click()
    page.locator("dialog").get_by_text("Trash", exact=True).click()
    period = page.get_by_label("Automatically delete after")
    period.wait_for()
    assert period.input_value() == "0"
    button("Empty Trash").click()
    page.wait_for_selector("button:focus >> text=Cancel")
    page.keyboard.press("Enter")
    assert page.evaluate("!window.deletion")
    period.select_option(label="30 days")
    button("Review retention").click()
    page.get_by_text("1 will be deleted permanently",exact=False).wait_for()
    button("Confirm retention").click()
    page.get_by_text("Trash is empty.").wait_for()
    assert page.evaluate("deletion") == {"days":30,"seen":"due"}
    page.close()

    page = load()
    button("Library settings").click()
    button("On-device AI").click()
    button("Pause background AI").click()
    button("Resume background AI").wait_for()
    battery = page.get_by_label("Pause background AI on battery power")
    battery.check()
    page.wait_for_function("power.battery && power.paused")
    page.evaluate("fail.ai_power = 'Disk full'")
    battery.uncheck()
    page.get_by_text("Disk full").wait_for()
    assert battery.is_checked()
    page.evaluate("delete fail.ai_power")
    button("Resume background AI").click()
    page.wait_for_function("power.battery && !power.paused")
    page.close()

    # Background completion and failure reach an open dialog without moving focus.
    for error, expected in [("", "On-device AI is ready. Summaries will appear as links are processed."),
                            ("Download failed", "AI setup stopped. Download failed")]:
        page = load("ai = {...ai, ready:false, running:true};")
        page.keyboard.press("Control+n")
        page.wait_for_selector("dialog textarea:focus")
        page.evaluate("error => { ai = {...ai, ready:!error, running:false, error}; }", error)
        page.wait_for_function("said.length")
        assert page.evaluate("said") == [expected]
        assert page.locator("dialog textarea:focus").count() == 1
        page.close()

    # The minimum and default windows at 200% zoom are 370 x 275 and 670 x 430 CSS pixels.
    for width, height in [(370, 275), (670, 430)]:
        page = load(viewport={"width": width, "height": height})

        def fits(name):
            wide = page.evaluate("""() => { const e = document.querySelector('dialog[open]') || document.documentElement;
              return e.scrollWidth - e.clientWidth; }""")
            assert wide <= 0, f"{name} overflows by {wide}px at {width}px"
            unnamed = re.findall(r"- (?:button|textbox|combobox|checkbox|spinbutton|progressbar)(?::| \[|$).*",
                                 page.locator("body").aria_snapshot(), re.M)
            assert not unnamed, f"{name}: {unnamed}"

        fits("Library")
        button("Select").click()
        fits("Selection")
        assert page.locator(".selection").evaluate("e => getComputedStyle(e).position") == "static"
        button("Done").click()
        button("Collections").click()
        page.locator("summary").click()
        button("Rename or move Work / Reading").click()
        fits("Projects")
        button("New smart collection").click()
        button("Add rule").click()
        button("Add group").click()
        fits("Smart collection")
        button("Library").click()
        card(1).click()
        fits("Resource")
        button("Edit").click()
        fits("Edit resource")
        page.keyboard.press("Escape")
        for label in ["On-device AI", "Trash", "Import bookmarks", "Export encrypted backup", "Quick search", "Shortcuts and saved searches"]:
            button("Library settings").click()
            fits("Settings")
            page.locator("dialog .option").filter(has_text=label).first.click()
            page.wait_for_timeout(100)
            fits(label)
            page.keyboard.press("Escape")
        page.close()

    page = load()
    ring = "e => { e.focus(); const s = getComputedStyle(e.closest('.search') || e); return s.outlineStyle + s.outlineWidth; }"
    style = "([e, name]) => getComputedStyle(document.querySelector(e))[name]"
    for media in [{}, {"forced_colors": "active"}, {"contrast": "more"}]:
        page.emulate_media(**media)
        for control in ['.search input', ".brand", ".card", ".tools .round"]:
            assert page.locator(control).first.evaluate(ring) == "solid2px", (media, control)
    assert page.evaluate(style, [".title small", "color"]) == page.evaluate(style, ["body", "color"])
    page.emulate_media(forced_colors="active", contrast="no-preference")
    page.keyboard.press("Control+Shift+p")
    page.wait_for_selector("#quick-0")
    assert page.evaluate(style, ["#quick-0", "borderTopWidth"]) == "2px"
    page.emulate_media(reduced_motion="reduce")
    assert page.evaluate(style, [".card", "transitionProperty"]) == "none"
    page.close()
    assert not errors, errors


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def check(engine, options, url):
    with sync_playwright() as playback:
        browser = getattr(playback, engine).launch(**options)
        exercise(browser, engine, url)
        print(f"{engine} {browser.version} on {platform.platform()}: accessibility checks passed")
        browser.close()


dist = Path(__file__).resolve().parents[1] / "dist"
with ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=str(dist))) as server:
    Thread(target=server.serve_forever, daemon=True).start()
    with ThreadPoolExecutor() as pool:
        runs = [pool.submit(check, engine, options, f"http://127.0.0.1:{server.server_port}")
                for engine, options in [("chromium", {"channel": "chrome"}), ("webkit", {})]]
    server.shutdown()
    for run in runs:
        run.result()
