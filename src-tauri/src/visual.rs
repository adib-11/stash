//! Opt-in visual lookup from existing JPEG previews. No network or downloaded AI models.
//! macOS adds optional labels and image embeddings from models built into the system.
mod ocr;
mod style;
use super::*;
use rusqlite::{params_from_iter, types::Value};
use std::collections::HashSet;

pub(super) const SETUP:&str="
CREATE VIRTUAL TABLE IF NOT EXISTS visual_text USING fts5(body, tokenize='unicode61 remove_diacritics 2');
CREATE TABLE IF NOT EXISTS visual(id INTEGER PRIMARY KEY, layout BLOB NOT NULL,palette BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS visual_image(id INTEGER PRIMARY KEY, body TEXT NOT NULL, embedding BLOB);
CREATE TRIGGER IF NOT EXISTS visual_image_purge AFTER DELETE ON visual BEGIN
 DELETE FROM visual_image WHERE id=old.id; END;
CREATE TRIGGER IF NOT EXISTS visual_image_url AFTER UPDATE OF url ON links
 WHEN old.url IS NOT new.url BEGIN DELETE FROM visual_image WHERE id=old.id; END;
CREATE TRIGGER IF NOT EXISTS visual_purge AFTER DELETE ON visual BEGIN
 DELETE FROM visual_text WHERE rowid=old.id; END;
CREATE TRIGGER IF NOT EXISTS visual_url AFTER UPDATE OF url ON links
 WHEN old.url IS NOT new.url BEGIN DELETE FROM visual_text WHERE rowid=old.id; END;
CREATE TRIGGER IF NOT EXISTS visual_changed AFTER UPDATE OF thumb,note ON links
WHEN (old.thumb IS NOT new.thumb AND new.thumb NOT GLOB 'pic:*') OR new.note='private' BEGIN DELETE FROM visual WHERE id=old.id; END;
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
    let mut layout = resize(&small, 4, 4, Triangle).into_raw();
    // Old 48-byte layouts remain searchable until the user indexes again.
    layout.push(style::hints(image));
    (layout, palette)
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
        WHERE links.id>? AND note<>'private' AND thumb<>'' AND NOT EXISTS(SELECT 1 FROM visual WHERE visual.id=links.id AND length(layout)<>48)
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
            let (id, revision, data) = row.map_err(err)?;
            Ok((
                id,
                revision,
                decode(&pictures::original(c, data)?).unwrap_or_default(),
            ))
        })
        .collect::<R<Vec<_>>>()?;
    drop(rows);
    let tx = c.transaction().map_err(err)?;
    for (id, revision, (layout, palette)) in &entries {
        tx.execute(
            "INSERT INTO visual SELECT id,?3,?4 FROM cards JOIN links USING(id)
            WHERE id=?1 AND picture_revision=?2 AND note<>'private'
            ON CONFLICT(id) DO UPDATE SET layout=excluded.layout,palette=excluded.palette WHERE length(visual.layout)=48",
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

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct Search {
    source: Option<i64>,
    picture: Option<String>,
    color: Option<[u8; 3]>,
    description: String,
    query: String,
    screenshot: String,
}

// What a picture is compared by. Both are derived again for every picture query.
type Look = (Vec<u8>, Option<Vec<u8>>);

fn example(c: &Connection, picture: &str) -> R<Look> {
    let raw = picture.split_once(',').map_or("", |(_, data)| data);
    if raw.len() > 28_000_000 {
        return Err("Choose a picture smaller than 20 MB.".into());
    }
    let image = pixels(&preview(&B.decode(raw).map_err(err)?))
        .ok_or("Choose a PNG, JPEG, WebP or GIF picture with some detail.")?;
    let indexed = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM visual_image WHERE embedding IS NOT NULL)",
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    // Without the optional model, the layout alone still ranks results.
    let vector = if indexed {
        ocr::png(&image).and_then(ocr::look).ok().map(|v| v.1)
    } else {
        None
    };
    Ok((describe(&image).0, vector))
}

fn color_name([r, g, b]: [u8; 3]) -> &'static str {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let range = f32::from(max - min);
    if max < 45 {
        return "black";
    }
    if range / f32::from(max) < 0.14 {
        return if max > 215 { "white" } else { "gray" };
    }
    let part = |x: u8, y: u8| (f32::from(x) - f32::from(y)) / range;
    let hue = 60.0
        * if max == r {
            part(g, b).rem_euclid(6.0)
        } else if max == g {
            part(b, r) + 2.0
        } else {
            part(r, g) + 4.0
        };
    match hue as u32 {
        15..=44 if max < 160 => "brown",
        15..=44 => "orange",
        45..=69 => "yellow",
        70..=159 => "green",
        160..=199 => "teal",
        200..=259 => "blue",
        260..=299 => "purple",
        300..=339 => "pink",
        _ if max > 200 && range / f32::from(max) < 0.5 => "pink",
        _ => "red",
    }
}

fn normalize_color(word: &str) -> &str {
    match word {
        "grey" => "gray",
        "cyan" | "turquoise" => "teal",
        "navy" => "blue",
        "violet" => "purple",
        other => other,
    }
}

fn layout_gap(grid: &[u8], target: &[u8]) -> f32 {
    // Compare only the 4×4 RGB grid. Newer indexes append a style byte.
    (distance(&grid[..48], &target[..48]) as f32 / 48.0).sqrt() / 255.0
}

/// Reuse the preview index without creating it or starting a scan of pictures.
pub(super) fn register_filters(c: &Connection) -> R<()> {
    use rusqlite::functions::FunctionFlags;
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_DIRECTONLY;
    c.create_scalar_function("stash_color", 2, flags, |ctx| {
        let palette = ctx.get_raw(0).as_blob().unwrap_or_default();
        let name = normalize_color(ctx.get_raw(1).as_str().unwrap_or_default());
        Ok(palette
            .chunks_exact(3)
            .any(|p| color_name([p[0], p[1], p[2]]) == name))
    })
    .map_err(err)?;
    c.create_scalar_function("stash_alike", 2, flags, |ctx| {
        let sample = ctx.get_raw(0).as_blob().unwrap_or_default();
        let target = ctx.get_raw(1).as_blob().unwrap_or_default();
        Ok(matches!(sample.len(), 48 | 49)
            && matches!(target.len(), 48 | 49)
            && layout_gap(sample, target) <= 0.2)
    })
    .map_err(err)
}

struct Word {
    text: String,
    color: String,
    screenshot: HashSet<i64>,
    saved: HashSet<i64>,
}

// Each word may match a color, a recognized object, screenshot text or saved text.
fn words(c: &Connection, description: &str) -> R<Vec<Word>> {
    const SKIP: &[&str] = &[
        "a", "an", "and", "at", "for", "in", "it", "of", "on", "or", "page", "site", "some",
        "that", "the", "to", "website", "with",
    ];
    let ids = |sql: &str, text: &str| -> R<HashSet<i64>> {
        c.prepare_cached(sql)
            .map_err(err)?
            .query_map([keyword(text)], |r| r.get(0))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)
    };
    short(description, 256)
        .to_lowercase()
        .replace("sans-serif", "sans")
        .replace("sans serif", "sans")
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty() && !SKIP.contains(word))
        .take(12)
        .map(|word| {
            Ok(Word {
                text: word.into(),
                color: normalize_color(word).into(),
                screenshot: ids(
                    "SELECT rowid FROM visual_text WHERE visual_text MATCH ?",
                    word,
                )?,
                saved: ids("SELECT rowid FROM idx WHERE idx MATCH ?", word)?,
            })
        })
        .collect()
}

// The share of described words that match, with a reason for each of them.
fn matched(
    words: &[Word],
    id: i64,
    (layout, palette, labels): (&[u8], &[u8], &str),
) -> (f32, Vec<String>) {
    let hint = layout.get(48).copied().unwrap_or_default();
    let layout = &layout[..48];
    let light = layout.iter().map(|&v| u32::from(v)).sum::<u32>() / layout.len() as u32;
    let mut reasons = vec![];
    let mut total = 0.0;
    for word in words {
        // Palettes are ordered by area, so a dominant color counts for more.
        let color = palette
            .chunks_exact(3)
            .position(|p| color_name([p[0], p[1], p[2]]) == word.color)
            .map(|at| 1.0 - at as f32 * 0.15)
            .or(match word.color.as_str() {
                "dark" if light < 85 => Some(1.0),
                "light" | "bright" if light > 170 => Some(1.0),
                _ => None,
            });
        let label = labels
            .split(", ")
            .find(|label| label.split(' ').any(|part| part == word.text));
        let mut score = color;
        for (hit, kind) in [
            (color.map(|_| word.color.as_str()), "Color"),
            (style::evidence(hint, &word.text), "Visual hint"),
            (label, "Picture"),
            (
                word.screenshot.contains(&id).then_some(&*word.text),
                "Screenshot text",
            ),
            (
                word.saved.contains(&id).then_some(&*word.text),
                "Saved text",
            ),
        ] {
            if let Some(hit) = hit {
                reasons.push(format!("{kind}: {hit}"));
                if kind != "Color" {
                    score = Some(1.0);
                }
            }
        }
        total += score.unwrap_or(0.0);
    }
    (total / words.len().max(1) as f32, reasons)
}

// Embeddings have unit length. A different length comes from another model revision.
fn unlike(a: &[u8], b: &[u8]) -> Option<f32> {
    let value = |v: &[u8]| f32::from_le_bytes([v[0], v[1], v[2], v[3]]);
    (a.len() == b.len()).then(|| {
        let dot: f32 = a
            .chunks_exact(4)
            .zip(b.chunks_exact(4))
            .map(|(x, y)| value(x) * value(y))
            .sum();
        (1.0 - dot).clamp(0.0, 1.0)
    })
}

fn alike(kind: &str, gap: f32) -> String {
    format!("{kind} {:.0}% alike", (1.0 - gap) * 100.0)
}

fn search(c: &Connection, find: &Search) -> R<V> {
    let sample = find
        .picture
        .as_deref()
        .map(|picture| example(c, picture))
        .transpose()?;
    let tx = c.unchecked_transaction().map_err(err)?;
    let look = match find.source {
        Some(id) => Some(
            tx.query_row(
                "SELECT layout,(SELECT embedding FROM visual_image WHERE id=visual.id)
                 FROM visual WHERE id=? AND length(layout) IN (48,49)",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| {
                "Index this preview first. Private or missing images cannot be compared."
            })?,
        ),
        None => sample,
    };
    let words = words(&tx, &find.description)?;
    if words.is_empty() && !find.description.trim().is_empty() {
        return Err("Describe a color, an object or words on the page.".into());
    }
    let (mut from, mut args) = library::visual_filter(&find.query)?;
    let term = keyword(&short(&find.screenshot, 256));
    if !find.screenshot.trim().is_empty() {
        if term.is_empty() {
            return Err("Enter words to find in screenshots.".into());
        }
        from.push_str(" AND cards.id IN (SELECT rowid FROM visual_text WHERE visual_text MATCH ?)");
        args.push(Value::Text(term.clone()));
    }
    if look.is_none()
        && find.color.is_none()
        && words.is_empty()
        && term.is_empty()
        && find.query.trim().is_empty()
    {
        return Err("Describe a page, or choose a color or picture.".into());
    }
    args.push(Value::Integer(find.source.unwrap_or(-1)));
    // Read the large vectors and the labels only when this search compares them.
    let extra = |wanted, column: &str| match wanted {
        true => format!("(SELECT {column} FROM visual_image WHERE id=cards.id)"),
        false => "NULL".into(),
    };
    let sql = format!(
        "SELECT cards.id,v.layout,v.palette,{},{} {from} AND cards.id<>? AND length(v.layout) IN (48,49)
         ORDER BY cards.id DESC",
        extra(look.as_ref().is_some_and(|v| v.1.is_some()), "embedding"),
        extra(!words.is_empty(), "body"),
    );
    let mut stmt = tx.prepare(&sql).map_err(err)?;
    let mut rows = stmt.query(params_from_iter(args)).map_err(err)?;
    let mut best: Vec<(f32, i64, Vec<u8>, Vec<String>)> = Vec::with_capacity(25);
    while let Some(row) = rows.next().map_err(err)? {
        let id: i64 = row.get(0).map_err(err)?;
        let grid = row.get_ref(1).map_err(err)?.as_blob().map_err(err)?;
        let palette = row.get_ref(2).map_err(err)?.as_blob().map_err(err)?;
        let vector = row
            .get_ref(3)
            .map_err(err)?
            .as_blob_or_null()
            .map_err(err)?;
        let labels = row.get_ref(4).map_err(err)?.as_str_or_null().map_err(err)?;
        let (share, mut reasons) = matched(&words, id, (grid, palette, labels.unwrap_or_default()));
        if !words.is_empty() && share == 0.0 {
            continue;
        }
        let mut score = -share;
        if let Some((target, embedding)) = &look {
            let layout = layout_gap(grid, target);
            reasons.push(alike("Layout and colors", layout));
            let gap = vector
                .zip(embedding.as_deref())
                .and_then(|(a, b)| unlike(a, b));
            if let Some(gap) = gap {
                reasons.push(alike("Appearance", gap));
            }
            score += (layout + gap.unwrap_or(layout)) / 2.0;
            // Favor matching structures, even when a model prefers similar lettering.
            if let (Some(&a), Some(&b)) = (grid.get(48), target.get(48)) {
                if a & 0xf0 != 0 && a & 0xf0 == b & 0xf0 {
                    score -= 0.035;
                    reasons.push("Similar page structure".into());
                }
                if a & 15 != 0 && a & 15 == b & 15 {
                    score -= if gap.is_some() { 0.025 } else { 0.01 };
                    reasons.push("Similar lettering".into());
                }
            }
        }
        if let Some(color) = &find.color {
            let gap = palette.chunks_exact(3).map(|p| distance(p, color)).min();
            let gap = (gap.unwrap_or(u32::MAX) as f32 / 3.0).sqrt() / 255.0;
            reasons.push(alike("Color", gap.min(1.0)));
            score += gap;
        }
        let at = best.partition_point(|v| v.0 <= score);
        if at < 24 {
            best.insert(at, (score, id, palette.to_vec(), reasons));
            best.truncate(24);
        }
    }
    drop(rows);
    drop(stmt);
    let ready = ai::ready("qwen");
    let mut results = vec![];
    for (_, id, palette, reasons) in best {
        if let Some(mut item) = library::card(&tx, id, ready)? {
            item["reasons"] = json!(reasons);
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

#[cfg(test)]
fn nearest(c: &Connection, source: Option<i64>, color: [u8; 3], query: &str, words: &str) -> R<V> {
    search(
        c,
        &Search {
            source,
            color: source.is_none().then_some(color),
            query: query.into(),
            screenshot: words.into(),
            ..Default::default()
        },
    )
}

fn counts(c: &Connection) -> R<V> {
    let available = ocr::engine().is_some();
    c.query_row("SELECT count(*),count(visual.id),count(*) FILTER(WHERE length(layout) IN (48,49)),
        (SELECT count(*) FROM visual_text), (SELECT count(*) FROM visual_text WHERE body<>''),
        (SELECT count(*) FROM visual_image),count(*) FILTER(WHERE length(layout)=48)
        FROM links LEFT JOIN visual USING(id) WHERE thumb<>'' AND note<>'private'",[],|r| {
        Ok(json!({"legacy":r.get::<_,i64>(6)?,"ocrAvailable":available,"pictureAvailable":available&&cfg!(target_os="macos"),"pictures":r.get::<_,i64>(5)?,"checked":r.get::<_,i64>(3)?,"recognized":r.get::<_,i64>(4)?,"total":r.get::<_,i64>(0)?,"processed":r.get::<_,i64>(1)?,"ready":r.get::<_,i64>(2)?}))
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
            "picture" => ocr::pass(&c, "visual_image", after, ocr::look),
            "clear_picture" => c
                .execute("DELETE FROM visual_image", [])
                .map(|_| V::Null)
                .map_err(err),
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
pub async fn visual_search(find: Search) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || search(&db()?, &find))
        .await
        .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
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
    fn descriptions_and_pictures_combine_signals() {
        for (rgb, name) in [
            ([20, 20, 20], "black"),
            ([250, 250, 250], "white"),
            ([120, 120, 125], "gray"),
            ([200, 20, 30], "red"),
            ([120, 70, 30], "brown"),
            ([240, 220, 60], "yellow"),
            ([20, 110, 45], "green"),
            ([20, 60, 170], "blue"),
            ([110, 40, 180], "purple"),
        ] {
            assert_eq!(color_name(rgb), name, "{rgb:?}");
        }
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        c.execute_batch(SETUP).unwrap();
        // The last one is a saved page without a capture.
        for (i, rgb) in [[20u8, 60, 170], [200, 20, 30], [20, 60, 170], [0; 3]]
            .into_iter()
            .enumerate()
        {
            save(&c, json!({"url":format!("example.org/{i}"),"title":"Page"})).unwrap();
            if i < 3 {
                c.execute(
                    "UPDATE links SET thumb=? WHERE id=?",
                    params![picture(rgb), i as i64 + 1],
                )
                .unwrap();
            }
        }
        c.execute(
            "UPDATE links SET data=json_set(data,'$.title','Alps') WHERE id=4",
            [],
        )
        .unwrap();
        batch(&mut c, 0).unwrap();
        let find = |find: V| search(&c, &serde_json::from_value(find).unwrap());
        let ids = |rows: &V| -> Vec<i64> {
            rows.as_array()
                .unwrap()
                .iter()
                .map(|r| r["id"].as_i64().unwrap())
                .collect()
        };
        // Optional passes are off: colors and saved text still work.
        let rows = find(json!({"description":"a blue mountain page"})).unwrap();
        assert_eq!(ids(&rows), [3, 1]);
        assert_eq!(rows[0]["reasons"], json!(["Color: blue"]));
        let rows = find(json!({"picture":picture([190, 30, 30])})).unwrap();
        assert_eq!(ids(&rows)[0], 2);

        let unit = |v: [f32; 2]| v.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>();
        for (label, vector) in [
            ("mountain, blue sky", unit([1.0, 0.0])),
            ("", unit([0.96, 0.28])),
            ("", unit([0.0, 1.0])),
        ] {
            ocr::pass(&c, "visual_image", 0, |_| Ok((label.into(), vector))).unwrap();
        }
        ocr::step(&c, 0, |_| Ok("Summit".into())).unwrap();
        let rows = find(json!({"description":"blue mountain summit"})).unwrap();
        assert_eq!(ids(&rows), [1, 3]);
        assert_eq!(
            rows[0]["reasons"],
            json!([
                "Color: blue",
                "Picture: blue sky",
                "Picture: mountain",
                "Screenshot text: summit"
            ])
        );
        // Appearance outweighs a plain color match, and both are shown.
        let rows = find(json!({"source":1})).unwrap();
        assert_eq!(rows[0]["reasons"].as_array().unwrap().len(), 2);
        assert_eq!(unlike(&unit([1.0, 0.0]), &[0; 4]), None);
        for bad in [
            json!({}),
            json!({"description":"the"}),
            json!({"picture":"data:image/png;base64,AAAA"}),
        ] {
            assert!(find(bad).is_err());
        }
        c.execute("DELETE FROM visual_image", []).unwrap();
        assert_eq!(ids(&find(json!({"source":1})).unwrap())[0], 3);
    }

    fn picture(rgb: [u8; 3]) -> String {
        // A dark band keeps the example from counting as blank.
        let img =
            image::RgbImage::from_fn(64, 64, |_, y| image::Rgb(if y < 8 { [0; 3] } else { rgb }));
        let mut bytes = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&img)
            .unwrap();
        format!("data:image/jpeg;base64,{}", B.encode(bytes))
    }

    // Run through tests/visual.py, which draws the pages and scores the ranked results.
    #[test]
    #[ignore = "needs pages from tests/visual.py"]
    fn visual_retrieval() {
        let dir = std::path::PathBuf::from(std::env::var_os("STASH_VISUAL_SET").unwrap());
        let set: V = serde_json::from_slice(&fs::read(dir.join("set.json")).unwrap()).unwrap();
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        c.execute_batch(SETUP).unwrap();
        for (i, page) in set["pages"].as_array().unwrap().iter().enumerate() {
            save(
                &c,
                json!({"url":format!("example.org/{i}"),"title":"Page","capture":page}),
            )
            .unwrap();
        }
        let mut times = vec![];
        for kind in ["batch", "ocr", "picture"] {
            let start = std::time::Instant::now();
            let mut after = 0;
            loop {
                let step = match kind {
                    "batch" => batch(&mut c, after),
                    "ocr" if ocr::engine().is_some() => ocr::step(&c, after, ocr::recognize),
                    "picture" if cfg!(target_os = "macos") => {
                        ocr::pass(&c, "visual_image", after, ocr::look)
                    }
                    _ => break,
                }
                .unwrap();
                if step["done"] == true {
                    break;
                }
                after = step["after"].as_i64().unwrap();
            }
            times.push(start.elapsed().as_millis() as u64);
        }
        c.execute_batch(
            "CREATE TEMP TABLE kept_text AS SELECT rowid AS id,body FROM visual_text;
             CREATE TEMP TABLE kept_image AS SELECT * FROM visual_image;",
        )
        .unwrap();
        let mut ranked = vec![];
        for run in set["runs"].as_array().unwrap() {
            c.execute_batch(run.as_str().unwrap()).unwrap();
            let rows = set["searches"].as_array().unwrap().iter().map(|find| {
                let rows = search(&c, &Search::deserialize(find).unwrap()).unwrap();
                let rows = rows.as_array().unwrap();
                rows.iter().map(|r| r["id"].clone()).collect::<Vec<_>>()
            });
            ranked.push(rows.collect::<Vec<_>>());
        }
        fs::write(
            dir.join("results.json"),
            json!({"index_ms":times,"ranked":ranked}).to_string(),
        )
        .unwrap();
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
            INSERT INTO visual SELECT id,randomblob(48),randomblob(15) FROM links;
            INSERT INTO visual_image SELECT id,'mountain, sky',zeroblob(3072) FROM links;",
        )
        .unwrap();
        tx.commit().unwrap();
        // Known synthetic OCR tokens independent of the card metadata.
        c.execute_batch(
            "INSERT INTO visual_text(rowid,body)
             SELECT id,CASE WHEN id%500=0 THEN 'Alpine meadow' ELSE 'Other' END FROM links;",
        )
        .unwrap();
        for (find, expected) in [
            (json!({"color":[40, 80, 125]}), 24),
            (json!({"source":10}), 24),
            (json!({"color":[40, 80, 125],"screenshot":"alpine"}), 20),
            (json!({"description":"blue mountain with alpine card"}), 24),
        ] {
            let find = Search::deserialize(find).unwrap();
            let mut times = vec![];
            for _ in 0..21 {
                let start = std::time::Instant::now();
                let rows = search(&c, &find).unwrap();
                times.push(start.elapsed());
                assert_eq!(rows.as_array().unwrap().len(), expected);
            }
            times.sort();
            println!(
                "10k visual query {:?} {:?} {:?} median {:?}, p95 {:?}",
                find.source, find.screenshot, find.description, times[10], times[19]
            );
        }
    }
    #[test]
    fn updating_old_layouts_preserves_optional_passes() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        c.execute_batch(SETUP).unwrap();
        save(&c, json!({"url":"example.org"})).unwrap();
        c.execute("UPDATE links SET thumb=?", [picture([30, 60, 180])])
            .unwrap();
        c.execute_batch(
            "INSERT INTO visual VALUES(1,zeroblob(48),x'1e3cb4');
            INSERT INTO visual_text(rowid,body) VALUES(1,'Alpine');
            INSERT INTO visual_image VALUES(1,'mountain',NULL)",
        )
        .unwrap();
        assert_eq!(counts(&c).unwrap()["legacy"], 1);
        assert_eq!(
            nearest(&c, None, [30, 60, 180], "", "Alpine").unwrap()[0]["id"],
            1
        );
        assert_eq!(batch(&mut c, 0).unwrap()["count"], 1);
        assert_eq!(batch(&mut c, 0).unwrap()["count"], 0);
        let status = counts(&c).unwrap();
        for key in ["checked", "processed", "pictures", "ready"] {
            assert_eq!(status[key], 1);
        }
        assert_eq!(status["legacy"], 0);
        assert_eq!(
            nearest(&c, None, [30, 60, 180], "", "Alpine").unwrap()[0]["id"],
            1
        );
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
