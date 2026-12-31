//! Reader text lives outside card JSON. A stable key survives trash/restore,
//! while queries and backup exports only join against active links.
use super::*;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
const MAX_BYTES: usize = 256 * 1024;
const MAX_VERSIONS: i64 = 8;

pub const SETUP:&str="
CREATE TABLE IF NOT EXISTS reader_versions(id INTEGER PRIMARY KEY AUTOINCREMENT,owner TEXT NOT NULL,captured INTEGER NOT NULL,pinned INTEGER DEFAULT 0,body TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS reader_owner ON reader_versions(owner,id);
CREATE TABLE IF NOT EXISTS reader_budget(id INTEGER PRIMARY KEY CHECK(id=1),mib INTEGER NOT NULL,used INTEGER NOT NULL DEFAULT 0);
INSERT OR IGNORE INTO reader_budget(id,mib) VALUES(1,128);
CREATE VIRTUAL TABLE IF NOT EXISTS reader_fts USING fts5(body,content='reader_versions',content_rowid='id');
CREATE TRIGGER IF NOT EXISTS reader_insert AFTER INSERT ON reader_versions BEGIN
    UPDATE reader_budget SET used=used+octet_length(new.body) WHERE id=1;
    INSERT INTO reader_fts(rowid,body) VALUES(new.id,new.body);
END;
CREATE TRIGGER IF NOT EXISTS reader_delete AFTER DELETE ON reader_versions BEGIN
    UPDATE reader_budget SET used=used-octet_length(old.body) WHERE id=1;
    INSERT INTO reader_fts(reader_fts,rowid,body) VALUES('delete',old.id,old.body);
END;";

fn usage(c: &Connection) -> R<(i64, i64)> {
    c.query_row("SELECT used,mib FROM reader_budget WHERE id=1", [], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .map_err(err)
}

fn store(c: &Connection, owner: &str, text: &str, captured: i64, pinned: bool) -> R<()> {
    if text.trim().is_empty() || text.len() > MAX_BYTES {
        return Err("Choose a nonempty article up to 256 KiB.".into());
    }
    let count: i64 = c
        .query_row(
            "SELECT count(*) FROM reader_versions WHERE owner=?",
            [owner],
            |r| r.get(0),
        )
        .map_err(err)?;
    if count >= MAX_VERSIONS {
        return Err("Remove an old copy first. Each page can have eight versions.".into());
    }
    let (used, mib) = usage(c)?;
    if used + text.len() as i64 > mib * 1048576 {
        return Err("Reader storage is full. Increase the budget or remove an old version.".into());
    }
    c.execute(
        "INSERT INTO reader_versions(owner,captured,body,pinned) VALUES(?,?,?,?)",
        params![owner, captured, text, pinned],
    )
    .map_err(err)?;
    Ok(())
}

fn key(c: &Connection) -> R<String> {
    c.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .map_err(err)
}

pub fn capture(c: &mut Connection, item: V) -> R<()> {
    let url = clean(s(&item, "url"))?;
    let text = s(&item, "reader").trim();
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    save(
        &tx,
        json!({"url":url.as_str(),"title":s(&item,"title"),"collection":s(&item,"collection")}),
    )?;
    let id = tx
        .query_row("SELECT id FROM links WHERE url=?", [url.as_str()], |r| {
            r.get(0)
        })
        .map_err(err)?;
    add_note(&tx, id, s(&item, "notes").trim())?;
    let mut data = read(&tx, id)?;
    if !data["readerKey"].is_string() {
        data["readerKey"] = json!(key(&tx)?);
    }
    let owner = s(&data, "readerKey");
    let same = tx
        .query_row(
            "SELECT body=? FROM reader_versions WHERE owner=? ORDER BY id DESC LIMIT 1",
            params![text, owner],
            |r| r.get::<_, bool>(0),
        )
        .optional()
        .map_err(err)?;
    if same != Some(true) {
        store(&tx, owner, text, now(), false)?;
        tx.execute(
            "UPDATE links SET data=? WHERE id=?",
            params![data.to_string(), id],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)
}

// SQLite row IDs change on restore. Identify an immutable text snapshot by
// its capture time and exact bytes, not by an occurrence of the quote.
pub fn versions(c: &Connection, owner: &str) -> R<Vec<V>> {
    let mut st = c
        .prepare_cached(
            "SELECT id,captured,pinned,body FROM reader_versions WHERE owner=? ORDER BY id DESC",
        )
        .map_err(err)?;
    let rows = st
        .query_map([owner], |r| {
            let captured = r.get::<_, i64>(1)?;
            let text = r.get::<_, String>(3)?;
            let digest = Sha256::new()
                .chain_update(captured.to_be_bytes())
                .chain_update(text.as_bytes())
                .finalize();
            Ok(json!({
                "id":r.get::<_,i64>(0)?, "captured":captured, "pinned":r.get::<_,bool>(2)?,
                "text":text, "bytes":text.len(), "snapshot":B.encode(digest)
            }))
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

#[derive(serde::Deserialize)]
pub struct Selection {
    snapshot: String,
    start: usize,
    quote: String,
}

// DOM Range counts UTF-16 units. Do not round a split surrogate, normalize
// combining marks, or fall back to the first occurrence of a repeated quote.
fn passage<'a>(text: &'a str, start: usize, quote: &str) -> Option<(&'a str, &'a str)> {
    let mut remaining = start;
    for (byte, ch) in text.char_indices() {
        if remaining == 0 {
            let (before, rest) = text.split_at(byte);
            return Some((before, rest.strip_prefix(quote)?));
        }
        remaining = remaining.checked_sub(ch.len_utf16())?;
    }
    None
}

fn add_highlight(data: &mut V, version: &V, selection: Selection) -> R<()> {
    let Selection {
        snapshot,
        start,
        quote,
    } = selection;
    if quote.trim().is_empty() || quote.chars().count() > 12000 {
        return Err("Select between 1 and 12,000 characters.".into());
    }
    if snapshot != version["snapshot"] {
        return Err("The selected copy has changed.".into());
    }
    let (before, after) =
        passage(s(version, "text"), start, &quote).ok_or("Select text from this copy again.")?;
    let from = before.char_indices().rev().nth(79).map_or(0, |(i, _)| i);
    let source = data["url"].clone();
    let highlights = data
        .as_object_mut()
        .ok_or("Invalid card")?
        .entry("highlights")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or("Invalid highlights")?;
    if highlights.iter().any(|h| {
        h["snapshot"] == snapshot
            && h["start"] == start
            && h["quote"] == quote
            && h["detached"] != true
    }) {
        return Err("That passage is already highlighted.".into());
    }
    highlights.push(json!({
        "quote":quote, "captured":now(), "annotation":"", "source":source,
        "snapshot":snapshot, "snapshotCaptured":version["captured"], "start":start,
        "prefix":&before[from..], "suffix":after.chars().take(80).collect::<String>()
    }));
    Ok(())
}

pub fn check_highlights(data: &mut V, rows: &[V]) {
    for h in data["highlights"].as_array_mut().into_iter().flatten() {
        if h["snapshot"].is_string()
            && !rows.iter().any(|v| {
                v["snapshot"] == h["snapshot"]
                    && h["start"]
                        .as_u64()
                        .and_then(|n| {
                            passage(s(v, "text"), usize::try_from(n).ok()?, s(h, "quote"))
                        })
                        .is_some()
            })
        {
            h["detached"] = json!(true);
        }
    }
}

pub fn restore(c: &Connection, data: &mut V, rows: &[V]) -> R<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let owner = key(c)?;
    for row in rows.iter().rev() {
        store(
            c,
            &owner,
            s(row, "text"),
            row["captured"].as_i64().ok_or("Missing reader timestamp")?,
            row["pinned"] == true,
        )?;
    }
    data["readerKey"] = json!(owner);
    Ok(())
}

fn change(
    c: &mut Connection,
    id: i64,
    action: &str,
    value: i64,
    selection: Option<Selection>,
) -> R<V> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let mut data = if id == 0 && matches!(action, "view" | "budget") {
        json!({})
    } else {
        read(&tx, id)?
    };
    let owner = s(&data, "readerKey");
    match action {
        "view" | "highlight" => {}
        "budget" if (1..=4096).contains(&value) => {
            tx.execute("UPDATE reader_budget SET mib=?", [value])
                .map_err(err)?;
        }
        "pin" | "unpin" => {
            tx.execute(
                "UPDATE reader_versions SET pinned=? WHERE owner=? AND id=?",
                params![action == "pin", owner, value],
            )
            .map_err(err)?;
        }
        "remove" => {
            if tx
                .execute(
                    "DELETE FROM reader_versions WHERE owner=? AND id=? AND pinned=0",
                    params![owner, value],
                )
                .map_err(err)?
                != 1
            {
                return Err("The version is pinned or no longer available.".into());
            }
        }
        _ => return Err("Choose a budget between 1 and 4096 MiB.".into()),
    }
    let rows = versions(&tx, owner)?;
    if action == "highlight" {
        let version = rows
            .iter()
            .find(|v| v["id"] == value)
            .ok_or("This copy is no longer available.")?;
        add_highlight(
            &mut data,
            version,
            selection.ok_or("Select a passage first.")?,
        )?;
    }
    if action == "remove" {
        check_highlights(&mut data, &rows);
        if rows.is_empty() {
            data.as_object_mut()
                .ok_or("Invalid card")?
                .remove("readerKey");
        }
    }
    if matches!(action, "remove" | "highlight") {
        tx.execute(
            "UPDATE links SET data=? WHERE id=?",
            params![data.to_string(), id],
        )
        .map_err(err)?;
    }
    let (used, mib) = usage(&tx)?;
    tx.commit().map_err(err)?;
    Ok(json!({"versions":rows,"used":used,"mib":mib,"highlights":data["highlights"]}))
}

#[tauri::command]
pub async fn reader_view(
    id: i64,
    action: String,
    value: i64,
    selection: Option<Selection>,
) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || change(&mut db()?, id, &action, value, selection))
        .await
        .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_ranges_and_bounded_context() {
        let text = format!("{}e\u{301}বাংলা{}", "😀".repeat(100), "🌏".repeat(100));
        let version = json!({"text":text,"snapshot":"test","captured":1});
        let mut d = json!({"url":"https://example.org/"});
        let mut add = |start, quote: &str| {
            add_highlight(
                &mut d,
                &version,
                Selection {
                    snapshot: "test".into(),
                    start,
                    quote: quote.into(),
                },
            )
        };
        assert!(add(199, "e\u{301}বাংলা").is_err());
        assert!(add(200, "éবাংলা").is_err());
        assert!(add(0, " ").is_err());
        assert!(add(0, &"a".repeat(12001)).is_err());
        add(200, "e\u{301}বাংলা").unwrap();
        assert_eq!(d["highlights"][0]["prefix"], "😀".repeat(80));
        assert_eq!(d["highlights"][0]["suffix"], "🌏".repeat(80));
    }

    #[test]
    fn repeated_passages_survive_changes_backups_and_removal() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        let quote = "বাংলা 👩‍💻";
        let prefix = format!("{quote} — 😀\n");
        for text in [format!("{prefix}{quote} end"), format!("changed {quote}")] {
            capture(&mut c, json!({"url":"example.org","reader":text})).unwrap();
        }
        let report = change(&mut c, 1, "view", 0, None).unwrap();
        let snapshot = s(&report["versions"][1], "snapshot");
        let pick = |start| {
            Some(Selection {
                snapshot: snapshot.into(),
                start,
                quote: quote.into(),
            })
        };
        assert!(change(&mut c, 1, "highlight", 2, pick(0)).is_err());
        change(&mut c, 1, "highlight", 1, pick(0)).unwrap();
        let start = prefix.encode_utf16().count();
        change(&mut c, 1, "highlight", 1, pick(start)).unwrap();
        assert!(change(&mut c, 1, "highlight", 1, pick(start)).is_err());
        let mut card = read(&c, 1).unwrap();
        let h = &mut card["highlights"][1];
        assert_eq!(h["prefix"], prefix);
        assert_eq!(h["suffix"], " end");
        assert_eq!(h["source"], "https://example.org/");
        h["annotation"] = json!("quartz");
        edit_record(c.transaction().unwrap(), 1, card).unwrap();
        assert_eq!(library::reader_hits(&c, "note:quartz"), 1);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quotes.stash");
        backup::export(&c, &path, None, &|_, _| Ok(())).unwrap();
        let mut dest = init(Connection::open_in_memory().unwrap()).unwrap();
        capture(&mut dest, json!({"url":"example.net","reader":quote})).unwrap();
        backup::restore(&mut dest, &path, &|_, _| Ok(())).unwrap();
        let restored = change(&mut dest, 2, "view", 0, None).unwrap();
        let original = &restored["versions"][1];
        assert_ne!(original["id"], 1);
        assert_eq!(original["snapshot"], snapshot);
        let notes = &restored["highlights"];
        assert_eq!(notes[0]["annotation"], "");
        assert_eq!(notes[1]["annotation"], "quartz");
        assert_eq!(notes[1]["snapshot"], snapshot);
        assert_ne!(notes[1]["detached"], true);
        let id = original["id"].as_i64().unwrap();
        let remaining = change(&mut dest, 2, "remove", id, None).unwrap();
        assert_eq!(remaining["highlights"][1]["detached"], true);
        assert_eq!(remaining["highlights"][1]["prefix"], prefix);
        assert!(change(&mut dest, 2, "highlight", id, pick(0)).is_err());
        assert!(change(&mut dest, 2, "highlight", 1, pick(0)).is_err());
        let last = remaining["versions"][0]["id"].as_i64().unwrap();
        change(&mut dest, 2, "remove", last, None).unwrap();
        let detached = dir.path().join("detached.stash");
        backup::export(&dest, &detached, None, &|_, _| Ok(())).unwrap();
        let mut offline = init(Connection::open_in_memory().unwrap()).unwrap();
        backup::restore(&mut offline, &detached, &|_, _| Ok(())).unwrap();
        let id = offline
            .query_row(
                "SELECT id FROM links WHERE url='https://example.org/'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let card = read(&offline, id).unwrap();
        assert!(card.get("readerKey").is_none());
        assert_eq!(card["highlights"], remaining["highlights"]);
    }

    #[test]
    fn reader_roundtrip_pins_limits_and_search() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        for text in ["বাংলা archive", "বাংলা archive", "<script>Never run</script>"]
        {
            capture(&mut c, json!({"url":"example.org","reader":text})).unwrap();
        }
        let report = change(&mut c, 1, "pin", 1, None).unwrap();
        assert_eq!(report["versions"].as_array().unwrap().len(), 2);
        assert!(change(&mut c, 1, "remove", 1, None).is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reader.stash");
        backup::export(&c, &path, None, &|_, _| Ok(())).unwrap();
        let mut dest = init(Connection::open_in_memory().unwrap()).unwrap();
        backup::restore(&mut dest, &path, &|_, _| Ok(())).unwrap();
        let restored = change(&mut dest, 1, "view", 0, None).unwrap();
        assert_eq!(restored["versions"][1]["text"], "বাংলা archive");
        assert_eq!(restored["versions"][1]["pinned"], true);
        assert_eq!(library::reader_hits(&dest, "reader:archive"), 1);
        change(&mut dest, 1, "unpin", 1, None).unwrap();
        change(&mut dest, 1, "remove", 1, None).unwrap();
        assert_eq!(library::reader_hits(&dest, "reader:archive"), 0);
        change(&mut dest, 1, "budget", 1, None).unwrap();
        assert!(capture(
            &mut dest,
            json!({"url":"a.com","reader":"x".repeat(MAX_BYTES+1)})
        )
        .is_err());
        assert!(read(&dest, 2).is_err());
        for i in 0..3 {
            capture(
                &mut dest,
                json!({"url":"example.org","reader":i.to_string().repeat(MAX_BYTES)}),
            )
            .unwrap();
        }
        assert!(capture(
            &mut dest,
            json!({"url":"example.org","reader":"y".repeat(MAX_BYTES)})
        )
        .is_err());
    }
}
