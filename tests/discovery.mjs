import { test } from 'node:test';
import assert from 'node:assert/strict';
import { dayMs, recent, weeklySeed } from '../src/discovery.ts';

test('dismissals expire at the selected interval', () => {
  assert.deepEqual(recent({1:1,2:2},7,7*dayMs+1),[2]);
  assert.deepEqual(recent({},7,7*dayMs),[]);
});

test('weekly picks change on Monday UTC', () => {
  const monday = Date.UTC(2026,11,28);
  assert.equal(weeklySeed(monday),weeklySeed(monday+7*dayMs-1));
  assert.notEqual(weeklySeed(monday),weeklySeed(monday-1));
});
