//! Project order, empty projects and saved rules. Links stay the source of
//! truth for project paths, so a library works without any row in here.
use super::{db, err, json, library, params, with_reader, Connection, R, V};
use rusqlite::{params_from_iter, types::Value, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub(super) const SETUP: &str = "
CREATE TABLE IF NOT EXISTS projects(path TEXT PRIMARY KEY,position INTEGER);
CREATE TABLE IF NOT EXISTS smart_collections(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL,rules TEXT NOT NULL);";

const SEP: &str = " / ";
// Every path below ?1. A space sorts just before an exclamation mark.
const INSIDE: &str = "(folder=?1 OR (folder>=?1||' / ' AND folder<?1||' /!'))";

/// "Work / Reading" yields "Work", then the full path.
fn levels(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices(SEP)
        .map(|(i, _)| &path[..i])
        .chain([path])
        .filter(|p| !p.trim().is_empty())
}
fn parent(path: &str) -> &str {
    path.rsplit_once(SEP).map_or("", |(head, _)| head)
}

/// Every project in display order, parents first. Counts include subprojects.
fn tree(c: &Connection) -> R<Vec<(String, i64)>> {
    let positions = c
        .prepare_cached("SELECT path,position FROM projects")
        .map_err(err)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?
        .collect::<Result<HashMap<String, Option<i64>>, _>>()
        .map_err(err)?;
    let folders = c
        .prepare_cached(
            "SELECT folder,count(*) FROM cards WHERE trim(folder)<>'' GROUP BY folder
             UNION ALL SELECT path,0 FROM projects",
        )
        .map_err(err)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?
        .collect::<Result<Vec<(String, i64)>, _>>()
        .map_err(err)?;
    let mut counts = BTreeMap::new();
    for (path, n) in &folders {
        for level in levels(path) {
            *counts.entry(level).or_insert(0) += n;
        }
    }
    let mut rows: Vec<_> = counts.into_iter().collect();
    // Projects without a chosen position follow the ordered ones by name.
    rows.sort_by_cached_key(|(path, _)| {
        levels(path)
            .map(|p| (positions.get(p).copied().flatten().unwrap_or(i64::MAX), p))
            .collect::<Vec<_>>()
    });
    Ok(rows.into_iter().map(|(p, n)| (p.to_owned(), n)).collect())
}

/// Create (no `from`), remove an empty project (no `to`), or rename and move one.
fn edit(c: &Connection, from: &str, to: &str) -> R<()> {
    let removing = to.is_empty();
    let to = to
        .split(SEP)
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(SEP);
    if to.is_empty() && (!removing || from.is_empty()) {
        return Err("Enter a project path.".into());
    }
    if to.len() > 512 {
        return Err("Enter a shorter project path.".into());
    }
    let rows = tree(c)?;
    let find = |path: &str| rows.iter().find(|(p, _)| p == path);
    if !from.is_empty() && find(from).is_none() {
        return Err("This project no longer exists.".into());
    }
    if from == to {
        return Ok(());
    }
    if to.is_empty() {
        let below = format!("{from}{SEP}");
        if rows
            .iter()
            .any(|(p, n)| (p == from && *n > 0) || p.starts_with(&below))
        {
            return Err("Move the links and projects inside it first.".into());
        }
        c.execute("DELETE FROM projects WHERE path=?", [from])
            .map_err(err)?;
        return Ok(());
    }
    // Joining two projects could not be reversed, so it stays an explicit bulk move.
    if find(&to).is_some() {
        return Err("A project already uses this path. Nothing changed.".into());
    }
    // CLI/MCP grants belong to exact names and can outlive their last link.
    // Check destinations in the same write transaction as the move. Include
    // filing rules that could send future links to an otherwise empty path.
    if c.table_exists(None, "cli_read_grants").map_err(err)? {
        let blocked: Option<String> = c
            .query_row(
                &format!(
                    "WITH sources(folder) AS (
                        SELECT folder FROM cards
                        UNION ALL SELECT path FROM projects
                        UNION ALL SELECT folder FROM filing_rules
                     )
                     SELECT folder FROM cli_read_grants
                     WHERE folder=?2 OR folder IN (
                         SELECT ?2||substr(folder,length(?1)+1)
                         FROM sources WHERE ?1<>'' AND {INSIDE}
                     ) LIMIT 1"
                ),
                params![from, to],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        if let Some(path) = blocked {
            return Err(format!(
                "“{path}” has CLI/MCP read access. Revoke access first or choose another path."
            ));
        }
    }
    if from.is_empty() {
        c.execute("INSERT INTO projects(path) VALUES(?)", [to])
            .map_err(err)?;
        return Ok(());
    }
    if to.starts_with(&format!("{from}{SEP}")) {
        return Err("A project cannot move inside itself.".into());
    }
    let renamed = |column: &str| format!("?2||substr({column},length(?1)+1)");
    c.execute(
        &format!(
            "UPDATE links SET data=json_set(data,'$.collection',{}) WHERE id IN (SELECT id FROM cards WHERE {INSIDE})",
            renamed("json_extract(data,'$.collection')")
        ),
        params![from, to],
    )
    .map_err(err)?;
    c.execute(
        &format!(
            "UPDATE filing_rules SET folder={} WHERE {INSIDE}",
            renamed("folder")
        ),
        params![from, to],
    )
    .map_err(err)?;
    c.execute(
        &format!(
            "UPDATE projects SET path={} WHERE {}",
            renamed("path"),
            INSIDE.replace("folder", "path")
        ),
        params![from, to],
    )
    .map_err(err)?;
    let old = parent(from);
    if old != parent(&to) {
        c.execute("UPDATE projects SET position=NULL WHERE path=?", [&to])
            .map_err(err)?;
        // Moving the last subproject away must not make its parent disappear.
        if !old.is_empty() {
            c.execute("INSERT OR IGNORE INTO projects(path) VALUES(?)", [old])
                .map_err(err)?;
        }
    }
    Ok(())
}

fn shift(c: &Connection, path: &str, up: bool) -> R<()> {
    let rows = tree(c)?;
    let mut siblings: Vec<_> = rows
        .iter()
        .map(|(p, _)| p.as_str())
        .filter(|p| parent(p) == parent(path))
        .collect();
    let at = siblings
        .iter()
        .position(|p| *p == path)
        .ok_or("This project no longer exists.")?;
    let other = if up { at.wrapping_sub(1) } else { at + 1 };
    if other >= siblings.len() {
        return Ok(());
    }
    siblings.swap(at, other);
    for (i, p) in siblings.iter().enumerate() {
        c.execute(
            "INSERT INTO projects VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET position=?2",
            params![p, i as i64],
        )
        .map_err(err)?;
    }
    Ok(())
}

/// Two levels: groups of search filters, each level joined by AND or OR.
#[derive(Serialize, Deserialize)]
pub struct Rules {
    any: bool,
    groups: Vec<Group>,
}
#[derive(Serialize, Deserialize)]
struct Group {
    any: bool,
    rules: Vec<String>,
}

fn compile(c: &Connection, rules: &Rules) -> R<(String, Vec<Value>)> {
    if !(1..=10).contains(&rules.groups.len())
        || rules.groups.iter().any(|g| {
            !(1..=20).contains(&g.rules.len()) || g.rules.iter().any(|r| r.chars().count() > 200)
        })
    {
        return Err("Use 1 to 10 groups with 1 to 20 short rules each.".into());
    }
    let join =
        |any, parts: Vec<String>| format!("({})", parts.join(if any { " OR " } else { " AND " }));
    let mut args = vec![];
    let mut groups = vec![];
    for group in &rules.groups {
        let mut parts = vec![];
        for rule in &group.rules {
            let (sql, values) = library::rule(c, rule)?;
            parts.push(sql);
            args.extend(values);
        }
        groups.push(join(group.any, parts));
    }
    Ok((join(rules.any, groups), args))
}

/// Membership of a saved collection, evaluated against the current library.
pub(super) fn clause(c: &Connection, id: i64) -> R<(String, Vec<Value>)> {
    let raw: String = c
        .query_row(
            "SELECT rules FROM smart_collections WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .map_err(err)?;
    compile(c, &serde_json::from_str(&raw).map_err(err)?)
}

fn count(c: &Connection, rules: &Rules) -> R<i64> {
    let (sql, args) = compile(c, rules)?;
    c.query_row(
        &format!("SELECT count(*) FROM cards JOIN links ON links.id=cards.id WHERE {sql}"),
        params_from_iter(args),
        |r| r.get(0),
    )
    .map_err(err)
}

fn store(c: &Connection, id: Option<i64>, name: &str, rules: &Rules) -> R<()> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err("Enter a name of up to 120 characters.".into());
    }
    compile(c, rules)?;
    let raw = serde_json::to_string(rules).map_err(err)?;
    let changed = match id {
        Some(id) => c.execute(
            "UPDATE smart_collections SET name=?,rules=? WHERE id=?",
            params![name, raw, id],
        ),
        None => c.execute(
            "INSERT INTO smart_collections(name,rules) VALUES(?,?)",
            params![name, raw],
        ),
    }
    .map_err(err)?;
    if changed == 0 {
        return Err("This smart collection no longer exists.".into());
    }
    Ok(())
}

fn saved(c: &Connection) -> R<Vec<(i64, String, String)>> {
    c.prepare_cached("SELECT id,name,rules FROM smart_collections ORDER BY name COLLATE NOCASE,id")
        .map_err(err)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)
}

fn overview(c: &Connection) -> R<V> {
    let smart = saved(c)?
        .into_iter()
        .map(|(id, name, raw)| {
            let rules: Rules = serde_json::from_str(&raw).map_err(err)?;
            // One unreadable collection must not hide the others.
            let n = count(c, &rules).ok();
            Ok(json!({"id":id,"name":name,"rules":rules,"count":n}))
        })
        .collect::<R<Vec<V>>>()?;
    Ok(json!({"projects":tree(c)?,"smart":smart}))
}

/// One extra backup record. Older versions skip it as a link without a URL.
pub(super) fn export(c: &Connection) -> R<Option<V>> {
    // The command line opens libraries without upgrading them.
    if !c.table_exists(None, "smart_collections").map_err(err)? {
        return Ok(None);
    }
    let projects = c
        .prepare("SELECT path,position FROM projects ORDER BY path")
        .map_err(err)?
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let smart = saved(c)?
        .into_iter()
        .map(|(_, name, raw)| {
            let rules: V = serde_json::from_str(&raw).map_err(err)?;
            Ok(json!({"name":name,"rules":rules}))
        })
        .collect::<R<Vec<V>>>()?;
    Ok((!projects.is_empty() || !smart.is_empty())
        .then(|| json!({"organization":{"projects":projects,"smart":smart}})))
}

/// Adds what is missing and returns how many entries could not be read.
/// Existing order wins, and a changed collection of the same name is kept beside it.
pub(super) fn restore(c: &Connection, saved: &V) -> R<usize> {
    let mut invalid = 0;
    for row in saved["projects"].as_array().into_iter().flatten() {
        match row[0].as_str().filter(|p| !p.trim().is_empty()) {
            Some(path) => {
                c.execute(
                    "INSERT OR IGNORE INTO projects VALUES(?,?)",
                    params![path, row[1].as_i64()],
                )
                .map_err(err)?;
            }
            None => invalid += 1,
        }
    }
    for row in saved["smart"].as_array().into_iter().flatten() {
        let name = row["name"].as_str().unwrap_or_default().trim();
        let Ok(rules) = serde_json::from_value::<Rules>(row["rules"].clone()) else {
            invalid += 1;
            continue;
        };
        let exists: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM smart_collections WHERE name=? AND rules=?)",
                params![name, serde_json::to_string(&rules).map_err(err)?],
                |r| r.get(0),
            )
            .map_err(err)?;
        if !exists && store(c, None, name, &rules).is_err() {
            invalid += 1;
        }
    }
    Ok(invalid)
}

async fn write(change: impl FnOnce(&Connection) -> R<()> + Send + 'static) -> R<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = db()?;
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(err)?;
        change(&tx)?;
        tx.commit().map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn collections() -> R<V> {
    tauri::async_runtime::spawn_blocking(|| with_reader(overview))
        .await
        .map_err(err)?
}
#[tauri::command]
pub async fn project_edit(from: String, to: String) -> R<()> {
    write(move |c| edit(c, &from, &to)).await
}
#[tauri::command]
pub async fn project_move(path: String, up: bool) -> R<()> {
    write(move |c| shift(c, &path, up)).await
}
#[tauri::command]
pub async fn smart_count(rules: Rules) -> R<i64> {
    tauri::async_runtime::spawn_blocking(move || with_reader(|c| count(c, &rules)))
        .await
        .map_err(err)?
}
#[tauri::command]
pub async fn smart_save(id: Option<i64>, name: String, rules: Rules) -> R<()> {
    write(move |c| store(c, id, &name, &rules)).await
}
#[tauri::command]
pub async fn smart_delete(id: i64) -> R<()> {
    write(move |c| {
        c.execute("DELETE FROM smart_collections WHERE id=?", [id])
            .map(|_| ())
            .map_err(err)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backup, init, read, save};

    fn library(rows: &[(&str, &str)]) -> Connection {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        for (url, folder) in rows {
            save(&c, json!({"url":url,"title":"Page","collection":folder})).unwrap();
        }
        c
    }
    fn paths(c: &Connection) -> Vec<(String, i64)> {
        tree(c).unwrap()
    }
    fn rules(any: bool, groups: &[(bool, &[&str])]) -> Rules {
        serde_json::from_value(json!({"any":any,"groups":groups
            .iter()
            .map(|(any, rules)| json!({"any":any,"rules":rules}))
            .collect::<Vec<_>>()}))
        .unwrap()
    }
    fn row(path: &str, n: i64) -> (String, i64) {
        (path.into(), n)
    }

    #[test]
    fn repeated_folder_names_order_and_edits_stay_separate() {
        let c = library(&[
            ("one.org", "Work / Reading"),
            ("two.org", "Home / Reading"),
            ("three.org", "Home / Reading / বাংলা"),
            ("four.org", "Home / Readings"),
            ("five.org", "Work/Reading"),
        ]);
        c.execute(
            "INSERT INTO filing_rules VALUES('two.org','Home / Reading')",
            [],
        )
        .unwrap();
        assert_eq!(
            paths(&c),
            [
                row("Home", 3),
                row("Home / Reading", 2),
                row("Home / Reading / বাংলা", 1),
                row("Home / Readings", 1),
                row("Work", 1),
                row("Work / Reading", 1),
                row("Work/Reading", 1),
            ]
        );
        // Whole branches move together. The ends of the list are fixed.
        shift(&c, "Work", true).unwrap();
        shift(&c, "Work", true).unwrap();
        shift(&c, "Home / Readings", true).unwrap();
        let order: Vec<_> = paths(&c).into_iter().map(|(p, _)| p).collect();
        assert_eq!(
            order,
            [
                "Work",
                "Work / Reading",
                "Home",
                "Home / Readings",
                "Home / Reading",
                "Home / Reading / বাংলা",
                "Work/Reading"
            ]
        );

        edit(&c, "Home / Reading", " Work  /  Later ").unwrap();
        for (id, folder) in [
            (1, "Work / Reading"),
            (2, "Work / Later"),
            (3, "Work / Later / বাংলা"),
            (4, "Home / Readings"),
            (5, "Work/Reading"),
        ] {
            assert_eq!(read(&c, id).unwrap()["collection"], folder);
        }
        assert_eq!(library::destination(&c, "two.org").unwrap(), "Work / Later");
        for (from, to) in [
            ("Work", "Home"),
            ("Work", "Work / Later / Inner"),
            ("Missing", "Other"),
            ("Work / Later", ""),
            ("", " / "),
            ("", "Work"),
        ] {
            let before = paths(&c);
            assert!(edit(&c, from, to).is_err(), "{from} to {to}");
            assert_eq!(paths(&c), before);
        }
        // An emptied parent stays until it is removed.
        edit(&c, "Work / Later", "Later").unwrap();
        edit(&c, "Work / Reading", "Reading").unwrap();
        assert!(paths(&c).contains(&row("Work", 0)));
        edit(&c, "Work", "").unwrap();
        edit(&c, "", "New / Empty").unwrap();
        assert!(!paths(&c).iter().any(|(p, _)| p == "Work"));
        assert!(edit(&c, "New / Empty", "   /   ").is_err());
        assert!(paths(&c).contains(&row("New / Empty", 0)));
        assert!(paths(&c).contains(&row("New", 0)));
    }

    #[test]
    fn moves_cannot_expose_links_to_stale_cli_grants() {
        let c = library(&[("one.org", "Home"), ("two.org", "Home / বাংলা / Reading")]);
        c.execute_batch(
            "CREATE TABLE cli_read_grants(folder TEXT PRIMARY KEY);
             INSERT INTO cli_read_grants VALUES('Granted'),('Shared / বাংলা / Reading'),('Other / Future');
             INSERT INTO filing_rules VALUES('example.org','Home / Future');",
        )
        .unwrap();
        for to in [" Granted ", "Shared", "Other"] {
            assert!(edit(&c, "Home", to).unwrap_err().contains("CLI/MCP"));
            assert_eq!(read(&c, 1).unwrap()["collection"], "Home");
            assert_eq!(read(&c, 2).unwrap()["collection"], "Home / বাংলা / Reading");
            assert_eq!(
                library::destination(&c, "example.org").unwrap(),
                "Home / Future"
            );
        }
        assert!(edit(&c, "", "Granted").is_err());
        // The grant is exact, and doesn't apply to a different descendant.
        edit(&c, "Home", "Granted / Private").unwrap();
        c.execute("DELETE FROM cli_read_grants", []).unwrap();
        edit(&c, "Granted / Private", "Shared").unwrap();
        assert_eq!(read(&c, 2).unwrap()["collection"], "Shared / বাংলা / Reading");
    }

    #[test]
    fn groups_combine_filters_and_membership_follows_edits() {
        let c = library(&[("a.org", ""), ("b.org", ""), ("c.org", ""), ("d.org", "")]);
        let set = |id: i64, key: &str, value: V| {
            c.execute(
                &format!("UPDATE links SET data=json_set(data,'$.{key}',json(?)) WHERE id=?"),
                params![value.to_string(), id],
            )
            .unwrap();
        };
        set(1, "tags", json!("machine learning, rust"));
        set(2, "tags", json!("rust"));
        set(3, "tags", json!("machine tools"));
        set(3, "category", json!("Design"));
        set(2, "reading", json!("read"));
        set(3, "facts", json!(["Language · Rust", "Stars · 10"]));
        set(4, "kind", json!("Video"));
        set(4, "date", json!(0));
        let n = |any, groups: &[(bool, &[&str])]| count(&c, &rules(any, groups)).unwrap();
        for (rule, expected) in [
            ("tag:machine learning", 1),
            ("site:a.org", 1),
            ("type:Video", 1),
            ("topic:design", 1),
            ("is:read", 1),
            ("before:2000-01-01", 1),
            ("after:2000-01-01", 3),
            ("meta:language rust", 1),
            ("meta:unseen", 0),
            ("page", 4),
            ("tag:rust is:unread", 1),
        ] {
            assert_eq!(n(false, &[(false, &[rule])]), expected, "{rule}");
        }
        let rust = &["tag:rust", "is:unread"][..];
        let other = &["topic:design", "type:video"][..];
        assert_eq!(n(false, &[(false, rust)]), 1);
        assert_eq!(n(false, &[(true, rust)]), 4);
        assert_eq!(n(true, &[(false, rust), (true, other)]), 3);
        assert_eq!(n(false, &[(false, rust), (true, other)]), 0);
        assert_eq!(n(false, &[(true, rust), (false, other)]), 0);
        for bad in ["", " ", "...", "after:soon", "tag:", "site:?"] {
            assert!(
                count(&c, &rules(false, &[(false, &[bad])])).is_err(),
                "{bad}"
            );
        }
        assert!(count(&c, &rules(false, &[])).is_err());
        assert!(count(&c, &rules(false, &[(false, &[])])).is_err());

        store(&c, None, "Rust to read", &rules(false, &[(false, rust)])).unwrap();
        let live = || overview(&c).unwrap()["smart"][0]["count"].clone();
        assert_eq!(live(), 1);
        save(&c, json!({"url":"new.org","tags":"rust"})).unwrap();
        assert_eq!(live(), 2);
        set(1, "reading", json!("read"));
        assert_eq!(live(), 1);
        c.execute("DELETE FROM links WHERE id=5", []).unwrap();
        assert_eq!(live(), 0);
        store(
            &c,
            Some(1),
            "Design",
            &rules(false, &[(false, &["topic:design"])]),
        )
        .unwrap();
        assert_eq!(live(), 1);
        assert!(store(&c, Some(9), "Gone", &rules(false, &[(false, rust)])).is_err());
        assert!(store(&c, None, " ", &rules(false, &[(false, rust)])).is_err());
    }

    #[test]
    fn older_libraries_gain_storage_and_backups_round_trip() {
        let ok = |_, _| Ok(());
        let old = library(&[("one.org", "Work / Reading"), ("two.org", "Home / Reading")]);
        let mut plain = vec![];
        backup::encode(&old, &mut plain, &ok).unwrap();
        old.execute_batch("DROP TABLE projects;DROP TABLE smart_collections")
            .unwrap();
        // The command line can export before the desktop app upgrades the library.
        let mut bytes = vec![];
        assert_eq!(backup::encode(&old, &mut bytes, &ok).unwrap(), 2);
        assert_eq!(bytes, plain);

        let c = init(old).unwrap();
        assert_eq!(read(&c, 1).unwrap()["collection"], "Work / Reading");
        shift(&c, "Work", true).unwrap();
        edit(&c, "", "Home / Empty").unwrap();
        let set = rules(
            true,
            &[(false, &["tag:machine learning"]), (true, &["is:unread"])],
        );
        store(&c, None, "Next", &set).unwrap();
        let mut bytes = vec![];
        assert_eq!(backup::encode(&c, &mut bytes, &ok).unwrap(), 2);

        let mut target = library(&[]);
        for _ in 0..2 {
            backup::decode(&mut target, bytes.as_slice(), &ok).unwrap();
            assert_eq!(overview(&target).unwrap(), overview(&c).unwrap());
        }
        // A differing collection of the same name survives next to the restored one.
        let mut other = library(&[]);
        store(
            &other,
            None,
            "Next",
            &rules(false, &[(false, &["is:read"])]),
        )
        .unwrap();
        let report = backup::decode(&mut other, bytes.as_slice(), &ok).unwrap();
        assert_eq!(report, "2 saved · 0 duplicates · 0 invalid");
        assert_eq!(saved(&other).unwrap().len(), 2);
        let bad =
            json!({"projects":[[" ",1]],"smart":[{"name":"x","rules":{"any":true,"groups":[]}},3]});
        assert_eq!(restore(&other, &bad).unwrap(), 3);
    }
}
