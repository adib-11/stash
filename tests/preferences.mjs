import test from "node:test";
import assert from "node:assert/strict";
import { protectedStore } from "../src/preferences.ts";

test("protected notes, tracking and update preferences stay with the selected library", async () => {
  const saved = { automaticUpdates:"on", recentQueries:"old" };
  const write = async (key, value) => {
    if (value === null) delete saved[key];
    else saved[key] = value;
  };
  const store = protectedStore(saved, write, assert.fail);
  assert.equal(store.getItem("automaticUpdates"), "on");
  store.removeItem("recentQueries");
  store.setItem("stash.boards.v1", "private");
  assert.equal(store.getItem("stash.boards.v1"), "private");
  const separate = protectedStore({}, write, assert.fail);
  assert.equal(separate.getItem("automaticUpdates"), "off");
  assert.equal(separate.getItem("stash.boards.v1"), null);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(saved, { automaticUpdates:"on", "stash.boards.v1":"private" });
});

test("pending edits coalesce and a failed write does not stop later saves", async () => {
  const writes = [];
  let errors = 0;
  const store = protectedStore({}, async (_key, value) => {
    writes.push(value);
    if (value === "a") throw new Error("busy");
  }, () => errors++);
  for (const note of ["a","ab","abc"]) store.setItem("stash.boards.v1",note);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(errors,1);
  assert.deepEqual(writes,["a","abc"]);
});
