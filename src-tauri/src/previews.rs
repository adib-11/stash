use super::*;

pub fn status(u: &Url) -> Option<String> {
    let host = u.host_str()?;
    if !["x.com", "twitter.com"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
    {
        return None;
    }
    let mut path = u.path_segments()?;
    path.find(|p| matches!(*p, "status" | "statuses" | "article"))?;
    let id = path.next()?;
    (!id.is_empty() && id.len() <= 22 && id.bytes().all(|b| b.is_ascii_digit()))
        .then(|| id.to_owned())
}

pub fn post(id: &str) -> Result<(String, String, String), Fail> {
    let api = Url::parse(&format!(
        "https://publish.twitter.com/oembed?url=https://twitter.com/i/status/{id}"
    ))
    .map_err(|_| Fail::Final)?;
    let v: V = serde_json::from_slice(&fetch(api, 100000)?).map_err(|_| Fail::Retry)?;
    let html = Html::parse_fragment(s(&v, "html"));
    let p = html
        .select(&Selector::parse("blockquote p").unwrap())
        .next()
        .ok_or(Fail::Final)?;
    let body = short(
        &p.text()
            .filter(|x| !x.starts_with("pic.twitter.com/"))
            .collect::<Vec<_>>()
            .join(" "),
        600,
    );
    // Articles and media-only posts contain nothing but a shortened link.
    let bare = body.starts_with("https://t.co/") && !body.contains(char::is_whitespace);
    let body = if bare { String::new() } else { body };
    let name = short(s(&v, "author_name"), 100);
    let handle = s(&v, "author_url")
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    Ok((format!("{name} (@{handle})"), body, String::new()))
}

#[cfg(not(target_os = "macos"))]
use crate::chromium::render;
#[cfg(target_os = "macos")]
fn render(input: &str) -> Option<String> {
    let bin = std::env::current_exe()
        .ok()?
        .with_file_name("stash-preview");
    let output = platform::command(bin).arg(input).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}
fn capture(u: &Url) -> Option<String> {
    if let Some(id) = status(u) {
        let result: V = serde_json::from_str(&render(&id)?).ok()?;
        for value in result["images"].as_array()?.iter().take(3) {
            let Ok(url) = Url::parse(value.as_str().unwrap_or_default()) else {
                continue;
            };
            if url.host_str() != Some("pbs.twimg.com") || url.scheme() != "https" {
                continue;
            }
            if let Ok(bytes) = fetch(url, 6000000) {
                let pic = preview(&bytes);
                if !pic.is_empty() {
                    return Some(pic);
                }
            }
        }
        return None;
    }
    // Only render reachable public documents, using the same destination checks as metadata.
    let bytes = fetch(u.clone(), 65536).ok()?;
    if bytes.is_empty() {
        return None;
    }
    if !String::from_utf8_lossy(&bytes)
        .to_lowercase()
        .contains("<html")
    {
        return None;
    }
    let out = render(u.as_str())?;
    Some(preview(&B.decode(out.trim()).ok()?))
}

#[tauri::command]
pub fn retry_preview(id: i64) -> R<()> {
    db()?.execute("UPDATE links SET stage=0,data=json_remove(data,'$.previewAttempt') WHERE id=? AND thumb=''",[id]).map_err(err)?;
    Ok(())
}

pub fn worker() -> R<()> {
    let c = db()?;
    loop {
        let task=c.query_row("SELECT id,url FROM links WHERE stage>0 AND thumb='' AND json_extract(data,'$.previewAttempt') IS NULL ORDER BY id DESC LIMIT 1",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)));
        if let Ok((id, raw)) = task {
            let pic = clean(&raw)
                .ok()
                .and_then(|u| capture(&u))
                .unwrap_or_default();
            c.execute("UPDATE links SET thumb=?1,data=json_set(data,'$.previewAttempt',1) WHERE id=?2 AND thumb='' AND stage>0",params![pic,id]).map_err(err)?;
        } else {
            thread::sleep(Duration::from_secs(2))
        }
    }
}
