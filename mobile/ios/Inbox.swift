import Foundation
import SQLite3

struct Entry: Identifiable {
    let id: String
    let isImage: Bool
    let title: String
    let note: String
    let collection: String
    let state: String
    let reason: String
}

enum Payload {
    case link(String)
    case image(Data)
}

func cleanLink(_ url: URL) -> String? {
    guard var parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
          let scheme = parts.scheme?.lowercased(), ["https", "http"].contains(scheme),
          parts.user == nil, parts.password == nil,
          let host = parts.host, host.contains("."), !host.contains(" ") else { return nil }
    parts.scheme = scheme
    if parts.path.isEmpty { parts.path = "/" }
    let kept = parts.queryItems?.filter {
        !$0.name.hasPrefix("utm_") && !["fbclid", "gclid", "mc_cid"].contains($0.name)
    } ?? []
    parts.queryItems = kept.isEmpty ? nil : kept
    return parts.string
}

enum InboxError: Error {
    case unavailable, unsupported, invalid
}

// The extension and the host have separate processes. SQLite serializes
// writers across them, while this actor keeps disk work off the UI thread.
actor Inbox {
    private let folder: URL?
    private let schema: URL?

    init(folder: URL?, schema: URL?) {
        self.folder = folder
        self.schema = schema
    }

    private func withDatabase<T>(_ body: (OpaquePointer) throws -> T) throws -> T {
        guard let folder, let schema else { throw InboxError.unavailable }
        var directory = folder.appendingPathComponent("LocalInbox", isDirectory: true)
        #if os(iOS)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true,
                                                attributes: [.protectionKey: FileProtectionType.complete])
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try directory.setResourceValues(values)
        #else
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        #endif
        let path = directory.appendingPathComponent("local.sqlite").path
        var handle: OpaquePointer?
        defer { sqlite3_close(handle) }
        guard sqlite3_open(path, &handle) == SQLITE_OK, let db = handle else {
            throw InboxError.unavailable
        }
        sqlite3_busy_timeout(db, 3000)
        func execute(_ sql: String) throws {
            guard sqlite3_exec(db, sql, nil, nil, nil) == SQLITE_OK else {
                throw InboxError.unavailable
            }
        }
        try execute("PRAGMA synchronous=FULL")
        func version() throws -> String {
            try statement(db, "PRAGMA user_version") { row in
                guard sqlite3_step(row) == SQLITE_ROW else { throw InboxError.unavailable }
                return text(row, 0)
            }
        }
        if try version() == "0" {
            // A simultaneous launch can install the schema between our
            // version check and BEGIN. Only proceed with a committed v1.
            let script = try String(contentsOf: schema, encoding: .utf8)
            do { try execute(script) } catch {
                _ = sqlite3_exec(db, "ROLLBACK", nil, nil, nil)
                guard try version() == "1" else { throw error }
            }
        }
        guard try version() == "1" else { throw InboxError.unsupported }
        // Keep local capture identities separate from future enrollment.
        try execute("""
            BEGIN IMMEDIATE;
            INSERT INTO allowed SELECT '' WHERE NOT EXISTS (SELECT 1 FROM writer);
            INSERT INTO writer(singleton,library,device)
            SELECT 1, 'local', lower(hex(randomblob(16))) WHERE NOT EXISTS (SELECT 1 FROM writer);
            COMMIT;
            """)
        return try body(db)
    }

    private func statement<T>(_ db: OpaquePointer, _ sql: String,
                              _ body: (OpaquePointer) throws -> T) throws -> T {
        var raw: OpaquePointer?
        defer { sqlite3_finalize(raw) }
        guard sqlite3_prepare_v2(db, sql, -1, &raw, nil) == SQLITE_OK, let row = raw else {
            throw InboxError.unavailable
        }
        return try body(row)
    }

    private func text(_ row: OpaquePointer, _ column: Int32) -> String {
        guard let value = sqlite3_column_text(row, column) else { return "" }
        return String(cString: value)
    }

    private func bind(_ row: OpaquePointer, _ index: Int32, _ value: String) throws {
        guard !value.utf8.contains(0),
              sqlite3_bind_text(row, index, value, -1, unsafeBitCast(-1, to: sqlite3_destructor_type.self)) == SQLITE_OK
        else { throw InboxError.invalid }
    }

    private func query<T>(_ sql: String, read: (OpaquePointer) -> T) throws -> [T] {
        try withDatabase { db in
            try statement(db, sql) { row in
                var result: [T] = []
                while true {
                    switch sqlite3_step(row) {
                    case SQLITE_ROW: result.append(read(row))
                    case SQLITE_DONE: return result
                    default: throw InboxError.unavailable
                    }
                }
            }
        }
    }

    func entries() throws -> [Entry] {
        try query("""
            SELECT token, coalesce(url, 'Photo'), note, collection, state, reason, kind
            FROM inbox ORDER BY counter DESC
            """) { row in
                Entry(id: text(row, 0), isImage: text(row, 6) == "image", title: text(row, 1), note: text(row, 2),
                      collection: text(row, 3), state: text(row, 4), reason: text(row, 5))
            }
    }

    func original(_ id: String) throws -> Data {
        try withDatabase { db in
            try statement(db, "SELECT original FROM captures WHERE token=? AND kind='image'") { row in
                try bind(row, 1, id)
                guard sqlite3_step(row) == SQLITE_ROW, let bytes = sqlite3_column_blob(row, 0)
                else { throw InboxError.unavailable }
                return Data(bytes: bytes, count: Int(sqlite3_column_bytes(row, 0)))
            }
        }
    }

    func collections() throws -> [String] {
        try query("SELECT collection FROM allowed ORDER BY collection COLLATE NOCASE") { text($0, 0) }
    }

    func addCollection(_ name: String) throws {
        guard !name.isEmpty, name.lowercased() != "inbox" else { throw InboxError.invalid }
        try withDatabase { db in
            try statement(db, "INSERT OR IGNORE INTO allowed VALUES (?)") { row in
                try bind(row, 1, name)
                guard sqlite3_step(row) == SQLITE_DONE else { throw InboxError.unavailable }
            }
        }
    }

    func save(_ payload: Payload, token: String, collection: String, note: String) throws {
        try withDatabase { db in
            guard sqlite3_exec(db, "BEGIN IMMEDIATE", nil, nil, nil) == SQLITE_OK
            else { throw InboxError.unavailable }
            defer {
                if sqlite3_get_autocommit(db) == 0 { sqlite3_exec(db, "ROLLBACK", nil, nil, nil) }
            }
            try statement(db, """
                INSERT INTO enqueue(token,collection,note,kind,url,original) VALUES (?,?,?,?,?,?)
                """) { row in
                try bind(row, 1, token)
                try bind(row, 2, collection)
                try bind(row, 3, note)
                switch payload {
                case .link(let url):
                    try bind(row, 4, "link")
                    try bind(row, 5, url)
                case .image(let data):
                    try bind(row, 4, "image")
                    let result = data.withUnsafeBytes { bytes in
                        sqlite3_bind_blob64(row, 6, bytes.baseAddress, UInt64(bytes.count),
                                            unsafeBitCast(-1, to: sqlite3_destructor_type.self))
                    }
                    guard result == SQLITE_OK else { throw InboxError.unavailable }
                }
                guard sqlite3_step(row) == SQLITE_DONE else { throw InboxError.unavailable }
            }
            try statement(db, "SELECT state FROM inbox WHERE token=?") { row in
                try bind(row, 1, token)
                guard sqlite3_step(row) == SQLITE_ROW, ["queued", "delivered"].contains(text(row, 0))
                else { throw InboxError.unavailable }
            }
            guard sqlite3_exec(db, "COMMIT", nil, nil, nil) == SQLITE_OK
            else { throw InboxError.unavailable }
        }
    }
}
