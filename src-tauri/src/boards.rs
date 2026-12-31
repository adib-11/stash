use super::*;

// Offline and newly captured links may not have a private flag yet.
fn sensitive(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return true;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return true;
    }
    match url.host() {
        Some(url::Host::Domain(h)) => {
            let host = h.trim_end_matches('.');
            !host.contains('.')
                || [".local", ".localhost", ".internal", ".lan"]
                    .iter()
                    .any(|suffix| host.ends_with(suffix))
        }
        Some(url::Host::Ipv4(ip)) => !public(ip.into()),
        _ => true,
    }
}

// Resolve only live links, independent of the current library page and filters.
// Do not expose library notes or highlights to board presentations or exports.
fn sources(c: &Connection, ids: &[i64]) -> R<Vec<V>> {
    if ids.len() > 64 {
        return Err("Too many board sources".into());
    }
    let mut stmt = c
        .prepare_cached(
            "SELECT links.id,links.url,json_extract(data,'$.title'),json_extract(data,'$.domain'),
         note='private', CASE WHEN thumb<>'' THEN picture_revision ELSE 0 END
         FROM json_each(?) requested JOIN links ON links.id=requested.value
         JOIN cards ON cards.id=links.id",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([json!(ids).to_string()], |r| {
            let url: String = r.get(1)?;
            Ok(json!({
                "id": r.get::<_,i64>(0)?,
                "url": url,
                "title": r.get::<_,Option<String>>(2)?.unwrap_or_default(),
                "domain": r.get::<_,Option<String>>(3)?.unwrap_or_default(),
                "private": r.get::<_,bool>(4)? || sensitive(&url),
                "pictureRevision": r.get::<_,i64>(5)?
            }))
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

#[tauri::command]
pub async fn board_sources(ids: Vec<i64>) -> R<Vec<V>> {
    tauri::async_runtime::spawn_blocking(move || with_reader(|c| sources(c, &ids)))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn save_board_png(image: String) -> R<bool> {
    tauri::async_runtime::spawn_blocking(move || {
        if image.len() > 96 * 1024 * 1024 {
            return Err("Board image too large".into());
        }
        let bytes = B.decode(image).map_err(err)?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("Expected a PNG image".into());
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name("Stash board.png")
            .save_file()
        else {
            return Ok(false);
        };
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            return Err("Use a .png filename".into());
        }
        fs::write(path, bytes).map_err(err)?;
        Ok(true)
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_pending_and_sensitive_urls() {
        assert!(sensitive("http://localhost/path"));
        assert!(sensitive("http://192.168.1.1"));
        assert!(sensitive("https://example.com/?secret"));
        assert!(!sensitive("https://example.com/design"));
    }

    #[test]
    fn only_live_sources_with_privacy_flag() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE links(id,url,data,note,thumb);
          CREATE TABLE cards(id,picture_revision);
          INSERT INTO links VALUES(1,'https://example.org','{\"notes\":\"secret\"}','private','');
          INSERT INTO cards VALUES(1,4),(2,5);",
        )
        .unwrap();
        let rows = sources(&c, &[1, 2]).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["private"], true);
        assert_eq!(rows[0]["pictureRevision"], 0);
        assert!(rows[0].get("notes").is_none());
        assert!(sources(&c, &[1; 65]).is_err());
    }
}
