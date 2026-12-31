use super::{db, err, json, library::Request, now, params, read, s, Connection, R, V};

// Keep removed rows out of the active indexes, background queues and backups.
// Restoring assigns a fresh id so a late preview cannot overwrite the restored link.
pub(super) fn prepare(c: &Connection) -> R<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS trash(
        id INTEGER PRIMARY KEY,url TEXT,data TEXT,thumb TEXT,stage INTEGER,
        tries INTEGER,due INTEGER,note TEXT,removed INTEGER);
        CREATE TABLE IF NOT EXISTS last_edit(
        id INTEGER PRIMARY KEY,field TEXT,before TEXT,after TEXT);
        CREATE TABLE IF NOT EXISTS trash_settings(
        id INTEGER PRIMARY KEY CHECK(id=1),days INTEGER NOT NULL);",
    )
    .map_err(err)
}

fn restore(c: &Connection, id: i64) -> R<()> {
    let count = c
        .prepare_cached(
            "INSERT OR IGNORE INTO links(url,data,thumb,stage,tries,due,note)
        SELECT url,data,thumb,stage,tries,due,note FROM trash WHERE id=?",
        )
        .map_err(err)?
        .execute([id])
        .map_err(err)?;
    if count != 1 {
        return Err(
            "This URL is already saved or no longer in Trash. Nothing was restored.".into(),
        );
    }
    c.prepare_cached("DELETE FROM trash WHERE id=?")
        .map_err(err)?
        .execute([id])
        .map_err(err)?;
    Ok(())
}

fn change(c: &Connection, id: i64, field: &str, value: &V) -> R<()> {
    let changed = c.prepare_cached(
        "UPDATE links SET data=json_set(data,?1,json(?2)),vec=CASE WHEN ?3 THEN '' ELSE vec END WHERE id=?4"
    ).map_err(err)?.execute(params![format!("$.{field}"), value.to_string(),field=="tags",id]).map_err(err)?;
    if changed != 1 {
        return Err("A selected resource is missing. Nothing changed.".into());
    }
    Ok(())
}

pub(crate) mod merge;
pub(crate) mod trash;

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
    let n=c.prepare_cached("INSERT INTO trash SELECT id,url,data,thumb,stage,tries,due,note,? FROM links WHERE id=?").map_err(err)?.execute(params![now(),id]).map_err(err)?;
    if n != 1 {
        return Err("A selected resource is missing. Nothing moved.".into());
    }
    c.prepare_cached("INSERT INTO last_edit(id,field) VALUES(?,'trash')")
        .map_err(err)?
        .execute([id])
        .map_err(err)?;
    c.prepare_cached("DELETE FROM links WHERE id=?")
        .map_err(err)?
        .execute([id])
        .map_err(err)?;
    Ok(())
}

fn undo(c: &Connection) -> R<()> {
    if ids(c, "SELECT id FROM last_edit LIMIT 1", [])?.is_empty() {
        return Err("There is nothing left to undo.".into());
    }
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

fn begin(c: &mut Connection) -> R<rusqlite::Transaction<'_>> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    prepare(&tx)?;
    Ok(tx)
}

fn ids(c: &Connection, sql: &str, args: impl rusqlite::Params) -> R<Vec<i64>> {
    c.prepare(sql)
        .map_err(err)?
        .query_map(args, |r| r.get(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)
}

// Identifies an exact set of ids, so a set of the same size with other members is noticed.
// Marks last for one session. The hash is not stable across Rust versions.
fn mark(ids: &[i64]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::hash::DefaultHasher::new();
    ids.hash(&mut hash);
    format!("{}-{:x}", ids.len(), hash.finish())
}

fn matching(c: &Connection, request: &Request) -> R<Vec<i64>> {
    let (from, args) = request.members(c)?;
    ids(
        c,
        &format!("SELECT cards.id {from} ORDER BY cards.id"),
        rusqlite::params_from_iter(args),
    )
}

#[derive(serde::Deserialize)]
pub struct Selection {
    request: Request,
    mark: String,
    without: Vec<i64>,
}

fn apply_matching(c: &mut Connection, chosen: &Selection, action: &str, value: &str) -> R<()> {
    if !matches!(action, "trash" | "favorite" | "collection" | "tags") {
        return Err("Unknown library action".into());
    }
    let tx = begin(c)?;
    let mut ids = matching(&tx, &chosen.request)?;
    if mark(&ids) != chosen.mark {
        return Err("These results changed after you selected them. Nothing was changed. Select them again.".into());
    }
    let without: std::collections::HashSet<_> = chosen.without.iter().collect();
    ids.retain(|id| !without.contains(id));
    run(tx, &ids, action, value)
}

#[tauri::command]
pub async fn select_matching(request: Request) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || {
        let ids = matching(&db()?, &request)?;
        Ok(json!({"count":ids.len(),"mark":mark(&ids)}))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn organize_matching(selection: Selection, action: String, value: String) -> R<()> {
    tauri::async_runtime::spawn_blocking(move || {
        apply_matching(&mut db()?, &selection, &action, &value)
    })
    .await
    .map_err(err)?
}

fn apply(c: &mut Connection, ids: &[i64], action: &str, value: &str) -> R<()> {
    run(begin(c)?, ids, action, value)
}

fn run(tx: rusqlite::Transaction, ids: &[i64], action: &str, value: &str) -> R<()> {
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
                let before: String = tx
                    .prepare_cached("SELECT coalesce(data -> ?1,'null') FROM links WHERE id=?2")
                    .map_err(err)?
                    .query_row(params![format!("$.{action}"), id], |r| r.get(0))
                    .map_err(err)?;
                let after = match action {
                    "favorite" => json!(value == "true"),
                    "collection" => json!(value.trim()),
                    _ => {
                        let data: V = serde_json::from_str(&before).map_err(err)?;
                        let mut tags: Vec<&str> = data
                            .as_str()
                            .unwrap_or_default()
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
                tx.prepare_cached("INSERT INTO last_edit VALUES(?,?,?,?)")
                    .map_err(err)?
                    .execute(params![id, action, before, after.to_string()])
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
    fn select(c: &Connection, request: V, without: &[i64]) -> Selection {
        let request: Request = serde_json::from_value(request).unwrap();
        let ids = matching(c, &request).unwrap();
        Selection {
            request,
            mark: mark(&ids),
            without: without.to_vec(),
        }
    }
    fn filter(query: &str, group: &str) -> V {
        json!({"query":query,"semantic":false,"kind":"All","favorites":false,"group":group,"known":[]})
    }

    #[test]
    fn filtered_selection_covers_unloaded_results() {
        let mut c = fixture();
        c.execute(
            "UPDATE links SET data=json_set(data,'$.collection','Work') WHERE id<=100",
            [],
        )
        .unwrap();
        let chosen = select(&c, filter("tag:one", "Work"), &[7, 90]);
        assert!(chosen.mark.starts_with("100-"));
        apply_matching(&mut c, &chosen, "collection", "Home").unwrap();
        let home = |c: &Connection| {
            ids(
                c,
                "SELECT id FROM cards WHERE folder='Home' ORDER BY id",
                [],
            )
            .unwrap()
        };
        assert_eq!(
            home(&c),
            (1..=100)
                .filter(|id| ![7, 90].contains(id))
                .collect::<Vec<_>>()
        );
        apply(&mut c, &[], "undo", "").unwrap();
        assert!(home(&c).is_empty());

        // One link leaves the results and another one joins, so the count stays the same.
        let chosen = select(&c, filter("", "Work"), &[]);
        change(&c, 1, "collection", &json!("Other")).unwrap();
        change(&c, 101, "collection", &json!("Work")).unwrap();
        let error = apply_matching(&mut c, &chosen, "trash", "").unwrap_err();
        assert!(error.starts_with("These results changed"), "{error}");
        assert_eq!(list(&c, "").unwrap().len(), 110);

        let everyone = select(&c, filter("", ""), &(1..=110).collect::<Vec<_>>());
        assert!(apply_matching(&mut c, &everyone, "trash", "").is_err());
        assert!(apply_matching(&mut c, &everyone, "merge", "").is_err());
        let mut similar = filter("", "");
        similar["semantic"] = json!(true);
        assert!(matching(&c, &serde_json::from_value(similar).unwrap()).is_err());
    }

    #[test]
    fn large_batches() {
        batches(256);
    }

    #[test]
    #[ignore = "30,000-link timing run"]
    fn very_large_batches() {
        batches(30000);
    }

    fn batches(size: i64) {
        let dir = tempfile::tempdir().unwrap();
        let mut c = init(Connection::open(dir.path().join("test.db")).unwrap()).unwrap();
        c.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?)
            INSERT INTO links(url,data,thumb,stage) SELECT 'https://site.org/'||i,
            json_object('url','https://site.org/'||i,'title','Card '||i,'tags','one'),'picture',4 FROM n",
            [size],
        )
        .unwrap();
        let count =
            |c: &Connection, sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        for (action, value) in [("tags", "two"), ("collection", "Big"), ("trash", "")] {
            let start = std::time::Instant::now();
            let chosen = select(&c, filter("tag:one", ""), &[]);
            apply_matching(&mut c, &chosen, action, value).unwrap();
            println!("{action}: {:?}", start.elapsed());
        }
        assert_eq!(count(&c, "SELECT count(*) FROM trash"), size);
        assert_eq!(count(&c, "SELECT count(*) FROM links"), 0);
        // One address was saved again, so the whole restore is refused.
        save(&c, json!({"url":format!("https://site.org/{}",size-1)})).unwrap();
        assert!(apply(&mut c, &[], "undo", "").is_err());
        assert_eq!(count(&c, "SELECT count(*) FROM links"), 1);
        c.execute("DELETE FROM links", []).unwrap();
        let start = std::time::Instant::now();
        apply(&mut c, &[], "undo", "").unwrap();
        println!("undo: {:?}", start.elapsed());
        assert_eq!(
            count(&c, "SELECT count(*) FROM cards WHERE folder='Big'"),
            size
        );
        let chosen = select(&c, filter("", "Big"), &[]);
        apply_matching(&mut c, &chosen, "trash", "").unwrap();
        let start = std::time::Instant::now();
        let seen = ids(&c, "SELECT id FROM trash ORDER BY id", []).unwrap();
        trash::delete(&mut c, None, &mark(&seen)).unwrap();
        println!("purge: {:?}", start.elapsed());
        assert_eq!(count(&c, "SELECT count(*) FROM trash"), 0);
    }
}
