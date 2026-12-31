import { invoke } from "@tauri-apps/api/core";

type Listener = (image: string) => void;
type Request = {
  id: number;
  revision: number;
  width: number;
  listeners: Set<Listener>;
  active: boolean;
};

const cache = new Map<string, string>();
const requests = new Map<string, Request>();
const byteBudget = 16 * 1024 * 1024;
const batchSize = 12;
let bytes = 0;
let running = 0;
let frame = 0;

function remember(key: string, image: string) {
  const cost = image.length * 2;
  if (!image || cost > byteBudget) return;
  while (cache.size >= 128 || bytes + cost > byteBudget) {
    const oldest = cache.entries().next().value;
    if (!oldest) break;
    bytes -= oldest[1].length * 2;
    cache.delete(oldest[0]);
  }
  cache.set(key, image);
  bytes += cost;
}

function schedule() {
  if (!frame && running < 2) frame = requestAnimationFrame(flush);
}

function flush() {
  frame = 0;
  if (running >= 2) return;
  const batch = [...requests].filter(([, r]) => !r.active).slice(0, batchSize);
  if (!batch.length) return;
  running++;
  const keys = batch.map(([, r]) => {
    r.active = true;
    return [r.id, r.revision];
  });
  const widths = batch.map(([, request]) => request.width);
  invoke<[number, string][]>("thumbnails", { keys, widths })
    .then((rows) => {
      const images = new Map(rows);
      for (const [index, [key, request]] of batch.entries()) {
        const image = images.get(index);
        if (!image || !request.listeners.size) continue;
        remember(key, image);
        for (const display of request.listeners) display(image);
      }
    })
    .catch(() => {
      // The excerpt remains available when the database is busy.
    })
    .finally(() => {
      for (const [key] of batch) requests.delete(key);
      running--;
      schedule();
    });
  if (batch.length === batchSize) schedule();
}

export function pictureWidth(width: number, height: number, density: number) {
  // object-fit: cover can scale by height on narrow cards.
  const target = Math.max(width, height * 720 / 500) * density;
  if (!target) return 0;
  return target <= 240 ? 240 : target <= 480 ? 480 : 720;
}

export function subscribePicture(id: number, revision: number, width: number, display: Listener) {
  if (!revision || !width) return;
  const key = id + "/" + revision + "/" + width;
  const hit = cache.get(key);
  if (hit) {
    cache.delete(key);
    cache.set(key, hit);
    display(hit);
    return;
  }
  let request = requests.get(key);
  if (!request) {
    request = { id, revision, width, listeners: new Set(), active: false };
    requests.set(key, request);
  }
  request.listeners.add(display);
  schedule();
  return () => {
    request.listeners.delete(display);
    if (!request.active && !request.listeners.size) requests.delete(key);
  };
}
