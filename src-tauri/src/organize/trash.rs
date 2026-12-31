//! Permanent deletion. Everything a purge removes goes in one transaction, so an
//! interrupted purge leaves the library as it was before.
use super::*;

const CHANGED: &str = "Trash changed. Nothing was deleted. Check the count again.";

fn purge(c: &Connection, ids: &[i64]) -> R<()> {
    let list = json!(ids).to_string();
    let owners = c
        .prepare("SELECT DISTINCT json_extract(data,'$.readerKey') FROM trash WHERE id IN (SELECT value FROM json_each(?)) AND json_extract(data,'$.readerKey') IS NOT NULL")
        .map_err(err)?
        .query_map([&list], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<Vec<String>, _>>()
        .map_err(err)?;
    let gone = c
        .execute(
            "DELETE FROM trash WHERE id IN (SELECT value FROM json_each(?))",
            [&list],
        )
        .map_err(err)?;
    if gone != ids.len() {
        return Err(CHANGED.into());
    }
    // Picture triggers queue cleanup after commit. Reader versions use separate owners.
    if !owners.is_empty() {
        c.execute(
            "DELETE FROM reader_versions WHERE owner IN (SELECT value FROM json_each(?))
            AND owner NOT IN (
                SELECT json_extract(data,'$.readerKey') FROM links WHERE json_extract(data,'$.readerKey') IS NOT NULL
                UNION ALL
                SELECT json_extract(data,'$.readerKey') FROM trash WHERE json_extract(data,'$.readerKey') IS NOT NULL)",
            [json!(owners).to_string()],
        )
        .map_err(err)?;
    }
    // Undo is all or nothing, so an edit that needs a deleted link cannot be undone.
    c.execute(
        "DELETE FROM last_edit WHERE EXISTS (SELECT 1 FROM last_edit WHERE field='trash' AND id IN (SELECT value FROM json_each(?)))",
        [&list],
    )
    .map_err(err)?;
    Ok(())
}

fn expired(c: &Connection, days: i64) -> R<Vec<i64>> {
    if days == 0 {
        return Ok(vec![]);
    }
    ids(
        c,
        "SELECT id FROM trash WHERE removed<=? ORDER BY id",
        [now() - days * 86400],
    )
}

fn retention(c: &Connection) -> R<i64> {
    use rusqlite::OptionalExtension;
    Ok(
        c.query_row("SELECT days FROM trash_settings", [], |r| r.get(0))
            .optional()
            .map_err(err)?
            .unwrap_or(0),
    )
}

fn everything(c: &Connection) -> R<Vec<i64>> {
    ids(c, "SELECT id FROM trash ORDER BY id", [])
}

fn reclaim(c: &mut Connection) -> i64 {
    compact(c) + crate::pictures::collect(c).unwrap_or_default()
}

/// Returns the bytes given back to the disk.
fn compact(c: &Connection) -> i64 {
    let measure = || {
        c.query_row(
            "SELECT page_count*page_size,freelist_count*page_size FROM pragma_page_count,pragma_page_size,pragma_freelist_count",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
    };
    let Ok((size, free)) = measure() else {
        return 0;
    };
    // VACUUM rewrites the whole library. Below this share, new links reuse the space instead.
    if free * 10 < size {
        return 0;
    }
    if let Err(e) = c.execute_batch("VACUUM") {
        eprintln!("Trash space stays reserved for new links: {e}");
        return 0;
    }
    measure().map_or(0, |(after, _)| (size - after).max(0))
}

fn state(c: &Connection, days: i64) -> R<V> {
    let bytes: i64 = c
        .query_row(
            "SELECT coalesce(sum(octet_length(data)+CASE WHEN thumb GLOB 'pic:*' THEN 0 ELSE octet_length(coalesce(thumb,'')) END),0) FROM trash",
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    let bytes = bytes + crate::pictures::file_bytes(c, "trash")?;
    let all = everything(c)?;
    let due = expired(c, days)?;
    Ok(
        json!({"count":all.len(),"mark":mark(&all),"bytes":bytes,"days":retention(c)?,
        "due":due.len(),"dueMark":mark(&due)}),
    )
}

/// `id` deletes one link. Without it, all of Trash goes if it still matches `seen`.
pub(super) fn delete(c: &mut Connection, id: Option<i64>, seen: &str) -> R<V> {
    let tx = begin(c)?;
    let ids = match id {
        Some(id) => vec![id],
        None => everything(&tx)?,
    };
    if id.is_none() && mark(&ids) != seen {
        return Err(CHANGED.into());
    }
    purge(&tx, &ids)?;
    tx.commit().map_err(err)?;
    Ok(json!({"deleted":ids.len(),"freed":reclaim(c)}))
}

/// `seen` marks the links that the user agreed to delete at once.
fn retain(c: &mut Connection, days: i64, seen: &str) -> R<V> {
    if !matches!(days, 0 | 7 | 30 | 90 | 365) {
        return Err("Choose one of the listed periods.".into());
    }
    let tx = begin(c)?;
    let ids = expired(&tx, days)?;
    if days > 0 && mark(&ids) != seen {
        return Err(CHANGED.into());
    }
    tx.execute("INSERT OR REPLACE INTO trash_settings VALUES(1,?)", [days])
        .map_err(err)?;
    purge(&tx, &ids)?;
    tx.commit().map_err(err)?;
    let freed = if ids.is_empty() { 0 } else { reclaim(c) };
    Ok(json!({"deleted":ids.len(),"freed":freed}))
}

fn expire(c: &mut Connection) -> R<()> {
    prepare(c)?;
    if expired(c, retention(c)?)?.is_empty() {
        return Ok(());
    }
    let tx = begin(c)?;
    let ids = expired(&tx, retention(&tx)?)?;
    purge(&tx, &ids)?;
    tx.commit().map_err(err)?;
    reclaim(c);
    Ok(())
}

pub(crate) fn worker() {
    loop {
        if let Err(e) = db().and_then(|mut c| expire(&mut c)) {
            eprintln!("Trash retention: {e}");
        }
        std::thread::sleep(std::time::Duration::from_secs(60 * 60));
    }
}

#[tauri::command]
pub async fn trash_state(days: i64) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = db()?;
        prepare(&c)?;
        let tx = c.unchecked_transaction().map_err(err)?;
        state(&tx, days)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn purge_trash(id: Option<i64>, seen: String) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || delete(&mut db()?, id, &seen))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn trash_retention(days: i64, seen: String) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || retain(&mut db()?, days, &seen))
        .await
        .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{init, list, reader};
    use std::path::Path;

    fn open(dir: &Path) -> Connection {
        init(Connection::open(dir.join("library.sqlite")).unwrap()).unwrap()
    }
    fn number(c: &Connection, sql: &str) -> i64 {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }
    fn sound(c: &Connection) {
        let result: String = c
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(result, "ok");
    }
    fn add(c: &mut Connection, n: i64) {
        reader::capture(
            c,
            json!({"url":format!("https://site.org/{n}"),"title":format!("Orchid {n}"),"reader":format!("Article {n} ").repeat(40)}),
        )
        .unwrap();
        c.execute(
            "UPDATE links SET thumb=hex(randomblob(20000)) WHERE id=?",
            [n],
        )
        .unwrap();
    }
    fn library(dir: &Path, n: i64) -> Connection {
        let mut c = open(dir);
        for i in 1..=n {
            add(&mut c, i);
        }
        c
    }
    fn all(c: &mut Connection) -> R<V> {
        let seen = mark(&everything(c)?);
        delete(c, None, &seen)
    }

    #[test]
    fn interrupted_purge_keeps_everything() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = library(dir.path(), 60);
        apply(&mut c, &(1..=50).collect::<Vec<_>>(), "trash", "").unwrap();
        let file = dir.path().join("library.sqlite");
        let before = std::fs::read(&file).unwrap();

        // Copy the files while a purge is half written, as a crash or power cut leaves them.
        c.execute_batch("PRAGMA cache_size=5").unwrap();
        let crashed = tempfile::tempdir().unwrap();
        let tx = begin(&mut c).unwrap();
        purge(&tx, &(1..=50).collect::<Vec<_>>()).unwrap();
        for name in ["library.sqlite", "library.sqlite-journal"] {
            std::fs::copy(dir.path().join(name), crashed.path().join(name)).unwrap();
        }
        assert_ne!(
            before,
            std::fs::read(crashed.path().join("library.sqlite")).unwrap(),
            "The purge must have reached the file for this test to mean anything"
        );
        drop(tx);

        for mut c in [c, open(crashed.path())] {
            sound(&c);
            assert_eq!(number(&c, "SELECT count(*) FROM trash"), 50);
            assert_eq!(number(&c, "SELECT count(*) FROM reader_versions"), 60);
            apply(&mut c, &[1], "restore", "").unwrap();
            assert_eq!(all(&mut c).unwrap()["deleted"], 49);
            sound(&c);
            assert_eq!(number(&c, "SELECT count(*) FROM links"), 11);
            assert_eq!(number(&c, "SELECT count(*) FROM reader_versions"), 11);
        }
    }

    #[test]
    fn purge_returns_disk_space_and_keeps_search() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = library(dir.path(), 40);
        let size = || {
            std::fs::metadata(dir.path().join("library.sqlite"))
                .unwrap()
                .len() as i64
        };
        apply(&mut c, &(1..=30).collect::<Vec<_>>(), "trash", "").unwrap();
        let before = size();
        let shown = state(&c, 0).unwrap();
        assert_eq!(shown["count"], 30);
        assert!(shown["bytes"].as_i64().unwrap() > 30 * 40_000);

        // A reader blocks the delete commit. The entire purge must roll back.
        let other = open(dir.path());
        let reading = other.unchecked_transaction().unwrap();
        number(&reading, "SELECT count(*) FROM links");
        c.busy_timeout(std::time::Duration::ZERO).unwrap();
        assert!(delete(&mut c, Some(1), "").is_err());
        assert_eq!(number(&c, "SELECT count(*) FROM trash"), 30);
        drop(reading);
        let freed = all(&mut c).unwrap()["freed"].as_i64().unwrap();
        assert!(freed > 30 * 40_000, "{freed}");
        assert_eq!(size(), before - freed);

        sound(&c);
        assert_eq!(list(&c, "Orchid").unwrap().len(), 10);
        assert_eq!(
            number(
                &c,
                "SELECT count(*) FROM reader_fts WHERE reader_fts MATCH 'article'"
            ),
            10
        );
        assert_eq!(
            number(&c, "SELECT used FROM reader_budget"),
            number(&c, "SELECT sum(octet_length(body)) FROM reader_versions")
        );
    }

    #[test]
    fn failed_vacuum_leaves_committed_deletion_intact() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = library(dir.path(), 10);
        let selected = (1..=9).collect::<Vec<_>>();
        apply(&mut c, &selected, "trash", "").unwrap();
        let tx = begin(&mut c).unwrap();
        purge(&tx, &selected).unwrap();
        tx.commit().unwrap();
        // SQLite refuses VACUUM in a transaction.
        let tx = c.transaction().unwrap();
        assert_eq!(compact(&tx), 0);
        tx.rollback().unwrap();
        assert_eq!(number(&c, "SELECT count(*) FROM trash"), 0);
        assert_eq!(number(&c, "SELECT count(*) FROM links"), 1);
        assert!(compact(&c) > 0);
        sound(&c);
    }

    #[test]
    fn purge_keeps_shared_media() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = library(dir.path(), 4);
        // Links 1 to 3 share the offline copies and the picture of link 1.
        c.execute(
            "UPDATE links SET thumb=(SELECT thumb FROM links WHERE id=1),
            data=json_set(data,'$.readerKey',(SELECT json_extract(data,'$.readerKey') FROM links WHERE id=1)) WHERE id IN (2,3)",
            [],
        )
        .unwrap();
        let owner = s(&read(&c, 1).unwrap(), "readerKey").to_string();
        let copies = |c: &Connection| reader::versions(c, &owner).unwrap().len();
        let pictures = |c: &Connection, table: &str| {
            number(
                c,
                &format!("SELECT count(*) FROM {table} WHERE length(thumb)=40000"),
            )
        };
        apply(&mut c, &[1, 3], "trash", "").unwrap();
        delete(&mut c, Some(1), "").unwrap();
        assert_eq!(copies(&c), 1);
        assert_eq!((pictures(&c, "links"), pictures(&c, "trash")), (2, 1));
        // The last active owner goes to Trash. A trashed link can still be restored with its copy.
        apply(&mut c, &[2], "trash", "").unwrap();
        delete(&mut c, Some(2), "").unwrap();
        assert_eq!(copies(&c), 1);
        delete(&mut c, Some(3), "").unwrap();
        assert_eq!(copies(&c), 0);
        assert_eq!(pictures(&c, "links"), 1);
    }

    #[test]
    fn purge_matches_the_confirmed_count_and_undo_stays_whole() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = library(dir.path(), 6);
        apply(&mut c, &[1, 2], "trash", "").unwrap();
        let seen = state(&c, 0).unwrap()["mark"].as_str().unwrap().to_string();
        // Same size, other links.
        apply(&mut c, &[1], "restore", "").unwrap();
        apply(&mut c, &[3], "trash", "").unwrap();
        assert!(delete(&mut c, None, &seen).is_err());
        assert!(delete(&mut c, Some(99), "").is_err());
        assert_eq!(number(&c, "SELECT count(*) FROM trash"), 2);

        // Deleting an unrelated link keeps the undo. Deleting part of the batch clears it.
        apply(&mut c, &[4, 5], "trash", "").unwrap();
        delete(&mut c, Some(2), "").unwrap();
        apply(&mut c, &[], "undo", "").unwrap();
        assert_eq!(number(&c, "SELECT count(*) FROM links"), 4);
        let pair = ids(&c, "SELECT id FROM links ORDER BY id DESC LIMIT 2", []).unwrap();
        apply(&mut c, &pair, "trash", "").unwrap();
        delete(&mut c, Some(pair[0]), "").unwrap();
        assert!(apply(&mut c, &[], "undo", "").is_err());
        assert_eq!(number(&c, "SELECT count(*) FROM links"), 2);
    }

    #[test]
    fn retention_is_off_until_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = library(dir.path(), 4);
        apply(&mut c, &[1, 2, 3], "trash", "").unwrap();
        c.execute("UPDATE trash SET removed=removed-40*86400 WHERE id<3", [])
            .unwrap();
        expire(&mut c).unwrap();
        assert_eq!(number(&c, "SELECT count(*) FROM trash"), 3);
        let shown = state(&c, 30).unwrap();
        assert_eq!((&shown["days"], &shown["due"]), (&json!(0), &json!(2)));

        assert!(retain(&mut c, 30, "").is_err());
        assert!(retain(&mut c, -1, "").is_err());
        assert_eq!(retention(&c).unwrap(), 0);
        retain(&mut c, 30, shown["dueMark"].as_str().unwrap()).unwrap();
        assert_eq!(everything(&c).unwrap(), [3]);
        drop(c);

        let mut c = open(dir.path());
        expire(&mut c).unwrap();
        assert_eq!(everything(&c).unwrap(), [3]);
        c.execute("UPDATE trash SET removed=removed-31*86400", [])
            .unwrap();
        expire(&mut c).unwrap();
        assert!(everything(&c).unwrap().is_empty());
        assert_eq!(number(&c, "SELECT count(*) FROM links"), 1);
        retain(&mut c, 0, "").unwrap();
        assert_eq!(retention(&c).unwrap(), 0);
    }
}
