//! The JPEG in links/trash is the durable queue. Move one at a time, leaving
//! the inline representation usable until its complete file is on disk.
use super::*;
use rusqlite::{OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const JPEG: &str = "data:image/jpeg;base64,";
const MAX: usize = 2 * 1024 * 1024;

pub fn setup(c: &Connection) -> R<()> {
    organize::prepare(c)?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS picture_files(
            ref TEXT PRIMARY KEY, bytes INTEGER NOT NULL, pending INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS picture_gc ON picture_files(ref) WHERE pending=1;
        DROP TRIGGER IF EXISTS picture_update;
        CREATE TRIGGER picture_update AFTER UPDATE OF thumb ON links
            WHEN new.thumb NOT GLOB 'pic:*' BEGIN
            UPDATE cards SET picture_revision=picture_revision+1 WHERE id=new.id;
        END;",
    )
    .map_err(err)?;
    for table in ["links", "trash"] {
        c.execute_batch(&format!(
            "
            CREATE INDEX IF NOT EXISTS pending_{table}_pictures ON {table}(id)
                WHERE thumb GLOB '{JPEG}*' AND octet_length(thumb)<{MAX};
            CREATE INDEX IF NOT EXISTS stored_{table}_pictures ON {table}(thumb)
                WHERE thumb GLOB 'pic:*';
            CREATE TRIGGER IF NOT EXISTS {table}_picture_removed AFTER DELETE ON {table}
                WHEN old.thumb GLOB 'pic:*' BEGIN
                UPDATE picture_files SET pending=1 WHERE ref=old.thumb;
            END;
            CREATE TRIGGER IF NOT EXISTS {table}_picture_replaced AFTER UPDATE OF thumb ON {table}
                WHEN old.thumb GLOB 'pic:*' AND old.thumb IS NOT new.thumb BEGIN
                UPDATE picture_files SET pending=1 WHERE ref=old.thumb;
            END;"
        ))
        .map_err(err)?;
    }
    if c.table_exists(None, "visual").map_err(err)? {
        c.execute_batch("DROP TRIGGER IF EXISTS visual_changed")
            .map_err(err)?;
        c.execute_batch(visual::SETUP).map_err(err)?;
    }
    c.execute_batch("PRAGMA user_version=6").map_err(err)
}

fn path(c: &Connection, key: &str) -> R<PathBuf> {
    let hash = key
        .strip_prefix("pic:")
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Invalid preview reference")?;
    let database = c
        .path()
        .filter(|p| !p.is_empty())
        .ok_or("No library path")?;
    Ok(PathBuf::from(database)
        .with_extension("pictures")
        .join(format!("{hash}.jpgpack")))
}

fn key(bytes: &[u8]) -> String {
    let hash: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("pic:{hash}")
}

// The large variant keeps the original JPEG, including its exact encoding.
// Two little-endian offsets precede the large, medium and small JPEGs.
fn pack(raw: &str) -> Option<Vec<u8>> {
    let _decoder = previews::Slot::claim("#image", previews::budget("DECODERS", 1));
    let large = B.decode(raw.strip_prefix(JPEG)?).ok()?;
    let mut rd =
        image::ImageReader::with_format(std::io::Cursor::new(&large), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(720);
    limits.max_image_height = Some(500);
    limits.max_alloc = Some(8 * 1024 * 1024);
    rd.limits(limits);
    let img = rd.decode().ok()?;
    let mut out = vec![0; 8];
    out.extend_from_slice(&large);
    for (offset, width, height) in [(0, 480, 334), (4, 240, 167)] {
        let start = out.len();
        out[offset..offset + 4].copy_from_slice(&(start as u32).to_le_bytes());
        if img.width() > width || img.height() > height {
            let small = img.thumbnail(width, height).to_rgb8();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
                .encode_image(&small)
                .ok()?;
        }
    }
    (out.len() <= MAX).then_some(out)
}

pub fn variant(c: &Connection, raw: String, width: u32) -> R<String> {
    if !raw.starts_with("pic:") {
        return Ok(raw);
    }
    let mut buf = vec![];
    fs::File::open(path(c, &raw)?)
        .and_then(|f| f.take((MAX + 1) as u64).read_to_end(&mut buf))
        .map_err(|e| {
            format!("Saved preview unavailable. Restore the library.pictures folder. {e}")
        })?;
    if buf.len() < 8 || buf.len() > MAX || key(&buf) != raw {
        return Err("Damaged saved preview. Restore the library.pictures folder.".into());
    }
    let medium = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
    let small = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
    if !(8 < medium && medium <= small && small <= buf.len()) {
        return Err("Invalid preview sizes".into());
    }
    let bytes = match width {
        1..=240 if small < buf.len() => &buf[small..],
        1..=480 if medium < small => &buf[medium..small],
        _ => &buf[8..medium],
    };
    Ok(format!("{JPEG}{}", B.encode(bytes)))
}

pub fn original(c: &Connection, raw: String) -> R<String> {
    variant(c, raw, 0)
}

pub fn check_copy(c: &Connection) -> R<()> {
    if !c.table_exists(None, "picture_files").map_err(err)? {
        return Ok(());
    }
    for table in ["links", "trash"] {
        let mut statement = c
            .prepare(&format!(
                "SELECT thumb,picture_files.bytes FROM {table}
                 LEFT JOIN picture_files ON ref=thumb WHERE thumb GLOB 'pic:*'"
            ))
            .map_err(err)?;
        let mut rows = statement.query([]).map_err(err)?;
        while let Some(row) = rows.next().map_err(err)? {
            let marker: String = row.get(0).map_err(err)?;
            let length: Option<i64> = row.get(1).map_err(err)?;
            let length = length.and_then(|bytes| u64::try_from(bytes).ok());
            if !fs::metadata(path(c, &marker)?)
                .is_ok_and(|metadata| metadata.is_file() && length == Some(metadata.len()))
            {
                return Err("The copied library has missing or incomplete previews. Copy the full library.pictures folder and try again.".into());
            }
        }
    }
    Ok(())
}

fn store(c: &mut Connection, table: &str, id: i64, raw: &str, bytes: &[u8]) -> R<()> {
    let marker = key(bytes);
    let file = path(c, &marker)?;
    let dir = file.parent().unwrap();
    fs::create_dir_all(dir).map_err(err)?;
    // Record a cleanup candidate before publishing. A crash after rename
    // but before COMMIT can then leave only a recoverable orphan.
    c.execute(
        "INSERT OR IGNORE INTO picture_files VALUES(?,?,1)",
        params![marker, bytes.len() as i64],
    )
    .map_err(err)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(err)?;
    tmp.write_all(bytes).map_err(err)?;
    tmp.as_file().sync_all().map_err(err)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(err)?;
    // Another instance may already have collected this candidate.
    if tx
        .execute("UPDATE picture_files SET pending=0 WHERE ref=?", [&marker])
        .map_err(err)?
        == 0
    {
        return Ok(());
    }
    let updated = tx
        .execute(
            &format!("UPDATE {table} SET thumb=? WHERE id=? AND thumb=?"),
            params![marker, id, raw],
        )
        .map_err(err)?;
    if updated == 0 {
        return Ok(());
    }
    if !fs::metadata(&file).is_ok_and(|m| {
        m.len() == bytes.len() as u64 && fs::read(&file).is_ok_and(|data| data == bytes)
    }) {
        tmp.persist(&file).map_err(err)?;
        #[cfg(unix)]
        fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(err)?;
    }
    tx.commit().map_err(err)
}

#[derive(Default)]
struct LastPicture {
    raw: String,
    packed: Option<Vec<u8>>,
}

fn migrate_one(
    c: &mut Connection,
    table: &str,
    after: i64,
    last: &mut LastPicture,
) -> R<Option<i64>> {
    let sql = format!(
        "SELECT id,thumb FROM {table} INDEXED BY pending_{table}_pictures
            WHERE id>? AND thumb GLOB '{JPEG}*' AND octet_length(thumb)<{MAX}
            ORDER BY id LIMIT 1"
    );
    let row = c
        .prepare_cached(&sql)
        .map_err(err)?
        .query_row([after], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .optional()
        .map_err(err)?;
    let Some((id, raw)) = row else {
        return Ok(None);
    };
    if raw != last.raw {
        last.packed = pack(&raw);
        last.raw = raw;
    }
    if let Some(bytes) = &last.packed {
        store(c, table, id, &last.raw, bytes)?;
    }
    Ok(Some(id))
}

// Deletions are queued transactionally, including moves to and from Trash.
// Check both tables under the writer lock immediately before unlinking.
pub fn collect(c: &mut Connection) -> R<i64> {
    let mut freed = 0;
    loop {
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let refs = tx
            .prepare("SELECT ref FROM picture_files WHERE pending=1 LIMIT 64")
            .map_err(err)?
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        for marker in &refs {
            let used: bool = tx
                .prepare_cached(
                    "SELECT EXISTS(
                SELECT 1 FROM links WHERE thumb GLOB 'pic:*' AND thumb=?1
                UNION ALL SELECT 1 FROM trash WHERE thumb GLOB 'pic:*' AND thumb=?1)",
                )
                .map_err(err)?
                .query_row([marker], |r| r.get(0))
                .map_err(err)?;
            if !used {
                let file = path(&tx, marker)?;
                let len = fs::metadata(&file).map_or(0, |m| m.len());
                match fs::remove_file(file) {
                    Ok(()) => freed += len as i64,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(err(e)),
                }
                tx.execute("DELETE FROM picture_files WHERE ref=?", [marker])
                    .map_err(err)?;
            } else {
                tx.execute("UPDATE picture_files SET pending=0 WHERE ref=?", [marker])
                    .map_err(err)?;
            }
        }
        tx.commit().map_err(err)?;
        if refs.len() < 64 {
            return Ok(freed);
        }
    }
}

// Count shared files once per view. A read-only CLI can still open a v5 library.
pub fn file_bytes(c: &Connection, table: &str) -> R<i64> {
    if !c.table_exists(None, "picture_files").map_err(err)? {
        return Ok(0);
    }
    c.query_row(
        &format!(
            "SELECT coalesce(sum(bytes),0) FROM picture_files WHERE ref IN
        (SELECT thumb FROM {table} WHERE thumb GLOB 'pic:*')"
        ),
        [],
        |r| r.get(0),
    )
    .map_err(err)
}

fn pass(c: &mut Connection) -> R<()> {
    collect(c)?;
    let dir = PathBuf::from(c.path().ok_or("Missing library path")?);
    let dir = dir.parent().ok_or("Missing library directory")?;
    let mut last_picture = LastPicture::default();
    for table in ["links", "trash"] {
        let mut last = 0;
        while previews::limit(dir) > 0 {
            let Some(id) = migrate_one(c, table, last, &mut last_picture)? else {
                break;
            };
            last = id;
        }
    }
    Ok(())
}

pub fn worker() {
    loop {
        if let Err(e) = db().and_then(|mut c| pass(&mut c)) {
            eprintln!("Preview storage: {e}")
        }
        thread::sleep(Duration::from_secs(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        preview(include_bytes!("../icons/128x128.png"))
    }
    fn add(c: &Connection, id: i64, raw: &str) {
        let url = format!("https://example.org/{id}");
        c.execute(
            "INSERT INTO links(id,url,data,thumb) VALUES(?,?,?,?)",
            params![
                id,
                url,
                json!({"url":url,"title":"Fixture"}).to_string(),
                raw
            ],
        )
        .unwrap();
    }
    fn thumb(c: &Connection, id: i64) -> String {
        c.query_row("SELECT thumb FROM links WHERE id=?", [id], |r| r.get(0))
            .unwrap()
    }
    fn archive(c: &Connection) -> R<Vec<u8>> {
        let mut out = Vec::new();
        backup::encode(c, &mut out, &|_, _| Ok(()))?;
        Ok(out)
    }

    #[test]
    fn interrupted_upgrade_preserves_originals_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("library.sqlite");
        let mut c = init(Connection::open(&db).unwrap()).unwrap();
        let raw = sample();
        add(&c, 1, &raw);
        add(&c, 2, &raw);
        let before = archive(&c).unwrap();
        c.execute_batch(visual::SETUP).unwrap();
        c.execute_batch("INSERT INTO visual VALUES(1,x'01',x'02'); PRAGMA user_version=5;")
            .unwrap();
        migrate(&mut c).unwrap();
        assert_eq!(
            migrate_one(&mut c, "links", 0, &mut LastPicture::default()).unwrap(),
            Some(1)
        );
        let marker = thumb(&c, 1);
        assert!(marker.starts_with("pic:"));
        assert_eq!(thumb(&c, 2), raw);
        assert_eq!(archive(&c).unwrap(), before);
        drop(c);
        let mut c = init(Connection::open(&db).unwrap()).unwrap();
        pass(&mut c).unwrap();
        assert_eq!(thumb(&c, 2), marker);
        assert_eq!(
            c.query_row("SELECT count(*) FROM visual", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        let file = path(&c, &marker).unwrap();
        assert_eq!(
            file_bytes(&c, "links").unwrap(),
            fs::metadata(&file).unwrap().len() as i64
        );
        let after = archive(&c).unwrap();
        assert_eq!(before, after);
        fs::remove_file(&file).unwrap();
        assert!(archive(&c).unwrap_err().contains("Restore"));
        assert!(picture_batch(&c, &[(1, 1)], &[]).unwrap().is_empty());
        let mut restored =
            init(Connection::open(dir.path().join("restored.sqlite")).unwrap()).unwrap();
        backup::decode(&mut restored, &after[..], &|_, _| Ok(())).unwrap();
        pass(&mut restored).unwrap();
        assert!(original(&restored, thumb(&restored, 1))
            .unwrap()
            .starts_with(JPEG));
    }

    #[test]
    fn storage_failure_and_concurrent_changes_keep_live_data() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = init(Connection::open(dir.path().join("library.sqlite")).unwrap()).unwrap();
        let raw = sample();
        add(&c, 1, &raw);
        let bytes = pack(&raw).unwrap();
        fs::write(dir.path().join("preview-paused"), b"").unwrap();
        pass(&mut c).unwrap();
        assert_eq!(thumb(&c, 1), raw);
        fs::remove_file(dir.path().join("preview-paused")).unwrap();
        fs::write(dir.path().join("library.pictures"), b"not a directory").unwrap();
        assert!(pass(&mut c).is_err());
        assert_eq!(thumb(&c, 1), raw);
        fs::remove_file(dir.path().join("library.pictures")).unwrap();
        c.execute("UPDATE links SET thumb='replacement'", [])
            .unwrap();
        store(&mut c, "links", 1, &raw, &bytes).unwrap();
        assert_eq!(thumb(&c, 1), "replacement");
        // Crash after rename and before SQL commit.
        let file = path(&c, &key(&bytes)).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert_eq!(collect(&mut c).unwrap(), bytes.len() as i64);
        assert!(!file.exists());
    }

    #[test]
    fn collection_respects_trash_and_shared_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = init(Connection::open(dir.path().join("library.sqlite")).unwrap()).unwrap();
        let raw = sample();
        add(&c, 1, &raw);
        add(&c, 2, &raw);
        c.execute_batch("INSERT INTO trash SELECT id,url,data,thumb,stage,tries,due,note,1 FROM links WHERE id=1; DELETE FROM links WHERE id=1").unwrap();
        pass(&mut c).unwrap();
        let file = path(&c, &thumb(&c, 2)).unwrap();
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        c.execute("DELETE FROM links", []).unwrap();
        assert_eq!(collect(&mut c).unwrap(), 0);
        assert!(file.exists());
        c.execute("DELETE FROM trash", []).unwrap();
        assert!(collect(&mut c).unwrap() > 0);
        assert!(!file.exists());
    }

    #[test]
    fn size_selection_and_integrity() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = init(Connection::open(dir.path().join("library.sqlite")).unwrap()).unwrap();
        let raw = sample();
        add(&c, 1, &raw);
        pass(&mut c).unwrap();
        let marker = thumb(&c, 1);
        assert_eq!(original(&c, marker.clone()).unwrap(), raw);
        for width in [240, 480, 720] {
            let batch = picture_batch(&c, &[(1, 1)], &[width]).unwrap();
            let bytes = B.decode(batch[0].1.strip_prefix(JPEG).unwrap()).unwrap();
            let image = image::load_from_memory(&bytes).unwrap();
            assert!(image.width() <= width);
            assert_eq!(image.height(), (width * 500).div_ceil(720));
        }
        fs::write(path(&c, &marker).unwrap(), b"broken").unwrap();
        assert!(original(&c, marker).is_err());
        assert!(original(&c, "pic:../../bad".into()).is_err());
    }

    #[test]
    #[ignore = "optional comparison of built-in thumbnail encoders"]
    fn compare_encoders() {
        let mut image = image::RgbImage::from_fn(720, 500, |x, y| {
            image::Rgb([x as u8, y as u8, (x * y) as u8])
        });
        for name in ["texture", "icon"] {
            if name == "icon" {
                image = visual_image();
            }
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
                .encode_image(&image)
                .unwrap();
            let source = image::load_from_memory(&jpeg).unwrap();
            let mut sizes = [0, 0];
            for (w, h) in [(240, 167), (480, 334)] {
                let small = source.thumbnail(w, h).to_rgb8();
                let mut data = vec![];
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 80)
                    .encode_image(&small)
                    .unwrap();
                sizes[0] += data.len();
                data.clear();
                image::codecs::webp::WebPEncoder::new_lossless(&mut data)
                    .encode(
                        &small,
                        small.width(),
                        small.height(),
                        image::ExtendedColorType::Rgb8,
                    )
                    .unwrap();
                sizes[1] += data.len();
            }
            println!(
                "{name} medium+small JPEG {} WebP lossless {}",
                sizes[0], sizes[1]
            );
        }
        fn visual_image() -> image::RgbImage {
            image::load_from_memory(&B.decode(sample().strip_prefix(JPEG).unwrap()).unwrap())
                .unwrap()
                .to_rgb8()
        }
    }
}
