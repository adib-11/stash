import { snapshot, captureTabs } from "./tabs.js";

const byId = id => document.getElementById(id);
const controls = byId("controls");
const status = byId("status");
const rows = byId("rows");
const save = byId("save");
const scopes = ["page", "group", "window"];
let source;
let items = [];
const selected = () => items.filter((_, i) => rows.children[i].firstChild.checked);

function count() {
  const n = selected().length;
  save.textContent = n > 200 ? "Select up to 200" : "Save " + n;
  save.disabled = n === 0 || n > 200;
}

async function review(scope) {
  controls.disabled = true;
  status.textContent = "";
  rows.replaceChildren();
  items = [];
  count();
  for (const id of scopes) byId(id).setAttribute("aria-pressed", String(id === scope));
  try {
    items = scope === "page" ? snapshot([source], source, scope) : await captureTabs(source, scope);
    if (!items.length) throw new Error("No eligible web links found.");
    for (const item of items) {
      const label = document.createElement("label");
      const check = document.createElement("input");
      check.type = "checkbox";
      check.checked = true;
      check.addEventListener("change", count);
      const text = document.createElement("span");
      text.textContent = item.title;
      const url = document.createElement("small");
      url.textContent = item.url;
      text.append(url);
      label.append(check, text);
      rows.append(label);
    }
    count();
  } catch (error) {
    status.textContent = error.message;
  } finally {
    controls.disabled = false;
  }
}

save.addEventListener("click", async () => {
  controls.disabled = true;
  status.textContent = "Saving…";
  try {
    const result = await chrome.runtime.sendNativeMessage("local.adib.stash", {
      tabs: selected(), collection: byId("collection").value, notes: byId("notes").value,
    });
    if (result.error) throw new Error(result.error);
    status.textContent = `Saved ${result.saved} · Already in Stash ${result.duplicates}`;
    const close = document.createElement("button");
    close.textContent = "Close";
    close.onclick = () => window.close();
    status.append(" ", close);
    close.focus();
  } catch (error) {
    status.textContent = error.message;
    controls.disabled = false;
  }
});

try {
  const token = location.hash.slice(1);
  if (!/^[a-f0-9-]{36}$/.test(token)) throw new Error("Open this window from Stash.");
  source = (await chrome.storage.session.get(token))[token];
  await chrome.storage.session.remove(token);
  if (!source) throw new Error("Reopen from the Stash toolbar menu.");
  byId("group").disabled = !(source.groupId >= 0);
  for (const id of scopes) byId(id).onclick = () => review(id);
  await review("page");
} catch (error) {
  status.textContent = error.message;
}
