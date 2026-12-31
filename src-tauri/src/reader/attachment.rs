//! PDF originals stay out of WebView responses. Only a single raster page
//! is returned on demand. Backups include original bytes alongside the text.
use super::*;

pub struct Attachment {
    kind: String,
    bytes: Vec<u8>,
    digest: String,
}

impl Attachment {
    fn new(kind: &str, bytes: Vec<u8>) -> R<Self> {
        if bytes.len() > previews::PDF_BYTES {
            return Err("Choose a file up to 6 MB.".into());
        }
        match kind {
            "pdf"
                if bytes.starts_with(b"%PDF-")
                    && bytes.windows(5).rev().take(1024).any(|s| s == b"%%EOF") => {}
            "screenshot" => {
                let _slot = previews::Slot::claim("#image", previews::budget("DECODERS", 1));
                let mut rd = image::ImageReader::with_format(
                    std::io::Cursor::new(&bytes),
                    image::ImageFormat::Jpeg,
                );
                let mut limits = image::Limits::default();
                limits.max_image_width = Some(1280);
                limits.max_image_height = Some(12000);
                limits.max_alloc = Some(96 * 1024 * 1024);
                rd.limits(limits);
                rd.decode().map_err(err)?;
            }
            _ => return Err("Invalid PDF or unknown attachment.".into()),
        }
        let digest = B.encode(Sha256::digest(&bytes));
        Ok(Self {
            kind: kind.into(),
            bytes,
            digest,
        })
    }
    pub fn from_row(row: &V) -> R<Option<Self>> {
        if row["fileKind"].is_null() && row["file"].is_null() {
            return Ok(None);
        }
        let bytes = B.decode(s(row, "file")).map_err(err)?;
        Self::new(s(row, "fileKind"), bytes).map(Some)
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
    pub fn insert(&self, c: &Connection, id: i64) -> R<()> {
        c.execute(
            "INSERT INTO reader_files(version,kind,bytes,digest) VALUES(?,?,?,?)",
            params![id, self.kind, self.bytes, self.digest],
        )
        .map_err(err)?;
        Ok(())
    }
}

pub fn archive(c: &Connection, owner: &str) -> R<Vec<V>> {
    let mut rows = versions(c, owner)?;
    for row in &mut rows {
        if row["fileKind"].is_string() {
            let bytes: Vec<u8> = c
                .query_row(
                    "SELECT bytes FROM reader_files WHERE version=?",
                    [row["id"].as_i64().ok_or("Missing version")?],
                    |r| r.get(0),
                )
                .map_err(err)?;
            row["file"] = json!(B.encode(bytes));
        }
    }
    Ok(rows)
}

fn attach(c: &mut Connection, id: i64, pdf: Vec<u8>) -> R<()> {
    let attachment = Attachment::new("pdf", pdf)?;
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let mut data = read(&tx, id)?;
    let text = format!("PDF · {}", s(&data, "url"));
    append(&tx, id, &mut data, &text, "", Some(&attachment))?;
    tx.commit().map_err(err)
}

#[tauri::command]
pub async fn attach_pdf(id: i64) -> R<bool> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .pick_file()
        else {
            return Ok(false);
        };
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(err)?
            .take(previews::PDF_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(err)?;
        attach(&mut db()?, id, bytes)?;
        Ok(true)
    })
    .await
    .map_err(err)?
}

fn file(c: &Connection, id: i64, version: i64) -> R<(String, Vec<u8>)> {
    c.query_row(
        "SELECT kind,bytes FROM reader_files f JOIN reader_versions v ON v.id=f.version
         JOIN links l ON json_extract(l.data,'$.readerKey')=v.owner WHERE l.id=? AND v.id=?",
        params![id, version],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(err)
}

#[tauri::command]
pub async fn reader_page(id: i64, version: i64, page: u32) -> R<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (kind, bytes) = file(&db()?, id, version)?;
        if kind == "screenshot" {
            return Ok(format!("data:image/jpeg;base64,{}", B.encode(bytes)));
        }
        let _slot = previews::Slot::claim("#pdf", 1);
        let unavailable =
            "Page unavailable. Check the page number, PDF permissions and installed PDF renderer.";
        previews::pdf_page(&bytes, page, &|| false).ok_or_else(|| unavailable.to_owned())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn export_pdf(id: i64, version: i64) -> R<bool> {
    tauri::async_runtime::spawn_blocking(move || {
        let (kind, bytes) = file(&db()?, id, version)?;
        if kind != "pdf" {
            return Err("Choose a PDF copy.".into());
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("Archive.pdf")
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return Ok(false);
        };
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            return Err("Use a .pdf filename.".into());
        }
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Choose a folder.")?)
            .map_err(err)?;
        temp.write_all(&bytes).map_err(err)?;
        temp.persist(&path).map_err(err)?;
        Ok(true)
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_text_only_schema_without_recounting_or_losing_text() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        let current = schema_version(&c).unwrap();
        capture(&mut c, json!({"url":"example.org","reader":"signed note"})).unwrap();
        let before = change(&mut c, 1, "view", 0, None).unwrap();
        c.execute_batch(
            "DROP TRIGGER reader_file_delete;
            DROP TRIGGER reader_media_delete;
            DROP TABLE reader_files;
            DROP TABLE reader_media;
            PRAGMA user_version=5;",
        )
        .unwrap();
        assert_eq!(schema_version(&c).unwrap(), 5);
        migrate(&mut c).unwrap();
        migrate(&mut c).unwrap();
        assert_eq!(schema_version(&c).unwrap(), current);
        assert_eq!(change(&mut c, 1, "view", 0, None).unwrap(), before);
        attach(&mut c, 1, b"%PDF-1.5 %%EOF".to_vec()).unwrap();
        assert_eq!(library::reader_hits(&c, "reader:signed"), 1);
    }

    #[test]
    fn attachment_limits_rollback_without_eviction() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        save(&c, json!({"url":"example.org"})).unwrap();
        let mut large = b"%PDF-1.5".to_vec();
        large.resize(previews::PDF_BYTES - 5, 0);
        large.extend_from_slice(b"%%EOF");
        change(&mut c, 1, "budget", 1, None).unwrap();
        assert!(attach(&mut c, 1, large.clone())
            .unwrap_err()
            .contains("storage is full"));
        assert_eq!(usage(&c).unwrap().0, 0);
        change(&mut c, 1, "budget", 10, None).unwrap();
        attach(&mut c, 1, large).unwrap();
        let before = usage(&c).unwrap();
        assert!(attach(&mut c, 1, b"%PDF-1.5 %%EOF".to_vec())
            .unwrap_err()
            .contains("6 MB"));
        assert_eq!(usage(&c).unwrap(), before);
        assert_eq!(file(&c, 1, 1).unwrap().1.len(), previews::PDF_BYTES);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("over-budget.stash");
        backup::export(&c, &path, None, &|_, _| Ok(())).unwrap();
        let mut restored = init(Connection::open_in_memory().unwrap()).unwrap();
        change(&mut restored, 0, "budget", 1, None).unwrap();
        backup::restore(&mut restored, &path, &|_, _| Ok(())).unwrap();
        assert_eq!(usage(&restored).unwrap(), (before.0, 1));
        assert_eq!(file(&restored, 1, 1).unwrap().1.len(), previews::PDF_BYTES);
        assert!(capture(
            &mut restored,
            json!({"url":"new.example","reader":"A new copy."})
        )
        .unwrap_err()
        .contains("storage is full"));
    }

    #[test]
    fn file_ownership_budget_and_archive() {
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        save(&c, json!({"url":"example.org"})).unwrap();
        save(&c, json!({"url":"example.net"})).unwrap();
        let bytes = b"%PDF-1.5\n%%EOF".to_vec();
        assert!(attach(&mut c, 1, b"bad".to_vec()).is_err());
        attach(&mut c, 1, bytes.clone()).unwrap();
        attach(&mut c, 1, bytes.clone()).unwrap();
        assert!(file(&c, 2, 1).is_err());
        let report = change(&mut c, 1, "view", 0, None).unwrap();
        assert_eq!(report["versions"].as_array().unwrap().len(), 1);
        assert!(report["versions"][0].get("file").is_none());
        assert_eq!(
            report["used"],
            s(&report["versions"][0], "text").len() + bytes.len()
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("files.stash");
        backup::export(&c, &path, None, &|_, _| Ok(())).unwrap();
        let mut dest = init(Connection::open_in_memory().unwrap()).unwrap();
        backup::restore(&mut dest, &path, &|_, _| Ok(())).unwrap();
        assert_eq!(file(&dest, 1, 1).unwrap(), ("pdf".into(), bytes));
        change(&mut dest, 1, "remove", 1, None).unwrap();
        assert_eq!(usage(&dest).unwrap().0, 0);
        assert!(file(&dest, 1, 1).is_err());
    }
}
