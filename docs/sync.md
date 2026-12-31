# Optional sync and mobile capture — proposed v1 (#31)

Design only. Local-only remains the default: no account, journal or network
required. Do not wire this model into Stash. Run the synthetic offline tests
from the repository root with `node --test tests/sync.mjs`.

## Identity and revisions

- Scope each journal to one immutable library ID and collection ID. Within it, a link ID is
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

## Collection boundaries

A revision is unique within its journal. Persist immutable project IDs before
enrollment. Desktop project paths change on rename and cannot serve as IDs.
Selection is exact, never inherited by descendants or a smart view. Keep
private collections and unassigned items local. Reserve a separate image ID
namespace with a random UUID generated once at capture, independent of file
name, bytes or a later URL. Keep the ID across retries and moves.

On a move, commit all applicable changes in one local transaction. Emit a
delete in a selected source and a fresh share of current fields in a selected
destination. Never name the opposite collection or export edit history.
If the destination already has a link or tombstone, pause for an explicit
merge or restore decision before changing either side. Remote journals can
arrive separately. Concurrent moves to different destinations may yield two
memberships. Preserve both for reconciliation by a device allowed to see
both. A partial view cannot resolve that conflict safely.

## Proposed transport and recovery for review

- Select a dedicated folder managed by the user’s file provider. Require
  support for offline writes and eventual delivery of immutable objects.
  Grant only that directory. Keep a private local outbox and stage downloads
  outside the live library. Publish opaque random filenames, authenticate and
  encrypt metadata and payload together. The provider can observe sizes,
  timing and counts. Never place a live SQLite file in the folder.
- The owner pairs a new device via a single-use, expiring QR invitation and
  confirms a matching verification string on both screens. Show device name
  and exact collections before approval. Give each approved writer only the
  corresponding collection keys. Store device secrets in OS secure storage.
- Send only new revisions, tracking individual receipts to tolerate gaps.
  Authenticate the writer, scope, epoch and payload before calling the
  modeled receive operation. Peers cannot relay another writer’s revisions
  under their own identity. New members start from an owner-approved
  checkpoint. The offline model assumes trusted membership and does no
  cryptography.
- After loss or removal, freeze publication until remaining devices have
  the latest owner-approved membership and fresh keys for affected scopes.
  Start each new epoch from the last accepted checkpoint. Reject stale
  packets and quarantine offline work for review. Already downloaded data
  stays readable. A folder alone cannot prove freshness against rollback
  or notify disconnected writers. Resolve this before promising immediate
  revocation, especially for devices publishing after offline edits.
- Keep a separate offline recovery code for an encrypted owner recovery
  bundle. Restore into staging, verify membership against a current trusted
  device, rotate keys and enroll a fresh writer before publishing. If no
  current device remains, recover into a new isolated library and review
  missing changes before re-enrollment. Without the code or an authorized
  device there is no remote reset.

## Approval boundary

Agree on provider, key recovery, pairing, permissions and revocation before
connecting real devices. Validate provider behavior, key management and
rollback protection separately. The JavaScript tests exercise synthetic plaintext
events only. They cannot establish confidentiality or enforce revocation
on a disconnected device.

## Offline packet rehearsal

Run `cargo test --locked --manifest-path src-tauri/Cargo.toml sync_packet`.
The test-only Rust module signs a versioned synthetic batch with ring
Ed25519 and encrypts it with age to independently generated recipients.
The signature, writer, scope, epoch and event data travel inside the
ciphertext. The harness checks the expected writer key and scope supplied
separately. It exercises interrupted staging, recovery from disk, removal
of one recipient and retention of another. Previously addressed batches
remain readable by the removed device.

This is a feasibility check, not an interoperable wire format. Recipient
count and length can still be observable. Tests use disposable identities,
a one MiB packet ceiling and a separate recovery recipient. They assume
fresh membership, do not protect against rollback within an epoch, and
do not simulate a crash during filesystem replacement. The JavaScript
model separately checks event semantics. Neither test enables transport.
