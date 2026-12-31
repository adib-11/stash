//! Local, opt-in measurements. No network, model calls or personal data.
use super::*;
use std::time::Instant;

fn measure<T>(out: &mut V, label: &str, mut work: impl FnMut() -> T) {
    std::hint::black_box(work());
    let mut samples = Vec::new();
    for _ in 0..21 {
        let start = Instant::now();
        std::hint::black_box(work());
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    println!("{label}: p50 {:?}, p95 {:?}", samples[10], samples[19]);
    out[label] =
        json!({"p50_ms":samples[10].as_secs_f64()*1e3,"p95_ms":samples[19].as_secs_f64()*1e3});
}

/// Text-like noise on a gradient, stored through the same resize and JPEG step as real captures.
fn capture(seed: u32) -> String {
    let mut x = seed + 1;
    let mut blocks = vec![0u8; 90 * 63];
    for b in &mut blocks {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        *b = (x >> 24) as u8;
    }
    let im = image::RgbImage::from_fn(720, 500, |x, y| {
        let ink = y % 24 < 12 && blocks[(y / 8 * 90 + x / 8) as usize] > 110;
        let v = if ink { 40 } else { 235 - (y / 5) as u8 };
        image::Rgb([v, v.saturating_add((seed * 20) as u8), (x / 3) as u8])
    });
    let mut png = std::io::Cursor::new(vec![]);
    im.write_to(&mut png, image::ImageFormat::Png).unwrap();
    preview(&png.into_inner())
}

/// STASH_BENCH_SIZE selects one size. STASH_BENCH_DIR adds pictures and full vectors,
/// and leaves library.sqlite and storage.json there for tests/performance.py.
#[test]
#[ignore = "disk-backed scale benchmark"]
fn library_scale() {
    let keep = std::env::var_os("STASH_BENCH_DIR").map(std::path::PathBuf::from);
    let sizes = match std::env::var("STASH_BENCH_SIZE") {
        Ok(n) => vec![n.parse().unwrap()],
        Err(_) => vec![100, 1000, 10_000, 50_000, 100_000],
    };
    let temp = tempfile::tempdir().unwrap();
    let dir = keep.as_deref().unwrap_or(temp.path());
    let path = dir.join("library.sqlite");
    assert!(!path.exists(), "Use an empty benchmark directory");
    let pictures: Vec<String> = match keep {
        Some(_) => (0..8).map(capture).collect(),
        None => vec![String::new()],
    };
    let vector = |id: usize| -> Vec<f32> {
        (0..384)
            .map(|i| ((id * 31 + i * 17) % 97) as f32 / 97. - 0.5)
            .collect()
    };
    let mut c = init(Connection::open(&path).unwrap()).unwrap();
    let mut out = json!({});
    let mut previous = 0;
    for size in sizes {
        let start = Instant::now();
        let tx = c.transaction().unwrap();
        {
            let mut insert = tx
                .prepare("INSERT INTO links(url,data,thumb,stage,vec) VALUES(?1,?2,?3,4,?4)")
                .unwrap();
            for id in previous..size {
                let url = format!("https://example.org/{id}");
                let data = json!({"url":url,"domain":"example.org","kind":"Website","title":format!("Title {id}"),
                    "description":"A short synthetic description of the page","date":1_700_000_000_000i64+id as i64,
                    "collection":format!("Project {}",id%25),"favorite":id%10==0,
                    "summary":"Indexed example","previewAttempt":1,"tags":if id%100==0 {"needle"} else {"other"}});
                let vec = match keep {
                    Some(_) => library::pack(&vector(id)),
                    None => "[0.1]".to_owned().into(),
                };
                insert
                    .execute(params![
                        url,
                        data.to_string(),
                        pictures[id % pictures.len()],
                        vec
                    ])
                    .unwrap();
            }
        }
        tx.commit().unwrap();
        let seeded = start.elapsed();
        let bytes = path.metadata().unwrap().len();
        println!(
            "{size} rows, added {} in {seeded:?}, {bytes} bytes",
            size - previous
        );
        out["seed_ms"] = json!(seeded.as_secs_f64() * 1e3);
        out["disk_bytes"] = json!(bytes);
        out["picture_bytes"] =
            json!(pictures.iter().map(String::len).sum::<usize>() / pictures.len());
        previous = size;
        library::benchmark_patch(&c);
        measure(&mut out, "idle queue", || {
            assert_eq!(next(&c, true, true, 0), None)
        });
        // Reading past every picture would dominate this historical comparison.
        if keep.is_none() {
            measure(&mut out, "prior idle scan", || {
                let query = format!("SELECT id,CASE WHEN stage<2 THEN stage WHEN vec='' AND ?1 THEN 2 ELSE 3 END
                FROM links NOT INDEXED WHERE (stage=0 AND due<=?3) OR stage=1 OR (stage>=2 AND vec='' AND ?1)
                OR (stage IN (2,3) AND ?2 AND NOT {NEEDS_TEXT}) ORDER BY id DESC LIMIT 1");
                let result = c.query_row(&query, params![true, true, 0], |r| r.get::<_, i64>(0));
                assert!(matches!(result, Err(rusqlite::Error::QueryReturnedNoRows)));
            });
        }
        measure(&mut out, "keyword (all matches)", || {
            assert_eq!(list(&c, "needle").unwrap().len(), size / 100)
        });
        measure(&mut out, "library page", || {
            assert_eq!(library::benchmark_page(&c, "", &[]), size)
        });
        measure(&mut out, "keyword page", || {
            assert_eq!(library::benchmark_page(&c, "needle", &[]), size / 100)
        });
        if keep.is_some() {
            let query = vector(7);
            measure(&mut out, "semantic page (no model)", || {
                assert_eq!(library::benchmark_page(&c, "", &query), 30)
            });
            measure(&mut out, "hybrid page (no model)", || {
                let total = library::benchmark_page(&c, "needle", &query);
                assert!((size / 100..=size / 100 + 30).contains(&total));
            });
            c.execute_batch(library::DROP_VECTORS).unwrap();
            let start = Instant::now();
            c = init(c).unwrap();
            let elapsed = start.elapsed();
            println!("copy vectors: {elapsed:?}");
            out["copy vectors"] = json!({"once_ms":elapsed.as_secs_f64()*1e3});
            let keys: Vec<_> = (1..=12).map(|id| (id, 1)).collect();
            measure(&mut out, "12 previews", || {
                assert_eq!(picture_batch(&c, &keys, &[]).unwrap().len(), 12)
            });
        }
        measure(&mut out, "save + delete", || {
            let tx = c.transaction().unwrap();
            assert!(save(&tx, json!({"url":"https://example.org/new"})).unwrap());
            tx.commit().unwrap();
            c.execute("DELETE FROM links WHERE url='https://example.org/new'", [])
                .unwrap();
        });
        // The add and edit commands open the library for every call.
        let open = || init(Connection::open(&path).unwrap()).unwrap();
        let mut n = 0;
        measure(&mut out, "add command", || {
            n += 1;
            let input = json!({"url":format!("https://example.org/new/{n}")});
            assert_eq!(save_batch(&mut open(), input).unwrap()["saved"], 1);
        });
        c.execute("DELETE FROM links WHERE stage=0", []).unwrap();
        let mut value = false;
        measure(&mut out, "favorite command", || {
            value = !value;
            let mut c = open();
            let tx = c
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            edit_record(tx, 2, json!({"favorite":value})).unwrap();
        });
        assert_eq!(read(&c, 2).unwrap()["favorite"], false);
        if size == 10_000 {
            import(&c, dir, &mut out);
        }
    }
    if keep.is_some() {
        std::fs::write(dir.join("storage.json"), out.to_string()).unwrap();
    }
}

/// Single runs of the two import paths, without fetching or AI.
fn import(c: &Connection, dir: &std::path::Path, out: &mut V) {
    let ok = |_, _| Ok(());
    let file = dir.join("import.stash");
    backup::export(c, &file, None, &ok).unwrap();
    let mut time = |label: &str, work: &dyn Fn(&mut Connection)| {
        let target = tempfile::tempdir_in(dir).unwrap();
        let mut c = init(Connection::open(target.path().join("new.sqlite")).unwrap()).unwrap();
        let start = Instant::now();
        work(&mut c);
        let elapsed = start.elapsed();
        assert_eq!(library::benchmark_page(&c, "", &[]), 10_000);
        println!("{label}: {elapsed:?}");
        out[label] = json!({"once_ms":elapsed.as_secs_f64()*1e3});
    };
    time("import 10k bookmarks", &|c| {
        let tx = c.transaction().unwrap();
        let mut report = backup::Report::default();
        for id in 0..10_000 {
            let item = json!({"url":format!("https://example.org/{id}"),"title":format!("Title {id}"),"collection":"Imported"});
            report.add(&tx, item, false).unwrap();
        }
        tx.commit().unwrap();
    });
    time("restore 10k backup", &|c| {
        backup::restore(c, &file, &ok).unwrap();
    });
    std::fs::remove_file(file).unwrap();
}

#[test]
fn committed_saves_survive_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "bench::interrupted_writer", "--ignored"])
        .current_dir(dir.path())
        .env("STASH_RECOVERY_CHILD", "1")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(42));
    let c = init(Connection::open(dir.path().join("recovery.sqlite")).unwrap()).unwrap();
    let saved = list(&c, "").unwrap();
    assert_eq!(saved.len(), 10);
    assert_eq!(list(&c, "committed").unwrap().len(), 10);
    assert!(list(&c, "unfinished").unwrap().is_empty());
    assert_eq!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
#[ignore = "child process for recovery test"]
fn interrupted_writer() {
    if std::env::var_os("STASH_RECOVERY_CHILD").is_none() {
        return;
    }
    let mut c = init(Connection::open("recovery.sqlite").unwrap()).unwrap();
    for i in 0..10 {
        assert!(save(&c, json!({"url":format!("example.org/committed/{i}")})).unwrap());
    }
    c.execute_batch("PRAGMA cache_size=5").unwrap();
    let tx = c.transaction().unwrap();
    for i in 0..100 {
        assert!(save(&tx, json!({"url":format!("example.org/unfinished/{i}")})).unwrap());
    }
    std::process::exit(42);
}

/// Answers for every host under .test. The query says how a page or picture behaves:
/// delay=ms, status=code, drop=1 (first request only), to=host (redirect), cdn=host (picture).
pub mod mock {
    use super::*;
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
        net::{SocketAddr, TcpListener, TcpStream},
        sync::{LazyLock, Mutex},
    };

    #[derive(Clone, Copy, Default, Debug)]
    pub struct Seen {
        pub active: usize,
        pub most: usize,
        pub total: usize,
    }
    static SEEN: LazyLock<Mutex<HashMap<String, Seen>>> = LazyLock::new(Default::default);
    pub fn seen(host: &str) -> Seen {
        let seen = SEEN.lock().unwrap();
        seen.get(host).copied().unwrap_or_default()
    }
    // A photo with detail, so that its size and decoding cost are realistic.
    static PHOTO: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let edge = |name, default| {
            std::env::var(name).map_or(default, |v: String| v.parse::<u32>().unwrap())
        };
        let (w, h) = (edge("STASH_PHOTO", 400), edge("STASH_PHOTO", 400) * 3 / 4);
        let photo = image::RgbImage::from_fn(w, h, |x, y| {
            let noise = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)) % 23;
            image::Rgb([
                (x * 200 / w + noise) as u8,
                (y * 200 / h + noise) as u8,
                (120 + noise) as u8,
            ])
        });
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
            .encode_image(&photo)
            .unwrap();
        out
    });
    /// Measured processes use the server of the process that started them.
    pub fn address() -> SocketAddr {
        static SERVER: LazyLock<SocketAddr> = LazyLock::new(|| {
            if let Ok(parent) = std::env::var("STASH_MOCK") {
                return parent.parse().unwrap();
            }
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = server.local_addr().unwrap();
            thread::spawn(move || {
                for stream in server.incoming().flatten() {
                    thread::spawn(move || answer(stream));
                }
            });
            address
        });
        *SERVER
    }
    fn answer(mut stream: TcpStream) -> std::io::Result<()> {
        let mut lines = BufReader::new(stream.try_clone()?).lines();
        let first = lines.next().unwrap_or(Ok(String::new()))?;
        let mut host = String::new();
        for line in lines.by_ref() {
            let line = line?.to_lowercase();
            if let Some(name) = line.strip_prefix("host: ") {
                host = name.into();
            }
            if line.is_empty() {
                break;
            }
        }
        let path = first.split(' ').nth(1).unwrap_or_default();
        let Ok(url) = Url::parse(&format!("http://{host}{path}")) else {
            return Ok(());
        };
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        let earlier = {
            let mut seen = SEEN.lock().unwrap();
            let entry = seen.entry(host.clone()).or_default();
            entry.active += 1;
            entry.total += 1;
            entry.most = entry.most.max(entry.active);
            entry.total - 1
        };
        let delay = query.get("delay").and_then(|v| v.parse().ok());
        thread::sleep(Duration::from_millis(delay.unwrap_or(0)));
        let status = query.get("status").map_or("200", String::as_str);
        let (status, extra, body) = if url.path() == "/photo" {
            ("200", "content-type: image/jpeg".into(), PHOTO.clone())
        } else if let Some(to) = query.get("to") {
            let next = url
                .as_str()
                .replace(&format!("&to={to}"), "")
                .replace(&host, to);
            ("302", format!("location: {next}"), vec![])
        } else {
            let cdn = query.get("cdn").map_or(host.as_str(), String::as_str);
            let icon = query
                .get("icon")
                .map_or("", |_| "<link rel='shortcut icon' href='/photo?icon'>");
            let words = format!("<html><head>{icon}<title>Page {host}</title><meta name=description content='Words about {host}'><meta property='og:image' content='http://{cdn}/photo?delay={}'></head><body style='background:linear-gradient(red,blue)'><h1>Page</h1><p>{}</p></body></html>", delay.unwrap_or(0), "Visible words. ".repeat(40));
            (status, "content-type: text/html".into(), words.into_bytes())
        };
        // Released first: the client may start its next request as soon as it has the body.
        SEEN.lock().unwrap().get_mut(&host).unwrap().active -= 1;
        write!(
            stream,
            "HTTP/1.1 {status} Mock\r\n{extra}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        )?;
        let cut = query.contains_key("drop") && earlier == 0;
        stream.write_all(if cut { &body[..10] } else { &body })
    }
}

fn queue(c: &Connection, urls: impl IntoIterator<Item = String>) {
    for url in urls {
        save(c, json!({ "url": url })).unwrap();
    }
}
/// Runs the page queue until nothing is due. Failed links wait for their next attempt.
fn drain(c: &mut Connection, dir: &std::path::Path) {
    let mut active = Vec::new();
    let channel = std::sync::mpsc::sync_channel(MAX_FETCHES);
    let start = Instant::now();
    while !active.is_empty() || pending_fetch(c, &[], now()).unwrap().is_some() {
        network_step(c, &mut active, &channel, dir);
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "The queue is stuck"
        );
    }
}

#[test]
fn slow_throttled_and_dropped_sites_share_the_queue_fairly() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
    queue(
        &c,
        (0..4)
            .map(|i| format!("http://hop{i}.test/p?delay=30&cdn=media.test&to=shared.test"))
            .chain((0..4).map(|i| format!("http://plain{i}.test/p?delay=30&cdn=media.test")))
            .chain([
                "http://limited.test/p?status=429".into(),
                "http://down.test/p?status=503".into(),
                "http://dropped.test/p?drop=1".into(),
                "http://slow.test/p?delay=1500".into(),
            ]),
    );
    drain(&mut c, dir.path());
    // Unrelated bookmarks met at these hosts, but only one request at a time reached them.
    for host in ["shared.test", "media.test"] {
        let seen = mock::seen(host);
        assert_eq!(seen.most, 1, "{host}");
        assert!(seen.total >= 4, "{host}");
    }
    let row = |c: &Connection, name: &str| {
        c.query_row(
            "SELECT stage,tries,due>0,thumb<>'' FROM links WHERE url LIKE ?",
            [format!("http://{name}.test/%")],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    };
    for name in ["hop0", "hop3", "plain0", "plain3", "slow"] {
        assert_eq!(row(&c, name), (1, 0, false, true), "{name}");
    }
    for name in ["limited", "down", "dropped"] {
        assert_eq!(row(&c, name), (0, 1, true, false), "{name}");
        assert_eq!(mock::seen(&format!("{name}.test")).total, 1, "{name}");
    }
    // The connection returns before the next attempt.
    c.execute("UPDATE links SET due=0 WHERE url LIKE '%dropped%'", [])
        .unwrap();
    drain(&mut c, dir.path());
    assert_eq!(row(&c, "dropped"), (1, 0, false, true));
}

#[test]
fn limited_retries_and_refused_redirects_leave_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
    queue(
        &c,
        [
            "http://entry.test/p?to=refused.test".to_owned(),
            "http://refused.test/p".into(),
            "http://entry.test/p?later=1".into(),
        ]
        .into_iter(),
    );
    // Requests in progress read the rules from the app's own library.
    let rule = "INSERT OR IGNORE INTO enrichment_rules VALUES('refused.test',2)";
    db().unwrap().execute(rule, []).unwrap();
    c.execute(rule, []).unwrap();
    c.execute("UPDATE links SET due=? WHERE id<3", [NOW])
        .unwrap();
    drain(&mut c, dir.path());
    let rows = |c: &Connection| -> Vec<(i64, i64, i64, String)> {
        c.prepare("SELECT stage,tries,due,note FROM links ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let held = (1, 0, 0, "rule".to_owned());
    let loaded = (1, 0, 0, String::new());
    assert_eq!(rows(&c), [held.clone(), held, loaded.clone()]);
    // An optional video page must honor both a new rule and a redirect.
    for url in [
        "http://refused.test/watch",
        "http://video.test/watch?to=refused.test",
    ] {
        assert_eq!(video_page(&clean(url).unwrap()), Err(Fail::Rule));
    }
    assert_eq!(mock::seen("refused.test").total, 0);
    assert!(!previews::busy().contains(&"entry.test".to_owned()));
    // Only the links that still lack a page are queued again.
    c.execute("DELETE FROM enrichment_rules", []).unwrap();
    enrichment::release(&c).unwrap();
    let owed = (0, 0, 0, String::new());
    assert_eq!(rows(&c), [owed.clone(), owed, loaded]);
}

#[test]
fn site_icons_load_once_through_the_page_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
    queue(
        &c,
        [
            "http://icon.test/a?icon=1".into(),
            "http://www.icon.test/b?icon=1".into(),
            "http://moved.test/p?icon=1&to=elsewhere.test".into(),
        ],
    );
    drain(&mut c, dir.path());
    let names = ["icon.test", "moved.test", "elsewhere.test"].map(String::from);
    let found = icon_batch(&c, &names).unwrap();
    assert_eq!(
        found.len(),
        1,
        "A redirect to another site must not supply an icon"
    );
    assert_eq!(found[0].0, "icon.test");
    assert!(found[0].1.starts_with("data:image/png;base64,"));
    // Two pages with one photo each, and one icon for the site.
    let total = mock::seen("icon.test").total + mock::seen("www.icon.test").total;
    assert_eq!(total, 5);
    assert!(icon_batch(&c, &vec![String::new(); 101]).is_err());
    assert_eq!(icon(b"<svg/>"), "");
    let url = Url::parse("http://iconsource.test/x?icon=1&to=iconblocked.test").unwrap();
    let html = Html::parse_document("<link rel=icon href='http://iconblocked.test/i.png'>");
    assert!(icon_link(&html, &url, &url).is_empty());
    assert!(download(url, 200_000, false, None).is_err());
    assert_eq!(mock::seen("iconblocked.test").total, 0);
}

/// One measured process: loads STASH_LINKS links with the budgets from the environment.
#[test]
#[ignore = "Started by preview_budgets"]
fn preview_budget_run() {
    let number = |name: &str| std::env::var(name).unwrap().parse::<usize>().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut c = init(Connection::open(dir.path().join("library.sqlite")).unwrap()).unwrap();
    let (links, run) = (number("STASH_LINKS"), number("STASH_RUN"));
    // One link in ten is slow, one in twenty is throttled or disconnects, and half of the
    // pictures come from three shared hosts.
    queue(
        &c,
        (0..links).map(|i| {
            let extra = match i % 20 {
                3 => "delay=300&status=429".into(),
                7 => "delay=300&drop=1".into(),
                9 | 19 => "delay=3000".into(),
                n if n % 2 == 0 => format!("delay=300&cdn=media{}-{run}.test", i % 3),
                _ => "delay=300".to_string(),
            };
            format!("http://site{i}-{run}.test/p?{extra}")
        }),
    );
    let pages = std::env::var("STASH_PAGES").unwrap();
    fs::write(dir.path().join("preview-limit"), pages).unwrap();
    let start = Instant::now();
    drain(&mut c, dir.path());
    let ready: i64 = c
        .query_row("SELECT count(*) FROM links WHERE thumb<>''", [], |r| {
            r.get(0)
        })
        .unwrap();
    println!("RESULT {:.2} {ready}", start.elapsed().as_secs_f64());
}

/// Varies one budget at a time. Reads peak memory from macOS, without the mock server.
#[test]
#[ignore = "Takes about one minute"]
#[cfg(target_os = "macos")]
fn preview_budgets() {
    let list = |name: &str, default: &str| std::env::var(name).unwrap_or(default.into());
    let links = list("STASH_LINKS", "60");
    println!("pages downloads decoders | seconds links/s with-picture peak-MiB");
    for (run, config) in list(
        "STASH_CONFIGS",
        "1,4,1 4,4,1 8,4,1 12,4,1 12,2,1 12,8,1 12,8,2 12,8,4",
    )
    .split(' ')
    .enumerate()
    {
        let budgets: Vec<_> = config.split(',').collect();
        let out = std::process::Command::new("/usr/bin/time")
            .arg("-l")
            .arg(std::env::current_exe().unwrap())
            .args([
                "bench::preview_budget_run",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env("STASH_MOCK", mock::address().to_string())
            .env("STASH_LINKS", &links)
            .env("STASH_RUN", run.to_string())
            .env("STASH_PAGES", budgets[0])
            .env("STASH_DOWNLOADS", budgets[1])
            .env("STASH_DECODERS", budgets[2])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{text}");
        let result = text
            .lines()
            .find_map(|l| l.split_once("RESULT "))
            .unwrap()
            .1;
        let (seconds, ready) = result.split_once(' ').unwrap();
        let rate = links.parse::<f64>().unwrap() / seconds.parse::<f64>().unwrap();
        let peak = text
            .lines()
            .find(|l| l.contains("peak memory footprint"))
            .unwrap();
        let peak: f64 = peak.split_whitespace().next().unwrap().parse().unwrap();
        println!(
            "{config} | {seconds} {rate:.2} {ready} {:.0}",
            peak / 1_048_576.
        );
    }
}

/// Renders the same mock pages with one, two and three isolated Chrome sessions.
#[test]
#[ignore = "Needs Google Chrome in /Applications"]
#[cfg(target_os = "macos")]
fn browser_sessions() {
    use std::{os::unix::fs::PermissionsExt, sync::atomic};
    let dir = tempfile::tempdir().unwrap();
    // The last resolver rule wins, so every address leads to the mock server.
    let wrapper = dir.path().join("google-chrome");
    fs::write(&wrapper, format!("#!/bin/sh\nexec '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' \"$@\" '--host-resolver-rules=MAP * {}'\n", mock::address())).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("PATH", format!("{}:/usr/bin:/bin", dir.path().display()));
    // Adds the resident memory of all child processes. Shared pages count more than once.
    let memory = || -> u64 {
        let out = platform::command("ps")
            .args(["-axo", "pid=,ppid=,rss="])
            .output()
            .unwrap();
        let rows: Vec<Vec<u64>> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| {
                l.split_whitespace()
                    .filter_map(|v| v.parse().ok())
                    .collect()
            })
            .collect();
        let mut family = vec![u64::from(std::process::id())];
        let mut total = 0;
        while let Some(parent) = family.pop() {
            for row in rows.iter().filter(|r| r.len() == 3 && r[1] == parent) {
                family.push(row[0]);
                total += row[2];
            }
        }
        total / 1024
    };
    println!("sessions | seconds pages/min rendered peak-MiB");
    for sessions in [1, 2, 3] {
        let (next, done) = (atomic::AtomicUsize::new(0), atomic::AtomicUsize::new(0));
        let start = Instant::now();
        let mut peak = 0;
        thread::scope(|scope| {
            let workers: Vec<_> = (0..sessions)
                .map(|_| {
                    scope.spawn(|| loop {
                        let i = next.fetch_add(1, atomic::Ordering::Relaxed);
                        if i >= 6 {
                            break;
                        }
                        let url = format!("http://view{i}-{sessions}.test/p?delay=300");
                        if chromium::render(&url, &|| false)
                            .is_some_and(|p| p.contains("Visible words"))
                        {
                            done.fetch_add(1, atomic::Ordering::Relaxed);
                        }
                    })
                })
                .collect();
            while workers.iter().any(|w| !w.is_finished()) {
                peak = memory().max(peak);
                thread::sleep(Duration::from_millis(100));
            }
        });
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "{sessions} | {seconds:.2} {:.1} {} {peak}",
            360. / seconds,
            done.into_inner()
        );
    }
}
