//! Local, opt-in measurements. No network, model calls or personal data.
use super::*;
use std::time::Instant;

fn measure<T>(label: &str, mut work: impl FnMut() -> T) {
    std::hint::black_box(work());
    let mut samples = Vec::new();
    for _ in 0..21 {
        let start = Instant::now();
        std::hint::black_box(work());
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    println!("{label}: p50 {:?}, p95 {:?}", samples[10], samples[19]);
}

#[test]
#[ignore = "disk-backed scale benchmark"]
fn library_scale() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("benchmark.sqlite");
    let mut c = init(Connection::open(&path).unwrap()).unwrap();
    let mut previous = 0;
    for size in [100, 1000, 10_000, 50_000, 100_000] {
        let start = Instant::now();
        let tx = c.transaction().unwrap();
        {
            let mut insert = tx
                .prepare("INSERT INTO links(url,data,stage,vec) VALUES(?1,?2,4,'[0.1]')")
                .unwrap();
            for id in previous..size {
                let url = format!("https://example.org/{id}");
                let data = json!({"url":url,"kind":"Website","title":format!("Title {id}"),
                    "collection":format!("Project {}",id%25),"favorite":id%10==0,
                    "summary":"Indexed example","previewAttempt":1,"tags":if id%100==0 {"needle"} else {"other"}});
                insert.execute(params![url, data.to_string()]).unwrap();
            }
        }
        tx.commit().unwrap();
        println!(
            "{size} rows, added {} in {:?}, {} bytes",
            size - previous,
            start.elapsed(),
            path.metadata().unwrap().len()
        );
        previous = size;
        library::benchmark_patch(&c);
        measure("idle queue", || assert_eq!(next(&c, true, true, 0), None));
        measure("prior idle scan", || {
            let query = format!("SELECT id,CASE WHEN stage<2 THEN stage WHEN vec='' AND ?1 THEN 2 ELSE 3 END
                FROM links NOT INDEXED WHERE (stage=0 AND due<=?3) OR stage=1 OR (stage>=2 AND vec='' AND ?1)
                OR (stage IN (2,3) AND ?2 AND NOT {NEEDS_TEXT}) ORDER BY id DESC LIMIT 1");
            let result = c.query_row(&query, params![true, true, 0], |r| r.get::<_, i64>(0));
            assert!(matches!(result, Err(rusqlite::Error::QueryReturnedNoRows)));
        });
        measure("keyword (all matches)", || {
            assert_eq!(list(&c, "needle").unwrap().len(), size / 100)
        });
        measure("save + delete", || {
            let tx = c.transaction().unwrap();
            assert!(save(&tx, json!({"url":"https://example.org/new"})).unwrap());
            tx.commit().unwrap();
            c.execute("DELETE FROM links WHERE url='https://example.org/new'", [])
                .unwrap();
        });
    }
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
