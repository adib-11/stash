// swiftc Inbox.swift InboxTest.swift -o build/inbox-test && build/inbox-test
import Foundation
import SQLite3

@main
struct InboxTest {
    static func main() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: directory) }
        let sql = URL(fileURLWithPath: "../inbox.sql")
        let host = Inbox(folder: directory, schema: sql)
        let share = Inbox(folder: directory, schema: sql)
        async let first = host.collections()
        async let second = share.collections()
        let initial = try await [first, second]
        precondition(initial == [[""], [""]])

        let title = "Later 📖"
        try await host.addCollection(title)
        let names = try await share.collections()
        precondition(names == ["", title])
        precondition(cleanLink(URL(string: "https://example.test?utm_medium=x&id=3&fbclid=y")!) ==
                     "https://example.test/?id=3")
        precondition(cleanLink(URL(string: "https://user@example.test/")!) == nil)
        do {
            try await share.save(.link("https://example.test/"), token: "excluded", collection: "Unknown", note: "")
            fatalError("Queued an unknown destination")
        } catch InboxError.unavailable {}
        let link = Payload.link("https://example.test/story")
        for _ in 0..<2 {
            try await share.save(link, token: "retry", collection: title, note: "Alice’s note")
        }
        let bytes = Data([1, 2, 0, 3, 4])
        try await share.save(.image(bytes), token: "photo", collection: "", note: "")
        let restarted = Inbox(folder: directory, schema: sql)
        let entries = try await restarted.entries()
        precondition(entries.map(\.id) == ["photo", "retry"])
        precondition(entries.allSatisfy { $0.state == "queued" })
        precondition(entries[1].collection == title && entries[1].note == "Alice’s note")
        precondition(entries[1].title == "https://example.test/story")

        let original = try await restarted.original("photo")
        precondition(original == bytes && entries[0].isImage && !entries[1].isImage)

        var db: OpaquePointer?
        precondition(sqlite3_open(directory.appendingPathComponent("LocalInbox/local.sqlite").path, &db) == SQLITE_OK)
        defer { sqlite3_close(db) }
        let confirm = """
            INSERT INTO receipt
            SELECT 1,library,device,token,counter,collection,kind FROM inbox
            WHERE original = X'0102000304';
            UPDATE writer SET revoked=1;
            """
        precondition(sqlite3_exec(db, confirm, nil, nil, nil) == SQLITE_OK)
        let after = try await host.entries()
        precondition(after.map(\.state) == ["delivered", "failed"])
        precondition(after[1].reason == "revoked")
        do {
            try await share.save(link, token: "blocked", collection: "", note: "")
            fatalError("Accepted a revoked writer")
        } catch InboxError.unavailable {}
        let final = try await host.entries()
        precondition(final.count == 2)
        print("Inbox persistence, retries, receipts and revocation passed")
    }
}
