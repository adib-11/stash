# Optional sync and mobile capture — proposed v1 (#31)

Design only. Local-only remains the default: no account, journal or network
required. Do not wire this model into Stash. Run the synthetic offline tests
from the repository root with `node --test tests/sync/model.test.mjs`.

## Identity and revisions

- Scope each journal to one immutable library ID. Within it, a link ID is
  the exact cleaned URL, not a SQLite row number. Pin desktop URL cleaning
  rules across clients before rollout; the model accepts already-cleaned
  strings. URL changes are delete + share. Collection and device IDs are
  opaque, unique and never reused; rename or move does not change identity.
  Keep IDs and URLs inside the protected payload, not in storage paths.
- Each immutable event carries version 1, URL, kind, string value, sorted
  delete IDs and revision ID `device:counter`. A single writer per device
  increments the largest observed counter, including after restart. Compare
  numerically, then by ASCII device ID; never use wall time. Stop on counter
  exhaustion. A cloned or rolled-back writer must enroll with a fresh ID.
- Merge by set union, rejecting conflicting payloads for one revision.
  Independent shares of the same URL create one entry; the lowest revision
  supplies the initial title. Explicit title and note edits win separately
  by highest revision, including empty strings. Retain losing edits in history.
  No share can overwrite an explicit edit.

## Deletion and recovery

Every delete adds a permanent tombstone. Only an explicit restore naming
**all** known tombstones can reopen a link. A concurrent unseen delete wins
when it arrives. The sorted set of delete IDs defines the generation: ordinary
shares always target the original generation; edits target the observed one.
Ignore earlier generations. Highest matching restore supplies a fresh title,
with notes initially empty. Concurrent restores share that generation.

The journal doubles as the offline queue. A future iOS/Android share sheet
must commit the event and counter atomically before confirming a save.
Retry the same revision after interruption or a lost acknowledgement.
Replay the entire journal in any order; a high counter alone cannot prove
delivery of lower revisions. No compaction or tombstone expiry in v1.

Checkpoint format: `{ "version": 1, "events": [...] }` in revision order.
Write a new checkpoint atomically and retain the previous good copy. Parse,
validate and merge with pending local events in staging before switching.
Reject truncated JSON, unsupported versions or ID collisions without replacing
live state. Future migrations must preserve IDs and tombstones and keep a
rollback copy. A stale checkpoint alone cannot recover later deletions:
reconcile with current peers before publishing. This is not a Stash backup
format. The model simulates recovery in memory, not disk durability.

## Approval boundary

Before any transport, agree on user-selected storage, end-to-end encryption
and recovery, enrollment and revocation, and collection permissions (including
moves across scopes). Only explicitly selected collections should sync.
Revocation must block future access, not promise erasure of downloaded copies.
The model assumes trusted inputs from one scope and covers links, title and
note only. No services, keys, device controls or mobile clients are implemented.
