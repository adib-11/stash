# Offline mobile inbox

[mobile/inbox.sql](../mobile/inbox.sql) is the local SQLite contract for
[#146](https://github.com/adib-11/stash/issues/146). It extends the
[offline sync design](sync.md) with immutable share requests. A request
reserves a revision before any delivery attempt. It is separate from the
desktop journal and cannot be imported as a journal checkpoint.

## Save from the share menu

1. Use a private on-device database per library and device enrollment.
   Protect the file and sidecars with platform data protection and exclude
   them from cloud backups. The SQL itself provides **no encryption**.
   Set `PRAGMA synchronous=FULL` on every connection, keep journaling on,
   and serialize first setup between the app and extension. Install the
   script once on an empty database. Check `PRAGMA user_version` on open
   and refuse unknown versions. In one transaction initialize
   `INSERT INTO writer(singleton,library,device) VALUES(1,?,?)` and add
   each explicitly selected destination to `allowed(collection)`.
   The empty string means the default inbox. It needs permission too.
   Missing setup fails closed. Never replace or reset the writer row.
2. Generate a random unique token once per share action. Preserve it across
   retries of that action. Validate and clean links before binding them.
   Copy the entire image while the temporary share grant is valid. Enforce
   a platform-tested size limit before buffering and reject unsupported
   input visibly. The schema stores bytes, never a temporary file reference.
3. Bind the following statements on the same connection. Use an empty
   string for an omitted note. Bind either `link` with an HTTP(S) URL and
   a null original, or `image` with a null URL and a nonempty original BLOB.

```sql
BEGIN IMMEDIATE;
INSERT INTO enqueue(token,collection,note,kind,url,original) VALUES(?,?,?,?,?,?);
SELECT counter,state,reason FROM inbox WHERE token=?;
COMMIT;
```

Only acknowledge the local save after reading the row and committing.
On any failure roll back and show a retry option. A busy database, lack
of space or expired share grant must never look like a successful save.
A retry with identical data returns the same revision. Reusing a token for
different data aborts. A deliberate second share gets its own token.
For incoming revisions, advance `writer.clock` to the maximum of its
current value and the observed counter in the same transaction as import.

## Delivery contract

- Read `inbox` rows with `state='queued'` in counter order. List only
  metadata until loading one payload. Recheck authorization before each
  transfer. Never keep a database transaction open across network I/O.
- Use the same library, device, counter and token on every attempt, including
  after a lost response. The receiver must atomically record the revision
  with the saved item, reject collisions and repeat the receipt on replay.
  Independent link shares converge by cleaned URL. Images have no URL and
  retain their token across retries. Independent photo deduplication and
  resumable encrypted uploads remain part of #151.
- When offline, leave requests queued. To report a failed attempt use
  `UPDATE captures SET failure=? WHERE token=? AND delivered=0` with
  `network`, `incompatible` or `rejected`. Retry by binding SQL NULL for
  the failure. Never modify the original request.
- Only after authenticating a compatible library's durable acceptance
  of the full payload, bind its reply to
  `INSERT INTO receipt(version,library,device,token,counter,collection,kind) VALUES(?,?,?,?,?,?,?)`.
  Version 1 requires all fields to match. A preview, storage upload or
  acknowledgement of a link without its required data is insufficient.
  An older desktop without image support cannot confirm an image. The
  database retains delivered rows too. Cleanup requires a separate
  retention policy preserving replay protection.
- Remove a destination from `allowed` to exclude it. Reauthorizing it
  resumes eligible pending requests, so show these before confirming.
  On revocation set `UPDATE writer SET revoked=1`, cancel workers and
  require a fresh enrollment. Pending originals remain available locally.
  SQL checks local state only. The receiver must independently enforce
  current permissions even when a sender has stale authorization.

Run `python3 -m unittest discover -s tests -p test_inbox.py` from the
repository root. Tests use synthetic files and SQLite on disk. They do
not test mobile file protection, native share menus, pairing or transport.
