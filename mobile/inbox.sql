-- One private database per (library, device) enrollment. Install once.
BEGIN IMMEDIATE;

CREATE TABLE writer (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    library TEXT NOT NULL CHECK (length(library) > 0),
    device TEXT NOT NULL CHECK (length(device) > 0 AND device NOT GLOB '*[^a-z0-9-]*'),
    clock INTEGER NOT NULL DEFAULT 0
        CHECK (typeof(clock) = 'integer' AND clock BETWEEN 0 AND 9007199254740991),
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1))
);

CREATE TRIGGER protect_writer BEFORE UPDATE ON writer
WHEN NEW.library <> OLD.library OR NEW.device <> OLD.device
    OR NEW.clock < OLD.clock OR NEW.revoked < OLD.revoked
BEGIN
    SELECT RAISE(ABORT, 'invalid writer transition');
END;

-- Empty string is the default inbox, which also requires explicit permission.
CREATE TABLE allowed (collection TEXT PRIMARY KEY NOT NULL);

CREATE TABLE captures (
    token TEXT PRIMARY KEY NOT NULL CHECK (length(token) > 0),
    counter INTEGER UNIQUE NOT NULL CHECK (counter > 0),
    collection TEXT NOT NULL,
    note TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('link', 'image')),
    url TEXT,
    original BLOB,
    failure TEXT CHECK (failure IN ('network', 'incompatible', 'rejected')),
    delivered INTEGER NOT NULL DEFAULT 0 CHECK (delivered IN (0, 1)),
    CHECK (
        (kind = 'link' AND original IS NULL AND typeof(url) = 'text'
            AND (url GLOB 'https://?*' OR url GLOB 'http://?*'))
        OR (kind = 'image' AND url IS NULL AND typeof(original) = 'blob'
            AND length(original) > 0)
    )
);

CREATE TRIGGER immutable_capture BEFORE UPDATE OF
    token, counter, collection, note, kind, url, original ON captures
BEGIN
    SELECT RAISE(ABORT, 'capture is immutable');
END;

-- A retry after losing the commit result must return the original revision.
CREATE VIEW enqueue AS SELECT token, collection, note, kind, url, original FROM captures;
CREATE TRIGGER save_capture INSTEAD OF INSERT ON enqueue
BEGIN
    SELECT RAISE(IGNORE) WHERE EXISTS (
        SELECT 1 FROM captures WHERE token = NEW.token AND collection = NEW.collection
            AND note = NEW.note AND kind = NEW.kind
            AND url IS NEW.url AND original IS NEW.original
    );
    SELECT RAISE(ABORT, 'writer unavailable')
        WHERE NOT EXISTS (SELECT 1 FROM writer WHERE revoked = 0);
    UPDATE writer SET clock = clock + 1 WHERE singleton = 1;
    INSERT INTO captures(token, counter, collection, note, kind, url, original)
        SELECT NEW.token, clock, NEW.collection, NEW.note, NEW.kind, NEW.url, NEW.original
        FROM writer;
END;

CREATE VIEW inbox AS
SELECT library, device, token, counter, collection, kind, note, url, original,
    CASE WHEN delivered THEN 'delivered'
         WHEN revoked OR allowed.collection IS NULL OR failure IS NOT NULL THEN 'failed'
         ELSE 'queued' END AS state,
    CASE WHEN delivered THEN NULL
         WHEN revoked THEN 'revoked'
         WHEN allowed.collection IS NULL THEN 'excluded'
         ELSE failure END AS reason
FROM captures JOIN writer ON writer.singleton = 1 LEFT JOIN allowed USING (collection);

-- Only pass authenticated, committed library receipts here. A storage upload
-- or transport acknowledgement is never a receipt.
CREATE VIEW receipt AS
SELECT 1 AS version, library, device, token, counter, collection, kind
FROM inbox WHERE state = 'delivered';

CREATE TRIGGER confirm_capture INSTEAD OF INSERT ON receipt
BEGIN
    SELECT RAISE(ABORT, 'unmatched receipt') WHERE NEW.version IS NOT 1 OR NOT EXISTS (
        SELECT 1 FROM inbox WHERE library = NEW.library AND device = NEW.device
            AND token = NEW.token AND counter = NEW.counter
            AND collection = NEW.collection AND kind = NEW.kind
            AND (reason IS NULL OR reason NOT IN ('revoked', 'excluded'))
    );
    UPDATE captures SET delivered = 1, failure = NULL WHERE token = NEW.token;
END;

PRAGMA user_version = 1;
COMMIT;
