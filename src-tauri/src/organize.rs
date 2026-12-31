use super::{db, err, json, now, params, read, s, Connection, R, V};

// Keep removed rows out of the active indexes, background queues and backups.
// Restoring assigns a fresh id so a late preview cannot overwrite the restored link.
fn prepare(c: &Connection) -> R<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS trash(
        id INTEGER PRIMARY KEY,url TEXT,data TEXT,thumb TEXT,stage INTEGER,
        tries INTEGER,due INTEGER,note TEXT,removed INTEGER);
        CREATE TABLE IF NOT EXISTS last_edit(
        id INTEGER PRIMARY KEY,field TEXT,before TEXT,after TEXT);",
    )
    .map_err(err)
}

fn restore(c: &Connection, id: i64) -> R<()> {
    let count = c
        .execute(
            "INSERT OR IGNORE INTO links(url,data,thumb,stage,tries,due,note)
        SELECT url,data,thumb,stage,tries,due,note FROM trash WHERE id=?",
            [id],
        )
        .map_err(err)?;
    if count != 1 {
        return Err(
            "This URL is already saved or no longer in Trash. Nothing was restored.".into(),
        );
    }
    c.execute("DELETE FROM trash WHERE id=?", [id])
        .map_err(err)?;
    Ok(())
}

fn change(c: &Connection, id: i64, field: &str, value: &V) -> R<()> {
    let mut data = read(c, id)?;
    data[field] = value.clone();
    c.execute(
        "UPDATE links SET data=?,vec=CASE WHEN ? THEN '' ELSE vec END WHERE id=?",
        params![data.to_string(), field == "tags", id],
    )
    .map_err(err)?;
    Ok(())
}

pub(crate) mod merge;

#[tauri::command]
pub async fn merge_preview(ids: Vec<i64>) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = db()?;
        let tx = c.transaction().map_err(err)?;
        merge::preview(&tx, &ids)
    })
    .await
    .map_err(err)?
}

fn discard(c: &Connection, id: i64) -> R<()> {
    let n=c.execute("INSERT INTO trash SELECT id,url,data,thumb,stage,tries,due,note,? FROM links WHERE id=?",params![now(),id]).map_err(err)?;
    if n != 1 {
        return Err("A selected resource is missing. Nothing moved.".into());
    }
    c.execute("INSERT INTO last_edit(id,field) VALUES(?,'trash')", [id])
        .map_err(err)?;
    c.execute("DELETE FROM links WHERE id=?", [id])
        .map_err(err)?;
    Ok(())
}

fn undo(c: &Connection) -> R<()> {
    let mut st = c
        .prepare("SELECT id,field,before,after FROM last_edit")
        .map_err(err)?;
    let mut rows = st.query([]).map_err(err)?;
    while let Some(row) = rows.next().map_err(err)? {
        let id: i64 = row.get(0).map_err(err)?;
        let field: String = row.get(1).map_err(err)?;
        if field == "merge" {
            merge::undo(c, id, row.get(2).map_err(err)?, row.get(3).map_err(err)?)?;
            continue;
        }
        if field == "trash" {
            restore(c, id)?;
            continue;
        }
        if !matches!(field.as_str(), "collection" | "favorite" | "tags")
            || read(c, id)?[&field].to_string() != row.get::<_, String>(3).map_err(err)?
        {
            return Err("A resource changed since this edit. Nothing was undone.".into());
        }
        let before: V =
            serde_json::from_str(&row.get::<_, String>(2).map_err(err)?).map_err(err)?;
        change(c, id, &field, &before)?;
    }
    Ok(())
}

fn apply(c: &mut Connection, ids: &[i64], action: &str, value: &str) -> R<()> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    prepare(&tx)?;
    if action == "undo" {
        undo(&tx)?
    } else if ids.is_empty() {
        return Err("Select a resource first.".into());
    }
    tx.execute("DELETE FROM last_edit", []).map_err(err)?;
    if action == "undo" {
        super::enrichment::release(&tx)?;
        return tx.commit().map_err(err);
    }
    if matches!(action, "merge" | "merge_trash") {
        merge::apply(&tx, ids, value, action == "merge_trash")?;
        return tx.commit().map_err(err);
    }
    for &id in ids {
        match action {
            "restore" => restore(&tx, id)?,
            "trash" => discard(&tx, id)?,
            "favorite" | "collection" | "tags" => {
                let data = read(&tx, id)?;
                let after = match action {
                    "favorite" => json!(value == "true"),
                    "collection" => json!(value.trim()),
                    _ => {
                        let mut tags: Vec<&str> = s(&data, "tags")
                            .split(',')
                            .map(str::trim)
                            .filter(|x| !x.is_empty())
                            .collect();
                        for tag in value.split(',').map(str::trim).filter(|x| !x.is_empty()) {
                            if !tags.contains(&tag) {
                                tags.push(tag)
                            }
                        }
                        json!(tags.join(", "))
                    }
                };
                tx.execute(
                    "INSERT INTO last_edit VALUES(?,?,?,?)",
                    params![id, action, data[action].to_string(), after.to_string()],
                )
                .map_err(err)?;
                change(&tx, id, action, &after)?;
            }
            _ => return Err("Unknown library action".into()),
        }
    }
    if action == "restore" {
        // Its website rule may have been removed while it was in Trash.
        super::enrichment::release(&tx)?;
    }
    tx.commit().map_err(err)
}

#[tauri::command]
pub async fn organize(ids: Vec<i64>, action: String, value: String) -> R<()> {
    tauri::async_runtime::spawn_blocking(move || apply(&mut db()?, &ids, &action, &value))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn discarded(before: Option<i64>) -> R<Vec<V>> {
    tauri::async_runtime::spawn_blocking(move||{
        let c=db()?;
        prepare(&c)?;
        let mut st=c.prepare("SELECT id,url,json_extract(data,'$.title') FROM trash WHERE id<? ORDER BY id DESC LIMIT 50").map_err(err)?;
        let rows=st.query_map([before.unwrap_or(i64::MAX)],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"url":r.get::<_,String>(1)?,"title":r.get::<_,Option<String>>(2)?}))).map_err(err)?;
        rows.collect::<Result<Vec<_>,_>>().map_err(err)
    }).await.map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{init, list, save};
    fn fixture() -> Connection {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        for i in 1..=110 {
            save(
                &c,
                json!({"url":format!("https://site.org/{i}"),"tags":"one"}),
            )
            .unwrap();
        }
        c
    }
    #[test]
    fn batch_rollback_and_undo() {
        let mut c = fixture();
        let ids: Vec<_> = (1..=110).collect();
        apply(&mut c, &ids, "tags", "one, two").unwrap();
        assert_eq!(read(&c, 110).unwrap()["tags"], "one, two");
        assert!(apply(&mut c, &[1, 999], "trash", "").is_err());
        apply(&mut c, &[], "undo", "").unwrap();
        assert_eq!(read(&c, 1).unwrap()["tags"], "one");
        apply(&mut c, &ids, "collection", "New").unwrap();
        change(&c, 110, "collection", &json!("Later")).unwrap();
        assert!(apply(&mut c, &[], "undo", "").is_err());
        assert_eq!(read(&c, 1).unwrap()["collection"], "New");
    }
    #[test]
    fn restart_and_duplicate_restore() {
        let dir = tempfile::tempdir().unwrap();
        let open = || init(Connection::open(dir.path().join("test.db")).unwrap()).unwrap();
        let mut c = open();
        save(&c, json!({"url":"example.org","title":"Orchids"})).unwrap();
        c.execute("UPDATE links SET thumb='image'", []).unwrap();
        apply(&mut c, &[1], "trash", "").unwrap();
        assert!(list(&c, "Orchids").unwrap().is_empty());
        drop(c);
        let mut c = open();
        apply(&mut c, &[], "undo", "").unwrap();
        assert_eq!(list(&c, "Orchids").unwrap().len(), 1);
        assert_eq!(
            c.query_row("SELECT thumb FROM links WHERE id=2", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "image"
        );
        apply(&mut c, &[2], "trash", "").unwrap();
        save(&c, json!({"url":"example.org"})).unwrap();
        assert!(apply(&mut c, &[2], "restore", "").is_err());
        assert_eq!(
            c.query_row("SELECT count(*) FROM trash", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            1
        );
    }
}
