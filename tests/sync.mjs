import assert from 'node:assert/strict';
import test from 'node:test';
import { append, checkpoint, merge, move, read, receive, recover } from './sync/model.mjs';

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

const scope = { library: 'one', collection: 'work', epoch: 1, writers: ['desktop', 'phone'] };
const packet = { library: 'one', collection: 'work', epoch: 1, writer: 'phone',
  events: edit(base, 'phone', 'title', 'On device').slice(1) };

test('incremental delivery is scoped to a library, collection and authenticated writer', () => {
  const log = receive(scope, base, packet);
  assert.deepEqual(receive(scope, log, packet), log);
  assert.equal(read(log, url).title, 'On device');
  for (const change of [{ library: 'two' }, { collection: 'other' }, { epoch: 2 },
    { writer: 'desktop' }, { events: [...packet.events, ...base] }]) {
    assert.throws(() => receive(scope, base, { ...packet, ...change }));
  }
  assert.equal(read(base, url).title, 'Story');
});

test('rotation retains accepted history and rejects stale or revoked writers after restart', () => {
  const accepted = recover(checkpoint(receive(scope, base, packet)));
  const rotated = { ...scope, epoch: 2, writers: ['desktop'] };
  assert.throws(() => receive(rotated, accepted, packet));
  assert.throws(() => receive(rotated, accepted, { ...packet, epoch: 2 }));
  assert.throws(() => receive(rotated, accepted, { ...packet, writer: 'desktop', events: base }));
  const fresh = edit(accepted, 'desktop', 'note', 'Current').slice(-1);
  assert.deepEqual(read(receive(rotated, accepted,
    { ...packet, writer: 'desktop', epoch: 2, events: fresh }), url),
    { title: 'On device', note: 'Current' });
});

test('moving across selection boundaries reveals only the destination snapshot or source delete', () => {
  const item = { url, title: 'Public', note: 'Current' };
  const selected = new Map([['work', base], ['reading', []]]);
  const out = move(selected, 'desktop', 'work', 'private', item);
  assert.equal(out.has('private'), false);
  assert.deepEqual(out.get('work').slice(1).map(e => [e.kind, e.value]), [['delete', '']]);
  assert.equal(read(merge(out.get('work'), packet.events), url).deleted, true);
  const into = move(out, 'desktop', 'private', 'reading', item);
  const across = move(selected, 'desktop', 'work', 'reading', item);
  assert.deepEqual(into, across);
  assert.deepEqual(read(across.get('reading'), url), { title: 'Public', note: 'Current' });
  assert.doesNotMatch(checkpoint(across.get('reading')), /Story|private|work/);
  assert.deepEqual(move(selected, 'desktop', 'local', 'private', item), selected);
});

test('destination collisions and tombstones leave both original journals intact', () => {
  for (const target of [base, edit(base, 'phone', 'delete')]) {
    const logs = new Map([['work', base], ['reading', target]]);
    assert.throws(() => move(logs, 'desktop', 'work', 'reading', { url, title: 'New' }));
    assert.deepEqual(logs, new Map([['work', base], ['reading', target]]));
  }
});
