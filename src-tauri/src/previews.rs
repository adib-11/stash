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
    // The embed ends with a link to the post itself that shows its date.
    if let Some(date) = html
        .select(&Selector::parse("blockquote > a[href]").unwrap())
        .filter(|a| {
            let link = a.value().attr("href").and_then(|h| Url::parse(h).ok());
            link.and_then(|u| status(&u)).as_deref() == Some(id)
        })
        .last()
    {
        source::add(
            &mut facts,
            "Published ",
            &json!(date.text().collect::<String>()),
        );
    }
    // The embed names no parent, but a reply starts with the people it answers.
    if let Some(to) = body.split_whitespace().next().filter(|w| {
        w.len() > 1
            && w.starts_with('@')
            && w[1..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }) {
        facts.push(format!("To {to}"));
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
    Ok((title, body, String::new(), facts, String::new()))
}

#[cfg(not(target_os = "macos"))]
use crate::chromium::render;
#[cfg(target_os = "macos")]
fn render(input: &str, stop: &dyn Fn() -> bool) -> Option<String> {
    use std::io::Seek;
    let bin = std::env::current_exe()
        .ok()?
        .with_file_name("stash-preview");
    // The helper sees every redirect of the page, including those made by scripts.
    let rules: std::collections::HashMap<_, _> =
        with_reader(enrichment::rules).ok()?.into_iter().collect();
    // A file, because nothing reads a pipe while waiting.
    let mut out = platform::library_scratch().ok()?;
    let mut child = platform::command(bin)
        .arg(input)
        .env("STASH_RULES", json!(rules).to_string())
        .stdin(std::process::Stdio::null())
        .stdout(out.try_clone().ok()?)
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // The helper has its own, shorter deadlines.
    let status = platform::wait(&mut child, Duration::from_secs(90), stop).ok()?;
    if !status.success() {
        return None;
    }
    let mut text = String::new();
    out.rewind().ok()?;
    out.read_to_string(&mut text).ok()?;
    Some(text)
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
/// The browser counts toward the limit of the site it opens.
fn render_at(host: &str, input: &str, stop: &dyn Fn() -> bool) -> Option<String> {
    let _destination = Slot::host(host);
    // Waiting for the site can take a while.
    if stop() {
        return None;
    }
    render(input, stop)
}
pub const PDF_BYTES: usize = 6_000_000;
// The helper receives only document bytes through an anonymous temporary file.
fn pdf_cover(bytes: &[u8], stop: &dyn Fn() -> bool) -> Option<String> {
    pdf_raster(bytes, 1, false, stop)
}

pub fn pdf_page(bytes: &[u8], page: u32, stop: &dyn Fn() -> bool) -> Option<String> {
    pdf_raster(bytes, page, true, stop)
}

fn pdf_raster(bytes: &[u8], page: u32, reader: bool, stop: &dyn Fn() -> bool) -> Option<String> {
    use std::io::{Seek, Write};
    if page == 0
        || page > 100_000
        || bytes.len() > PDF_BYTES
        || !bytes.starts_with(b"%PDF-")
        || !bytes.windows(5).rev().take(1024).any(|s| s == b"%%EOF")
        || stop()
    {
        return None;
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut cmd = platform::command(
            std::env::current_exe()
                .ok()?
                .with_file_name("stash-preview"),
        );
        cmd.arg("--pdf");
        if reader {
            cmd.arg(page.to_string());
        }
        cmd
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let mut cmd = platform::command(platform::binary(&["pdftoppm"], vec![])?);
        let page = page.to_string();
        cmd.args([
            "-f",
            &page,
            "-l",
            &page,
            "-singlefile",
            "-scale-to",
            if reader { "1800" } else { "800" },
            "-jpeg",
            "-",
        ]);
        cmd
    };
    let mut input = platform::library_scratch().ok()?;
    input.write_all(bytes).ok()?;
    input.rewind().ok()?;
    let mut output = platform::library_scratch().ok()?;
    let mut child = cmd
        .stdin(input)
        .stdout(output.try_clone().ok()?)
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    if !platform::wait(&mut child, Duration::from_secs(10), stop)
        .ok()?
        .success()
        || stop()
    {
        return None;
    }
    output.rewind().ok()?;
    let mut jpeg = Vec::new();
    output.take(6_000_000).read_to_end(&mut jpeg).ok()?;
    if reader {
        return (jpeg.starts_with(&[255, 216]) && jpeg.ends_with(&[255, 217]))
            .then(|| format!("data:image/jpeg;base64,{}", B.encode(jpeg)));
    }
    Some(preview(&jpeg))
}

fn capture(u: &Url, pdf: bool, stop: &dyn Fn() -> bool) -> Result<Shot, Fail> {
    // Use the metadata probe's file signature, independent of filename and MIME type.
    // One extra byte distinguishes an oversized document from an exact fit.
    if pdf {
        let (bytes, _) = fetch_page(u.clone(), PDF_BYTES as u64 + 1, Some(true))?;
        let pic = pdf_cover(&bytes, stop).unwrap_or_default();
        return Ok(Shot {
            pic,
            ..Shot::default()
        });
    }
    // Without a browser there is nothing to wait for. Retry works once one is installed.
    #[cfg(not(target_os = "macos"))]
    if !crate::chromium::available() {
        return Ok(Shot::default());
    }
    if let Some(id) = status(u) {
        let out = render_at("platform.twitter.com", &id, stop).ok_or(Fail::Retry)?;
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
    let mut site = u.clone();
    let failure = match fetch_page(u.clone(), 65536, Some(true)) {
        Ok((bytes, _))
            if !String::from_utf8_lossy(&bytes)
                .to_lowercase()
                .contains("<html") =>
        {
            return Ok(Shot::default());
        }
        Ok((_, redirect)) => {
            site = redirect.unwrap_or(site);
            Fail::Retry
        }
        Err(Fail::Rule) => return Err(Fail::Rule),
        // The macOS helper refuses private addresses and HTTP errors itself, so it can still try
        // pages that are too slow for, or closed to, a plain request. Chromium cannot do that.
        Err(f) if cfg!(target_os = "macos") => f,
        Err(f) => return Err(f),
    };
    let out = render_at(site.host_str().unwrap_or_default(), u.as_str(), stop).ok_or(failure)?;
    if out.trim() == "limited" {
        return Err(Fail::Rule);
    }
    page(&out).ok_or(Fail::Final)
}

fn next(c: &Connection, now: i64) -> Option<(i64, String, bool)> {
    let sql = format!("SELECT id,url,json_extract(data,'$.facts[0]') IS 'PDF' FROM links INDEXED BY pending_render WHERE stage>0 AND due<=? AND ((thumb='' AND json_extract(data,'$.previewAttempt') IS NULL) OR {NEEDS_TEXT}) AND {} ORDER BY id DESC LIMIT 1", enrichment::eligible(true));
    [NOW, now].into_iter().find_map(|due| {
        c.query_row(&sql, [due], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .ok()
    })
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
        Err(Fail::Rule) => {
            tx.execute(
                &format!("UPDATE links SET {} WHERE id=?", enrichment::HOLD_RENDER),
                [id],
            )
            .map_err(err)?;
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
            && next(&c, now()).is_some_and(|(id, raw, pdf)| {
                let Some(_permit) = network::permit() else {
                    return false;
                };
                clean(&raw)
                    .and_then(|u| {
                        if !enrichment::allowed(&c, &u, true)? {
                            return Err("Site rendering paused".into());
                        }
                        // Going offline or limiting the site ends a running render.
                        let cancelled = std::cell::Cell::new(false);
                        let shot = capture(&u, pdf, &|| {
                            if network::blocked()
                                || matches!(enrichment::allowed(&c, &u, true), Ok(false))
                            {
                                cancelled.set(true);
                            }
                            cancelled.get()
                        });
                        if cancelled.get() {
                            // Not a failed attempt, so the link keeps its place in the queue.
                            return Err("Render cancelled".into());
                        }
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
    fn pdf_cover_respects_cancellation_and_skips_truncated_data() {
        assert!(pdf_cover(b"%PDF-1.4", &|| panic!("unexpected check after validation")).is_none());
        assert!(pdf_cover(b"%PDF-1.4\n%%EOF", &|| true).is_none());
        let mut large = vec![0; PDF_BYTES + 1];
        large[..5].copy_from_slice(b"%PDF-");
        large[PDF_BYTES - 4..].copy_from_slice(b"%%EOF");
        assert!(pdf_cover(&large, &|| panic!("oversized PDF")).is_none());
    }
    #[test]
    fn pdf_queue_uses_cached_file_signature_and_site_rules() {
        let (c, _) = link("document");
        assert!(!next(&c, 0).unwrap().2);
        c.execute(
            "UPDATE links SET data=json_set(data,'$.facts',json_array('PDF','Pages 2'))",
            [],
        )
        .unwrap();
        assert!(next(&c, 0).unwrap().2);
        c.execute("INSERT INTO enrichment_rules VALUES('a.com',1)", [])
            .unwrap();
        assert!(next(&c, 0).is_none());
    }
    #[test]
    fn render_queue_skips_restricted_sites() {
        let (c, _) = link("example");
        c.execute("INSERT INTO enrichment_rules VALUES('a.com',1)", [])
            .unwrap();
        assert!(next(&c, 0).is_none());
        c.execute("UPDATE enrichment_rules SET level=2", [])
            .unwrap();
        assert!(next(&c, 0).is_none());
        c.execute("DELETE FROM enrichment_rules", []).unwrap();
        assert_eq!(next(&c, 0).unwrap().0, 1);
    }
    #[cfg(unix)]
    #[test]
    fn cancelled_renders_are_killed_and_reaped() {
        let start = std::time::Instant::now();
        let run = |limit, stop: &dyn Fn() -> bool| {
            let mut child = platform::command("sleep").arg("30").spawn().unwrap();
            let status = platform::wait(&mut child, Duration::from_millis(limit), stop).unwrap();
            assert!(!status.success());
            // Signal 0 only succeeds while the process exists.
            let alive = platform::command("kill")
                .args(["-0", &child.id().to_string()])
                .output()
                .unwrap();
            assert!(!alive.status.success());
        };
        run(20_000, &|| start.elapsed() > Duration::from_millis(300));
        run(300, &|| false);
        assert!(start.elapsed() < Duration::from_secs(10));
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

/// Tests and measurements vary one budget at a time. The app always uses the default.
pub(super) fn budget(_name: &str, default: usize) -> usize {
    #[cfg(test)]
    if let Some(n) = std::env::var(format!("STASH_{_name}"))
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return n;
    }
    default
}

// Settings are files, so they survive a restart and apply to every Stash window.
const PAUSED: &str = "preview-paused";
const BATTERY: &str = "preview-battery-pause";
/// Settings that cannot be read stop previews instead of ignoring the user's choice.
fn marked(dir: &std::path::Path, name: &str) -> bool {
    dir.join(name).try_exists().unwrap_or(true)
}
fn mark(dir: &std::path::Path, name: &str, on: bool) -> R<()> {
    if on {
        return fs::write(dir.join(name), b"").map_err(err);
    }
    match fs::remove_file(dir.join(name)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
        _ => Ok(()),
    }
}
/// The chosen number of simultaneous pages. 0.4.0 stored zero for paused.
fn chosen(dir: &std::path::Path) -> usize {
    match fs::read_to_string(dir.join("preview-limit")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_FETCHES,
        Ok(value) => value.parse::<usize>().unwrap_or(0).min(MAX_FETCHES),
        Err(_) => 0,
    }
}
/// Pages that may load now. Zero stops admission to both queues, and running work drains.
pub(super) fn limit(dir: &std::path::Path) -> usize {
    allowed(dir, platform::on_battery())
}
fn allowed(dir: &std::path::Path, battery: bool) -> usize {
    if marked(dir, PAUSED) || battery && marked(dir, BATTERY) {
        return 0;
    }
    chosen(dir).min(if battery { 1 } else { MAX_FETCHES })
}
fn configure(
    dir: &std::path::Path,
    value: Option<usize>,
    paused: Option<bool>,
    battery: Option<bool>,
) -> R<()> {
    if value.is_some_and(|v| !(1..=MAX_FETCHES).contains(&v)) {
        return Err("Invalid preview limit".into());
    }
    let mut value = value;
    if chosen(dir) == 0 {
        // Keep an older pause while moving it to its own setting.
        mark(dir, PAUSED, true)?;
        value = value.or(Some(DEFAULT_FETCHES));
    }
    if let Some(value) = value {
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(err)?;
        write!(temp, "{value}").map_err(err)?;
        temp.persist(dir.join("preview-limit")).map_err(err)?;
    }
    if let Some(on) = paused {
        mark(dir, PAUSED, on)?;
    }
    if let Some(on) = battery {
        mark(dir, BATTERY, on)?;
    }
    Ok(())
}
/// Waiting fetches, waiting renders, and all links that a website rule does not hold back.
// ponytail: scans the library for held links, but only while rules exist and Settings is open.
fn counts(c: &Connection) -> R<(i64, i64, i64)> {
    c.query_row(&format!("SELECT
       (SELECT count(*) FROM links INDEXED BY pending_fetch WHERE stage=0),
       (SELECT count(*) FROM links INDEXED BY pending_render WHERE stage>0 AND ((thumb='' AND json_extract(data,'$.previewAttempt') IS NULL) OR {NEEDS_TEXT})),
       (SELECT count(*) FROM links)-(SELECT count(*) FROM links WHERE EXISTS(SELECT 1 FROM enrichment_rules) AND stage>0 AND json_extract(data,'$.previewAttempt')=2)"),[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(err)
}
#[tauri::command]
pub async fn preview_queue(
    value: Option<usize>,
    paused: Option<bool>,
    battery: Option<bool>,
) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || {
        with_reader(|c| {
            let dir = root();
            if value.is_some() || paused.is_some() || battery.is_some() {
                configure(&dir, value, paused, battery)?;
            }
            let (metadata, renders, total) = counts(c)?;
            let limit = chosen(&dir);
            Ok(json!({
                "limit": if limit == 0 { DEFAULT_FETCHES } else { limit },
                "maximum": MAX_FETCHES,
                "paused": limit == 0 || marked(&dir, PAUSED),
                "offline": network::blocked(),
                "onBattery": platform::on_battery(),
                "batteryPause": marked(&dir, BATTERY),
                "metadata": metadata,
                "renders": renders,
                "total": total,
            }))
        })
    })
    .await
    .map_err(err)?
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
        assert_eq!(counts(&c).unwrap(), (3, 0, 3));
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut hosts = vec![];
        assert_eq!(limit(dir), DEFAULT_FETCHES);
        configure(dir, Some(6), Some(true), None).unwrap();
        assert!(network::permit_at(dir).is_some());
        dispatch_fetches(&c, &mut hosts, &tx, |_, _| panic!("paused"), dir).unwrap();
        assert!(hosts.is_empty());
        assert!(configure(dir, Some(MAX_FETCHES + 1), None, None).is_err());
        assert_eq!(limit(dir), 0);
        configure(dir, None, Some(false), None).unwrap();
        assert_eq!(limit(dir), 6);
        configure(dir, Some(1), None, None).unwrap();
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
        assert_eq!(counts(&c).unwrap(), (2, 1, 3));
        // Links held back by a website rule are neither waiting nor part of the total.
        c.execute("INSERT INTO enrichment_rules VALUES('b.org',2)", [])
            .unwrap();
        enrichment::withhold(&c).unwrap();
        assert_eq!(counts(&c).unwrap(), (1, 1, 2));
    }
    #[test]
    fn battery_reduces_or_pauses_previews() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(allowed(dir, false), DEFAULT_FETCHES);
        assert_eq!(allowed(dir, true), 1);
        configure(dir, None, None, Some(true)).unwrap();
        assert_eq!(allowed(dir, true), 0);
        assert_eq!(allowed(dir, false), DEFAULT_FETCHES);
        configure(dir, None, Some(true), Some(false)).unwrap();
        assert_eq!((allowed(dir, true), allowed(dir, false)), (0, 0));
    }
    #[test]
    fn older_pause_survives_until_resumed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::write(dir.join("preview-limit"), "0").unwrap();
        assert_eq!(limit(dir), 0);
        configure(dir, Some(3), None, None).unwrap();
        assert_eq!(limit(dir), 0);
        configure(dir, None, Some(false), None).unwrap();
        assert_eq!(limit(dir), 3);
        fs::write(dir.join("preview-limit"), "0").unwrap();
        configure(dir, None, Some(false), None).unwrap();
        assert_eq!(limit(dir), DEFAULT_FETCHES);
    }
    #[test]
    fn retries_and_edits_survive_a_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let open = || init(Connection::open(tmp.path().join("library.sqlite")).unwrap()).unwrap();
        let c = open();
        for host in ["old.org", "mid.org", "new.org"] {
            save(&c, json!({"url":host})).unwrap();
        }
        c.execute_batch("UPDATE links SET due=9000,tries=2")
            .unwrap();
        let running = {
            c.execute("UPDATE links SET due=0 WHERE id=1", []).unwrap();
            pending_fetch(&c, &[], 0).unwrap().unwrap()
        };
        c.execute("UPDATE links SET due=9000 WHERE id=1", [])
            .unwrap();
        assert_eq!(retry_selection(&c, &[1]).unwrap(), [1]);
        c.execute(
            "UPDATE links SET data=json_set(data,'$.title','Mine') WHERE id=1",
            [],
        )
        .unwrap();
        drop(c);

        let mut c = open();
        let page = |title: &str| {
            Ok((
                title.into(),
                "Words".into(),
                String::new(),
                vec![],
                String::new(),
            ))
        };
        // A result from before the restart no longer matches the card.
        loaded(
            &mut c,
            1,
            &running.url,
            page("Old"),
            "",
            0,
            Some(running.revision),
        )
        .unwrap();
        let job = pending_fetch(&c, &[], 10_000).unwrap().unwrap();
        assert_eq!(job.id, 1);
        loaded(
            &mut c,
            1,
            &job.url,
            page("Theirs"),
            "",
            0,
            Some(job.revision),
        )
        .unwrap();
        assert_eq!(s(&read(&c, 1).unwrap(), "title"), "Mine");
        // The retry also goes first in the browser queue, then gives up its place.
        c.execute("UPDATE links SET stage=1,due=0 WHERE id>1", [])
            .unwrap();
        assert_eq!(next(&c, 0).unwrap().0, 1);
        store(&mut c, 1, &job.url, Err(Fail::Retry), 0).unwrap();
        assert_eq!(next(&c, 0).unwrap().0, 3);
    }
}

// Redirects, oEmbed and CDN requests from unrelated bookmarks can converge.
// Hold just one destination at a time, releasing it before the next hop.
use std::sync::{Condvar, Mutex};
static CLAIMS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static AVAILABLE: Condvar = Condvar::new();
/// Hosts and shared budgets in use. Budget names start with "#", so they never match a host.
pub(super) struct Slot(String);
impl Slot {
    pub(super) fn host(host: &str) -> Self {
        Self::claim(host.trim_end_matches('.').trim_start_matches("www."), 1)
    }
    pub(super) fn claim(name: &str, limit: usize) -> Self {
        let claims = CLAIMS.lock().unwrap_or_else(|e| e.into_inner());
        let mut claims = AVAILABLE
            .wait_while(claims, |all| {
                all.iter().filter(|n| *n == name).count() >= limit
            })
            .unwrap_or_else(|e| e.into_inner());
        claims.push(name.to_owned());
        Self(name.to_owned())
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut claims = CLAIMS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = claims.iter().position(|n| *n == self.0) {
            claims.swap_remove(i);
        }
        AVAILABLE.notify_all();
    }
}
pub(super) fn busy() -> Vec<String> {
    CLAIMS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
#[cfg(test)]
#[test]
fn shared_media_hosts_wait_without_blocking_other_hosts() {
    let first = Slot::host("cdn.example.org");
    let (tx, rx) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(move || {
            let _other = Slot::host("different.example.org");
            tx.send(1).unwrap();
            let _same = Slot::host("www.cdn.example.org.");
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
    let (title, body, _, facts, _) = post_details(&v, "10").unwrap();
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
    let reply = json!({"html":"<blockquote><p><a href='https://x.com/ada'>@ada</a> Yes</p>&mdash; Alex <a href='https://x.com/a/status/20?ref_src=x'>March 21, 2006</a></blockquote>"});
    assert_eq!(
        post_details(&reply, "20").unwrap().3,
        ["Published March 21, 2006", "To @ada"]
    );
}

#[test]
fn budgets_admit_only_their_limit() {
    let first = Slot::claim("#test", 2);
    let _second = Slot::claim("#test", 2);
    let (tx, rx) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(move || {
            let _third = Slot::claim("#test", 2);
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(40)).is_err());
        drop(first);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    });
}
