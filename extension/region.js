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
