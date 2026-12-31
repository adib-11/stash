"""Run the real extension in Chrome against a real Stash binary with the app closed.

Usage: python3 tests/extension.py path/to/stash
Needs Python Playwright and Chrome. Uses a temporary profile and home directory,
so it never reads the user's library, browser profile or host registration."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile
from threading import Thread
from urllib.error import HTTPError
from urllib.request import urlopen

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
ID = (ROOT / "extension-id").read_text().strip()
binary = Path(sys.argv[1]).resolve()


def main(tmp):
    profile, home, site = tmp / "profile", tmp / "home", tmp / "site"
    hosts = profile / "NativeMessagingHosts"
    for folder in (hosts, home, site):
        folder.mkdir(parents=True)
    host = tmp / "host.sh"
    host.write_text(f'#!/bin/sh\nexport HOME="{home}"\nunset XDG_DATA_HOME\nexec "{binary}" "$@"\n')
    host.chmod(0o755)
    (hosts / "local.adib.stash.json").write_text(json.dumps({
        "name": "local.adib.stash", "description": "test", "path": str(host),
        "type": "stdio", "allowed_origins": [f"chrome-extension://{ID}/"]}))
    for name in ("tea", "kettle", "coffee"):
        (site / f"{name}.html").write_text(f"<title>{name} guide</title><h1>{name}</h1><article>About {name}</article>")
    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=site))
    Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://stash.example:{server.server_port}"
    # Chrome shows its own permission dialog, which a test cannot click. A first copy
    # with required tab access leaves it active for one request by the real manifest.
    extension = tmp / "extension"
    shutil.copytree(ROOT / "extension", extension)
    manifest = json.loads((extension / "manifest.json").read_text())
    manifest["permissions"] += manifest.pop("optional_permissions")

    def links():
        path = home / "Library/Application Support/local.adib.stash/library.sqlite"
        if sys.platform != "darwin":
            path = home / ".local/share/local.adib.stash/library.sqlite"
        if not path.exists():
            return []
        db = sqlite3.connect(path)
        try:
            return [(json.loads(d), t) for d, t in db.execute("SELECT data,thumb FROM links ORDER BY id")]
        finally:
            db.close()

    with sync_playwright() as p:
        context = p.chromium.launch_persistent_context(
            profile, channel="chrome", headless=True, no_viewport=True, ignore_default_args=["--disable-extensions"],
            args=["--enable-unsafe-extension-debugging", "--host-resolver-rules=MAP stash.example 127.0.0.1"])
        cdp = context.browser.new_browser_cdp_session()
        page = context.pages[0]

        def load():
            assert cdp.send("Extensions.loadUnpacked", {"path": str(extension)}) == {"id": ID}
            page.wait_for_timeout(1500)
            return context.service_workers[-1]

        def click():
            """Click the toolbar button for real, which grants activeTab for the current page."""
            tabs = cdp.send("Target.getTargets", {"filter": [{"type": "tab"}]})["targetInfos"]
            target = next(t for t in tabs if t["url"] == page.url)
            cdp.send("Extensions.triggerAction", {"id": ID, "targetId": target["targetId"]})

        def menu(item, **info):
            """Send a menu event. Unlike a real click it grants no access."""
            worker.evaluate("""async ([item, info, url]) => {
              const tab = (await chrome.tabs.query({})).find(t => !t.url || t.url === url);
              chrome.contextMenus.onClicked.dispatch({menuItemId: item, ...info}, {...tab, url, title: "Guide"});
            }""", [item, info, page.url])

        def badge(text):
            for _ in range(40):
                shown = worker.evaluate("""async () => {
                  for (const t of await chrome.tabs.query({})) {
                    const text = await chrome.action.getBadgeText({tabId: t.id});
                    if (!text) continue;
                    await chrome.action.setBadgeText({tabId: t.id, text: ""});
                    return [text, await chrome.action.getTitle({tabId: t.id})];
                  }
                }""")
                if shown:
                    assert shown[0] == text, shown
                    return shown[1]
                page.wait_for_timeout(100)
            raise AssertionError(f"Badge {text} never appeared")

        def opened(action):
            with context.expect_page() as waiting:
                action()
            window = waiting.value
            window.wait_for_timeout(700)
            return window

        worker = load()
        page.goto(base + "/tea.html")

        # Six top-level toolbar items is Chromium's limit. A seventh fails silently.
        assert not worker.evaluate("chrome.contextMenus.update('details', {}).then(() => null, e => e.message)")

        # No click means no page access, and a denied capture saves nothing.
        menu("page")
        print("Denied page access:", badge("!"))
        assert links() == []

        click()
        badge("✓")
        assert len(links()) == 1 and links()[0][0]["title"] == "tea guide" and links()[0][1]
        print("Toolbar click saved the page and screenshot with the app closed")

        # Reader capture asks before accessing signed-in text or loaded pixels.
        page.evaluate("""async () => {
            const article=document.querySelector("article");
            const image=new Image();
            const canvas=document.createElement("canvas");
            canvas.width=canvas.height=100;
            image.src=canvas.toDataURL();
            await image.decode();
            article.append(image);
            article.style.height="180vh";
            scrollTo(0,100);
        }""")
        page.once("dialog", lambda d: d.dismiss())
        menu("complete")
        badge("!")
        assert not links()[0][0].get("readerKey")
        page.once("dialog", lambda d: d.accept())
        menu("complete")
        badge("✓")
        assert links()[0][0]["readerKey"]
        page.once("dialog", lambda d: d.accept())
        menu("fullpage")
        badge("✓")
        assert page.evaluate("scrollY") == 100
        with sqlite3.connect(next(home.rglob("library.sqlite"))) as db:
            assert db.execute("SELECT count(*) FROM reader_media").fetchone()[0] == 1
            kind, data = db.execute("SELECT kind,bytes FROM reader_files").fetchone()
            assert kind == "screenshot" and data.startswith(b"\xff\xd8")
            frame = data.index(b"\xff\xc0")
            height = int.from_bytes(data[frame+5:frame+7], "big")
            assert height > page.evaluate("innerHeight")
        print("Cancelled consent saved nothing, confirmed article and full page stored offline")
        page.evaluate("scrollTo(0,0)")

        # Switch tabs while choosing a region.
        page.evaluate("document.title = 'tea guide'")
        menu("region")
        page.wait_for_function("document.documentElement.children.length > 2")
        other = context.new_page()
        other.goto(base + "/coffee.html")
        other.bring_to_front()
        page.wait_for_timeout(800)
        page.bring_to_front()
        page.wait_for_timeout(800)
        assert len(links()) == 1
        print("Tab switch cancelled the region")

        # Hold a selection for an annotation and collection.
        menu("details", checked=True)
        window = opened(lambda: menu("selection", selectionText="About <b>tea</b>"))
        assert "About <b>tea</b>" in window.inner_text("#rows")
        assert "Already in Stash" in window.inner_text("#rows")
        assert len(links()[0][0].get("highlights", [])) == 0
        window.fill("#notes", "Useful")
        window.fill("#collection", "Drinks")
        window.click("#save")
        window.get_by_role("button", name="Close").wait_for()
        assert links()[0][0]["highlights"][0]["annotation"] == "Useful"
        window.close()
        window = opened(lambda: menu("image", srcUrl="https://example.org/cup.png"))
        window.fill("#notes", "Cup")
        window.fill("#collection", "Drinks")
        window.click("#save")
        window.get_by_role("button", name="Close").wait_for()
        assert (links()[1][0]["notes"], links()[1][0]["collection"]) == ("Cup", "Drinks")
        window.close()
        window = opened(click)
        assert window.locator("#rows img").evaluate("i => i.naturalWidth") > 0
        window.close()
        menu("details", checked=False)
        print("Notes and collection reached the highlight and image")

        # Review nearby text before sending it. The same quote can occur twice
        # and script-like source text must stay inert in the review window.
        quote = "বাংলা 👩‍💻"
        page.bring_to_front()
        page.evaluate("""quote => {
          const article = document.querySelector("article");
          article.textContent = "<tag> " + quote + " end " + quote + " here";
          const node = article.firstChild;
          const range = new Range();
          range.setStart(node, node.data.lastIndexOf(quote));
          range.setEnd(node, node.data.lastIndexOf(quote) + quote.length);
          const selection = getSelection();
          selection.removeAllRanges();
          selection.addRange(range);
        }""", quote)
        menu("selection-context", selectionText="The page selection changed")
        assert "Cannot read nearby text" in badge("!")
        window = opened(lambda: menu("selection-context", selectionText=quote))
        assert window.locator("#rows mark").inner_text() == quote
        assert "<tag> " + quote + " end " in window.locator("#rows blockquote").inner_text()
        assert window.locator("#rows tag").count() == 0
        assert len(links()[0][0]["highlights"]) == 1
        window.close()
        page.bring_to_front()
        window = opened(lambda: menu("selection-context", selectionText=quote))
        window.click("#save")
        window.get_by_role("button", name="Close").wait_for()
        saved = links()[0][0]["highlights"][1]
        assert (saved["quote"], saved["prefix"], saved["suffix"], saved["source"]) == (
            quote, "<tag> " + quote + " end ", " here", page.url)
        window.close()
        print("Reviewed Unicode browser context reached the saved highlight")

        # Tab access waits for the dialog. Nothing is listed or saved before an answer.
        window = opened(lambda: menu("review"))
        window.click("#window")
        window.wait_for_timeout(1000)
        assert window.inner_text("#rows") == "" and window.is_disabled("#save")
        window.close()
        print("Tab access waits for permission")

        # Library page.
        window = opened(lambda: menu("library"))
        (site / "tea.html").unlink()
        try:
            urlopen(f"http://127.0.0.1:{server.server_port}/tea.html", timeout=5)
        except HTTPError as error:
            assert error.code == 404
        else:
            raise AssertionError("Deleted source is still served")
        window.fill("#query", "reader:tea")
        window.press("#query", "Enter")
        window.get_by_text("Links found: 1").wait_for()
        assert window.locator("#results a").get_attribute("href") == base + "/tea.html"
        with sqlite3.connect(next(home.rglob("library.sqlite"))) as db:
            assert db.execute("SELECT body FROM reader_versions WHERE body = 'About tea'").fetchone()
        print("Archived article remains searchable after the original returns 404")

        window.fill("#query", "tag:none")
        window.press("#query", "Enter")
        window.get_by_text("Links found: 0").wait_for()
        window.fill("#query", "cup")
        window.press("#query", "Enter")
        window.get_by_text("Links found: 1").wait_for()
        assert window.locator("#results a").get_attribute("href") == "https://example.org/cup.png"
        window.close()
        # Web pages cannot open the page, the worker or the host.
        assert page.evaluate(f"""async () => {{
          const blocked = await fetch("chrome-extension://{ID}/review.html").then(() => false, () => true);
          return blocked && !globalThis.chrome?.runtime?.sendNativeMessage && !globalThis.chrome?.runtime?.sendMessage;
        }}""")
        print("Library search works and is closed to web pages")

        # Record the grant, then return to the shipped manifest.
        (extension / "manifest.json").write_text(json.dumps(manifest))
        load()
        shutil.copyfile(ROOT / "extension/manifest.json", extension / "manifest.json")
        worker = load()
        access = "chrome.permissions.contains({permissions: ['tabs']})"
        assert worker.evaluate(access)
        page.goto(base + "/kettle.html")
        page.bring_to_front()
        click()
        badge("✓")
        worker.evaluate("""async url => {
          const tab = (await chrome.tabs.query({})).find(t => t.url === url);
          await chrome.tabGroups.update(await chrome.tabs.group({tabIds: tab.id}), {title: "Kitchen"});
        }""", other.url)
        window = opened(lambda: menu("review"))
        assert window.is_disabled("#group")
        window.click("#window")
        window.locator("#rows h2").first.wait_for()
        assert not worker.evaluate(access)
        assert not worker.evaluate(access.replace("tabs", "tabGroups"))
        window.get_by_text("Already in Stash").first.wait_for()
        if len(sys.argv) > 2:
            window.screenshot(path=sys.argv[2])
        window.click("#save")
        window.get_by_role("button", name="Close").wait_for()
        assert window.inner_text("#status").startswith("Saved 1 · Already in Stash 1")
        assert links()[-1][0]["title"] == "coffee guide" and links()[-1][0]["collection"] == "Kitchen"
        print("Group name became the collection and tab access was released")
        context.close()


with tempfile.TemporaryDirectory() as folder:
    main(Path(folder).resolve())
