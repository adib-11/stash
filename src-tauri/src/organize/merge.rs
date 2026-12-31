use super::*;

// Discard only identified tracking fields for comparison. Never parse and
// reserialize values, sort, collapse repeat keys, or drop a fragment.
fn target(url: &str) -> String {
    let (base, hash) = url.split_at(url.find('#').unwrap_or(url.len()));
    let Some((path, query)) = base.split_once('?') else {
        return url.into();
    };
    let fields: Vec<_> = query
        .split('&')
        .filter(|pair| {
            let Some((key, _)) = pair.split_once('=') else {
                return true;
            };
            !matches!(
                key.to_ascii_lowercase().as_str(),
                "gclid"
                    | "fbclid"
                    | "msclkid"
                    | "mc_cid"
                    | "utm_campaign"
                    | "utm_source"
                    | "utm_medium"
                    | "utm_term"
                    | "utm_content"
                    | "utm_id"
            )
        })
        .collect();
    if fields.is_empty() {
        format!("{path}{hash}")
    } else {
        format!("{path}?{}{hash}", fields.join("&"))
    }
}

// URLs are unique on insert. Look up tracked variants via the existing URL
// index instead of pulling all cards or grouping the full JSON projection.
pub(crate) fn pairs(c: &Connection) -> R<Vec<V>> {
    let mut scan = c
        .prepare("SELECT id,url FROM links WHERE instr(url,'?')>0 ORDER BY id DESC")
        .map_err(err)?;
    let mut lookup = c
        .prepare_cached("SELECT id FROM links WHERE url=?")
        .map_err(err)?;
    let mut rows = scan.query([]).map_err(err)?;
    let mut matches = Vec::new();
    let mut variants = std::collections::HashMap::new();
    while let Some(row) = rows.next().map_err(err)? {
        let id: i64 = row.get(0).map_err(err)?;
        let url: String = row.get(1).map_err(err)?;
        let key = target(&url);
        if key == url {
            continue;
        }
        use rusqlite::OptionalExtension;
        let clean: Option<i64> = lookup
            .query_row([&key], |r| r.get(0))
            .optional()
            .map_err(err)?;
        if let Some(keep) = clean.or_else(|| variants.insert(key.clone(), id)) {
            matches.push(json!({"ids":[keep,id],"url":key}));
            if matches.len() == 20 {
                break;
            }
        }
    }
    Ok(matches)
}

fn append(existing: &str, extra: &str) -> String {
    if extra.is_empty()
        || existing == extra
        || existing
            .strip_suffix(extra)
            .is_some_and(|prefix| prefix.ends_with("\n\n"))
    {
        existing.into()
    } else if existing.is_empty() {
        extra.into()
    } else {
        format!("{existing}\n\n{extra}")
    }
}

const FIELDS: [&str; 4] = ["notes", "highlights", "tags", "favorite"];
fn content(data: &V) -> V {
    let mut fields = json!({});
    for key in FIELDS {
        if let Some(value) = data.get(key) {
            fields[key] = value.clone()
        }
    }
    fields
}
fn source(c: &Connection, id: i64) -> R<V> {
    let data = read(c, id)?;
    let (rev, url): (i64, String) = c
        .query_row(
            "SELECT revision,url FROM cards JOIN links USING(id) WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?;
    if url.is_empty() || s(&data, "url") != url {
        return Err("Inconsistent saved address. Cannot merge.".into());
    }
    let mut out = content(&data);
    for key in ["title", "url", "collection"] {
        out[key] = data[key].clone()
    }
    out["id"] = json!(id);
    out["revision"] = json!(rev);
    Ok(out)
}
pub(super) fn preview(c: &Connection, ids: &[i64]) -> R<V> {
    let [first, second] = ids else {
        return Err("Select exactly two links.".into());
    };
    if first == second {
        return Err("Select two different links.".into());
    }
    let keep = source(c, *first)?;
    let other = source(c, *second)?;
    let same = target(s(&keep, "url")) == target(s(&other, "url"));
    let mut result = content(&keep);
    result["notes"] = json!(append(s(&keep, "notes"), s(&other, "notes")));
    let mut highlights = keep["highlights"].as_array().cloned().unwrap_or_default();
    for h in other["highlights"].as_array().into_iter().flatten() {
        let mut h = h.clone();
        if !h["source"].is_string() {
            h["source"] = other["url"].clone();
        }
        // Reader versions stay with the other card, even if it goes to Trash.
        if h["snapshot"].is_string() {
            h["detached"] = json!(true);
        }
        if let Some(existing) = highlights
            .iter_mut()
            .find(|e| crate::highlight_key(e) == crate::highlight_key(&h))
        {
            existing["annotation"] = json!(append(s(existing, "annotation"), s(&h, "annotation")));
        } else {
            highlights.push(h);
        }
    }
    result["highlights"] = json!(highlights);
    result["favorite"] = json!(keep["favorite"] == true || other["favorite"] == true);
    let mut tags = Vec::new();
    for tag in [s(&keep, "tags"), s(&other, "tags")]
        .iter()
        .flat_map(|v| v.split(','))
        .map(str::trim)
    {
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag)
        }
    }
    result["tags"] = json!(tags.join(", "));
    Ok(json!({"keep":keep,"other":other,"same":same,"result":result}))
}

fn replace(c: &Connection, id: i64, fields: &V) -> R<()> {
    let mut data = read(c, id)?;
    for key in FIELDS {
        if let Some(value) = fields.get(key) {
            data[key] = value.clone()
        } else if let Some(map) = data.as_object_mut() {
            map.remove(key);
        }
    }
    c.execute(
        "UPDATE links SET data=?,vec='' WHERE id=?",
        params![data.to_string(), id],
    )
    .map_err(err)?;
    Ok(())
}

pub(super) fn apply(c: &Connection, ids: &[i64], value: &str, trash: bool) -> R<()> {
    let reviewed: V = serde_json::from_str(value).map_err(err)?;
    let plan = preview(c, ids)?;
    if reviewed != plan {
        return Err("The links changed. Review them again.".into());
    }
    if trash && plan["same"] != true {
        return Err("Different addresses must be kept.".into());
    }
    let before = content(&plan["keep"]);
    let after = &plan["result"];
    c.execute(
        "INSERT INTO last_edit VALUES(?,'merge',?,?)",
        params![ids[0], before.to_string(), after.to_string()],
    )
    .map_err(err)?;
    replace(c, ids[0], after)?;
    if trash {
        super::discard(c, ids[1])?
    }
    Ok(())
}

pub(super) fn undo(c: &Connection, id: i64, before: String, after: String) -> R<()> {
    if content(&read(c, id)?).to_string() != after {
        return Err("Merged notes or tags changed. Nothing was undone.".into());
    }
    replace(c, id, &serde_json::from_str(&before).map_err(err)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{init, save};
    fn library() -> Connection {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        for (query, notes) in [
            ("v=one", "first"),
            ("v=one&msclkid=a", "second"),
            ("v=two", "third"),
        ] {
            save(&c,json!({"url":format!("example.org/watch?{query}#part"),"notes":notes,"title":"Same title","tags":notes})).unwrap();
        }
        c.execute_batch("UPDATE links SET data=json_set(data,'$.highlights',json_array(json_object('quote','quote','annotation',json_extract(data,'$.notes'),'captured',id)));").unwrap();
        c
    }
    #[test]
    fn tracking_pairs_preserve_distinct_parameters() {
        let c = library();
        assert_eq!(
            pairs(&c).unwrap(),
            vec![json!({"ids":[1,2],"url":"https://example.org/watch?v=one#part"})]
        );
        assert_eq!(
            target("a?utm_source=t&v=1&v=2#?gclid=t"),
            "a?v=1&v=2#?gclid=t"
        );
        assert_ne!(target("a?b=1&b=2"), target("a?b=2&b=1"));
        assert_ne!(target("a?utm_custom=1"), target("a?utm_custom=2"));
    }
    #[test]
    fn merging_a_reader_quote_keeps_its_source_and_separate_annotation() {
        let c = library();
        c.execute_batch("UPDATE links SET data=json_set(data,'$.highlights[0].snapshot','original','$.highlights[0].source',url) WHERE id=2;").unwrap();
        let plan = preview(&c, &[1, 2]).unwrap();
        let highlights = &plan["result"]["highlights"];
        assert_eq!(highlights[0]["annotation"], "first");
        assert_eq!(highlights[1]["annotation"], "second");
        assert_eq!(highlights[1]["source"], read(&c, 2).unwrap()["url"]);
        assert_eq!(highlights[1]["detached"], true);
    }

    #[test]
    fn explicit_preview_checked_and_trash_is_undoable() {
        let mut c = library();
        let original = read(&c, 1).unwrap();
        let other = read(&c, 2).unwrap();
        let ids = [1, 2];
        let plan = preview(&c, &ids).unwrap();
        let quotes = &plan["result"]["highlights"];
        assert_eq!(quotes[0]["annotation"], "first");
        assert_eq!(quotes[1]["annotation"], "second");
        assert_eq!(quotes[1]["source"], other["url"]);
        assert_eq!(plan["result"]["notes"], "first\n\nsecond");
        assert_eq!(read(&c, 1).unwrap(), original);
        for invalid in [&[][..], &[1], &[1, 1], &[2, 1], &[3, 2], &[1, 2, 3]] {
            assert!(
                super::super::apply(&mut c, invalid, "merge_trash", &plan.to_string()).is_err()
            );
        }
        assert_eq!(read(&c, 2).unwrap(), other);
        super::super::apply(&mut c, &ids, "merge_trash", &plan.to_string()).unwrap();
        assert!(read(&c, 2).is_err());
        assert_eq!(read(&c, 1).unwrap()["tags"], "first, second");
        super::super::apply(&mut c, &[], "undo", "").unwrap();
        assert_eq!(read(&c, 1).unwrap(), original);
        assert_eq!(read(&c, 4).unwrap(), other);
    }
    #[test]
    fn distinct_links_cannot_be_trashed_by_merge() {
        let mut c = library();
        let ids = [1, 3];
        let plan = preview(&c, &ids).unwrap().to_string();
        assert!(super::super::apply(&mut c, &ids, "merge_trash", &plan).is_err());
        super::super::apply(&mut c, &ids, "merge", &plan).unwrap();
        assert_eq!(read(&c, 3).unwrap()["notes"], "third");
        assert_eq!(read(&c, 1).unwrap()["notes"], "first\n\nthird");
        assert_eq!(
            preview(&c, &ids).unwrap()["result"]["notes"],
            "first\n\nthird"
        );
        super::super::change(&c, 1, "notes", &json!("newer")).unwrap();
        assert!(super::super::apply(&mut c, &[], "undo", "").is_err());
        assert_eq!(read(&c, 1).unwrap()["notes"], "newer");
    }
    #[test]
    fn stale_resource_prevents_merge() {
        let mut c = library();
        let plan = preview(&c, &[1, 2]).unwrap();
        super::super::change(&c, 2, "notes", &json!("newer")).unwrap();
        assert!(super::super::apply(&mut c, &[1, 2], "merge_trash", &plan.to_string()).is_err());
        assert_eq!(read(&c, 1).unwrap()["notes"], "first");
        assert_eq!(read(&c, 2).unwrap()["notes"], "newer");
    }
}
