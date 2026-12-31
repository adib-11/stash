//! A UTF-8 header, one JSON object per line, then a digest of all record
//! lines. gzip covers the entire stream, including the count and footer.
use super::{clean, err, params, read, s, save, Connection, R, V};
use flate2::{read::MultiGzDecoder, write::GzEncoder, Compression};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::Emitter;

const LIMIT: usize = 16 * 1024 * 1024;
static STOP: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
pub struct Transfer;
impl Transfer {
    pub fn begin() -> R<Self> {
        if BUSY.swap(true, Ordering::SeqCst) {
            return Err("Another transfer is running".into());
        }
        STOP.store(false, Ordering::SeqCst);
        Ok(Self)
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst)
    }
}

#[tauri::command]
pub fn cancel_transfer() {
    STOP.store(true, Ordering::SeqCst)
}

pub fn progress(app: &tauri::AppHandle, n: usize, total: usize) -> R<()> {
    if STOP.load(Ordering::SeqCst) {
        return Err("Transfer cancelled".into());
    }
    if n % 100 == 0 || n == total {
        let _ = app.emit("transfer-progress", (n, total));
    }
    Ok(())
}

pub(super) fn encode(
    c: &Connection,
    out: impl Write,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<usize> {
    let snapshot = c.unchecked_transaction().map_err(err)?;
    let total = snapshot
        .query_row("SELECT count(*) FROM links", [], |r| r.get::<_, i64>(0))
        .map_err(err)? as usize;
    let mut gzip = GzEncoder::new(out, Compression::fast());
    writeln!(gzip, "STASH 1 {total}").map_err(err)?;
    let mut digest = Sha256::new();
    let mut st = snapshot
        .prepare("SELECT data,thumb FROM links ORDER BY id")
        .map_err(err)?;
    let mut rows = st.query([]).map_err(err)?;
    let mut n = 0;
    while let Some(row) = rows.next().map_err(err)? {
        progress(n, total)?;
        let mut item: V =
            serde_json::from_str(&row.get::<_, String>(0).map_err(err)?).map_err(err)?;
        if let Some(owner) = item["readerKey"].as_str() {
            let versions = super::reader::versions(&snapshot, owner)?;
            item["readerVersions"] = V::Array(versions);
            item.as_object_mut().unwrap().remove("readerKey");
        }
        item["capture"] = V::String(row.get(1).map_err(err)?);
        let mut line = serde_json::to_vec(&item).map_err(err)?;
        line.push(b'\n');
        if line.len() > LIMIT {
            return Err("A bookmark exceeds the 16 MiB backup record limit".into());
        }
        digest.update(&line);
        gzip.write_all(&line).map_err(err)?;
        n += 1;
    }
    gzip.write_all(&digest.finalize()).map_err(err)?;
    gzip.finish().map_err(err)?.flush().map_err(err)?;
    progress(n, total)?;
    Ok(n)
}

pub fn export(c: &Connection, path: &Path, progress: &impl Fn(usize, usize) -> R<()>) -> R<String> {
    if path.extension().and_then(|x| x.to_str()) != Some("stash") {
        return Err("Choose a filename ending in .stash".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing backup folder")?)
        .map_err(err)?;
    let n = encode(c, BufWriter::new(tmp.as_file_mut()), progress)?;
    tmp.as_file().sync_all().map_err(err)?;
    progress(n, n)?;
    tmp.persist(path).map_err(err)?;
    Ok(format!("Backed up {n} links"))
}

fn line(input: &mut impl BufRead, limit: usize) -> R<Vec<u8>> {
    let mut bytes = Vec::new();
    input
        .take(limit as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(err)?;
    if !bytes.ends_with(b"\n") {
        return Err("Truncated or oversized backup record".into());
    }
    Ok(bytes)
}

#[derive(Default)]
pub struct Report {
    saved: usize,
    duplicates: usize,
    invalid: usize,
}
impl Report {
    pub fn add(&mut self, c: &Connection, item: V, backup: bool) -> R<()> {
        let Ok(url) = clean(s(&item, "url")) else {
            self.invalid += 1;
            return Ok(());
        };
        let exists: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM links WHERE url=?)",
                [url.as_str()],
                |r| r.get(0),
            )
            .map_err(err)?;
        if exists {
            self.duplicates += 1;
            return Ok(());
        }
        if !save(c, item.clone())? {
            self.duplicates += 1;
            return Ok(());
        }
        if backup {
            let id = c.last_insert_rowid();
            let mut d = read(c, id)?;
            for key in ["category", "summary", "title", "description"] {
                if item[key].is_string() {
                    d[key] = item[key].clone()
                }
            }
            if !item["developer"].is_null() {
                d["developer"] = crate::developer::restore(&item["developer"])?;
            }
            if let Some(versions) = item["readerVersions"].as_array() {
                super::reader::restore(c, &mut d, versions)?;
            }
            if item["manualTopic"].is_boolean() {
                d["manualTopic"] = item["manualTopic"].clone();
            }
            if item["reading"].is_string() {
                d["reading"] = item["reading"].clone();
            }
            if let Some(rows) = item["highlights"].as_array() {
                if rows.iter().any(|h| {
                    !h["quote"].is_string()
                        || !h["captured"].is_i64()
                        || !h["annotation"].is_string()
                }) {
                    return Err("Malformed saved highlight".into());
                }
                d["highlights"] = item["highlights"].clone();
                if rows.iter().any(|h| h["snapshot"].is_string()) {
                    let versions = super::reader::versions(c, s(&d, "readerKey"))?;
                    super::reader::check_highlights(&mut d, &versions);
                }
            }
            if item["favorite"].is_boolean() {
                d["favorite"] = item["favorite"].clone()
            }
            if item["date"].is_i64() {
                d["date"] = item["date"].clone()
            }
            c.execute(
                "UPDATE links SET data=?,stage=4 WHERE id=?",
                params![d.to_string(), id],
            )
            .map_err(err)?;
        }
        self.saved += 1;
        Ok(())
    }
    pub fn message(&self) -> String {
        format!(
            "{} saved · {} duplicates · {} invalid",
            self.saved, self.duplicates, self.invalid
        )
    }
}

pub(super) fn visit(
    mut record: impl FnMut(V) -> R<()>,
    source: impl Read,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<()> {
    let mut stream = BufReader::new(MultiGzDecoder::new(source));
    let header = String::from_utf8(line(&mut stream, 64)?).map_err(err)?;
    let total: usize = header
        .trim_end()
        .strip_prefix("STASH 1 ")
        .ok_or("Unsupported backup format")?
        .parse()
        .map_err(err)?;
    let mut digest = Sha256::new();
    for i in 0..total {
        progress(i, total)?;
        let bytes = line(&mut stream, LIMIT)?;
        digest.update(&bytes);
        let item: V = serde_json::from_slice(&bytes).map_err(err)?;
        record(item)?;
    }
    let mut checksum = [0u8; 32];
    stream.read_exact(&mut checksum).map_err(err)?;
    if checksum[..] != digest.finalize()[..] || !stream.fill_buf().map_err(err)?.is_empty() {
        return Err("Backup integrity check failed".into());
    }
    progress(total, total)
}

pub(super) fn decode(
    c: &mut Connection,
    source: impl Read,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<String> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let mut report = Report::default();
    visit(|item| report.add(&tx, item, true), source, progress)?;
    tx.commit().map_err(err)?;
    Ok(report.message())
}

#[cfg(test)]
pub fn restore(
    c: &mut Connection,
    path: &Path,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<String> {
    decode(c, std::fs::File::open(path).map_err(err)?, progress)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, export, Connection, Report, R};
    use crate::{init, json, read, save, Engine, B};

    fn library() -> Connection {
        init(Connection::open_in_memory().unwrap()).unwrap()
    }
    fn ok(_: usize, _: usize) -> R<()> {
        Ok(())
    }

    #[test]
    fn restore_checks_every_record_before_commit() {
        let c = library();
        let capture = format!(
            "data:image/png;base64,{}",
            B.encode(include_bytes!("../icons/32x32.png"))
        );
        save(&c,json!({"url":"example.org","capture":capture,"notes":"Hi\nthere","collection":"A","tags":"b"})).unwrap();
        save(&c, json!({"url":"example.com"})).unwrap();
        c.execute_batch(
            "UPDATE links SET data=json_set(data,'$.date',123,'$.favorite',json('true'))",
        )
        .unwrap();
        let highlights = json!([{"quote":"বাংলা","annotation":"context","captured":345}]);
        c.execute("UPDATE links SET data=json_set(data,'$.highlights',json(?),'$.reading','reading','$.manualTopic',json('true')) WHERE id=1",[highlights.to_string()]).unwrap();
        let snippet = "    return \"বাংলা\";\n";
        c.execute(
            "UPDATE links SET data=json_set(data,'$.developer',json(?)) WHERE id=1",
            [json!({"code":snippet,"version":"v1","days":1}).to_string()],
        )
        .unwrap();
        let mut bytes = vec![];
        assert_eq!(encode(&c, &mut bytes, &ok).unwrap(), 2);
        let mut dest = library();
        assert!(decode(&mut dest, &bytes[..bytes.len() - 1], &ok).is_err());
        assert!(read(&dest, 1).is_err());
        let cancel = |i, _| if i == 1 { Err("cancel".into()) } else { Ok(()) };
        assert!(decode(&mut dest, &bytes[..], &cancel).is_err());
        assert!(read(&dest, 1).is_err());
        decode(&mut dest, &bytes[..], &ok).unwrap();
        let item = read(&dest, 1).unwrap();
        assert_eq!(item["notes"], "Hi\nthere");
        assert_eq!(item["developer"]["code"], snippet);
        assert_eq!(item["developer"]["version"], "v1");
        assert_eq!(item["developer"]["days"], 0);
        assert_eq!(item["highlights"], highlights);
        assert_eq!(item["manualTopic"], true);
        assert_eq!(item["reading"], "reading");
        assert_eq!(item["collection"], "A");
        assert_eq!(item["tags"], "b");
        assert_eq!(item["date"], 123);
        assert_eq!(item["favorite"], true);
        let has_capture: bool = dest
            .query_row("SELECT thumb<>'' FROM links WHERE id=1", [], |r| r.get(0))
            .unwrap();
        assert!(has_capture);
        dest.execute_batch("UPDATE links SET thumb='preserve' WHERE id=1")
            .unwrap();
        assert!(decode(&mut dest, &bytes[..], &ok)
            .unwrap()
            .contains("2 duplicates"));
        assert_eq!(
            dest.query_row("SELECT thumb FROM links WHERE id=1", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "preserve"
        );
    }

    #[test]
    fn cancelled_export_preserves_destination() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.stash");
        std::fs::write(&path, "old").unwrap();
        assert!(export(&library(), &path, &|_, _| Err("cancel".into())).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        export(&library(), &path, &ok).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn checksum_mismatch_and_write_errors_are_not_success() {
        use std::io::{Read, Write};
        let c = library();
        save(&c, json!({"url":"example.com"})).unwrap();
        let mut small = [0u8; 8];
        assert!(encode(&c, &mut small[..], &ok).is_err());
        let mut bytes = Vec::new();
        encode(&c, &mut bytes, &ok).unwrap();
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(&bytes[..])
            .read_to_end(&mut raw)
            .unwrap();
        *raw.last_mut().unwrap() ^= 1;
        let mut other = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        other.write_all(&raw).unwrap();
        let mut dest = library();
        assert!(decode(&mut dest, other.finish().unwrap().as_slice(), &ok)
            .unwrap_err()
            .contains("integrity"));
        assert!(read(&dest, 1).is_err());
    }

    #[test]
    #[ignore = "large archive round-trip"]
    fn archive_scale() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("large.stash");
        let c = library();
        let tx = c.unchecked_transaction().unwrap();
        for i in 0..10000 {
            save(
                &tx,
                json!({"url":format!("example.org/{i}"),"notes":"abc".repeat(100)}),
            )
            .unwrap();
        }
        tx.commit().unwrap();
        export(&c, &path, &ok).unwrap();
        let mut other = library();
        let report = super::restore(&mut other, &path, &ok).unwrap();
        assert_eq!(report, "10000 saved · 0 duplicates · 0 invalid");
        assert_eq!(read(&other, 10000).unwrap()["notes"], "abc".repeat(100));
    }

    #[test]
    fn legacy_import_reports_invalid_urls() {
        let c = library();
        let mut report = Report::default();
        report
            .add(&c, json!({"url":"example.org","favorite":true}), true)
            .unwrap();
        report.add(&c, json!({"url":""}), true).unwrap();
        assert_eq!(report.message(), "1 saved · 0 duplicates · 1 invalid");
        assert_eq!(read(&c, 1).unwrap()["favorite"], true);
    }
}
