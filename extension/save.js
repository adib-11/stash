chrome.action.onClicked.addListener(async (tab) => {
  const badge = async (text, title) => {
    await chrome.action.setBadgeText({ tabId: tab.id, text });
    await chrome.action.setTitle({ tabId: tab.id, title });
  };
  try {
    if (!/^https?:/.test(tab.url)) throw Error("Open a website first");
    const [{ result: description }] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () =>
        (
          document.querySelector('[data-testid="tweetText"]')?.innerText ||
          document.querySelector(
            'meta[name=description],meta[property="og:description"]',
          )?.content ||
          document.querySelector("article p")?.textContent ||
          ""
        ).slice(0, 900),
    });
    const capture = await chrome.tabs.captureVisibleTab(tab.windowId, {
      format: "jpeg",
      quality: 66,
    });
    if (
      (await chrome.tabs.query({ active: true, windowId: tab.windowId }))[0]
        ?.id !== tab.id
    )
      throw Error("Tab changed. Try again.");
    const res = await chrome.runtime.sendNativeMessage("local.adib.stash", {
      url: tab.url,
      title: tab.title,
      description,
      capture,
    });
    if (res.error) throw Error(res.error);
    await badge("✓", "Saved in Stash");
    setTimeout(() => badge("", "Save to Stash"), 2300);
  } catch (e) {
    await badge("!", e.message);
  }
});
