//! Limits apply to the saved URL, not every third-party request a page might make.
use super::*;
use rusqlite::functions::FunctionFlags;

pub const SETUP: &str = "CREATE TABLE IF NOT EXISTS enrichment_rules(
    site TEXT PRIMARY KEY, level INTEGER NOT NULL CHECK(level IN (1,2))) WITHOUT ROWID";

// A missing rule allows both fetch and render. Level 1 disables renders.
// Level 2 also disables metadata, preview downloads and developer feed checks.
const PAUSED: i64 = 2;
const NO_RENDER: i64 = 1;

fn host(url: &Url) -> R<String> {
    let h = url
        .host_str()
        .ok_or("Missing hostname")?
        .trim_end_matches('.');
    // www.com must not become the invalid hostname "com".
    let bare = h.strip_prefix("www.").filter(|rest| rest.contains('.'));
    Ok(bare.unwrap_or(h).to_owned())
}

pub fn register(c: &Connection) -> R<()> {
    c.create_scalar_function(
        "stash_site",
        1,
        FunctionFlags::SQLITE_UTF8
            | FunctionFlags::SQLITE_DETERMINISTIC
            | FunctionFlags::SQLITE_DIRECTONLY,
        |ctx| {
            Ok(ctx
                .get_raw(0)
                .as_str()
                .ok()
                .and_then(|value| Url::parse(value).ok())
                .and_then(|u| host(&u).ok()))
        },
    )
    .map_err(err)
}

// The empty-rules fast path avoids parsing URLs for a regular queue.
// SQL excludes paused rows so one site's backlog can't starve other sites.
pub fn eligible(render: bool) -> String {
    let level = if render { NO_RENDER } else { PAUSED };
    format!(
        "(NOT EXISTS (SELECT 1 FROM enrichment_rules) OR
        stash_site(links.url) NOT IN (SELECT site FROM enrichment_rules WHERE level>={level}))"
    )
}

// Check again *after* obtaining the shared network permit. A stale selection
// must not initiate a request after a rule change.
pub fn allowed(c: &Connection, url: &Url, render: bool) -> R<bool> {
    c.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM enrichment_rules WHERE site=? AND level>=?)",
        params![host(url)?, if render { NO_RENDER } else { PAUSED }],
        |r| r.get(0),
    )
    .map_err(err)
}

fn change(c: &Connection, raw: &str, level: i64) -> R<()> {
    if raw.trim().is_empty()
        || raw.len() > 2048
        || raw.chars().any(char::is_whitespace)
        || raw.contains('*')
    {
        return Err("Enter one website or hostname without wildcards.".into());
    }
    let site = host(&clean(raw)?)?;
    match level {
        0=>c.execute("DELETE FROM enrichment_rules WHERE site=?", [site]),
        NO_RENDER|PAUSED=>c.execute("INSERT INTO enrichment_rules(site,level) VALUES(?,?) ON CONFLICT(site) DO UPDATE SET level=excluded.level",params![site,level]),
        _=>return Err("Invalid website rule.".into())
    }.map_err(err)?;
    Ok(())
}

fn rules(c: &Connection) -> R<Vec<(String, i64)>> {
    let mut stmt = c
        .prepare("SELECT site,level FROM enrichment_rules ORDER BY site")
        .map_err(err)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

#[tauri::command]
pub async fn enrichment_rules(update: Option<(String, i64)>) -> R<Vec<(String, i64)>> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = db()?;
        if let Some((raw, level)) = update {
            // Requests already running may finish. Waiting for the network lock here
            // could take as long as a model download or a busy import queue.
            change(&c, &raw, level)?;
        }
        rules(&c)
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_rules_survive_restart_and_do_not_capture_other_sites() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("lib.sqlite");
        let c = init(Connection::open(&path).unwrap()).unwrap();
        change(&c, "https://WWW.Example.ORG./private?q=secret", PAUSED).unwrap();
        drop(c);
        let c = init(Connection::open(path).unwrap()).unwrap();
        assert_eq!(rules(&c).unwrap(), vec![("example.org".into(), PAUSED)]);
        for raw in [
            "example.org",
            "www.example.org.",
            "http://example.org:9000/",
        ] {
            assert!(!allowed(&c, &clean(raw).unwrap(), false).unwrap());
        }
        for raw in ["sub.example.org", "example.org.evil.test", "other.org"] {
            assert!(allowed(&c, &clean(raw).unwrap(), true).unwrap());
        }
        for raw in [
            "",
            "*.example.org",
            "https://user:pass@example.org",
            "a.org b.org",
        ] {
            assert!(change(&c, raw, NO_RENDER).is_err());
        }
        assert!(change(&c, "example.org", 9).is_err());
        change(&c, "www.example.org", NO_RENDER).unwrap();
        assert!(allowed(&c, &clean("example.org").unwrap(), false).unwrap());
        assert!(!allowed(&c, &clean("example.org").unwrap(), true).unwrap());
        change(&c, "example.org", 0).unwrap();
        change(&c, "www.com", PAUSED).unwrap();
        assert!(!allowed(&c, &clean("www.com").unwrap(), false).unwrap());
        change(&c, &rules(&c).unwrap()[0].0, 0).unwrap();
        assert!(rules(&c).unwrap().is_empty());
    }

    #[test]
    fn current_libraries_gain_the_rules_table() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("lib.sqlite");
        let c = init(Connection::open(&path).unwrap()).unwrap();
        save(&c, json!({"url":"example.org"})).unwrap();
        c.execute_batch("DROP TABLE enrichment_rules").unwrap();
        drop(c);
        let c = init(Connection::open(path).unwrap()).unwrap();
        assert!(rules(&c).unwrap().is_empty());
        assert_eq!(fetch_candidate(&c, &[], 0, 0).unwrap().unwrap().id, 1);
        change(&c, "example.org", NO_RENDER).unwrap();
        assert_eq!(fetch_candidate(&c, &[], 0, 0).unwrap().unwrap().id, 1);
    }

    #[test]
    fn retries_stay_queued_and_rule_removal_cannot_override_offline() {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for url in ["other.test", "blocked.test", "www.blocked.test/page"] {
            save(&c, json!({"url":url})).unwrap();
        }
        change(&c, "blocked.test", PAUSED).unwrap();
        requeue(&c, &[2, 3]).unwrap();
        assert_eq!(fetch_candidate(&c, &[], 0, 0).unwrap().unwrap().id, 1);
        assert!(fetch_candidate(&c, &[], 0, 3).unwrap().is_none());
        c.execute("DELETE FROM links WHERE id=1", []).unwrap();
        let (send, _) = std::sync::mpsc::sync_channel(1);
        let mut active = vec![];
        dispatch_fetches(
            &c,
            &mut active,
            &send,
            |_, _| panic!("site paused"),
            dir.path(),
        )
        .unwrap();
        assert!(active.is_empty());
        fs::write(dir.path().join("offline"), b"paused").unwrap();
        change(&c, "blocked.test", 0).unwrap();
        dispatch_fetches(&c, &mut active, &send, |_, _| panic!("offline"), dir.path()).unwrap();
        assert!(active.is_empty());
        assert_eq!(fetch_candidate(&c, &[], 0, 0).unwrap().unwrap().id, 3);
    }
}
