import { snapshot, captureTabs } from "./tabs.js";

const byId = id => document.getElementById(id);
const controls = byId("controls");
const status = byId("status");
const rows = byId("rows");
const save = byId("save");
const scopes = ["page", "group", "window"];
let source;
let items = [];
const host = message => chrome.runtime.sendNativeMessage("local.adib.stash", message).then(result => {
  if (result.error) throw new Error(result.error);
  return result;
});
const small = text => {
  const line = document.createElement("small");
  line.textContent = text;
  return line;
};
const selected = () => items.filter((_, i) => rows.querySelectorAll("input")[i].checked);

function count() {
  const n = selected().length;
  save.textContent = n > 200 ? "Select up to 200" : "Save " + n;
  save.disabled = n === 0 || n > 200;
}

// Saved titles and addresses are untrusted text. Never insert them as markup.
function links(found) {
  return found.map(({ url, title, label, collection }) => {
    const row = document.createElement("li");
    const link = document.createElement("a");
    link.textContent = title || label || url;
    if (/^https?:\/\//.test(url)) link.href = url;
    link.target = "_blank";
    link.rel = "noreferrer";
    row.append(link, small([collection, url].filter(Boolean).join(" · ")));
    return row;
  });
}

async function markSaved(labels) {
  try {
    const { saved, collections } = await host({ lookup: items.map(item => item.url).slice(0, 1000) });
    saved.forEach((folder, i) => {
      if (folder !== null) labels[i].append(small("Already in Stash" + (folder && " · " + folder)));
    });
    byId("collections").replaceChildren(...collections.map(name => new Option(name, name)));
  } catch (error) {
    status.textContent ||= "Cannot check saved links. " + error.message;
  }
}

async function review(scope) {
  controls.disabled = true;
  status.textContent = "";
  rows.replaceChildren();
  items = [];
  count();
  for (const id of scopes) byId(id).setAttribute("aria-pressed", String(id === scope));
  try {
    items = source.item ? [source.item]
      : scope === "page" ? snapshot([source], source, scope) : await captureTabs(source, scope);
    if (!items.length) throw new Error("No eligible web links found.");
    const labels = [];
    let group;
    for (const item of items) {
      if (item.group !== group) {
        const heading = document.createElement("h2");
        heading.textContent = item.group || "No named group";
        rows.append(heading);
        group = item.group;
      }
      const label = document.createElement("label");
      const check = document.createElement("input");
      check.type = "checkbox";
      check.checked = true;
      check.addEventListener("change", count);
      const text = document.createElement("span");
      text.textContent = item.title;
      text.append(small(item.url));
      labels.push(text);
      label.append(check, text);
      rows.append(label);
    }
    count();
    void markSaved(labels); // It reports its own errors. Do not hold up the review.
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
    const { item } = source;
    const collection = byId("collection").value;
    const notes = byId("notes").value;
    const result = await host(item
      ? { ...item, collection, [item.highlight ? "annotation" : "notes"]: notes }
      : { tabs: selected(), collection, notes });
    status.textContent = item ? "Saved" : `Saved ${result.saved} · Already in Stash ${result.duplicates}`;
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

byId("related").addEventListener("toggle", async event => {
  const box = event.target;
  if (!box.open || box.children.length > 1) return;
  const list = document.createElement("ul");
  box.append(list);
  try {
    const { url, title } = source.item || source;
    const { related } = await host({ related: { url, title } });
    list.append(...links(related));
    if (!related.length) list.textContent = "No related links.";
  } catch (error) {
    list.textContent = error.message;
  }
});

let latest;
async function search(event) {
  event?.preventDefault();
  const query = latest = byId("query").value;
  status.textContent = "Searching…";
  try {
    const { items: found, total } = await host({ search: query });
    if (query !== latest) return;
    byId("results").replaceChildren(...links(found));
    status.textContent = found.length < total ? `Showing ${found.length} of ${total}` : `Links found: ${total}`;
  } catch (error) {
    byId("results").replaceChildren();
    status.textContent = error.message;
  }
}

// Add notes to one finished capture. The page may have changed since.
function showItem({ capture, reader, readerImages = [], highlight, notes, context, fileKind, file }) {
  if (fileKind === "screenshot") capture = "data:image/jpeg;base64," + file;
  byId("scopes").hidden = true;
  byId("hint").textContent = "Review this capture before saving.";
  byId("collection").placeholder = "Blank uses filing rules";
  byId("noteLabel").textContent = highlight ? "Annotation" : "Notes";
  byId("existing").textContent = "An existing link keeps its collection.";
  const preview = document.createElement(capture ? "img" : "blockquote");
  if (capture) Object.assign(preview, { src: capture, alt: "Captured screenshot" });
  else if (highlight && context) {
    const quote = document.createElement("mark");
    quote.textContent = notes;
    preview.append(context.prefix, quote, context.suffix);
    byId("hint").textContent = "Review the highlighted quote and nearby text. Save includes both in Stash and backups.";
  } else preview.textContent = reader || (highlight ? notes : "");
  rows.append(preview);
  for (const image of readerImages) {
    const picture = document.createElement("img");
    picture.src = "data:image/jpeg;base64," + image;
    picture.alt = "Offline article illustration";
    rows.append(picture);
  }
}

if (location.hash === "#library") {
  document.querySelector("h1").textContent = document.title = "Search Stash";
  controls.hidden = true;
  byId("library").hidden = false;
  byId("library").addEventListener("submit", search);
  byId("query").focus();
  await search();
} else try {
  const token = location.hash.slice(1);
  if (!/^[a-f0-9-]{36}$/.test(token)) throw new Error("Open this window from Stash.");
  source = (await chrome.storage.session.get(token))[token];
  await chrome.storage.session.remove(token);
  if (!source) throw new Error("Reopen from the Stash toolbar menu.");
  byId("group").disabled = !(source.groupId >= 0);
  for (const id of scopes) byId(id).onclick = () => review(id);
  await review("page");
  if (source.item) showItem(source.item);
} catch (error) {
  status.textContent = error.message;
}
