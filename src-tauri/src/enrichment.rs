//! Limits apply to the saved URL and the sites it redirects to, not every third-party request
//! a page might make.
use super::*;
use rusqlite::functions::FunctionFlags;

pub const SETUP: &str = "CREATE TABLE IF NOT EXISTS enrichment_rules(
    site TEXT PRIMARY KEY, level INTEGER NOT NULL CHECK(level IN (0,1,2))) WITHOUT ROWID";

// Level 0 allows both fetch and render. Level 1 disables renders.
// Level 2 also disables metadata, preview downloads and developer feed checks.
const PAUSED: i64 = 2;
const NO_RENDER: i64 = 1;
// The default for sites without a rule. No hostname can collide with it.
const DEFAULT: &str = "*";

// What `withhold` records on a link, and what a redirect to a limited site records.
pub const HOLD_FETCH: &str =
    "stage=1,tries=0,due=0,note='rule',data=json_set(data,'$.previewAttempt',2)";
pub const HOLD_RENDER: &str = "due=0,data=json_set(data,'$.previewAttempt',2)";

fn level_sql(site: &str) -> String {
    format!(
        "coalesce((SELECT level FROM enrichment_rules WHERE site={site}),
        (SELECT level FROM enrichment_rules WHERE site='{DEFAULT}'),0)"
    )
}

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
        {}<{level})",
        level_sql("stash_site(links.url)")
    )
}

fn level(c: &Connection, url: &Url) -> R<i64> {
    c.query_row(&format!("SELECT {}", level_sql("?1")), [host(url)?], |r| {
        r.get(0)
    })
    .map_err(err)
}

// Check again *after* obtaining the shared network permit. A stale selection
// must not initiate a request after a rule change.
pub fn allowed(c: &Connection, url: &Url, render: bool) -> R<bool> {
    Ok(level(c, url)? < if render { NO_RENDER } else { PAUSED })
}

/// Whether a saved page may redirect to this address. Its own site was checked already.
pub fn follows(c: &Connection, saved: &Url, to: &Url, render: bool) -> R<bool> {
    Ok(host(saved)? == host(to)? || allowed(c, to, render)?)
}

/// Lets limited links finish locally from the text they already have. `note='rule'` records
/// an owed fetch and `previewAttempt=2` an owed render, so `release` can queue them again.
// ponytail: rechecks every waiting URL per pass, but only while rules exist.
pub fn withhold(c: &Connection) -> R<()> {
    let fetch = format!("stage=0 AND NOT {}", eligible(false));
    let render = format!(
        "stage>0 AND ((thumb='' AND json_extract(data,'$.previewAttempt') IS NULL) OR {NEEDS_TEXT}) AND NOT {}",
        eligible(true)
    );
    // Look first, so an idle pass never takes the write lock.
    let found: bool = c
        .query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM enrichment_rules) AND (
                EXISTS(SELECT 1 FROM links INDEXED BY pending_fetch WHERE {fetch}) OR
                EXISTS(SELECT 1 FROM links INDEXED BY pending_render WHERE {render}))"
            ),
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    if found {
        c.execute_batch(&format!(
            "UPDATE links SET {HOLD_FETCH} WHERE {fetch};
            UPDATE links SET {HOLD_RENDER} WHERE {render};"
        ))
        .map_err(err)?;
    }
    Ok(())
}

/// Queues whatever a rule held back, once no rule applies to it.
pub fn release(c: &Connection) -> R<()> {
    // Test the marker first: `note` is stored after the thumbnail and is slower to read.
    c.execute_batch(&format!(
        "UPDATE links SET stage=0,note='' WHERE json_extract(data,'$.previewAttempt')=2 AND note='rule' AND {};
        UPDATE links SET data=json_remove(data,'$.previewAttempt') WHERE json_extract(data,'$.previewAttempt')=2 AND {};",
        eligible(false),
        eligible(true)
    ))
    .map_err(err)
}

/// No level removes the rule.
fn change(c: &mut Connection, raw: &str, level: Option<i64>) -> R<()> {
    let site = if raw == DEFAULT {
        raw.to_owned()
    } else {
        hostname(raw)?
    };
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    match level {
        None=>tx.execute("DELETE FROM enrichment_rules WHERE site=?", [site]),
        Some(level @ 0..=PAUSED)=>tx.execute("INSERT INTO enrichment_rules(site,level) VALUES(?,?) ON CONFLICT(site) DO UPDATE SET level=excluded.level",params![site,level]),
        _=>return Err("Invalid website rule.".into())
    }.map_err(err)?;
    release(&tx)?;
    withhold(&tx)?;
    tx.commit().map_err(err)
}

fn hostname(raw: &str) -> R<String> {
    if raw.trim().is_empty()
        || raw.len() > 2048
        || raw.chars().any(char::is_whitespace)
        || raw.contains('*')
    {
        return Err("Enter one website or hostname without wildcards.".into());
    }
    host(&clean(raw)?)
}

pub fn rules(c: &Connection) -> R<Vec<(String, i64)>> {
    let mut stmt = c
        .prepare("SELECT site,level FROM enrichment_rules ORDER BY site")
        .map_err(err)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

#[tauri::command]
pub async fn enrichment_rules(update: Option<(String, Option<i64>)>) -> R<Vec<(String, i64)>> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = db()?;
        if let Some((raw, level)) = update {
            // A running render stops by itself, but other requests may finish. Waiting for
            // the network lock here could take as long as a busy import queue.
            change(&mut c, &raw, level)?;
        }
        rules(&c)
    })
    .await
    .map_err(err)?
}

/// The strictest limit among the links about to be saved.
fn strictest(c: &Connection, urls: &str) -> R<i64> {
    let mut most = 0;
    for url in urls.split_whitespace().filter_map(|u| clean(u).ok()) {
        most = most.max(level(c, &url)?);
    }
    Ok(most)
}

#[tauri::command]
pub async fn site_limit(urls: String) -> R<i64> {
    tauri::async_runtime::spawn_blocking(move || with_reader(|c| strictest(c, &urls)))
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
        let mut c = init(Connection::open(&path).unwrap()).unwrap();
        change(
            &mut c,
            "https://WWW.Example.ORG./private?q=secret",
            Some(PAUSED),
        )
        .unwrap();
        drop(c);
        let mut c = init(Connection::open(path).unwrap()).unwrap();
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
            assert!(change(&mut c, raw, Some(NO_RENDER)).is_err());
        }
        assert!(change(&mut c, "example.org", Some(9)).is_err());
        change(&mut c, "www.example.org", Some(NO_RENDER)).unwrap();
        assert!(allowed(&c, &clean("example.org").unwrap(), false).unwrap());
        assert!(!allowed(&c, &clean("example.org").unwrap(), true).unwrap());
        change(&mut c, "example.org", None).unwrap();
        change(&mut c, "www.com", Some(PAUSED)).unwrap();
        assert!(!allowed(&c, &clean("www.com").unwrap(), false).unwrap());
        let listed = rules(&c).unwrap().remove(0).0;
        change(&mut c, &listed, None).unwrap();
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
        let mut c = init(Connection::open(path).unwrap()).unwrap();
        assert!(rules(&c).unwrap().is_empty());
        assert_eq!(pending_fetch(&c, &[], 0).unwrap().unwrap().id, 1);
        change(&mut c, "example.org", Some(NO_RENDER)).unwrap();
        assert_eq!(pending_fetch(&c, &[], 0).unwrap().unwrap().id, 1);
    }

    #[test]
    fn limited_links_finish_locally_and_rule_removal_queues_the_fetch() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        for v in [
            json!({"url":"other.test"}),
            json!({"url":"blocked.test","title":"T","description":"D"}),
            json!({"url":"www.blocked.test/page"}),
        ] {
            save(&c, v).unwrap();
        }
        let get = |c: &Connection, id: i64| -> (i64, String, String, i64) {
            c.query_row(
                "SELECT stage,vec,note,retry FROM links JOIN cards USING(id) WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
        };
        let shown = |c: &Connection, id| {
            s(&library::card(c, id, true).unwrap().unwrap(), "state").to_owned()
        };
        c.execute_batch("UPDATE links SET due=900,tries=1 WHERE id=3")
            .unwrap();
        change(&mut c, "blocked.test", Some(PAUSED)).unwrap();
        // Topic, embedding and summary still run, from the saved text.
        for job in 1..=3 {
            assert_eq!(next_job(&c, true, true, 0, false), Some((3, job)));
            let d = read(&c, 3).unwrap();
            let vector = (job == 2).then(|| "[3]".to_owned().into());
            finish(&mut c, 3, job, job, &d, json!({}), vector).unwrap();
        }
        assert_eq!(next_job(&c, true, true, 0, false), Some((2, 1)));
        c.execute_batch(
            "UPDATE links SET stage=4,vec='[2]',data=json_set(data,'$.summary','S') WHERE id=2",
        )
        .unwrap();
        for id in [2, 3] {
            assert_eq!(shown(&c, id), "rule");
            assert_eq!(get(&c, id), (4, format!("[{id}]"), "rule".into(), 0));
        }
        assert!(retry_selection(&c, &[2, 3]).unwrap().is_empty());
        // Even a forced retry keeps the embedding.
        requeue(&c, &[2, 3]).unwrap();
        withhold(&c).unwrap();
        assert_eq!(get(&c, 2), (1, "[2]".into(), "rule".into(), 0));
        assert_eq!(pending_fetch(&c, &[], 0).unwrap().unwrap().id, 1);
        // A limited link does not hold up others, even when the user retried it.
        c.execute("UPDATE links SET due=? WHERE id=3", [NOW])
            .unwrap();
        assert_eq!(pending_fetch(&c, &[], 0).unwrap().unwrap().id, 1);

        // Allowing only the fetch keeps the render withheld afterwards.
        change(&mut c, "blocked.test", Some(NO_RENDER)).unwrap();
        assert_eq!(get(&c, 2).0, 0);
        let u = clean("blocked.test").unwrap();
        loaded(&mut c, 2, &u, Ok(Default::default()), "", 0, None).unwrap();
        c.execute_batch("UPDATE links SET stage=4 WHERE id=2")
            .unwrap();
        assert_eq!(shown(&c, 2), "rule");
        assert_eq!(get(&c, 2).3, 0);
        change(&mut c, "blocked.test", None).unwrap();
        // Page details were already loaded for link 2, so only its render is owed.
        assert_eq!(get(&c, 2).0, 4);
        assert!(read(&c, 2).unwrap()["previewAttempt"].is_null());
        assert_eq!(pending_fetch(&c, &[], 0).unwrap().unwrap().id, 3);
    }

    #[test]
    fn redirects_to_limited_sites_are_withheld_until_rules_change() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        save(&c, json!({"url":"short.test/a"})).unwrap();
        let u = clean("short.test/a").unwrap();
        change(&mut c, "blocked.test", Some(PAUSED)).unwrap();
        change(&mut c, "shots.test", Some(NO_RENDER)).unwrap();
        let may = |c: &Connection, to, render| follows(c, &u, &clean(to).unwrap(), render).unwrap();
        assert!(!may(&c, "www.blocked.test/x", false));
        assert!(may(&c, "shots.test", false) && !may(&c, "shots.test", true));
        assert!(may(&c, "other.test", true));

        loaded(&mut c, 1, &u, Err(Fail::Rule), "", 0, None).unwrap();
        let row = |c: &Connection| -> (i64, i64, String) {
            c.query_row("SELECT stage,tries,note FROM links", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap()
        };
        assert_eq!(row(&c), (1, 0, "rule".into()));
        change(&mut c, "blocked.test", None).unwrap();
        assert_eq!(row(&c), (0, 0, String::new()));
        // With everything else limited, the saved site can still redirect to itself.
        change(&mut c, "short.test", Some(0)).unwrap();
        change(&mut c, "*", Some(PAUSED)).unwrap();
        assert!(may(&c, "http://www.short.test/b", true) && !may(&c, "other.test", false));
    }

    #[test]
    fn site_rules_override_the_default() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        for url in ["open.test", "other.test", "shots.test"] {
            save(&c, json!({"url":url})).unwrap();
        }
        change(&mut c, "open.test", Some(0)).unwrap();
        change(&mut c, "shots.test", Some(NO_RENDER)).unwrap();
        change(&mut c, "*", Some(PAUSED)).unwrap();
        let level = |c: &Connection, urls| strictest(c, urls).unwrap();
        assert_eq!(level(&c, "https://www.open.test/a not-a-link"), 0);
        assert_eq!(level(&c, "open.test shots.test"), NO_RENDER);
        assert_eq!(level(&c, "open.test\nnew.test"), PAUSED);
        let queued = |c: &Connection| -> i64 {
            c.query_row("SELECT count(*) FROM links WHERE stage=0", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(queued(&c), 2);
        assert_eq!(pending_fetch(&c, &[], 0).unwrap().unwrap().id, 3);
        // Removing the exception falls back to the default.
        change(&mut c, "open.test", None).unwrap();
        assert_eq!(queued(&c), 1);
        change(&mut c, "*", None).unwrap();
        assert_eq!(queued(&c), 3);
    }

    #[test]
    fn rule_removal_cannot_override_offline() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for url in ["other.test", "blocked.test", "www.blocked.test/page"] {
            save(&c, json!({"url":url})).unwrap();
        }
        change(&mut c, "blocked.test", Some(PAUSED)).unwrap();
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
        change(&mut c, "blocked.test", None).unwrap();
        dispatch_fetches(&c, &mut active, &send, |_, _| panic!("offline"), dir.path()).unwrap();
        assert!(active.is_empty());
        assert_eq!(pending_fetch(&c, &[], 0).unwrap().unwrap().id, 3);
    }
}
