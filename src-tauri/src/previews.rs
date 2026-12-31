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

pub fn post(id: &str) -> PageMetadata {
    let api = Url::parse(&format!(
        "https://publish.twitter.com/oembed?url=https://twitter.com/i/status/{id}"
    ))
    .map_err(|_| Fail::Final)?;
    let v: V = serde_json::from_slice(&fetch(api, 100000)?).map_err(|_| Fail::Retry)?;
    post_details(&v, id)
}

fn post_details(v: &V, id: &str) -> PageMetadata {
    let html = Html::parse_fragment(s(v, "html"));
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
    let name = short(s(v, "author_name"), 100);
    let handle = s(v, "author_url")
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let title = match (name.is_empty(), handle.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!("@{}", short(handle, 60)),
        (false, true) => name,
        _ => format!("{name} (@{})", short(handle, 60)),
    };
    let mut facts = Vec::new();
    if !title.is_empty() {
        facts.push(format!("Post by {title}"))
    }
    if p.text().any(|t| t.contains("pic.twitter.com/"))
        || html
            .select(&Selector::parse("blockquote img,blockquote video").unwrap())
            .next()
            .is_some()
    {
        facts.push("Attached media".into());
    }
    if let Some(related) = html
        .select(&Selector::parse("blockquote a[href]").unwrap())
        .filter_map(|a| Url::parse(a.value().attr("href")?).ok())
        .filter_map(|u| status(&u))
        .find(|other| other != id)
    {
        facts.push(format!("Linked post · {related}"));
    }
    if let Some(parent) = v["in_reply_to_status_id_str"]
        .as_str()
        .filter(|p| !p.is_empty() && p.len() <= 22 && p.bytes().all(|v| v.is_ascii_digit()))
    {
        facts.push(format!("Reply to post · {parent}"));
    }
    Ok((title, body, String::new(), facts))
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
/// What the browser render found. Any field can be empty.
#[derive(Default)]
struct Shot {
    pic: String,
    title: String,
    text: String,
}
/// Reads the renderer's answer for a page: base64 image, title, description and visible text.
fn page(out: &str) -> Option<Shot> {
    let v: V = serde_json::from_str(out).ok()?;
    if v["login"] == true || shell(s(&v, "title")) {
        return None;
    }
    let description = s(&v, "description").trim();
    Some(Shot {
        pic: B
            .decode(s(&v, "image").trim())
            .map(|b| super::preview(&b))
            .unwrap_or_default(),
        title: s(&v, "title").into(),
        text: if description.is_empty() {
            s(&v, "text").into()
        } else {
            description.into()
        },
    })
}
fn capture(u: &Url) -> Result<Shot, Fail> {
    // Without a browser there is nothing to wait for. Retry works once one is installed.
    #[cfg(not(target_os = "macos"))]
    if !crate::chromium::available() {
        return Ok(Shot::default());
    }
    if let Some(id) = status(u) {
        let out = render(&id).ok_or(Fail::Retry)?;
        let result: V = serde_json::from_str(&out).map_err(|_| Fail::Retry)?;
        let mut outcome = Ok(Shot::default());
        for value in result["images"].as_array().into_iter().flatten().take(3) {
            let Ok(url) = Url::parse(value.as_str().unwrap_or_default()) else {
                continue;
            };
            if url.host_str() != Some("pbs.twimg.com") || url.scheme() != "https" {
                continue;
            }
            match fetch(url, 6000000) {
                Ok(bytes) => {
                    let pic = preview(&bytes);
                    if !pic.is_empty() {
                        return Ok(Shot {
                            pic,
                            ..Shot::default()
                        });
                    }
                }
                Err(f) => outcome = Err(f),
            }
        }
        // A post without media still has its own card. Its title and text only describe the embed.
        let card = page(&out).map(|p| p.pic).unwrap_or_default();
        return if card.is_empty() {
            outcome
        } else {
            Ok(Shot {
                pic: card,
                ..Shot::default()
            })
        };
    }
    let failure = match fetch(u.clone(), 65536) {
        Ok(bytes)
            if !String::from_utf8_lossy(&bytes)
                .to_lowercase()
                .contains("<html") =>
        {
            return Ok(Shot::default());
        }
        Ok(_) => Fail::Retry,
        // The macOS helper refuses private addresses and HTTP errors itself, so it can still try
        // pages that are too slow for, or closed to, a plain request. Chromium cannot do that.
        Err(f) if cfg!(target_os = "macos") => f,
        Err(f) => return Err(f),
    };
    let out = render(u.as_str()).ok_or(failure)?;
    page(&out).ok_or(Fail::Final)
}

fn next(c: &Connection, now: i64) -> Option<(i64, String)> {
    c.query_row(&format!("SELECT id,url FROM links INDEXED BY pending_render WHERE stage>0 AND due<=? AND ((thumb='' AND json_extract(data,'$.previewAttempt') IS NULL) OR {NEEDS_TEXT}) ORDER BY id DESC LIMIT 1"),[now],|r|Ok((r.get(0)?,r.get(1)?))).ok()
}
/// Stores a render, or schedules another attempt.
fn store(c: &mut Connection, id: i64, u: &Url, shot: Result<Shot, Fail>, now: i64) -> R<()> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let stage: i64 = tx
        .query_row("SELECT stage FROM links WHERE id=?", [id], |r| r.get(0))
        .map_err(err)?;
    if stage == 0 {
        // The user asked for a fresh start meanwhile.
        return Ok(());
    }
    match shot {
        Ok(shot) => {
            tx.execute("UPDATE links SET thumb=CASE WHEN thumb='' THEN ?1 ELSE thumb END,due=0,data=json_set(data,'$.previewAttempt',1) WHERE id=?2",params![shot.pic,id]).map_err(err)?;
            fill(&tx, id, &shot.title, &shot.text)?;
        }
        Err(Fail::Retry) if postpone(&tx, id, now)? => {}
        Err(f) => {
            give_up(&tx, id, u, f)?;
            tx.execute(
                "UPDATE links SET data=json_set(data,'$.previewAttempt',1) WHERE id=?",
                [id],
            )
            .map_err(err)?;
        }
    }
    tx.commit().map_err(err)
}

pub fn worker() -> R<()> {
    let mut c = db()?;
    loop {
        let done = limit(&root()) > 0
            && next(&c, now()).is_some_and(|(id, raw)| {
                let Some(_permit) = network::permit() else {
                    return false;
                };
                clean(&raw)
                    .and_then(|u| {
                        let shot = capture(&u);
                        store(&mut c, id, &u, shot, now())
                    })
                    .is_ok()
            });
        if !done {
            thread::sleep(Duration::from_secs(2))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn link(title: &str) -> (Connection, Url) {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        save(&c, json!({"url":"a.com","title":title})).unwrap();
        c.execute("UPDATE links SET stage=2,vec='[1]'", []).unwrap();
        (c, clean("a.com").unwrap())
    }
    #[test]
    fn render_supplies_missing_text() {
        let (mut c, u) = link("Mine");
        let image = B.encode(include_bytes!("../icons/32x32.png"));
        // No summary is written until the render had its chance to find text.
        assert_eq!(super::super::next(&c, true, true, 0), None);
        assert_eq!(next(&c, 0).unwrap().0, 1);
        let shot = page(
            &json!({"image":image,"title":"Theirs","description":"","text":"Visible words"})
                .to_string(),
        );
        store(&mut c, 1, &u, Ok(shot.unwrap()), 0).unwrap();
        let row = list(&c, "").unwrap().remove(0);
        assert_eq!(s(&row, "title"), "Mine");
        assert_eq!(s(&row, "description"), "Visible words");
        assert!(row["previewSize"].as_i64().unwrap() > 40);
        // The category, embedding and summary are made again.
        assert_eq!(super::super::next(&c, true, true, 0), Some((1, 1)));
        assert_eq!(next(&c, 0), None);
    }
    #[test]
    fn render_failures_back_off_then_release_the_summary() {
        let (mut c, u) = link("Title only");
        let mut at = 0;
        for wait in BACKOFF {
            store(&mut c, 1, &u, Err(Fail::Retry), at).unwrap();
            assert_eq!(next(&c, at + wait - 1), None);
            at += wait;
            assert!(next(&c, at).is_some());
        }
        store(&mut c, 1, &u, Err(Fail::Retry), at).unwrap();
        assert_eq!(next(&c, i64::MAX), None);
        assert_eq!(super::super::next(&c, true, true, at), Some((1, 3)));
    }
    #[test]
    fn empty_and_late_renders() {
        let (mut c, u) = link("");
        store(&mut c, 1, &u, Ok(Shot::default()), 0).unwrap();
        c.execute("UPDATE links SET stage=4", []).unwrap();
        assert_eq!(list(&c, "").unwrap()[0]["state"], "text");
        // A retry that started meanwhile wins over an older render.
        super::super::requeue(&c, &[1]).unwrap();
        store(&mut c, 1, &u, Err(Fail::Final), 0).unwrap();
        assert!(read(&c, 1).unwrap()["previewAttempt"].is_null());
        assert!(page("not json").is_none());
    }
}

// Zero stops admission to both queues. Already running work drains normally.
pub(super) fn limit(dir: &std::path::Path) -> usize {
    match fs::read_to_string(dir.join("preview-limit")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => MAX_FETCHES,
        Ok(value) => value.parse::<usize>().unwrap_or(0).min(MAX_FETCHES),
        Err(_) => 0,
    }
}
fn configure(dir: &std::path::Path, value: usize) -> R<()> {
    if value > MAX_FETCHES {
        return Err("Invalid preview limit".into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(err)?;
    write!(temp, "{value}").map_err(err)?;
    temp.persist(dir.join("preview-limit")).map_err(err)?;
    Ok(())
}
fn counts(c: &Connection) -> R<(i64, i64)> {
    c.query_row(&format!("SELECT
       (SELECT count(*) FROM links INDEXED BY pending_fetch WHERE stage=0),
       (SELECT count(*) FROM links INDEXED BY pending_render WHERE stage>0 AND ((thumb='' AND json_extract(data,'$.previewAttempt') IS NULL) OR {NEEDS_TEXT}))"),[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(err)
}
#[tauri::command]
pub async fn preview_queue(value: Option<usize>) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || with_reader(|c| {
        let dir=root();
        if let Some(value)=value { configure(&dir,value)?; }
        let (metadata, renders)=counts(c)?;
        Ok(json!({"limit":limit(&dir),"metadata":metadata,"renders":renders,"maximum":MAX_FETCHES}))
    })).await.map_err(err)?
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    #[test]
    fn limits_survive_reopen_and_pause_only_previews() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        for host in ["a.org", "b.org", "c.org"] {
            save(&c, json!({"url":host})).unwrap();
        }
        assert_eq!(counts(&c).unwrap(), (3, 0));
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut hosts = vec![];
        assert_eq!(limit(dir), MAX_FETCHES);
        configure(dir, 0).unwrap();
        assert!(network::permit_at(dir).is_some());
        dispatch_fetches(&c, &mut hosts, &tx, |_, _| panic!("paused"), dir).unwrap();
        assert!(hosts.is_empty());
        assert!(configure(dir, MAX_FETCHES + 1).is_err());
        assert_eq!(limit(dir), 0);
        configure(dir, 1).unwrap();
        dispatch_fetches(
            &c,
            &mut hosts,
            &tx,
            |_, _| (Err(Fail::Limited), String::new()),
            dir,
        )
        .unwrap();
        assert_eq!(hosts.len(), 1);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap().1,
            Err(Fail::Limited)
        ));
        c.execute("UPDATE links SET stage=1 WHERE id=1", [])
            .unwrap();
        assert_eq!(counts(&c).unwrap(), (2, 1));
    }
}

// Redirects, oEmbed and CDN requests from unrelated bookmarks can converge.
// Hold just one destination at a time, releasing it before the next hop.
use std::sync::{Condvar, Mutex};
static HOSTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static AVAILABLE: Condvar = Condvar::new();
pub(super) struct Destination(String);
impl Destination {
    pub(super) fn acquire(host: &str) -> Self {
        let host = host
            .trim_end_matches('.')
            .trim_start_matches("www.")
            .to_owned();
        let active = HOSTS.lock().unwrap_or_else(|e| e.into_inner());
        let mut active = AVAILABLE
            .wait_while(active, |hosts| hosts.contains(&host))
            .unwrap_or_else(|e| e.into_inner());
        active.push(host.clone());
        Self(host)
    }
}
impl Drop for Destination {
    fn drop(&mut self) {
        HOSTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|h| h != &self.0);
        AVAILABLE.notify_all();
    }
}
#[cfg(test)]
#[test]
fn shared_media_hosts_wait_without_blocking_other_hosts() {
    let first = Destination::acquire("cdn.example.org");
    let (tx, rx) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(move || {
            let _other = Destination::acquire("different.example.org");
            tx.send(1).unwrap();
            let _same = Destination::acquire("www.cdn.example.org.");
            tx.send(2).unwrap();
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
        assert!(rx.recv_timeout(Duration::from_millis(40)).is_err());
        drop(first);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 2);
    });
}

#[test]
fn post_context_uses_supplied_embed_only() {
    let v = json!({"author_name":"Alex","html":"<blockquote><p>More <a>pic.twitter.com/ab</a></p><a href='https://x.com/a/status/11'>other</a></blockquote>","in_reply_to_status_id_str":"9"});
    let (title, body, _, facts) = post_details(&v, "10").unwrap();
    assert_eq!(title, "Alex");
    assert_eq!(body, "More");
    assert_eq!(
        facts,
        [
            "Post by Alex",
            "Attached media",
            "Linked post · 11",
            "Reply to post · 9"
        ]
    );
    assert_eq!(
        post_details(&json!({"html":"<blockquote><p>Text</p></blockquote>"}), "2")
            .unwrap()
            .3,
        Vec::<String>::new()
    );
    assert_eq!(post_details(&json!({}), "2"), Err(Fail::Final));
}
