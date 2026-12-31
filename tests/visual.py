"""Benchmark visual search on synthetic pages: typography, layout, color and screenshot text.

Needs Python Playwright and Chrome. See docs/performance.md. Nothing here enforces a threshold.
"""
import base64
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
FONTS = {"serif": "Georgia,serif", "sans": "Helvetica,Arial,sans-serif", "mono": "Menlo,monospace",
         "script": "Snell Roundhand,cursive", "heavy": "Impact,fantasy"}
COLORS = {"red": ("#a01515", "#fff"), "green": ("#146b2e", "#fff"), "blue": ("#1540a8", "#fff"),
          "yellow": ("#f2dc3c", "#111"), "white": ("#ffffff", "#111")}
LAYOUTS = {
    "sidebar": "<aside style='position:absolute;inset:0 70% 0 0;background:#8888'>{nav}</aside>"
               "<main style='margin-left:32%;padding:30px'><h1>{title}</h1><p>{body}</p></main>",
    "hero": "<main style='text-align:center;padding:170px 120px'><h1>{title}</h1><p>{nav}</p></main>",
    "grid": "<h1 style='margin:20px'>{title}</h1><div style='display:grid;grid-template-columns:repeat(3,1fr);"
            "gap:20px;padding:20px'>" + "<div style='background:#8888;height:210px;padding:10px'>{nav}</div>" * 6 + "</div>",
    "split": "<div style='position:absolute;inset:0 0 0 50%;background:#8888'></div>"
             "<main style='width:44%;padding:30px'><h1>{title}</h1><p>{body}</p></main>",
}
WORDS = """anchor basket candle desert engine falcon garden harbor island jacket kettle ladder magnet needle
orchard pepper quarry ribbon saddle tunnel umbrella velvet walnut zipper bridge copper dragon feather goblet
hammer insect jungle kitten lantern marble noodle oyster pirate rocket silver temple turtle valley window""".split()
RUNS = [
    ("everything", ""),
    ("no screenshot text", "DELETE FROM visual_text;"),
    ("no appearance model", "INSERT INTO visual_text(rowid,body) SELECT id,body FROM kept_text; DELETE FROM visual_image;"),
    ("neither", "DELETE FROM visual_text;"),
    ("20% captures missing", "INSERT INTO visual_text(rowid,body) SELECT id,body FROM kept_text;"
     "INSERT INTO visual_image SELECT * FROM kept_image; UPDATE links SET thumb='' WHERE id%5=0;"),
]


def page(rng, font, layout, color):
    """A page whose two code words appear only in the picture."""
    code = [rng.choice(WORDS) + str(rng.randrange(10, 99)) for _ in range(2)]
    text = lambda n: " ".join(rng.choices(WORDS, k=n))
    back, front = COLORS[color]
    html = (f"<body style='margin:0;height:800px;background:{back};color:{front};font:24px {FONTS[font]}'>"
            f"<style>h1{{font-size:64px;margin:0 0 20px;font-weight:400}}</style>"
            + LAYOUTS[layout].format(title=" ".join(code), nav=text(6), body=text(45)))
    return {"font": font, "layout": layout, "color": color, "code": code, "html": html}


def main():
    rng = random.Random(21)
    kinds = [(f, l, c) for f in FONTS for l in LAYOUTS for c in COLORS]
    pages = [page(rng, *kind) for kind in kinds]
    # New pages with the same style but other words.
    held = [page(rng, *kind) for kind in rng.sample(kinds, 25)]
    with sync_playwright() as p:
        chrome = p.chromium.launch(channel="chrome")
        tab = chrome.new_page(viewport={"width": 1200, "height": 800})
        for item in pages + held:
            tab.set_content(item["html"])
            item["picture"] = "data:image/jpeg;base64," + base64.b64encode(
                tab.screenshot(type="jpeg", quality=85)).decode()
        chrome.close()

    # (measure, search, is this page relevant, chance level)
    hexes = {k: [int(v[0][i:i + 2], 16) for i in (1, 3, 5)] for k, v in COLORS.items()}
    checks = []
    for q in held:
        for facet in ("font", "layout", "color"):
            checks.append((f"picture: same {facet}", {"picture": q["picture"]},
                           lambda x, q=q, f=facet: x[f] == q[f]))
        checks.append(("picture: exact style", {"picture": q["picture"]},
                       lambda x, q=q: all(x[f] == q[f] for f in ("font", "layout", "color"))))
    for layout in LAYOUTS:
        checks.append(("described layout", {"description": layout}, lambda x, l=layout: x["layout"] == l))
    for font in FONTS:
        checks.append(("described type", {"description": font}, lambda x, f=font: x["font"] == f))
    for color in COLORS:
        checks.append(("described color", {"description": f"a {color} page"}, lambda x, c=color: x["color"] == c))
        checks.append(("picked color", {"color": hexes[color]}, lambda x, c=color: x["color"] == c))
    for q in rng.sample(pages, 25):
        same = lambda x, q=q: x is q
        checks.append(("screenshot text", {"description": " ".join(q["code"])}, same))
        checks.append(("color + screenshot text", {"description": f"{q['color']} {q['code'][0]}"}, same))

    log = subprocess.run(["cargo", "test", "--manifest-path", str(ROOT / "src-tauri/Cargo.toml"), "--locked",
                          "--release", "-j", "4", "--features", "tauri/custom-protocol", "--no-run",
                          "--message-format=json-render-diagnostics"], stdout=subprocess.PIPE, text=True, check=True)
    found = [json.loads(line) for line in log.stdout.splitlines() if line.startswith("{")]
    binary = Path([v["executable"] for v in found if v.get("executable")][-1])
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        # The app looks for its helper next to itself.
        program = folder / binary.name
        shutil.copy2(binary, program)
        for helper in (ROOT / "src-tauri").glob("stash-preview-*"):
            shutil.copy2(helper, folder / "stash-preview")
        (folder / "set.json").write_text(json.dumps({
            "pages": [x["picture"] for x in pages], "runs": [sql for _, sql in RUNS],
            "searches": [search for _, search, _ in checks]}))
        subprocess.run([program, "--exact", "visual::tests::visual_retrieval", "--ignored", "--nocapture"],
                       env={**os.environ, "STASH_VISUAL_SET": str(folder), "STASH_TEST_DATA": str(folder)}, check=True)
        output = json.loads((folder / "results.json").read_text())
    table = {}
    for (name, _), ranked in zip(RUNS, output["ranked"]):
        scores = {}
        for (measure, _, relevant), ids in zip(checks, ranked):
            hits = [relevant(pages[i - 1]) for i in ids]
            one = measure in ("picture: exact style", "screenshot text", "color + screenshot text")
            # One right answer: first place. Many right answers: share of the first five.
            scores.setdefault(measure, []).append(sum(hits[:1]) if one else sum(hits[:5]) / 5)
        table[name] = {k: round(sum(v) / len(v), 2) for k, v in scores.items()}
    result = {"pages": len(pages), "queries": len(checks), "index_ms": output["index_ms"], "scores": table}
    print(json.dumps(result, indent=2))
    if len(sys.argv) > 1:
        Path(sys.argv[1]).write_text(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
