//! Reader text lives outside card JSON. A stable key survives trash/restore,
//! while queries and backup exports only join against active links.
pub mod attachment;
use super::*;
use attachment::Attachment;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
const MAX_BYTES: usize = 256 * 1024;
const MAX_MEDIA: usize = 512 * 1024;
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
END;
CREATE TABLE IF NOT EXISTS reader_media(version INTEGER PRIMARY KEY,images TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS reader_media_insert AFTER INSERT ON reader_media BEGIN
    UPDATE reader_budget SET used=used+octet_length(new.images) WHERE id=1;
END;
CREATE TRIGGER IF NOT EXISTS reader_media_delete AFTER DELETE ON reader_versions BEGIN
    UPDATE reader_budget SET used=used-coalesce((SELECT octet_length(images) FROM reader_media WHERE version=old.id),0) WHERE id=1;
    DELETE FROM reader_media WHERE version=old.id;
END;
CREATE TABLE IF NOT EXISTS reader_files(version INTEGER PRIMARY KEY,kind TEXT NOT NULL,bytes BLOB NOT NULL,digest TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS reader_file_insert AFTER INSERT ON reader_files BEGIN
    UPDATE reader_budget SET used=used+length(new.bytes) WHERE id=1;
END;
CREATE TRIGGER IF NOT EXISTS reader_file_delete AFTER DELETE ON reader_versions BEGIN
    UPDATE reader_budget SET used=used-coalesce((SELECT length(bytes) FROM reader_files WHERE version=old.id),0) WHERE id=1;
    DELETE FROM reader_files WHERE version=old.id;
END;";

fn usage(c: &Connection) -> R<(i64, i64)> {
    c.query_row("SELECT used,mib FROM reader_budget WHERE id=1", [], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .map_err(err)
}

// Browser captures and restored backups have the same limits. Accept only
// bounded, decodable JPEGs, never HTML, remote URLs or arbitrary data URIs.
fn media(value: &V) -> R<String> {
    if value.is_null() {
        return Ok(String::new());
    }
    let images = value.as_array().ok_or("Expected reader pictures")?;
    if images.is_empty() {
        return Ok(String::new());
    }
    let encoded = value.to_string();
    if images.len() > 4 || encoded.len() > MAX_MEDIA {
        return Err("Offline pictures exceed the limit".into());
    }
    for image in images {
        let bytes = B
            .decode(image.as_str().ok_or("Invalid reader picture")?)
            .map_err(err)?;
        let mut rd =
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(1024);
        limits.max_image_height = Some(1024);
        rd.limits(limits);
        rd.decode().map_err(err)?;
    }
    Ok(encoded)
}

fn store(
    c: &Connection,
    owner: &str,
    text: &str,
    captured: i64,
    pinned: bool,
    images: &str,
    attachment: Option<&Attachment>,
) -> R<()> {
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
    // Keep the encoded versions below the 16 MiB per-link backup record limit.
    let prior: i64 = c
        .query_row(
            "SELECT coalesce(sum(length(bytes)),0) FROM reader_files
            JOIN reader_versions ON version=id WHERE owner=?",
            [owner],
            |r| r.get(0),
        )
        .map_err(err)?;
    let size = attachment.map_or(0, Attachment::len);
    if prior + size as i64 > previews::PDF_BYTES as i64 {
        return Err(
            "Remove an old file first. Each link can hold 6 MB of PDFs and screenshots.".into(),
        );
    }
    c.execute(
        "INSERT INTO reader_versions(owner,captured,body,pinned) VALUES(?,?,?,?)",
        params![owner, captured, text, pinned],
    )
    .map_err(err)?;
    let id = c.last_insert_rowid();
    if let Some(file) = attachment {
        file.insert(c, id)?;
    }
    if !images.is_empty() {
        c.execute(
            "INSERT INTO reader_media(version,images) VALUES(?,?)",
            params![id, images],
        )
        .map_err(err)?;
    }
    Ok(())
}

fn key(c: &Connection) -> R<String> {
    c.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .map_err(err)
}

pub fn capture(c: &mut Connection, item: V) -> R<()> {
    let url = clean(s(&item, "url"))?;
    let text = s(&item, "reader").trim();
    let images = media(&item["readerImages"])?;
    let file = Attachment::from_row(&item)?;
    if file.is_some() && item["fileKind"] != "screenshot" {
        return Err("Expected a screenshot".into());
    }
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
    append(&tx, id, &mut data, text, &images, file.as_ref())?;
    tx.commit().map_err(err)
}

fn append(
    tx: &Connection,
    id: i64,
    data: &mut V,
    text: &str,
    images: &str,
    file: Option<&Attachment>,
) -> R<()> {
    if !data["readerKey"].is_string() {
        data["readerKey"] = json!(key(tx)?);
    }
    let owner = s(data, "readerKey");
    let same = tx
        .query_row(
            "SELECT body=? AND coalesce(images,'')=? AND coalesce(digest,'')=?
             FROM reader_versions LEFT JOIN reader_media m ON m.version=id
             LEFT JOIN reader_files f ON f.version=id WHERE owner=? ORDER BY id DESC LIMIT 1",
            params![text, images, file.map_or("", Attachment::digest), owner],
            |r| r.get::<_, bool>(0),
        )
        .optional()
        .map_err(err)?;
    if same != Some(true) {
        let (used, mib) = usage(tx)?;
        let size = text.len() + images.len() + file.map_or(0, Attachment::len);
        if used + size as i64 > mib * 1048576 {
            return Err(
                "Reader storage is full. Increase the budget or remove an old version.".into(),
            );
        }
        store(tx, owner, text, now(), false, images, file)?;
        tx.execute(
            "UPDATE links SET data=? WHERE id=?",
            params![data.to_string(), id],
        )
        .map_err(err)?;
    }
    Ok(())
}

// SQLite row IDs change on restore. Identify an immutable text snapshot by
// its capture time and exact bytes, not by an occurrence of the quote.
pub fn versions(c: &Connection, owner: &str) -> R<Vec<V>> {
    let mut st = c
        .prepare_cached(
            "SELECT id,captured,pinned,body,coalesce(images,''),kind,coalesce(length(bytes),0),coalesce(digest,'')
             FROM reader_versions LEFT JOIN reader_media m ON m.version=id
             LEFT JOIN reader_files f ON f.version=id WHERE owner=? ORDER BY id DESC",
        )
        .map_err(err)?;
    let rows = st
        .query_map([owner], |r| {
            let captured = r.get::<_, i64>(1)?;
            let text = r.get::<_, String>(3)?;
            let media = r.get::<_, String>(4)?;
            let images: Vec<String> = if media.is_empty() {
                Vec::new()
            } else {
                serde_json::from_str(&media).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        4, rusqlite::types::Type::Text, Box::new(e),
                    )
                })?
            };
            let digest = Sha256::new()
                .chain_update(captured.to_be_bytes())
                .chain_update(text.as_bytes())
                .chain_update(media.as_bytes())
                .chain_update(r.get::<_,String>(7)?.as_bytes())
                .finalize();
            Ok(json!({
                "id":r.get::<_,i64>(0)?, "captured":captured, "pinned":r.get::<_,bool>(2)?,
                "text":text, "fileKind":r.get::<_,Option<String>>(5)?, "bytes":text.len()+media.len()+r.get::<_,u32>(6)? as usize,"images":images, "snapshot":B.encode(digest)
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
    // An explicit restore recovers existing copies even when their library
    // used a larger budget. Triggers still account for every restored byte.
    for row in rows.iter().rev() {
        store(
            c,
            &owner,
            s(row, "text"),
            row["captured"].as_i64().ok_or("Missing reader timestamp")?,
            row["pinned"] == true,
            &media(&row["images"])?,
            Attachment::from_row(row)?.as_ref(),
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

    #[test]
    fn offline_images_restore_and_count_toward_the_reader_budget() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&image::RgbImage::new(80, 80))
            .unwrap();
        let images = json!([B.encode(bytes)]);
        let mut item = json!({"url":"example.org","reader":"apple"});
        capture(&mut c, item.clone()).unwrap();
        item["readerImages"] = images.clone();
        capture(&mut c, item.clone()).unwrap();
        capture(&mut c, item.clone()).unwrap();
        let report = change(&mut c, 1, "pin", 2, None).unwrap();
        assert_eq!(report["versions"].as_array().unwrap().len(), 2);
        assert_eq!(report["versions"][0]["images"], images);
        assert_eq!(report["versions"][1]["images"], json!([]));
        assert_eq!(report["used"], 10 + images.to_string().len());
        assert!(read(&c, 1).unwrap()["readerImages"].is_null());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("media.stash");
        backup::export(&c, &path, None, &|_, _| Ok(())).unwrap();
        drop(c);
        let mut restored = init(Connection::open_in_memory().unwrap()).unwrap();
        backup::restore(&mut restored, &path, &|_, _| Ok(())).unwrap();
        assert_eq!(report, change(&mut restored, 1, "view", 0, None).unwrap());
        assert!(change(&mut restored, 1, "remove", 2, None).is_err());
        change(&mut restored, 1, "unpin", 2, None).unwrap();
        let remaining = change(&mut restored, 1, "remove", 2, None).unwrap();
        assert_eq!(remaining["used"], 5);
        assert_eq!(remaining["versions"][0]["text"], "apple");
        assert_eq!(
            restored
                .query_row("SELECT count(*) FROM reader_media", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        change(&mut restored, 1, "budget", 1, None).unwrap();
        for i in 0..3 {
            capture(
                &mut restored,
                json!({"url":"example.org","reader":i.to_string().repeat(MAX_BYTES)}),
            )
            .unwrap();
        }
        item["reader"] = json!("z".repeat(MAX_BYTES - 5));
        assert!(capture(&mut restored, item.clone())
            .unwrap_err()
            .contains("storage is full"));
        item["readerImages"] = json!([]);
        capture(&mut restored, item).unwrap();
        assert_eq!(usage(&restored).unwrap().0, 1048576);
    }

    #[test]
    fn rejects_active_content_and_oversized_images() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        for picture in [
            json!("https://example.org"),
            json!(B.encode("<svg onload='alert()'/>")),
            json!("a".repeat(MAX_MEDIA)),
        ] {
            assert!(capture(
                &mut c,
                json!({"url":"example.org","reader":"text","readerImages":[picture]})
            )
            .is_err());
            assert!(read(&c, 1).is_err());
        }
    }
}
