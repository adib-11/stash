//! Opt-in visual lookup from existing JPEG previews. No network or downloaded AI models.
mod ocr;
use super::*;
use rusqlite::{params_from_iter, types::Value};

const SETUP:&str="
CREATE VIRTUAL TABLE IF NOT EXISTS visual_text USING fts5(body, tokenize='unicode61 remove_diacritics 2');
CREATE TABLE IF NOT EXISTS visual(id INTEGER PRIMARY KEY, layout BLOB NOT NULL,palette BLOB NOT NULL);
CREATE TRIGGER IF NOT EXISTS visual_purge AFTER DELETE ON visual BEGIN
 DELETE FROM visual_text WHERE rowid=old.id; END;
CREATE TRIGGER IF NOT EXISTS visual_url AFTER UPDATE OF url ON links
 WHEN old.url IS NOT new.url BEGIN DELETE FROM visual_text WHERE rowid=old.id; END;
CREATE TRIGGER IF NOT EXISTS visual_changed AFTER UPDATE OF thumb,note ON links
WHEN old.thumb IS NOT new.thumb OR new.note='private' BEGIN DELETE FROM visual WHERE id=old.id; END;
CREATE TRIGGER IF NOT EXISTS visual_deleted AFTER DELETE ON links BEGIN DELETE FROM visual WHERE id=old.id; END;";

fn describe(image: &image::RgbImage) -> (Vec<u8>, Vec<u8>) {
    use image::imageops::{resize, FilterType::Triangle};
    let small = resize(image, 32, 32, Triangle);
    let mut bins = std::collections::BTreeMap::new();
    for pixel in small.pixels() {
        let bucket = pixel.0.map(|v| v / 32);
        let entry = bins.entry(bucket).or_insert((0u32, [0u32; 3]));
        entry.0 += 1;
        for (sum, value) in entry.1.iter_mut().zip(pixel.0) {
            *sum += value as u32;
        }
    }
    let mut ranked: Vec<_> = bins.into_values().collect();
    ranked.sort_by_key(|v| std::cmp::Reverse(v.0));
    let palette = ranked
        .into_iter()
        .take(5)
        .flat_map(|(n, sums)| sums.map(|v| (v / n) as u8))
        .collect();
    (resize(&small, 4, 4, Triangle).into_raw(), palette)
}

fn decode(raw: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    pixels(raw).map(|image| describe(&image))
}

fn pixels(raw: &str) -> Option<image::RgbImage> {
    let bytes = B
        .decode(raw.strip_prefix("data:image/jpeg;base64,")?)
        .ok()?;
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(720);
    limits.max_image_height = Some(500);
    reader.limits(limits);
    Some(reader.decode().ok()?.to_rgb8())
}

// Decode outside the write transaction. Never repopulate a changed thumbnail.
fn batch(c: &mut Connection, after: i64) -> R<V> {
    let mut rows=c.prepare("SELECT links.id,picture_revision,thumb FROM links JOIN cards USING(id)
        WHERE links.id>? AND note<>'private' AND thumb<>'' AND NOT EXISTS(SELECT 1 FROM visual WHERE visual.id=links.id)
        ORDER BY links.id LIMIT 24").map_err(err)?;
    let entries = rows
        .query_map([after], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(err)?
        .map(|row| {
            row.map(|(id, revision, data)| (id, revision, decode(&data).unwrap_or_default()))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    drop(rows);
    let tx = c.transaction().map_err(err)?;
    for (id, revision, (layout, palette)) in &entries {
        tx.execute(
            "INSERT OR IGNORE INTO visual SELECT id,?3,?4 FROM cards JOIN links USING(id)
            WHERE id=?1 AND picture_revision=?2 AND note<>'private'",
            params![id, revision, layout, palette],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(json!({"after":entries.last().map(|v|v.0),"count":entries.len(),"done":entries.len()<24}))
}

fn distance(a: &[u8], b: &[u8]) -> u32 {
    a.iter()
        .zip(b)
        .map(|(&x, &y)| (x.abs_diff(y) as u32).pow(2))
        .sum()
}

fn nearest(
    c: &Connection,
    source: Option<i64>,
    color: [u8; 3],
    query: &str,
    screenshot: &str,
) -> R<V> {
    let tx = c.unchecked_transaction().map_err(err)?;
    let layout = source
        .map(|id| {
            tx.query_row(
                "SELECT layout FROM visual WHERE id=? AND length(layout)=48",
                [id],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .map_err(|_| {
                "Index this preview first. Private or missing images cannot be compared."
                    .to_string()
            })
        })
        .transpose()?;
    let (mut from, mut args) = library::visual_filter(query);
    let term = keyword(&short(screenshot, 256));
    if !screenshot.trim().is_empty() {
        if term.is_empty() {
            return Err("Enter words to find in screenshots.".into());
        }
        from.push_str(" AND cards.id IN (SELECT rowid FROM visual_text WHERE visual_text MATCH ?)");
        args.push(Value::Text(term.clone()));
    }
    args.push(Value::Integer(source.unwrap_or(-1)));
    let sql = format!(
        "SELECT cards.id,v.layout,v.palette {from} AND cards.id<>? AND length(v.layout)=48"
    );
    let mut stmt = tx.prepare(&sql).map_err(err)?;
    let mut rows = stmt.query(params_from_iter(args)).map_err(err)?;
    let mut best = Vec::with_capacity(25);
    while let Some(row) = rows.next().map_err(err)? {
        let id: i64 = row.get(0).map_err(err)?;
        let grid = row.get_ref(1).map_err(err)?.as_blob().map_err(err)?;
        let palette = row.get_ref(2).map_err(err)?.as_blob().map_err(err)?;
        let score = match &layout {
            Some(target) => distance(grid, target),
            None => palette
                .chunks_exact(3)
                .map(|p| distance(p, &color))
                .min()
                .unwrap_or(u32::MAX),
        };
        let at = best.partition_point(|(rank, _, _)| *rank <= score);
        if at < 24 {
            best.insert(at, (score, id, palette.to_vec()));
            best.truncate(24);
        }
    }
    drop(rows);
    drop(stmt);
    let ready = ai::ready("qwen");
    let mut results = vec![];
    for (_, id, palette) in best {
        if let Some(mut item) = library::card(&tx, id, ready)? {
            item["palette"] = json!(palette
                .chunks_exact(3)
                .map(|p| format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2]))
                .collect::<Vec<_>>());
            if !term.is_empty() {
                let snippet: String = tx
                    .prepare_cached(
                        "SELECT snippet(visual_text,0,'[',']','…',16) FROM visual_text
                     WHERE rowid=? AND visual_text MATCH ?",
                    )
                    .map_err(err)?
                    .query_row(params![id, term], |r| r.get(0))
                    .map_err(err)?;
                item["evidence"] = json!(snippet);
            }
            results.push(item);
        }
    }
    Ok(json!(results))
}

fn counts(c: &Connection) -> R<V> {
    let available = ocr::engine().is_some();
    c.query_row("SELECT count(*),count(visual.id),count(*) FILTER(WHERE length(layout)=48),
        (SELECT count(*) FROM visual_text), (SELECT count(*) FROM visual_text WHERE body<>'')
        FROM links LEFT JOIN visual USING(id) WHERE thumb<>'' AND note<>'private'",[],|r| {
        Ok(json!({"ocrAvailable":available,"checked":r.get::<_,i64>(3)?,"recognized":r.get::<_,i64>(4)?,"total":r.get::<_,i64>(0)?,"processed":r.get::<_,i64>(1)?,"ready":r.get::<_,i64>(2)?}))
    }).map_err(err)
}

#[tauri::command]
pub async fn visual_index(action: String, after: i64) -> R<V> {
    // A clear issued after closing a dialog must wait for its active batch.
    static INDEX: std::sync::Mutex<()> = std::sync::Mutex::new(());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = INDEX.lock().map_err(err)?;
        let mut c = db()?;
        c.execute_batch(SETUP).map_err(err)?;
        match action.as_str() {
            "ocr" => ocr::step(&c, after, ocr::recognize),
            "clear_text" => c
                .execute("DELETE FROM visual_text", [])
                .map(|_| V::Null)
                .map_err(err),
            "batch" => batch(&mut c, after),
            "clear" => c
                .execute("DELETE FROM visual", [])
                .map(|_| V::Null)
                .map_err(err),
            "status" => counts(&c),
            _ => Err("Unknown index action".into()),
        }
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn visual_search(
    source: Option<i64>,
    color: [u8; 3],
    query: String,
    screenshot: String,
) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || {
        nearest(&db()?, source, color, &query, &screenshot)
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_distinguishes_the_same_colors_in_different_positions() {
        let stripes = |split| {
            image::RgbImage::from_fn(64, 64, |x, _| {
                image::Rgb(if x < split { [255, 0, 0] } else { [0, 0, 255] })
            })
        };
        let a = describe(&stripes(32));
        let b = describe(&stripes(30));
        let c = describe(&image::imageops::flip_horizontal(&stripes(32)));
        assert_eq!(a.1, c.1);
        assert!(distance(&a.0, &b.0) < distance(&a.0, &c.0));
        assert!(decode("data:image/jpeg;base64,AAAA").is_none());
    }

    #[test]
    #[ignore = "synthetic visual retrieval benchmark"]
    fn visual_scale() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        c.execute_batch(SETUP).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(
            "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10000)
            INSERT INTO links(id,data,stage) SELECT x,json_object('title','Card '||x),4 FROM n;
            INSERT INTO visual SELECT id,randomblob(48),randomblob(15) FROM links;",
        )
        .unwrap();
        tx.commit().unwrap();
        // Known synthetic OCR tokens independent of the card metadata.
        c.execute_batch(
            "INSERT INTO visual_text(rowid,body)
             SELECT id,CASE WHEN id%500=0 THEN 'Alpine meadow' ELSE 'Other' END FROM links;",
        )
        .unwrap();
        for (source, screenshot, expected) in
            [(None, "", 24), (Some(10), "", 24), (None, "alpine", 20)]
        {
            let mut times = vec![];
            for _ in 0..21 {
                let start = std::time::Instant::now();
                assert_eq!(
                    nearest(&c, source, [40, 80, 125], "", screenshot)
                        .unwrap()
                        .as_array()
                        .unwrap()
                        .len(),
                    expected
                );
                times.push(start.elapsed());
            }
            times.sort();
            println!(
                "10k visual query {source:?} {screenshot:?} median {:?}, p95 {:?}",
                times[10], times[19]
            );
        }
    }
    #[test]
    fn palette_layout_and_invalidation() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        c.execute_batch(SETUP).unwrap();
        for (i, rgb) in [[235u8, 5, 0], [210, 10, 0], [0, 0, 230], [230, 5, 0]]
            .into_iter()
            .enumerate()
        {
            save(
                &c,
                json!({"url":format!("example.org/{i}"),"title":if i==2{"Blue"}else{"Red"}}),
            )
            .unwrap();
            let img = image::RgbImage::from_pixel(32, 32, image::Rgb(rgb));
            let mut bytes = vec![];
            image::codecs::jpeg::JpegEncoder::new(&mut bytes)
                .encode_image(&img)
                .unwrap();
            c.execute(
                "UPDATE links SET thumb=? WHERE id=?",
                params![
                    format!("data:image/jpeg;base64,{}", B.encode(bytes)),
                    i as i64 + 1
                ],
            )
            .unwrap();
        }
        c.execute_batch("UPDATE links SET note='private' WHERE id=4")
            .unwrap();
        assert_eq!(batch(&mut c, 0).unwrap()["count"], 3);
        assert_eq!(batch(&mut c, 0).unwrap()["count"], 0);
        assert_eq!(nearest(&c, None, [0, 0, 255], "", "").unwrap()[0]["id"], 3);
        let related = nearest(&c, Some(1), [0; 3], "", "").unwrap();
        assert_eq!(related[0]["id"], 2);
        assert_eq!(related.as_array().unwrap().len(), 2);
        assert_eq!(
            nearest(&c, None, [0, 0, 255], "Red", "")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            2
        );
        c.execute_batch("UPDATE links SET thumb='' WHERE id=1; DELETE FROM links WHERE id=2; UPDATE links SET note='private' WHERE id=3").unwrap();
        assert!(nearest(&c, Some(1), [0; 3], "", "").is_err());
        assert_eq!(nearest(&c, None, [0; 3], "", "").unwrap(), json!([]));
    }
}
