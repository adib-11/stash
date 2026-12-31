// Never send browser-only fields, favicons, session IDs or pending destinations.
export function snapshot(tabs, source, scope, groups = []) {
  if (scope === "group" && !(source.groupId >= 0))
    throw new Error("This page is not in a tab group.");
  const seen = new Set();
  const rows = [];
  for (const tab of tabs) {
    if (tab.windowId !== source.windowId || tab.incognito !== source.incognito ||
        tab.pendingUrl || (scope === "group" && tab.groupId !== source.groupId)) continue;
    if (!URL.canParse(tab.url)) continue;
    const url = new URL(tab.url);
    if (!["https:", "http:"].includes(url.protocol) || !url.hostname.includes(".") ||
        url.username || url.password || seen.has(url.href)) continue;
    seen.add(url.href);
    const group = groups.find(g => g.id === tab.groupId)?.title?.trim().slice(0, 120);
    rows.push({ url: url.href, title: (tab.title || "").slice(0, 240), ...(group && { group }) });
  }
  return rows;
}

// Called directly by a button click. Drop access before displaying the list.
// Saving commits the exact reviewed snapshot, even if other tabs navigate later.
export async function captureTabs(source, scope) {
  const access = { permissions: ["tabs", "tabGroups"] };
  if (!await chrome.permissions.request(access)) throw new Error("Tab access denied. No tabs saved.");
  try {
    const tabs = await chrome.tabs.query({ windowId: source.windowId });
    const current = tabs.find(tab => tab.active);
    if (current?.id !== source.id || current.url !== source.url || current.pendingUrl ||
        (scope === "group" && current.groupId !== source.groupId))
      throw new Error("Source changed. Restart from the page you want to save.");
    const groups = await chrome.tabGroups.query({ windowId: source.windowId });
    return snapshot(tabs, source, scope, groups);
  } finally {
    await chrome.permissions.remove(access);
  }
}
