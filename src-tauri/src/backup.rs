//! A UTF-8 header, one JSON object per line, then a digest of all record
//! lines. gzip covers the entire stream, including the count and footer.
use super::{clean, err, params, read, s, save, Connection, R, V};
use age::secrecy::{ExposeSecret, SecretString};
use flate2::{read::MultiGzDecoder, write::GzEncoder, Compression};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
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
    encode_from(c, out, progress, None)
}

// A scheduled increment contains full changed records and forward-only line
// references into one verified STASH 1 file. Positions, not URLs, preserve
// ordering even across deletions and re-adds. The footer covers expanded data.
const FULL: &str = "STASH 1";
const DELTA: &str = "STASH DIFF 1";

fn records(input: &mut impl BufRead, kind: &str) -> R<usize> {
    let header = String::from_utf8(line(input, 64)?).map_err(err)?;
    header
        .trim_end()
        .strip_prefix(&format!("{kind} "))
        .ok_or("Unsupported backup format")?
        .parse()
        .map_err(err)
}

pub(super) fn encode_from(
    c: &Connection,
    out: impl Write,
    progress: &impl Fn(usize, usize) -> R<()>,
    base: Option<&mut File>,
) -> R<usize> {
    let mut positions = std::collections::HashMap::new();
    let kind = if let Some(file) = base {
        let mut input = BufReader::new(MultiGzDecoder::new(file));
        let count = records(&mut input, FULL)?;
        for i in 0..count {
            progress(i, count)?;
            positions.insert(Sha256::digest(line(&mut input, LIMIT)?), i);
        }
        DELTA
    } else {
        FULL
    };
    let mut next = 0;
    let snapshot = c.unchecked_transaction().map_err(err)?;
    let extra = super::collections::export(&snapshot)?;
    let total = snapshot
        .query_row("SELECT count(*) FROM links", [], |r| r.get::<_, i64>(0))
        .map_err(err)? as usize
        + usize::from(extra.is_some());
    let mut gzip = GzEncoder::new(out, Compression::fast());
    writeln!(gzip, "{kind} {total}").map_err(err)?;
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
            let versions = super::reader::attachment::archive(&snapshot, owner)?;
            item["readerVersions"] = V::Array(versions);
            item.as_object_mut().unwrap().remove("readerKey");
        }
        item["capture"] = V::String(super::pictures::original(
            &snapshot,
            row.get(1).map_err(err)?,
        )?);
        let mut line = serde_json::to_vec(&item).map_err(err)?;
        line.push(b'\n');
        if line.len() > LIMIT {
            return Err("A bookmark exceeds the 16 MiB backup record limit".into());
        }
        digest.update(&line);
        let index = if positions.is_empty() {
            None
        } else {
            positions
                .get(&Sha256::digest(&line))
                .copied()
                .filter(|i| *i >= next)
        };
        if let Some(i) = index {
            writeln!(gzip, "@{i}").map_err(err)?;
            next = i + 1;
        } else {
            gzip.write_all(&line).map_err(err)?;
        }
        n += 1;
    }
    if let Some(extra) = extra {
        let mut line = serde_json::to_vec(&extra).map_err(err)?;
        line.push(b'\n');
        if line.len() > LIMIT {
            return Err(
                "Projects and smart collections exceed the 16 MiB backup record limit".into(),
            );
        }
        digest.update(&line);
        gzip.write_all(&line).map_err(err)?;
    }
    gzip.write_all(&digest.finalize()).map_err(err)?;
    gzip.finish().map_err(err)?.flush().map_err(err)?;
    progress(total, total)?;
    Ok(n)
}

// Calibrating on a busy machine can produce different limits on export and
// restore, even in the same process. Use a portable, bounded age profile.
const BACKUP_LOG_N: u8 = 19;
pub(super) fn encryptor(secret: SecretString) -> R<age::Encryptor> {
    let mut recipient = age::scrypt::Recipient::new(secret);
    recipient.set_work_factor(BACKUP_LOG_N);
    age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient)).map_err(err)
}

pub fn export(
    c: &Connection,
    path: &Path,
    passphrase: Option<SecretString>,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<String> {
    let suffix = if let Some(secret) = &passphrase {
        if secret.expose_secret().trim().chars().count() < 12 {
            return Err("Use at least 12 characters for your backup passphrase".into());
        }
        ".stash.age"
    } else {
        ".stash"
    };
    if !path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().ends_with(suffix))
    {
        return Err(format!("Choose a filename ending in {suffix}"));
    }
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing backup folder")?)
        .map_err(err)?;
    let out = BufWriter::new(tmp.as_file_mut());
    let n = if let Some(secret) = passphrase {
        // Only the ciphertext writer touches disk. finish authenticates the last chunk.
        let mut encrypted = encryptor(secret)?.wrap_output(out).map_err(err)?;
        let n = encode(c, &mut encrypted, progress)?;
        encrypted.finish().map_err(err)?.flush().map_err(err)?;
        n
    } else {
        encode(c, out, progress)?
    };
    tmp.as_file().sync_all().map_err(err)?;
    progress(n, n)?;
    tmp.persist(path).map_err(err)?;
    Ok(format!("Backed up {n} links"))
}

/// Open a fresh authenticated reader for each pass, including the commit pass.
/// Never retry a failed decryption as a plain archive.
pub(super) fn archive<'a>(
    source: impl Read + 'a,
    passphrase: Option<&SecretString>,
) -> R<Box<dyn Read + 'a>> {
    let Some(secret) = passphrase else {
        return Ok(Box::new(source));
    };
    let decryptor = age::Decryptor::new_buffered(BufReader::new(source))
        .map_err(|_| "Invalid encrypted backup")?;
    if !decryptor.is_scrypt() {
        return Err("Choose a passphrase-encrypted Stash backup".into());
    }
    let mut identity = age::scrypt::Identity::new(secret.clone());
    identity.set_max_work_factor(BACKUP_LOG_N);
    let reader = decryptor
        .decrypt(std::iter::once(&identity as _))
        .map_err(|e| match e {
            age::DecryptError::ExcessiveWork { .. } => {
                "Backup exceeds this device’s decryption work limit"
            }
            _ => "Incorrect passphrase or damaged backup",
        })?;
    Ok(Box::new(reader))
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
    fill_blanks: bool,
    updated: usize,
    saved: usize,
    duplicates: usize,
    invalid: usize,
}
impl Report {
    pub fn filling_blanks() -> Self {
        Self {
            fill_blanks: true,
            ..Self::default()
        }
    }

    fn fill(&mut self, c: &Connection, url: &str, item: &V) -> R<()> {
        let id = c
            .query_row("SELECT id FROM links WHERE url=?", [url], |r| r.get(0))
            .map_err(err)?;
        let mut data = read(c, id)?;
        let mut changed = false;
        // Never move a duplicate between projects or change access, previews or tags.
        for key in ["title", "notes"] {
            if s(&data, key).trim().is_empty() && !s(item, key).trim().is_empty() {
                data[key] = item[key].clone();
                changed = true;
            }
        }
        if changed {
            c.execute(
                "UPDATE links SET data=? WHERE id=?",
                params![data.to_string(), id],
            )
            .map_err(err)?;
            self.updated += 1;
        }
        Ok(())
    }

    pub fn add(&mut self, c: &Connection, item: V, backup: bool) -> R<()> {
        if backup && item["organization"].is_object() {
            self.invalid += super::collections::restore(c, &item["organization"])?;
            return Ok(());
        }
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
            if self.fill_blanks {
                self.fill(c, url.as_str(), &item)?;
            }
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
        let mut message = format!(
            "{} saved · {} duplicates · {} invalid",
            self.saved, self.duplicates, self.invalid
        );
        if self.fill_blanks {
            message.push_str(&format!(" · {} duplicate records updated", self.updated));
        }
        message
    }
}

pub(super) fn visit_from(
    mut record: impl FnMut(V) -> R<()>,
    source: impl Read,
    progress: &impl Fn(usize, usize) -> R<()>,
    base: Option<&mut File>,
) -> R<()> {
    let mut stream = BufReader::new(MultiGzDecoder::new(source));
    let total = records(&mut stream, if base.is_some() { DELTA } else { FULL })?;
    let mut original = base.map(|file| BufReader::new(MultiGzDecoder::new(file)));
    let count = match &mut original {
        Some(file) => records(file, FULL)?,
        None => 0,
    };
    let mut next = 0;
    let mut digest = Sha256::new();
    for i in 0..total {
        progress(i, total)?;
        let mut bytes = line(&mut stream, LIMIT)?;
        if let Some(reference) = bytes.strip_prefix(b"@") {
            let index = std::str::from_utf8(reference)
                .map_err(err)?
                .trim_end()
                .parse::<usize>()
                .map_err(err)?;
            let file = original.as_mut().ok_or("Missing base snapshot")?;
            if !(next..count).contains(&index) {
                return Err("Invalid snapshot reference".into());
            }
            for _ in next..index {
                line(file, LIMIT)?;
            }
            bytes = line(file, LIMIT)?;
            next = index + 1;
        }
        digest.update(&bytes);
        let item: V = serde_json::from_slice(&bytes).map_err(err)?;
        record(item)?;
    }
    let mut checksum = [0u8; 32];
    stream.read_exact(&mut checksum).map_err(err)?;
    // MultiGzDecoder checks for another member by reading through source EOF.
    // This also forces age to verify its final chunk before the transaction commits.
    if checksum[..] != digest.finalize()[..] || !stream.fill_buf().map_err(err)?.is_empty() {
        return Err("Backup integrity check failed".into());
    }
    progress(total, total)
}

#[cfg(test)]
pub(super) fn decode(
    c: &mut Connection,
    source: impl Read,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<String> {
    decode_with(c, source, progress, Report::default(), None)
}

pub(super) fn decode_with(
    c: &mut Connection,
    source: impl Read,
    progress: &impl Fn(usize, usize) -> R<()>,
    mut report: Report,
    base: Option<&mut File>,
) -> R<String> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    visit_from(|item| report.add(&tx, item, true), source, progress, base)?;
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
    fn encrypted_backup_requires_a_passphrase_and_authenticates_before_commit() {
        use super::{archive, SecretString};
        use std::cell::Cell;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("example.stash.age");
        let secret = SecretString::from("synthetic backup বাংলা".to_owned());
        let c = library();
        save(&c, json!({"url":"first.example","notes":"synthetic"})).unwrap();
        save(&c, json!({"url":"second.example"})).unwrap();
        // Force multiple encrypted chunks so the first insert precedes the late failure.
        c.execute(
            "UPDATE links SET data=json_set(data,'$.padding',hex(randomblob(160000))) WHERE id=2",
            [],
        )
        .unwrap();
        assert!(export(&c, &path, None, &ok).is_err());
        assert!(export(&c, &path, Some("short".to_owned().into()), &ok).is_err());
        assert!(export(&c, &path.with_extension(""), Some(secret.clone()), &ok).is_err());
        export(&c, &path, Some(secret.clone()), &ok).unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"age-encryption.org/v1\n"));
        assert!(bytes.len() > 128 * 1024);
        let wrong = SecretString::from("another synthetic phrase".to_owned());
        assert!(archive(&bytes[..], Some(&wrong)).is_err());
        assert!(archive(&b"not an age file"[..], Some(&secret)).is_err());

        let mut dest = library();
        save(&dest, json!({"url":"existing.example","notes":"preserved"})).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        for damaged in [&bytes[..last], &bytes[..]] {
            let seen = Cell::new(0);
            let reader = archive(damaged, Some(&secret)).unwrap();
            assert!(decode(&mut dest, reader, &|i, _| {
                seen.set(i);
                Ok(())
            })
            .is_err());
            assert_eq!(seen.get(), 1);
            assert!(read(&dest, 2).is_err());
            assert_eq!(read(&dest, 1).unwrap()["notes"], "preserved");
        }
        bytes[last] ^= 1;
        let reader = archive(&bytes[..], Some(&secret)).unwrap();
        assert!(decode(&mut dest, reader, &ok)
            .unwrap()
            .starts_with("2 saved"));
        assert_eq!(read(&dest, 2).unwrap()["notes"], "synthetic");
        assert!(export(&c, &path, Some(secret), &|_, _| Err("cancel".into())).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn complete_gzip_without_authenticated_end_rolls_back() {
        use std::io::Write;

        let c = library();
        save(&c, json!({"url":"only.example"})).unwrap();
        let mut plain = Vec::new();
        encode(&c, &mut plain, &ok).unwrap();
        // Pad with an empty gzip member so the archive ends exactly at an age
        // chunk boundary. All records, gzip trailers and the checksum are valid.
        let empty_member = |n| {
            flate2::GzBuilder::new()
                .extra(vec![0; n])
                .write(Vec::new(), flate2::Compression::fast())
                .finish()
                .unwrap()
        };
        plain.extend(empty_member(
            65536 - plain.len() - empty_member(1).len() + 1,
        ));
        assert_eq!(plain.len(), 65536);
        decode(&mut library(), &plain[..], &ok).unwrap();

        let secret = super::SecretString::from("synthetic passphrase".to_owned());
        let mut bytes = Vec::new();
        let mut writer = super::encryptor(secret.clone())
            .unwrap()
            .wrap_output(&mut bytes)
            .unwrap();
        writer.write_all(&plain).unwrap();
        writer.write_all(&[0]).unwrap(); // flush the non-final chunk
        drop(writer); // simulate interruption before finish()
        let mut dest = library();
        let reader = super::archive(&bytes[..], Some(&secret)).unwrap();
        assert!(decode(&mut dest, reader, &ok).is_err());
        assert!(read(&dest, 1).is_err());
    }

    #[test]
    fn cancelled_export_preserves_destination() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.stash");
        std::fs::write(&path, "old").unwrap();
        assert!(export(&library(), &path, None, &|_, _| Err("cancel".into())).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        export(&library(), &path, None, &ok).unwrap();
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
        export(&c, &path, None, &ok).unwrap();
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
