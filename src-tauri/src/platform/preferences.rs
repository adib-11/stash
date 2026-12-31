// Protected windows have no persistent WebView store. Keep board notes,
// history and settings with the library instead of the OS user profile.
use crate::{db, err, Connection, R};
use std::collections::HashMap;

fn read(c: &Connection) -> R<HashMap<String, String>> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS protected_preferences(key TEXT PRIMARY KEY, value TEXT NOT NULL)").map_err(err)?;
    let mut stmt = c
        .prepare("SELECT key, value FROM protected_preferences")
        .map_err(err)?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

fn save(c: &Connection, key: &str, value: Option<&str>) -> R<()> {
    if let Some(value) = value {
        c.execute(
            "INSERT OR REPLACE INTO protected_preferences(key, value) VALUES (?1, ?2)",
            [key, value],
        )
        .map_err(err)?;
    } else {
        c.execute("DELETE FROM protected_preferences WHERE key=?1", [key])
            .map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn protected_preferences() -> R<Option<HashMap<String, String>>> {
    if !super::protected() {
        return Ok(None);
    }
    read(&db()?).map(Some)
}

#[tauri::command]
pub async fn save_protected_preference(key: String, value: Option<String>) -> R<()> {
    if !super::protected() {
        return Err("No protected library is open.".into());
    }
    save(&db()?, &key, value.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_survive_reopening_and_stay_with_their_library() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("library.sqlite");
        let c = Connection::open(&file).unwrap();
        assert!(read(&c).unwrap().is_empty());
        save(&c, "stash.boards.v1", Some("personal notes")).unwrap();
        save(&c, "recentQueries", Some("query")).unwrap();
        save(&c, "recentQueries", None).unwrap();
        drop(c);
        let reopened = Connection::open(&file).unwrap();
        assert_eq!(
            read(&reopened).unwrap(),
            HashMap::from([("stash.boards.v1".into(), "personal notes".into())])
        );
        assert!(read(&Connection::open_in_memory().unwrap())
            .unwrap()
            .is_empty());
    }
}
