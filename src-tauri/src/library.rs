use super::{ai, db, embed, err, json, keyword, requeue, state, with_reader, Connection, R, V};
use rusqlite::{params_from_iter, types::Value};
use std::collections::HashMap;

const PAGE: usize = 48;

// SQLite schema migration. The caller holds an immediate transaction.
pub(super) const MIGRATE: &str = r#"
-- Compact projection for navigation. Keep thumbnails and vectors out of scans.
CREATE VIEW library_metadata AS
WITH fields AS (
    SELECT id, stage, due, note, thumb<>'' AS picture,
        json_extract(data,'$.kind') AS kind,
        json_extract(data,'$.favorite')=1 AS favorite,
        json_extract(data,'$.collection') AS folder,
        json_extract(data,'$.category') AS topic,
        coalesce(json_extract(data,'$.title'),'')<>'' AS title,
        coalesce(json_extract(data,'$.description'),'')<>'' AS description,
        coalesce(json_extract(data,'$.summary'),'')<>'' AS summary,
        json_extract(data,'$.previewAttempt') IS NULL AS untried
    FROM links
)
SELECT id, kind, favorite, folder, topic,
    -- Mirror state() and the UI's exclusion of image-only failures on posts.
    -- 1 = retry even with AI, 2 = retry only while AI is disabled.
    CASE
        WHEN title AND summary AND picture THEN 0
        WHEN stage=0 OR (untried AND (NOT picture OR (NOT summary AND (NOT title OR NOT description))))
            THEN due>0
        WHEN stage=1 OR note='private' THEN 0
        WHEN note IN ('blocked','offline') OR NOT title OR (stage=4 AND NOT summary)
            OR (NOT picture AND coalesce(kind,'')<>'Post')
            THEN CASE WHEN stage<4 THEN 2 ELSE 1 END
        ELSE 0
    END AS retry
FROM fields;

CREATE TABLE cards(
    id INTEGER PRIMARY KEY, kind TEXT, favorite INTEGER, folder TEXT,
    topic TEXT, retry INTEGER, revision INTEGER DEFAULT 1,
    picture_revision INTEGER DEFAULT 1
);
INSERT INTO cards(id,kind,favorite,folder,topic,retry) SELECT id,kind,favorite,folder,topic,retry FROM library_metadata;
CREATE INDEX card_kind ON cards(kind,id);
CREATE INDEX card_favorites ON cards(id) WHERE favorite=1;
CREATE INDEX card_folder ON cards(folder,id);
CREATE INDEX card_topic ON cards(topic,id);
CREATE INDEX card_retry ON cards(retry);

CREATE TRIGGER card_insert AFTER INSERT ON links BEGIN
    INSERT INTO cards(id,kind,favorite,folder,topic,retry)
        SELECT id,kind,favorite,folder,topic,retry FROM library_metadata WHERE id=new.id;
END;
CREATE TRIGGER card_update AFTER UPDATE OF data,thumb,stage,due,note,vec ON links BEGIN
    UPDATE cards SET (kind,favorite,folder,topic,retry)=(
        SELECT kind,favorite,folder,topic,retry FROM library_metadata WHERE id=new.id
    ), revision=revision+1 WHERE id=new.id;
END;
CREATE TRIGGER picture_update AFTER UPDATE OF thumb ON links BEGIN
    UPDATE cards SET picture_revision=picture_revision+1 WHERE id=new.id;
END;
CREATE TRIGGER card_delete AFTER DELETE ON links BEGIN
    DELETE FROM cards WHERE id=old.id;
END;
DROP INDEX by_kind;
DROP INDEX favorites;
PRAGMA user_version=2;
"#;

#[derive(serde::Deserialize, Default)]
pub struct Request {
    query: String,
    semantic: bool,
    kind: String,
    favorites: bool,
    group: String,
    shuffle: Option<u32>,
    cursor: Option<(String, i64)>,
    known: Vec<(i64, i64)>,
    selected: Option<i64>,
}

fn groups(c: &Connection) -> R<Vec<(String, i64)>> {
    let mut stmt=c.prepare_cached("SELECT name,sum(n) FROM (
        SELECT folder AS name,count(*) AS n FROM cards WHERE folder<>'' GROUP BY folder
        UNION ALL SELECT topic,count(*) FROM cards WHERE topic<>'' AND topic IS NOT folder GROUP BY topic
        ) GROUP BY name ORDER BY name").map_err(err)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

fn retry_limit(ai: bool) -> i64 {
    if ai {
        1
    } else {
        2
    }
}

#[tauri::command]
pub async fn retry_all() -> R<()> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut c = db()?;
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(err)?;
        let ids = tx
            .prepare("SELECT id FROM cards WHERE retry BETWEEN 1 AND ?")
            .map_err(err)?
            .query_map([retry_limit(ai::ready("qwen"))], |r| r.get(0))
            .map_err(err)?
            .collect::<Result<Vec<i64>, _>>()
            .map_err(err)?;
        requeue(&tx, &ids)?;
        tx.commit().map_err(err)
    })
    .await
    .map_err(err)?
}

struct Matches {
    from: String,
    args: Vec<Value>,
    order: String,
}
impl Matches {
    fn new(req: &Request) -> Self {
        let mut args = Vec::new();
        let mut from = String::from("FROM cards");
        let mut filters = vec!["1"];
        let term = keyword(&req.query);
        let mut order = String::from("0.0");
        if !term.is_empty() && !req.semantic {
            from.push_str(" JOIN idx ON idx.rowid=cards.id");
            filters.push("idx MATCH ?");
            args.push(Value::Text(term));
            order = "idx.rank".into();
        }
        if let Some(seed) = req.shuffle {
            // A fixed integer multiplier keeps each shuffle stable across pages.
            order = format!("((cards.id * {}) % 2147483647)", seed.max(1));
        }
        if req.favorites {
            filters.push("favorite=1");
        }
        if !req.kind.is_empty() && req.kind != "All" {
            filters.push("kind=?");
            args.push(Value::Text(req.kind.clone()));
        }
        if !req.group.is_empty() {
            filters.push("(folder=? OR topic=?)");
            args.extend([
                Value::Text(req.group.clone()),
                Value::Text(req.group.clone()),
            ]);
        }
        from.push_str(" WHERE ");
        from.push_str(&filters.join(" AND "));
        Self { from, args, order }
    }

    fn window(mut self, c: &Connection, req: &Request, limit: usize) -> R<(usize, Vec<Hit>)> {
        let total = c
            .query_row(
                &format!("SELECT count(*) {}", self.from),
                params_from_iter(&self.args),
                |r| r.get::<_, i64>(0),
            )
            .map_err(err)?;
        let order = &self.order;
        let sorting = if order == "0.0" {
            "cards.id DESC".into()
        } else {
            format!("{order} ASC,cards.id DESC")
        };
        if let Some((key, id)) = &req.cursor {
            if order == "0.0" {
                self.from.push_str(" AND cards.id<?");
            } else {
                let key = key.parse::<f64>().map_err(err)?;
                self.from
                    .push_str(&format!(" AND ({order}>? OR ({order}=? AND cards.id<?))"));
                self.args.extend([Value::Real(key), Value::Real(key)]);
            }
            self.args.push(Value::Integer(*id));
        }
        let sql = format!(
            "SELECT cards.id,revision,{order} {} ORDER BY {sorting} LIMIT ?",
            self.from
        );
        self.args.push(Value::Integer(limit as i64));
        let mut st = c.prepare_cached(&sql).map_err(err)?;
        let hits = st
            .query_map(params_from_iter(self.args), |r| {
                Ok(Hit {
                    id: r.get(0)?,
                    revision: r.get(1)?,
                    key: r.get(2)?,
                })
            })
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        Ok((total as usize, hits))
    }

    fn nearest(self, c: &Connection, vector: &[f32]) -> R<(usize, Vec<Hit>)> {
        let mut sql = c
            .prepare(&format!(
                "SELECT cards.id,revision,(SELECT vec FROM links WHERE links.id=cards.id) {}",
                self.from
            ))
            .map_err(err)?;
        let mut rows = sql.query(params_from_iter(self.args)).map_err(err)?;
        let mut hits = Vec::with_capacity(31);
        while let Some(r) = rows.next().map_err(err)? {
            let raw: String = r.get(2).map_err(err)?;
            let Ok(v) = serde_json::from_str::<Vec<f32>>(&raw) else {
                continue;
            };
            if v.len() != vector.len() {
                continue;
            }
            let score: f32 = v.iter().zip(vector).map(|(x, y)| x * y).sum();
            let hit = Hit {
                id: r.get(0).map_err(err)?,
                revision: r.get(1).map_err(err)?,
                key: -(score as f64),
            };
            let pos = hits.partition_point(|other: &Hit| {
                other.key < hit.key || (other.key == hit.key && other.id > hit.id)
            });
            if pos < 30 {
                hits.insert(pos, hit);
                hits.truncate(30);
            }
        }
        Ok((hits.len(), hits))
    }
}
struct Hit {
    id: i64,
    revision: i64,
    key: f64,
}

fn card(c: &Connection, id: i64, ai: bool) -> R<Option<V>> {
    use rusqlite::OptionalExtension;
    let mut stmt = c
        .prepare_cached(
            "SELECT data,stage,thumb<>'',due,note,revision,picture_revision
         FROM links JOIN cards USING(id) WHERE id=?",
        )
        .map_err(err)?;
    let row = stmt
        .query_row([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })
        .optional()
        .map_err(err)?;
    let Some((data, stage, pic, due, note, revision, picture)) = row else {
        return Ok(None);
    };
    let mut d: V = serde_json::from_str(&data).map_err(err)?;
    d["state"] = json!(state(&d, stage, pic, due, &note, ai));
    d["stage"] = json!(stage);
    d["id"] = json!(id);
    d["revision"] = json!(revision * 2 + i64::from(ai));
    d["pictureRevision"] = json!(if pic { picture } else { 0 });
    Ok(Some(d))
}

fn read_page(c: &Connection, req: &Request, vector: &[f32], ai: bool) -> R<V> {
    let tx = c.unchecked_transaction().map_err(err)?;
    let matches = Matches::new(req);
    let limit = if req.cursor.is_some() {
        PAGE
    } else {
        req.known.len().max(PAGE).div_ceil(PAGE) * PAGE
    };
    let (total, hits) = if vector.is_empty() {
        matches.window(&tx, req, limit)?
    } else {
        matches.nearest(&tx, vector)?
    };
    let known: HashMap<_, _> = req.known.iter().copied().collect();
    let mut changed = vec![];
    let mut ids = vec![];
    for hit in &hits {
        ids.push(hit.id);
        if known.get(&hit.id) != Some(&(hit.revision * 2 + i64::from(ai))) {
            changed.push(card(&tx, hit.id, ai)?.ok_or("Missing card")?);
        }
    }
    let selected = match req.selected {
        Some(id) if !ids.contains(&id) => card(&tx, id, ai)?,
        _ => None,
    };
    let cursor = hits.last().map(|h| (h.key.to_string(), h.id));
    let retry: i64 = tx
        .query_row(
            "SELECT count(*) FROM cards WHERE retry BETWEEN 1 AND ?",
            [retry_limit(ai)],
            |r| r.get(0),
        )
        .map_err(err)?;
    let size: i64 = tx
        .query_row("SELECT count(*) FROM cards", [], |r| r.get(0))
        .map_err(err)?;
    Ok(
        json!({"ids":ids,"changed":changed,"selected":selected,"cursor":cursor,"total":total,"size":size,"retry":retry,"groups":groups(&tx)?}),
    )
}

// The desktop has a single library view. Interrupt its previous SQLite read
// when a different query starts. Never interrupt the worker or a writer.
static ACTIVE: std::sync::Mutex<(u64, Option<rusqlite::InterruptHandle>)> =
    std::sync::Mutex::new((0, None));

#[tauri::command]
pub async fn page(request: Request) -> R<V> {
    let ticket = {
        let mut active = ACTIVE.lock().map_err(err)?;
        if let Some(handle) = active.1.take() {
            handle.interrupt();
        }
        active.0 += 1;
        active.0
    };
    tauri::async_runtime::spawn_blocking(move || {
        let vector = if request.semantic && !request.query.is_empty() {
            let v = embed(&request.query);
            if v.is_empty() {
                return Err("Local search model unavailable".into());
            }
            v
        } else {
            vec![]
        };
        with_reader(|c| {
            {
                let mut active = ACTIVE.lock().map_err(err)?;
                if active.0 != ticket {
                    return Err("Search superseded".into());
                }
                active.1 = Some(c.get_interrupt_handle());
            }
            let result = read_page(c, &request, &vector, ai::ready("qwen"));
            let mut active = ACTIVE.lock().map_err(err)?;
            if active.0 == ticket {
                active.1 = None
            }
            result
        })
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::{json, read_page, Connection, Request, V};
    use crate::{init, save, schema_version};

    fn fixture(n: i64) -> Connection {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        for i in 1..=n {
            save(
                &c,
                json!({"url":format!("example.org/{i}"),"title":"Test card","collection":"Shared"}),
            )
            .unwrap();
        }
        c
    }

    fn load(c: &Connection, req: &Request) -> V {
        read_page(c, req, &[], false).unwrap()
    }

    #[test]
    fn upgrade_existing_cards_once() {
        let c = fixture(3);
        c.execute_batch(
            "DROP TRIGGER card_insert; DROP TRIGGER card_update;
            DROP TRIGGER picture_update; DROP TRIGGER card_delete;
            DROP TABLE cards; DROP VIEW library_metadata;
            CREATE INDEX by_kind ON links(json_extract(data,'$.kind'),id DESC);
            CREATE INDEX favorites ON links(id DESC) WHERE json_extract(data,'$.favorite')=1;
            PRAGMA user_version=1;",
        )
        .unwrap();
        let c = init(init(c).unwrap()).unwrap();
        assert_eq!(schema_version(&c).unwrap(), 2);
        assert_eq!(load(&c, &Request::default())["ids"], json!([3, 2, 1]));
    }

    #[test]
    fn stable_cursors() {
        let c = fixture(113);
        for mut req in [
            Request::default(),
            Request {
                query: "test".into(),
                ..Default::default()
            },
            Request {
                shuffle: Some(123456789),
                ..Default::default()
            },
        ] {
            let mut all = vec![];
            for count in [48, 48, 17] {
                let p = load(&c, &req);
                assert_eq!(p["total"], 113);
                let ids: Vec<i64> = serde_json::from_value(p["ids"].clone()).unwrap();
                assert_eq!(ids.len(), count);
                all.extend(ids);
                req.cursor = serde_json::from_value(p["cursor"].clone()).unwrap();
            }
            all.sort();
            assert_eq!(all, (1..=113).collect::<Vec<_>>());
        }
    }

    #[test]
    fn cursor_and_patches_across_writes() {
        let c = fixture(100);
        let mut req = Request::default();
        let p = load(&c, &req);
        req.known = p["changed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| (d["id"].as_i64().unwrap(), d["revision"].as_i64().unwrap()))
            .collect();
        assert_eq!(load(&c, &req)["changed"], json!([]));
        c.execute_batch(
            "UPDATE links SET thumb='x' WHERE id=99; UPDATE links SET thumb='y' WHERE id=99;",
        )
        .unwrap();
        let patch = load(&c, &req);
        assert_eq!(patch["changed"].as_array().unwrap().len(), 1);
        assert_eq!(patch["changed"][0]["pictureRevision"], 3);
        save(&c, json!({"url":"example.org/new"})).unwrap();
        c.execute_batch("DELETE FROM links WHERE id IN (53,52)")
            .unwrap();
        req.cursor = serde_json::from_value(p["cursor"].clone()).unwrap();
        req.selected = Some(99);
        let after = load(&c, &req);
        assert_eq!(after["selected"]["id"], 99);
        assert_eq!(after["ids"][0], 51);
        assert_eq!(after["total"], 99);
        req.cursor = None;
        let refresh = load(&c, &req);
        assert_eq!(refresh["ids"][0], 101);
        assert_eq!(refresh["changed"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn filters_groups_and_retries() {
        let c = fixture(3);
        c.execute_batch("UPDATE links SET data=json_set(data,'$.category','Shared','$.favorite',1,'$.previewAttempt',1),stage=4,vec='[1]' WHERE id=1;
            UPDATE links SET data=json_set(data,'$.category','Other','$.previewAttempt',1),stage=3,vec='[2]' WHERE id=2;").unwrap();
        let req = Request {
            favorites: true,
            kind: "Website".into(),
            group: "Shared".into(),
            ..Default::default()
        };
        let p = read_page(&c, &req, &[1.0], false).unwrap();
        assert_eq!(p["groups"], json!([["Other", 1], ["Shared", 3]]));
        assert_eq!(p["ids"], json!([1]));
        assert_eq!(p["retry"], 2);
        assert_eq!(read_page(&c, &req, &[], true).unwrap()["retry"], 1);
        assert_eq!(
            load(
                &c,
                &Request {
                    group: "Other".into(),
                    ..Default::default()
                }
            )["ids"],
            json!([2])
        );
    }
}

#[cfg(test)]
pub(super) fn benchmark_patch(c: &Connection) {
    let mut req = Request::default();
    let initial = read_page(c, &req, &[], false).unwrap();
    req.known = initial["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["id"].as_i64().unwrap(), d["revision"].as_i64().unwrap()))
        .collect();
    let id = req.known[0].0;
    c.execute(
        "UPDATE links SET data=json_set(data,'$.notes','edited') WHERE id=?",
        [id],
    )
    .unwrap();
    let patch = read_page(c, &req, &[], false).unwrap();
    assert_eq!(patch["changed"].as_array().unwrap().len(), 1);
    println!(
        "{} initial cards, {} bytes; one edit: 1 card, {} bytes including IDs and groups",
        req.known.len(),
        initial.to_string().len(),
        patch.to_string().len()
    );
}
