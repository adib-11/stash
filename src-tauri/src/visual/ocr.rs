//! Explicit OCR and picture passes over already indexed, non-private previews.
use super::*;
use rusqlite::OptionalExtension;
use std::path::PathBuf;
use std::process::Stdio;

#[cfg(target_os = "macos")]
pub fn engine() -> Option<PathBuf> {
    let helper = std::env::current_exe()
        .ok()?
        .with_file_name("stash-preview");
    helper.is_file().then_some(helper)
}

#[cfg(not(target_os = "macos"))]
pub fn engine() -> Option<PathBuf> {
    #[cfg(windows)]
    let dirs = vec![PathBuf::from(r"C:\Program Files\Tesseract-OCR")];
    #[cfg(not(windows))]
    let dirs = vec![PathBuf::from("/usr/bin"), PathBuf::from("/usr/local/bin")];
    platform::binary(&["tesseract"], dirs)
}

pub fn recognize(png: Vec<u8>) -> R<String> {
    let mut cmd = platform::command(engine().ok_or("Local OCR is unavailable.")?);
    #[cfg(target_os = "macos")]
    cmd.arg("--ocr");
    #[cfg(not(target_os = "macos"))]
    cmd.args(["stdin", "stdout"]).env("OMP_THREAD_LIMIT", "1");
    run(cmd, png)
}

// Labels and an image embedding from the models built into macOS. Other systems
// have none, so visual search compares layouts and colors there.
pub fn look(png: Vec<u8>) -> R<(String, Vec<u8>)> {
    let helper = engine().filter(|_| cfg!(target_os = "macos"));
    let mut cmd = platform::command(helper.ok_or("Picture recognition needs macOS.")?);
    cmd.arg("--picture");
    let out = run(cmd, png)?;
    let (labels, vector) = out.trim_end().split_once('\n').unwrap_or_default();
    let vector = B.decode(vector).map_err(err)?;
    if vector.is_empty() || vector.len() % 4 != 0 {
        return Err("Picture recognition failed.".into());
    }
    Ok((labels.into(), vector))
}

fn run(mut cmd: std::process::Command, png: Vec<u8>) -> R<String> {
    let mut process = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(err)?;
    let mut input = process.stdin.take().unwrap();
    let output = process.stdout.take().unwrap();
    // Drain both pipes while enforcing a wall-clock deadline on the helper.
    let writer = thread::spawn(move || input.write_all(&png));
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        output.take(65536).read_to_end(&mut bytes).map(|_| bytes)
    });
    let start = std::time::Instant::now();
    loop {
        match process.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => {
                return Err(
                    "Local recognition failed. Check the installed OCR engine and language data."
                        .into(),
                )
            }
            // macOS prepares its models on first use, which can take over 15 seconds.
            Ok(None) if start.elapsed() < Duration::from_secs(60) => {
                thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = process.kill();
                let _ = process.wait();
                return Err("Local recognition timed out. Retry to resume.".into());
            }
        }
    }
    writer
        .join()
        .map_err(|_| "OCR input failed")?
        .map_err(err)?;
    let bytes = reader
        .join()
        .map_err(|_| "OCR output failed")?
        .map_err(err)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// Captures from the extension can precede the background networking checks.
fn allowed(raw: &str) -> bool {
    let Ok(url) = clean(raw) else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(domain)) => {
            let host = domain.trim_end_matches('.');
            host.contains('.')
                && ![".local", ".localhost", ".internal", ".lan"]
                    .iter()
                    .any(|suffix| host.ends_with(suffix))
        }
        Some(url::Host::Ipv4(ip)) => public(ip.into()),
        _ => false,
    }
}

pub fn step(c: &Connection, after: i64, read: impl FnOnce(Vec<u8>) -> R<String>) -> R<V> {
    pass(c, "visual_text", after, |png| Ok((read(png)?, vec![])))
}

pub fn pass(
    c: &Connection,
    table: &str,
    after: i64,
    read: impl FnOnce(Vec<u8>) -> R<(String, Vec<u8>)>,
) -> R<V> {
    // Release the read statement before starting recognition. Check the revision,
    // visibility and URL again before accepting any result.
    let row = c
        .query_row(
            &format!(
                "SELECT links.id,picture_revision,links.url,thumb FROM visual
        JOIN links USING(id) JOIN cards USING(id)
        WHERE visual.id>? AND length(layout) IN (48,49) AND note<>'private'
        AND NOT EXISTS(SELECT 1 FROM {table} WHERE rowid=visual.id)
        ORDER BY visual.id LIMIT 1"
            ),
            [after],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(err)?;
    let Some((id, revision, url, data)) = row else {
        return Ok(json!({"done":true,"count":0}));
    };
    let (text, vector) = if allowed(&url) {
        // Feed only re-encoded pixels to the executable, never arbitrary file contents.
        let image =
            pixels(&pictures::original(c, data)?).ok_or("Unable to decode the indexed preview.")?;
        let (text, vector) = read(png(&image)?)?;
        (short(&text, 4096), vector)
    } else {
        Default::default()
    };
    let tx = c.unchecked_transaction().map_err(err)?;
    let count = tx
        .execute(
            &format!(
                "INSERT INTO {table}(rowid,body)
        SELECT visual.id,? FROM visual JOIN links USING(id) JOIN cards USING(id)
        WHERE visual.id=? AND picture_revision=? AND links.url=? AND note<>'private'"
            ),
            params![text, id, revision, url],
        )
        .map_err(err)?;
    if count == 1 && !vector.is_empty() {
        tx.execute(
            "UPDATE visual_image SET embedding=? WHERE id=?",
            params![vector, id],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(json!({"done":false,"count":count,"after":id}))
}

pub fn png(image: &image::RgbImage) -> R<Vec<u8>> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(err)?;
    Ok(bytes.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Connection {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        c.execute_batch(SETUP).unwrap();
        let img = image::RgbImage::from_pixel(32, 32, image::Rgb([0u8, 80, 150]));
        let mut bytes = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&img)
            .unwrap();
        for host in [
            "example.org",
            "example.com",
            "private.example.org",
            "printer.local",
            "192.168.1.2",
            "missing.example.org",
            "bad.example.org",
        ] {
            save(&c, json!({"url":host,"title":"Mountains"})).unwrap();
        }
        c.execute(
            "UPDATE links SET thumb=? WHERE id<=5",
            [format!("data:image/jpeg;base64,{}", B.encode(bytes))],
        )
        .unwrap();
        c.execute_batch("UPDATE links SET note='private' WHERE id=3; UPDATE links SET thumb='broken' WHERE id=7;").unwrap();
        batch(&mut c, 0).unwrap();
        c
    }

    #[test]
    fn separate_opt_in_resume_filter_and_evidence() {
        let c = fixture();
        assert_eq!(counts(&c).unwrap()["checked"], 0);
        assert!(step(&c, 0, |_| Err("test engine error".into())).is_err());
        assert_eq!(counts(&c).unwrap()["checked"], 0);
        assert_eq!(
            step(&c, 0, |png| {
                assert!(png.starts_with(b"\x89PNG"));
                Ok("Alpine\nMeadow".into())
            })
            .unwrap()["after"],
            1
        );
        assert_eq!(step(&c, 0, |_| Ok(String::new())).unwrap()["after"], 2);
        while step(&c, 0, |_| panic!("private or missing capture")).unwrap()["done"] == false {}
        assert_eq!(counts(&c).unwrap()["recognized"], 1);
        let hits = nearest(&c, Some(2), [0; 3], "Mountains", "alp mead").unwrap();
        assert_eq!(hits.as_array().unwrap().len(), 1);
        assert_eq!(hits[0]["evidence"], "[Alpine] [Meadow]");
        assert_eq!(
            nearest(&c, None, [0; 3], "other", "alpine").unwrap(),
            json!([])
        );
        assert_eq!(nearest(&c, None, [0; 3], "alpine", "").unwrap(), json!([]));
        assert!(nearest(&c, None, [0; 3], "", "***").is_err());
        c.execute("DELETE FROM visual_text", []).unwrap();
        assert_eq!(counts(&c).unwrap()["checked"], 0);
        assert_eq!(nearest(&c, None, [0; 3], "", "alpine").unwrap(), json!([]));
        assert!(counts(&c).unwrap()["ready"].as_u64().unwrap() > 0);
    }

    #[test]
    fn reject_stale_results_and_remove_existing_text() {
        for sql in [
            "UPDATE links SET thumb='' WHERE id=1",
            "UPDATE links SET note='private' WHERE id=1",
            "DELETE FROM links WHERE id=1",
            "UPDATE links SET url='https://printer.local' WHERE id=1",
            "DELETE FROM visual",
        ] {
            let c = fixture();
            assert_eq!(
                step(&c, 0, |_| {
                    c.execute_batch(sql).unwrap();
                    Ok("stale".into())
                })
                .unwrap()["count"],
                0
            );
            let c = fixture();
            step(&c, 0, |_| Ok("current".into())).unwrap();
            pass(&c, "visual_image", 0, |_| {
                Ok(("mountain".into(), vec![0; 8]))
            })
            .unwrap();
            assert_eq!(counts(&c).unwrap()["recognized"], 1);
            assert_eq!(counts(&c).unwrap()["pictures"], 1);
            c.execute_batch(sql).unwrap();
            assert_eq!(counts(&c).unwrap()["checked"], 0);
            assert_eq!(counts(&c).unwrap()["pictures"], 0);
        }
    }
}
