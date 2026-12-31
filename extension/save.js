import { selectRegion, validateRegion, cropRegion, fullPage } from "./region.js";

const defaults = { screenshots: true, details: false };
const tip = (enabled) => enabled
  ? "Save page and visible screenshot to Stash. Right-click for options."
  : "Save page without a screenshot. Right-click for options.";

chrome.runtime.onInstalled.addListener(async () => {
  const { screenshots, details } = await chrome.storage.local.get(defaults);
  await chrome.action.setTitle({ title: tip(screenshots) });
  chrome.contextMenus.removeAll(() => {
    const contexts = ["action", "page"];
    chrome.contextMenus.create({ id: "presets", title: "Save as", contexts });
    for (const [id, title] of [
      ["url", "Lightweight · URL only"],
      ["visual", "Visual · visible screenshot"],
      ["reader", "Reader · save article text offline"],
      ["complete", "Complete · article and available images"],
      ["research", "Research · article, images and notes…"],
    ]) {
      chrome.contextMenus.create({
        id, title, contexts, parentId: "presets", enabled: id !== "visual" || screenshots,
      });
    }
    chrome.contextMenus.create({
      id: "region", title: "Save screenshot region…", contexts: ["action", "page"],
      enabled: screenshots,
    });
    chrome.contextMenus.create({
      id: "review", title: "Review page or tabs with notes…", contexts: ["action", "page"],
    });
    chrome.contextMenus.create({
      id: "image", title: "Save image URL to Stash", contexts: ["image"],
    });
    chrome.contextMenus.create({
      id: "selection", title: "Save selected text to Stash", contexts: ["selection"],
    });
    chrome.contextMenus.create({
      id: "selection-context", title: "Review selected text and nearby text in Stash…", contexts: ["selection"],
    });
    chrome.contextMenus.create({
      id: "library", title: "Search Stash library…", contexts: ["action", "page"],
    });
    chrome.contextMenus.create({ id: "fullpage", title: "Save full-page screenshot…", contexts, enabled: screenshots });
    // Chromium allows six top-level toolbar items.
    chrome.contextMenus.create({ id: "options", title: "Options", contexts: ["action"] });
    chrome.contextMenus.create({
      id: "screenshots", title: "Enable screenshots (toolbar, full page and regions)",
      contexts: ["action"], type: "checkbox", checked: screenshots, parentId: "options",
    });
    chrome.contextMenus.create({
      id: "details", title: "Add notes and collection before saving",
      contexts: ["action"], type: "checkbox", checked: details, parentId: "options",
    });
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === "screenshots") {
    await chrome.storage.local.set({ screenshots: info.checked });
    await chrome.contextMenus.update("region", { enabled: info.checked });
    await chrome.contextMenus.update("fullpage", { enabled: info.checked });
    await chrome.contextMenus.update("visual", { enabled: info.checked });
    await chrome.action.setTitle({ title: tip(info.checked) });
  } else if (info.menuItemId === "details") {
    await chrome.storage.local.set({ details: info.checked });
  } else if (info.menuItemId === "library") {
    await popup("library");
  } else if (tab && (!info.pageUrl || info.pageUrl === tab.url)) {
    await save(tab, info.menuItemId, info.selectionText, info.srcUrl, info.frameId);
  }
});
chrome.action.onClicked.addListener((tab) => save(tab, "page"));

async function requireSameTab(tab) {
  const [active] = await chrome.tabs.query({ active: true, windowId: tab.windowId });
  if (tab.pendingUrl || active?.id !== tab.id || active.url !== tab.url || active.pendingUrl)
    throw new Error("Tab changed. Try again.");
}

function popup(hash) {
  return chrome.windows.create({
    type: "popup", url: chrome.runtime.getURL("review.html#" + hash),
    width: 510, height: 680, incognito: false,
  });
}

// item is a finished capture waiting for notes. Session storage stays in memory,
// is closed to web pages and holds 10 MB, so an oversized screenshot is refused.
async function review({ id, windowId, url, title, groupId, incognito }, item) {
  // Chromium cannot show this page in a private window. Do not move a private
  // address into a normal one.
  if (incognito) throw new Error("Notes and tab review are unavailable in private windows. Nothing was saved.");
  // Avoid putting potentially sensitive URLs in extension history.
  const token = crypto.randomUUID();
  await chrome.storage.session.set({ [token]: { id, windowId, url, title, groupId, incognito, item } });
  try {
    await popup(token);
  } catch (error) {
    await chrome.storage.session.remove(token);
    throw error;
  }
}

async function screenshot(tab, mode) {
  let changed = false;
  const activated = info => { if (info.windowId === tab.windowId) changed = true; };
  const updated = (id, info) => {
    if (id === tab.id && (info.url || info.status === "loading")) changed = true;
  };
  // Remember even brief switch-away-and-back events during selection and encoding.
  chrome.tabs.onActivated.addListener(activated);
  chrome.tabs.onUpdated.addListener(updated);
  async function check() {
    if (!(await chrome.storage.local.get(defaults)).screenshots)
      throw new Error("Enable screenshots in the Stash toolbar menu first.");
    await requireSameTab(tab);
    if (changed) throw new Error("Tab changed. Try again.");
  }
  try {
    await check();
    if (mode === "fullpage") return await fullPage(tab, check);
    const [{ result: rect, documentId }] = await chrome.scripting.executeScript({
      target: { tabId: tab.id }, func: selectRegion,
    });
    if (!rect) return null;
    validateRegion(rect);
    if (!documentId) throw new Error("Cannot verify the selected document.");
    async function verify() {
      const [current] = await chrome.scripting.executeScript({
        target: { tabId: tab.id, documentIds: [documentId] },
        func: view => !document.hidden && visualViewport.scale === 1 &&
          [innerWidth, innerHeight, devicePixelRatio, scrollX, scrollY].every((n, i) => n === view[i]),
        args: [rect.view],
      });
      if (!current?.result) throw new Error("Page changed. Select the region again.");
      await check();
    }
    await verify();
    // Chromium captures by window, not tab. Discard any frame racing a switch.
    const frame = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
    await verify();
    const capture = await cropRegion(frame, rect);
    await check();
    return { url: tab.url, title: tab.title, capture };
  } finally {
    chrome.tabs.onActivated.removeListener(activated);
    chrome.tabs.onUpdated.removeListener(updated);
  }
}

async function save(tab, mode, selection, srcUrl, frameId) {
  const badge = (text) => chrome.action.setBadgeText({ tabId: tab.id, text });
  try {
    if (!/^https?:\/\//.test(tab.url)) throw new Error("Open a website first");
    const { details } = await chrome.storage.local.get(defaults);
    const item = ["region", "fullpage"].includes(mode)
      ? await screenshot(tab, mode)
      : await saveItem(tab, mode, selection, srcUrl, frameId);
    if (!item) return;
    if (details || mode === "research" || mode === "selection-context") return await review(tab, item);
    const res = await chrome.runtime.sendNativeMessage("local.adib.stash", item);
    if (res.error) throw new Error(res.error);
    await badge("✓");
    await chrome.action.setTitle({ tabId: tab.id, title: "" });
    setTimeout(() => badge(""), 2300);
  } catch (e) {
    await badge("!");
    await chrome.action.setTitle({ tabId: tab.id, title: e.message });
  }
}

async function saveItem(tab, mode, selection, srcUrl, frameId) {
  const item = { url: tab.url };
  if (mode === "review") {
    await requireSameTab(tab);
    return review(tab);
  }
  if (mode === "image") {
    if (!/^https?:\/\//.test(srcUrl)) throw new Error("Choose an HTTP or HTTPS image.");
    item.url = srcUrl;
  } else if (mode === "selection" || mode === "selection-context") {
    if (!selection?.trim()) throw new Error("Select some text first");
    item.title = tab.title;
    if (selection.length > 24000 || Array.from(selection).length > 12000)
      throw new Error("Select up to 12,000 characters.");
    item.notes = selection.trim();
    item.highlight = true;
    if (mode === "selection-context") {
      if (tab.incognito || frameId)
        throw new Error("Save the selected text without nearby text in this window or frame.");
      await requireSameTab(tab);
      const [capture] = await chrome.scripting.executeScript({
        target: { tabId: tab.id }, func: selectionContext, args: [selection],
      });
      if (!capture?.result)
        throw new Error("Cannot read nearby text. Select the passage again, or save only the selected text.");
      item.context = capture.result;
    }
  } else if (["reader", "complete", "research"].includes(mode)) {
    await requireSameTab(tab);
    const [{ result }] = await chrome.scripting.executeScript({
      target: { tabId: tab.id }, func: articleCopy, args: [mode !== "reader"],
    });
    if (!result) throw new Error("No article saved.");
    if (result.error) throw new Error(result.error);
    item.title = tab.title;
    item.reader = result.text;
    if (result.images.length) item.readerImages = result.images;
  } else if (mode === "page" || mode === "visual") {
    const { screenshots } = await chrome.storage.local.get(defaults);
    if (!screenshots && mode === "visual") throw new Error("Enable screenshots first.");
    const [{ result }] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => (
        document.querySelector('[data-testid="tweetText"]')?.innerText ||
        document.querySelector('meta[name=description],meta[property="og:description"]')?.content ||
        document.querySelector("article p")?.textContent || ""
      ).slice(0, 900),
    });
    item.title = tab.title;
    item.description = result;
    if (screenshots) {
      await requireSameTab(tab);
      item.capture = await chrome.tabs.captureVisibleTab(tab.windowId, {
        format: "jpeg", quality: 66,
      });
      if (item.capture.length > 11000000) throw new Error("Image too large. Try Save as → Lightweight.");
    }
  }
  await requireSameTab(tab);
  return item;
}

// Runs in Chromium’s isolated world. Never request missing assets or read
// cookies, form values or markup. An unreadable canvas skips just that image.
function articleCopy(withImages) {
  const content = document.querySelector("article") || document.querySelector("main");
  if (!content?.getClientRects().length || content.isContentEditable) return null;
  const what = withImages ? "visible article text and up to four loaded images" : "visible article text";
  if (!confirm("Save " + what + " locally and include it in Stash backups? It may contain signed-in or personal content.")) return null;
  const text = content.innerText.trim();
  if (!text) return null;
  if (new TextEncoder().encode(text).length > 262144) return { error: "Article exceeds 256 KiB." };
  const images = [];
  if (withImages) {
    let remaining = 512 * 1024 - 16;
    for (const img of Array.from(content.querySelectorAll("img")).slice(0, 32)) {
      if (images.length === 4) break;
      if (!img.complete || !img.checkVisibility({ opacityProperty: true, visibilityProperty: true }) ||
          img.naturalWidth < 64 || img.naturalHeight < 64) continue;
      try {
        const canvas = document.createElement("canvas");
        const ratio = Math.min(1, 1024 / Math.max(img.naturalWidth, img.naturalHeight));
        canvas.width = Math.max(1, Math.round(img.naturalWidth * ratio));
        canvas.height = Math.max(1, Math.round(img.naturalHeight * ratio));
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = "white";
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
        const jpeg = canvas.toDataURL("image/jpeg", 0.76).split(",")[1];
        if (jpeg && jpeg.length <= remaining) {
          images.push(jpeg);
          remaining -= jpeg.length;
        }
      } catch { /* Browser denied pixel access. Keep the text. */ }
    }
  }
  return { text, images };
}

// Chrome serializes this function into its isolated world. Bound the context to
// the two text nodes the user actually selected, avoiding unrelated elements.
function selectionContext(expected) {
  const selected = window.getSelection();
  if (selected?.rangeCount !== 1 || selected.isCollapsed) return null;
  const range = selected.getRangeAt(0);
  const canonical = text => text.trim().replace(/\s+/g, " ");
  if (canonical(range.toString()) !== canonical(expected)) return null;
  const { startContainer, startOffset, endContainer, endOffset } = range;
  function readable(node) {
    const parent = node.parentElement;
    return node.nodeType === Node.TEXT_NODE && parent && document.body?.contains(parent) &&
      !parent.isContentEditable && !parent.closest("input, textarea, select, script, style, [hidden]");
  }
  if (!readable(startContainer) || !readable(endContainer)) return null;

  const position = [startOffset];
  for (let node = startContainer; node !== document.body; node = node.parentNode) {
    let index = 0;
    for (let previous = node.previousSibling; previous; previous = previous.previousSibling) {
      if (++index > 10000) return null;
    }
    position.push(index);
    if (position.length > 40) return null;
  }
  // Two UTF-16 units per character accommodate non-BMP text without copying a
  // whole text node merely to count the characters next to the range.
  const before = startContainer.data.slice(Math.max(0, startOffset - 160), startOffset);
  const after = endContainer.data.slice(endOffset, endOffset + 160);
  return {
    position: position.reverse().join("."),
    prefix: Array.from(before).slice(-80).join(""),
    suffix: Array.from(after).slice(0, 80).join(""),
  };
}
