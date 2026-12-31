// Runs in the isolated world. Only geometry leaves the page; the page never
// receives image bytes. executeScript waits for the selection promise.
export function selectRegion() {
  return new Promise(resolve => {
    const host = document.createElement("div");
    const root = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = `
      dialog { position:fixed; inset:0; width:100vw; height:100vh; max-width:none;
        max-height:none; margin:0; padding:0; border:0; background:transparent;
        overflow:hidden; cursor:crosshair; touch-action:none; user-select:none; }
      dialog::backdrop { background:transparent; }
      span { position:absolute; left:50%; top:16px; transform:translateX(-50%);
        background:#172135; color:white; padding:8px 14px; border-radius:8px;
        font:14px/1.4 system-ui; pointer-events:none; }
      div { position:absolute; outline:2px solid #408aff;
        box-shadow:0 0 0 100vmax #0006; pointer-events:none; }
    `;
    const dialog = document.createElement("dialog");
    dialog.setAttribute("aria-label", "Select screenshot region");
    const hint = document.createElement("span");
    hint.textContent = "Drag to save a region to Stash · Esc to cancel";
    const box = document.createElement("div");
    box.hidden = true;
    dialog.append(hint, box);
    root.append(style, dialog);
    document.documentElement.append(host);

    const events = new AbortController();
    const options = { signal: events.signal };
    const view = [innerWidth, innerHeight, devicePixelRatio, scrollX, scrollY];
    let start;
    function finish(rect) {
      if (events.signal.aborted) return;
      events.abort();
      clearTimeout(timer);
      dialog.close();
      host.remove();
      if (!rect) return resolve(null);
      // Allow the compositor to remove the overlay before capturing.
      requestAnimationFrame(() => requestAnimationFrame(() => resolve({ ...rect, view })));
    }
    const cancel = () => finish(null);
    const timer = setTimeout(cancel, 25000);
    for (const name of ["blur", "resize", "scroll", "pagehide"])
      window.addEventListener(name, cancel, options);
    document.addEventListener("visibilitychange", cancel, options);
    for (const name of ["cancel", "close", "pointercancel", "contextmenu"])
      dialog.addEventListener(name, cancel, options);
    dialog.addEventListener("pointerdown", e => {
      if (!e.isTrusted || !e.isPrimary || e.button !== 0 || start) return;
      dialog.setPointerCapture(e.pointerId);
      start = e;
      hint.hidden = true;
      box.hidden = false;
    }, options);
    function update(e) {
      if (!e.isTrusted || !start || start.pointerId !== e.pointerId) return;
      const left = Math.min(start.clientX, e.clientX);
      const top = Math.min(start.clientY, e.clientY);
      const width = Math.abs(start.clientX - e.clientX);
      const height = Math.abs(start.clientY - e.clientY);
      Object.assign(box.style, {
        left: left + "px", top: top + "px", width: width + "px", height: height + "px",
      });
      if (e.type === "pointerup")
        finish(width >= 4 && height >= 4 ? { left, top, width, height } : null);
    }
    dialog.addEventListener("pointermove", update, options);
    dialog.addEventListener("pointerup", update, options);
    dialog.showModal();
  });
}

export function validateRegion({ left, top, width, height, view: [w, h, scale] }) {
  if (![left, top, width, height, w, h, scale].every(Number.isFinite) ||
      scale <= 0 || left < 0 || top < 0 || width < 4 || height < 4 ||
      left + width > w || top + height > h || (width === w && height === h))
    throw new Error("Select a smaller region inside the page.");
}

export async function cropRegion(data, rect) {
  validateRegion(rect);
  const { left, top, width, height, view: [w, h, scale] } = rect;
  if (!data.startsWith("data:image/png;base64,")) throw new Error("Invalid screenshot.");
  const response = await fetch(data);
  const bitmap = await createImageBitmap(await response.blob());
  try {
    if (Math.abs(bitmap.width - w * scale) > 1 || Math.abs(bitmap.height - h * scale) > 1)
      throw new Error("Viewport changed. Select the region again.");
    // Round inward so fractional edges never include neighboring pixels.
    const x = Math.ceil(left * bitmap.width / w);
    const y = Math.ceil(top * bitmap.height / h);
    const cw = Math.floor((left + width) * bitmap.width / w) - x;
    const ch = Math.floor((top + height) * bitmap.height / h) - y;
    if (cw <= 0 || ch <= 0) throw new Error("Region too small.");
    const canvas = new OffscreenCanvas(cw, ch);
    canvas.getContext("2d").drawImage(bitmap, x, y, cw, ch, 0, 0, cw, ch);
    const jpeg = await canvas.convertToBlob({ type: "image/jpeg", quality: 0.8 });
    if (jpeg.type !== "image/jpeg" || !jpeg.size || jpeg.size > 8200000)
      throw new Error("Cannot encode region. Try a smaller area.");
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result);
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(jpeg);
    });
  } finally {
    bitmap.close();
  }
}

// A page may scroll on its own, change height while loading or navigate during
// a capture. Check the original document on both sides of every screenshot.
export async function fullPage(tab, check) {
  await check();
  const [first] = await chrome.scripting.executeScript({
    target: { tabId: tab.id },
    func: () => {
      if (document.hidden || visualViewport.scale !== 1 ||
          !confirm("Scroll this page and save a full-page screenshot locally and in backups? This can load more content and include signed-in or personal information.")) return null;
      return {
        width: innerWidth, height: innerHeight, scale: devicePixelRatio,
        total: document.scrollingElement.scrollHeight, left: scrollX, top: scrollY,
        wider: document.scrollingElement.scrollWidth > innerWidth + 1,
      };
    },
  });
  if (!first.result || !first.documentId) return null;
  const target = { tabId: tab.id, documentIds: [first.documentId] };
  const { width, height, scale, total, left, top, wider } = first.result;
  if (wider || total > 16 * height || total > 16000 || width * height * scale ** 2 > 20000000) {
    throw new Error("Page too large. Choose a region instead.");
  }
  const ratio = Math.min(1, 1280 / width, 12000 / total);
  const canvas = new OffscreenCanvas(Math.max(1, Math.floor(width * ratio)), Math.max(1, Math.floor(total * ratio)));
  const ctx = canvas.getContext("2d");
  const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
  async function verify(y) {
    const [view] = await chrome.scripting.executeScript({
      target, args: [first.result, y],
      func: (v, y) => !document.hidden && visualViewport.scale === 1 &&
        innerWidth === v.width && innerHeight === v.height && devicePixelRatio === v.scale &&
        Math.abs(scrollY - y) <= 1 && scrollX === 0 && document.scrollingElement.scrollHeight === v.total,
    });
    if (!view?.result) throw new Error("Page changed during capture. Try a region.");
    await check();
  }
  const move = (x, y) => chrome.scripting.executeScript({
    target, args: [x, y], func: (left, top) => scrollTo({ left, top, behavior: "instant" }),
  });
  try {
    for (let start = 0; start < total; start += height) {
      const y = Math.min(start, Math.max(0, total - height));
      await check();
      await move(0, y);
      // Chromium permits at most two visible-tab captures per second.
      await delay(start ? 560 : 150);
      await verify(y);
      const frame = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
      await verify(y);
      if (!frame.startsWith("data:image/png;base64,")) throw new Error("Invalid screenshot.");
      const bitmap = await createImageBitmap(await (await fetch(frame)).blob());
      try {
        if (Math.abs(bitmap.width - width * scale) > 1 || Math.abs(bitmap.height - height * scale) > 1)
          throw new Error("Viewport changed. Try again.");
        const end = Math.min(start + height, total);
        const from = Math.round(start * canvas.height / total);
        const to = Math.round(end * canvas.height / total);
        ctx.drawImage(bitmap, 0, (start - y) * bitmap.height / height, bitmap.width,
          (end - start) * bitmap.height / height, 0, from, canvas.width, to - from);
      } finally { bitmap.close(); }
    }
  } finally {
    await move(left, top).catch(() => {}); // The original document may have closed.
  }
  const blob = await canvas.convertToBlob({ type: "image/jpeg", quality: 0.82 });
  if (blob.type !== "image/jpeg" || !blob.size || blob.size > 6000000)
    throw new Error("Screenshot exceeds 6 MB. Try a region.");
  const file = await new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result.split(",")[1]);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
  await check();
  return { url: tab.url, title: tab.title, reader: "Full-page screenshot · " + tab.url, fileKind: "screenshot", file };
}
