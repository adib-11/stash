//! Developer notes travel with the bookmark. Checking public release feeds
//! requires a fresh opt-in on this device, including after a backup restore.
use super::{
    clean, db, enrichment, err, fetch, json, network, now, params, read, s, Connection, Fail, Url,
    R, V,
};
use serde::{Deserialize, Serialize};

const DAY: i64 = 86_400;

#[derive(Default, Serialize, Deserialize, PartialEq, Debug, Clone)]
#[serde(default)]
pub struct Notes {
    code: String,
    language: String,
    version: String,
    days: i64,
}

impl Notes {
    fn validate(&self) -> R<()> {
        if self.code.len() > 32_768
            || self.language.len() > 32
            || self.version.len() > 128
            || !matches!(self.days, 0 | 1 | 7)
        {
            return Err(
                "Use up to 32 KiB of code, 32 bytes for language and 128 bytes for version.".into(),
            );
        }
        Ok(())
    }
}

pub fn restore(value: &V) -> R<V> {
    let mut notes: Notes = serde_json::from_value(value.clone()).map_err(err)?;
    notes.days = 0;
    notes.validate()?;
    Ok(json!(notes))
}

// Only public repository and package identifiers enter these URLs. Never
// forward a saved query, anchor, path suffix or custom hostname.
fn endpoint(raw: &str) -> Option<(Url, &'static str)> {
    let u = clean(raw).ok()?;
    let parts = u.path_segments()?.collect::<Vec<_>>();
    let valid = |x: &str| {
        !x.is_empty()
            && x.len() <= 214
            && !matches!(x, "." | "..")
            && x.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    let (target, field) = match (u.host_str()?, parts.as_slice()) {
        ("github.com", [owner, name, ..]) if valid(owner) && valid(name) => (
            format!("https://api.github.com/repos/{owner}/{name}/releases/latest"),
            "tag_name",
        ),
        ("npmjs.com" | "www.npmjs.com", ["package", scope, name, ..])
            if scope.strip_prefix('@').is_some_and(valid) && valid(name) =>
        {
            (
                format!("https://registry.npmjs.org/{scope}%2F{name}/latest"),
                "version",
            )
        }
        ("npmjs.com" | "www.npmjs.com", ["package", name, ..]) if valid(name) => (
            format!("https://registry.npmjs.org/{name}/latest"),
            "version",
        ),
        _ => return None,
    };
    Some((Url::parse(&target).ok()?, field))
}

fn store(c: &Connection, id: i64, d: &V) -> R<()> {
    c.execute(
        "UPDATE links SET data=? WHERE id=?",
        params![d.to_string(), id],
    )
    .map_err(err)?;
    Ok(())
}

fn change(c: &mut Connection, id: i64, notes: Option<Notes>, dismiss: Option<String>) -> R<()> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let mut d = read(&tx, id)?;
    if let Some(value) = notes {
        value.validate()?;
        if value.days != 0 && endpoint(s(&d, "url")).is_none() {
            return Err("Choose a GitHub repository or npm package.".into());
        }
        d["developer"] = json!(value);
        store(&tx, id, &d)?;
    } else if let Some(tag) = dismiss {
        if !tag.is_empty() && d["release"]["latest"] == tag {
            d["release"]["dismissed"] = json!(tag);
            store(&tx, id, &d)?;
        }
    }
    tx.commit().map_err(err)
}

fn check(
    c: &mut Connection,
    id: i64,
    time: i64,
    load: impl FnOnce(Url) -> Result<Vec<u8>, Fail>,
) -> R<()> {
    let d = read(c, id)?;
    if !enrichment::allowed(c, &clean(s(&d, "url"))?, false)? {
        return Ok(());
    }
    let days = d["developer"]["days"].as_i64().unwrap_or(0);
    if !matches!(days, 1 | 7)
        || d["release"]["retry"].as_i64().unwrap_or(0) > time
        || d["release"]["checked"]
            .as_i64()
            .is_some_and(|at| time.saturating_sub(at) < days * DAY)
    {
        return Ok(());
    }
    let (url, field) = endpoint(s(&d, "url")).ok_or("Unsupported release feed")?;
    let result = load(url).and_then(|bytes| {
        let v: V = serde_json::from_slice(&bytes).map_err(|_| Fail::Retry)?;
        let tag = s(&v, field).trim();
        if tag.is_empty() || tag.len() > 128 || tag.chars().any(char::is_control) {
            return Err(Fail::Retry);
        }
        Ok(tag.to_owned())
    });
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let mut live = read(&tx, id)?;
    if live["url"] != d["url"]
        || live["developer"] != d["developer"]
        || live["release"] != d["release"]
    {
        return Ok(());
    }
    let status = &mut live["release"];
    match result {
        Ok(tag) => {
            status["latest"] = json!(tag);
            status["checked"] = json!(time);
            status["retry"] = json!(0);
            status["error"] = json!("");
        }
        Err(failure) => {
            let limited = matches!(failure, Fail::Limited | Fail::Final);
            status["retry"] = json!(time + if limited { DAY } else { 3600 });
            status["error"] = json!(if limited {
                "Rate limited or access denied"
            } else {
                "Release unavailable"
            });
        }
    }
    store(&tx, id, &live)?;
    tx.commit().map_err(err)
}

fn check_online(
    c: &mut Connection,
    id: i64,
    dir: &std::path::Path,
    load: impl FnOnce(Url) -> Result<Vec<u8>, Fail>,
) -> R<()> {
    if let Some(_permit) = network::permit_at(dir) {
        check(c, id, now(), load)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn developer_info(
    id: i64,
    notes: Option<Notes>,
    dismiss: Option<String>,
    refresh: bool,
) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = db()?;
        if notes.is_some() || dismiss.is_some() {
            change(&mut c, id, notes, dismiss)?;
        }
        if refresh {
            check_online(&mut c, id, &super::root(), |url| fetch(url, 512_000))?;
        }
        let d = read(&c, id)?;
        let service = endpoint(s(&d, "url")).map(|(url, _)| url.to_string());
        Ok(json!({"notes": d["developer"], "release": d["release"], "service": service}))
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{init, save};
    #[test]
    fn release_targets_exclude_private_details() {
        assert_eq!(
            endpoint("github.com/owner/repo/blob/main/code?t=token#anchor")
                .unwrap()
                .0
                .as_str(),
            "https://api.github.com/repos/owner/repo/releases/latest"
        );
        assert_eq!(
            endpoint("www.npmjs.com/package/@scope/name")
                .unwrap()
                .0
                .as_str(),
            "https://registry.npmjs.org/@scope%2Fname/latest"
        );
        for url in [
            "github.com.evil.com/a/b",
            "npmjs.com/package/abc%2fdef",
            "github.com/name",
        ] {
            assert!(endpoint(url).is_none());
        }
    }
    #[test]
    fn opt_in_limits_preserves_and_dismisses() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        save(&c, json!({"url":"npmjs.com/package/demo#install"})).unwrap();
        check(&mut c, 1, DAY, |_| panic!("not enabled")).unwrap();
        let notes = Notes {
            days: 1,
            code: "  const π = 3;\n".into(),
            ..Default::default()
        };
        change(&mut c, 1, Some(notes.clone()), None).unwrap();
        c.execute("INSERT INTO enrichment_rules VALUES('npmjs.com',2)", [])
            .unwrap();
        check(&mut c, 1, DAY, |_| panic!("site paused")).unwrap();
        c.execute("DELETE FROM enrichment_rules", []).unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("offline"), b"paused").unwrap();
        check_online(&mut c, 1, dir.path(), |_| panic!("offline")).unwrap();
        check(&mut c, 1, DAY, |_| Ok(br#"{"version":"2"}"#.to_vec())).unwrap();
        check(&mut c, 1, DAY + 1, |_| panic!("early")).unwrap();
        change(&mut c, 1, None, Some("2".into())).unwrap();
        check(&mut c, 1, 2 * DAY, |_| Err(Fail::Limited)).unwrap();
        let d = read(&c, 1).unwrap();
        assert_eq!(d["release"]["latest"], "2");
        assert_eq!(d["release"]["retry"], 3 * DAY);
        check(&mut c, 1, 3 * DAY - 1, |_| panic!("rate limit")).unwrap();
        check(&mut c, 1, 3 * DAY, |_| Ok(br#"{"version":"2"}"#.to_vec())).unwrap();
        let d = read(&c, 1).unwrap();
        assert_eq!(d["release"]["latest"], d["release"]["dismissed"]);
        assert_eq!(d["developer"], json!(notes));
        assert_eq!(restore(&d["developer"]).unwrap()["days"], 0);
    }
}
