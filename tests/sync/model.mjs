// Offline specification only. One already-scoped library; URLs are already cleaned.
const idPattern = /^[a-z0-9-]+:[1-9][0-9]*$/;
const kinds = ['share', 'title', 'note', 'delete', 'restore'];

function check(condition) {
  if (!condition) throw new Error('Invalid v1 sync data');
}

function validate(input) {
  check(Object.keys(input).length === 6);
  const { version, id, url, kind, value, deletes } = input;
  check(version === 1 && typeof id === 'string' && idPattern.test(id));
  check(Number.isSafeInteger(Number(id.split(':')[1])));
  check(typeof url === 'string' && /^https?:\/\//.test(url));
  check(kinds.includes(kind) && typeof value === 'string');
  check(kind !== 'delete' || value === '');
  check(Array.isArray(deletes) && deletes.every((d, i) =>
    typeof d === 'string' && idPattern.test(d) && (!i || d > deletes[i - 1])));
  check(kind !== 'restore' || deletes.length > 0);
  check(!['share', 'delete'].includes(kind) || deletes.length === 0);
  return { version, id, url, kind, value, deletes: [...deletes] };
}

function compare(a, b) {
  const [deviceA, clockA] = a.id.split(':');
  const [deviceB, clockB] = b.id.split(':');
  return Number(clockA) - Number(clockB) || (deviceA < deviceB ? -1 : deviceA > deviceB ? 1 : 0);
}

export function merge(...logs) {
  const events = new Map();
  for (const input of logs.flat()) {
    const event = validate(input);
    const prior = events.get(event.id);
    check(!prior || JSON.stringify(prior) === JSON.stringify(event));
    events.set(event.id, event);
  }
  return [...events.values()].sort(compare);
}

function tombstones(log) {
  return log.filter(e => e.kind === 'delete').map(e => e.id).sort();
}

export function read(log, url) {
  const events = merge(log).filter(e => e.url === url);
  const deletes = tombstones(events);
  const current = events.filter(e => e.deletes.join() === deletes.join());
  const start = deletes.length
    ? current.findLast(e => e.kind === 'restore')
    : current.find(e => e.kind === 'share');
  if (!start) return deletes.length ? { deleted: true, deletes } : null;
  return {
    title: current.findLast(e => e.kind === 'title')?.value ?? start.value,
    note: current.findLast(e => e.kind === 'note')?.value ?? '',
  };
}

// The durable log doubles as an outbox: never discard events on acknowledgement.
export function append(log, device, url, kind, value = '') {
  const events = merge(log);
  const clock = events.length ? Number(events.at(-1).id.split(':')[1]) + 1 : 1;
  const state = read(events, url);
  if (kind === 'restore') check(state?.deleted);
  if (kind === 'title' || kind === 'note') check(state && !state.deleted);
  const deletes = ['share', 'delete'].includes(kind)
    ? [] : tombstones(events.filter(e => e.url === url));
  return merge(events, [{ version: 1, id: device + ':' + clock, url, kind, value, deletes }]);
}

export function checkpoint(log) {
  return JSON.stringify({ version: 1, events: merge(log) });
}

export function recover(serialized, local = []) {
  const snapshot = JSON.parse(serialized);
  check(Object.keys(snapshot).length === 2);
  check(snapshot.version === 1 && Array.isArray(snapshot.events));
  return merge(local, snapshot.events);
}

// One independently permissioned journal per (library, collection). The caller
// supplies authenticated envelope fields and owner-approved membership.
// Earlier writers' accepted events survive rotation in the local checkpoint.
export function receive(scope, local, packet) {
  const { library, collection, epoch, writers } = scope;
  check([library, collection].every(id => typeof id === 'string' && id.length > 0));
  check(Number.isSafeInteger(epoch) && epoch > 0);
  check(packet.library === library && packet.collection === collection && packet.epoch === epoch);
  check(Array.isArray(writers) && writers.includes(packet.writer));
  check(Array.isArray(packet.events));
  const incoming = merge(packet.events);
  check(incoming.every(event => event.id.split(':')[0] === packet.writer));
  return merge(local, incoming);
}

// A local move projects into independent journals. Missing entries in the map
// are local-only. Never copy a source history or identify the other endpoint.
// Stage both changes before replacing either journal.
export function move(journals, device, from, to, { url, title, note }) {
  check(from !== to);
  const next = new Map(journals);
  if (next.has(from)) {
    next.set(from, append(next.get(from), device, url, 'delete'));
  }
  if (next.has(to)) {
    const destination = next.get(to);
    // An existing edit or deletion needs an explicit user decision.
    check(read(destination, url) === null);
    let log = append(destination, device, url, 'share', title);
    if (note) log = append(log, device, url, 'note', note);
    next.set(to, log);
  }
  return next;
}
