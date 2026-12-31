//! Reader text lives outside card JSON. A stable key survives trash/restore,
//! while queries and backup exports only join against active links.
use super::*;
use rusqlite::OptionalExtension;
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
    save(&tx, json!({"url":url.as_str(),"title":s(&item,"title")}))?;
    let id = tx
        .query_row("SELECT id FROM links WHERE url=?", [url.as_str()], |r| {
            r.get(0)
        })
        .map_err(err)?;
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

pub fn versions(c: &Connection, owner: &str) -> R<Vec<V>> {
    let mut st=c.prepare_cached("SELECT id,captured,pinned,body,octet_length(body) FROM reader_versions WHERE owner=? ORDER BY id DESC").map_err(err)?;
    let rows=st.query_map([owner],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"captured":r.get::<_,i64>(1)?,"pinned":r.get::<_,bool>(2)?,"text":r.get::<_,String>(3)?,"bytes":r.get::<_,i64>(4)?}))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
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

fn change(c: &mut Connection, id: i64, action: &str, value: i64) -> R<V> {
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
        "view" => {}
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
    if action == "remove" && rows.is_empty() {
        data.as_object_mut()
            .ok_or("Invalid card")?
            .remove("readerKey");
        tx.execute(
            "UPDATE links SET data=? WHERE id=?",
            params![data.to_string(), id],
        )
        .map_err(err)?;
    }
    let (used, mib) = usage(&tx)?;
    tx.commit().map_err(err)?;
    Ok(json!({"versions":rows,"used":used,"mib":mib}))
}

#[tauri::command]
pub async fn reader_view(id: i64, action: String, value: i64) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || change(&mut db()?, id, &action, value))
        .await
        .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reader_roundtrip_pins_limits_and_search() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        for text in ["বাংলা archive", "বাংলা archive", "<script>Never run</script>"]
        {
            capture(&mut c, json!({"url":"example.org","reader":text})).unwrap();
        }
        let report = change(&mut c, 1, "pin", 1).unwrap();
        assert_eq!(report["versions"].as_array().unwrap().len(), 2);
        assert!(change(&mut c, 1, "remove", 1).is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reader.stash");
        backup::export(&c, &path, None, &|_, _| Ok(())).unwrap();
        let mut dest = init(Connection::open_in_memory().unwrap()).unwrap();
        backup::restore(&mut dest, &path, &|_, _| Ok(())).unwrap();
        let restored = change(&mut dest, 1, "view", 0).unwrap();
        assert_eq!(restored["versions"][1]["text"], "বাংলা archive");
        assert_eq!(restored["versions"][1]["pinned"], true);
        assert_eq!(library::reader_hits(&dest, "reader:archive"), 1);
        change(&mut dest, 1, "unpin", 1).unwrap();
        change(&mut dest, 1, "remove", 1).unwrap();
        assert_eq!(library::reader_hits(&dest, "reader:archive"), 0);
        change(&mut dest, 1, "budget", 1).unwrap();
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
