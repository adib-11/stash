import assert from 'node:assert/strict';
import test from 'node:test';
import { append, checkpoint, merge, read, recover } from './sync/model.mjs';

const url = 'https://example.test/story';
const base = append([], 'desktop', url, 'share', 'Story');
const edit = (log, device, kind, value) => append(log, device, url, kind, value);

test('concurrent field edits converge, including same-clock ties and later changes', () => {
  const a = edit(base, 'a', 'title', 'A');
  const b = edit(base, 'b', 'title', 'B');
  const c = edit(base, 'c', 'note', 'Read later');
  const log = merge(a, b, c);
  assert.deepEqual(log, merge(c, merge(b, a), a));
  assert.deepEqual(read(log, url), { title: 'B', note: 'Read later' });
  assert.equal(read(edit(log, 'a', 'title', 'Next'), url).title, 'Next');
});

test('duplicate shares and redelivery neither duplicate the link nor overwrite edits', () => {
  const phone = edit([], 'phone', 'share', 'Mobile');
  const saved = edit(base, 'desktop', 'note', 'Keep');
  const log = merge(phone, saved, phone);
  assert.equal(log.length, 3);
  assert.deepEqual(read(log, url), { title: 'Story', note: 'Keep' });
  assert.deepEqual(read(edit(log, 'phone', 'share', 'Again'), url), read(log, url));
});

test('deletion survives recovery, stale shares, higher-clock edits and partial restores', () => {
  const a = edit(base, 'a', 'delete');
  const b = edit(base, 'b', 'delete');
  const stale = edit(edit(base, 'c', 'note', 'Old'), 'c', 'title', 'Late');
  const partial = edit(a, 'a', 'restore', 'Partial');
  const log = recover(checkpoint(merge(b, partial)), stale);
  assert.deepEqual(read(edit(log, 'c', 'share', 'Again'), url),
    { deleted: true, deletes: ['a:2', 'b:2'] });
  const restored = edit(log, 'b', 'restore', 'New');
  assert.deepEqual(read(merge(restored, stale, a), url), { title: 'New', note: '' });
  assert.equal(read(edit(restored, 'a', 'note', 'Fresh'), url).note, 'Fresh');
});

test('interrupted delivery: restart and resend the entire journal after a lost ack', () => {
  const phone = edit(edit(base, 'phone', 'note', 'Queued'), 'phone', 'delete');
  const disk = checkpoint(phone);
  for (let delivered = 0; delivered <= phone.length; delivered++) {
    const remote = merge(base, phone.slice(0, delivered));
    const replayed = merge(remote, recover(disk).reverse());
    assert.equal(checkpoint(replayed), disk);
    assert.equal(read(replayed, url).deleted, true);
  }
});

test('reject truncated, unsupported or conflicting recovery without changing local data', () => {
  const disk = checkpoint(base);
  assert.throws(() => recover(disk.slice(0, -1), base));
  assert.throws(() => recover('{"version":2,"events":[]}', base));
  assert.throws(() => merge(base, [{ ...base[0], version: 2 }]));
  assert.throws(() => recover(checkpoint(edit([], 'desktop', 'share', 'Collision')), base));
  assert.equal(checkpoint(base), disk);
});
