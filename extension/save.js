const defaults = { screenshots: true };
const tip = (enabled) => enabled
  ? "Save page and visible screenshot to Stash. Right-click for options."
  : "Save page without a screenshot. Right-click for options.";

chrome.runtime.onInstalled.addListener(async () => {
  const { screenshots } = await chrome.storage.local.get(defaults);
  await chrome.action.setTitle({ title: tip(screenshots) });
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: "url", title: "Save URL only to Stash", contexts: ["action", "page"],
    });
    chrome.contextMenus.create({
      id: "review", title: "Review page or tabs with notes…", contexts: ["action", "page"],
    });
    chrome.contextMenus.create({
      id: "image", title: "Save image URL to Stash", contexts: ["image"],
    });
    chrome.contextMenus.create({
      id: "reader", title: "Save article text offline", contexts: ["action", "page"],
    });
    chrome.contextMenus.create({
      id: "selection", title: "Save selected text to Stash", contexts: ["selection"],
    });
    chrome.contextMenus.create({
      id: "screenshots", title: "Include visible screenshot on toolbar save",
      contexts: ["action"], type: "checkbox", checked: screenshots,
    });
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === "screenshots") {
    await chrome.storage.local.set({ screenshots: info.checked });
    await chrome.action.setTitle({ title: tip(info.checked) });
  } else if (tab && (!info.pageUrl || info.pageUrl === tab.url)) {
    await save(tab, info.menuItemId, info.selectionText, info.srcUrl);
  }
});
chrome.action.onClicked.addListener((tab) => save(tab, "page"));

async function requireSameTab(tab) {
  const [active] = await chrome.tabs.query({ active: true, windowId: tab.windowId });
  if (active?.id !== tab.id || active.url !== tab.url || active.pendingUrl)
    throw new Error("Tab changed. Try again.");
}

async function review({ id, windowId, url, title, groupId, incognito }) {
  // Avoid putting potentially sensitive URLs in extension history.
  const token = crypto.randomUUID();
  await chrome.storage.session.set({ [token]: { id, windowId, url, title, groupId, incognito } });
  try {
    await chrome.windows.create({
      type: "popup", url: chrome.runtime.getURL("review.html#" + token),
      width: 510, height: 680, incognito: !!incognito,
    });
  } catch (error) {
    await chrome.storage.session.remove(token);
    throw error;
  }
}

async function save(tab, mode, selection, srcUrl) {
  const badge = (text) => chrome.action.setBadgeText({ tabId: tab.id, text });
  try {
    if (!/^https?:\/\//.test(tab.url)) throw new Error("Open a website first");
    const item = { url: tab.url };
    if (mode === "review") {
      await requireSameTab(tab);
      return await review(tab);
    }
    if (mode === "image") {
      if (!/^https?:\/\//.test(srcUrl)) throw new Error("Choose an HTTP or HTTPS image.");
      item.url = srcUrl;
    } else if (mode === "selection") {
      if (!selection?.trim()) throw new Error("Select some text first");
      item.title = tab.title;
      if (selection.length > 12000) throw new Error("Select up to 12,000 characters.");
      item.notes = selection.trim();
      item.highlight = true;
    } else if (mode === "reader") {
      await requireSameTab(tab);
      const [{result}] = await chrome.scripting.executeScript({
        target: {tabId:tab.id},
        func: () => {
          const content = document.querySelector("article") || document.querySelector("main");
          if (!content?.getClientRects().length || content.isContentEditable) return "";
          const text = content.innerText.trim();
          if (!text || !confirm("Save this article’s visible text locally and include it in Stash backups? It may contain signed-in or personal content.")) return "";
          return text;
        },
      });
      if (!result) throw new Error("No article saved.");
      if (new TextEncoder().encode(result).length > 262144) throw new Error("Article exceeds 256 KiB.");
      item.title = tab.title;
      item.reader = result;
    } else if (mode === "page") {
      const { screenshots } = await chrome.storage.local.get(defaults);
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
        if (item.capture.length > 11000000) throw new Error("Image too large. Try Save URL only.");
      }
    }
    await requireSameTab(tab);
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
