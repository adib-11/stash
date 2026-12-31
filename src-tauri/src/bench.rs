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
            let keys: Vec<_> = (1..=12).map(|id| (id, 1)).collect();
            measure(&mut out, "12 previews", || {
                assert_eq!(picture_batch(&c, &keys).unwrap().len(), 12)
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
