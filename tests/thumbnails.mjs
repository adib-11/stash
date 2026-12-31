import assert from "node:assert/strict";
import { pictureWidth, subscribePicture } from "../src/thumbnails.ts";

assert.equal(pictureWidth(0, 0, 2), 0);
assert.equal(pictureWidth(185, 100, 1), 240);
assert.equal(pictureWidth(185, 100, 2), 480);
assert.equal(pictureWidth(185, 280, 1), 480);
assert.equal(pictureWidth(300, 140, 2), 720);

let calls = 0;
let length = 10;
globalThis.requestAnimationFrame = (run) => setImmediate(run);
globalThis.window = { __TAURI_INTERNALS__: {
  async invoke(cmd, { keys, widths }) {
    assert.equal(cmd, "thumbnails");
    assert.ok(keys.length <= 12);
    calls += keys.length;
    return widths.map((size, i) => [i, String(size).padEnd(length, "x")]);
  }
}};
const load = (id, size = 240, rev = 1) =>
  new Promise((resolve) => subscribePicture(id, rev, size, resolve));
const images = await Promise.all([load(1), load(1), load(1, 480), load(1, 240, 2)]);
assert.deepEqual(images.map((v) => v.slice(0, 3)), ["240", "240", "480", "240"]);
assert.equal(calls, 3);
await Promise.all(Array.from({length: 125}, (_, i) => load(2 + i)));
await load(1);
assert.equal(calls, 128);
await load(127);
await load(1, 480);
assert.equal(calls, 130);
length = 5 * 1024 * 1024;
await load(128);
await load(129);
await load(128);
assert.equal(calls, 133);
