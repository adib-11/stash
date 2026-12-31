//! Local, self-contained archives. The manifest is the sole list of managed
//! files. We never discover deletion candidates by scanning a directory.
use super::{backup, clean, db, err, fs, json, now, root, s, short, Connection, R, V};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{BufWriter, Read, Seek},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

const INDEX: &str = "snapshots.json";
const DAY: i64 = 86400;
// Lines per list in a native review dialog.
const SHOWN: usize = 6;

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    at: i64,
    count: usize,
    digest: String,
}
impl Entry {
    fn name(&self) -> R<String> {
        if self.digest.len() != 64 || !self.digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid snapshot checksum".into());
        }
        Ok(format!("auto-{}-{}.stash", self.at, &self.digest[..16]))
    }
}

#[derive(Serialize, Deserialize)]
struct Plan {
    days: i64,
    keep: usize,
    entries: Vec<Entry>,
    error: String,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            days: 0,
            keep: 7,
            entries: vec![],
            error: String::new(),
        }
    }
}

fn validate(days: i64, keep: usize) -> R<()> {
    if !matches!(days, 0 | 1 | 7) || !(2..=30).contains(&keep) {
        return Err("Choose off, daily or weekly and keep 2 to 30 copies.".into());
    }
    Ok(())
}

struct SnapshotLock(File);

impl Drop for SnapshotLock {
    fn drop(&mut self) {
        // A concurrent process launch can briefly duplicate this descriptor.
        // Release the lock now instead of waiting for every copy to close.
        if let Err(e) = self.0.unlock() {
            eprintln!("Could not unlock snapshots: {e}");
        }
    }
}

fn lock(dir: &Path) -> R<SnapshotLock> {
    fs::create_dir_all(dir).map_err(err)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("snapshots.lock"))
        .map_err(err)?;
    file.try_lock()
        .map_err(|_| "Snapshot task busy. Try again shortly.".to_owned())?;
    Ok(SnapshotLock(file))
}

fn load(dir: &Path) -> R<Plan> {
    let path = dir.join(INDEX);
    if !path.try_exists().map_err(err)? {
        return Ok(Plan::default());
    }
    let plan: Plan = serde_json::from_reader(File::open(path).map_err(err)?).map_err(err)?;
    validate(plan.days, plan.keep)?;
    for entry in &plan.entries {
        entry.name()?;
    }
    Ok(plan)
}

fn persist(dir: &Path, plan: &Plan) -> R<()> {
    let mut tmp = NamedTempFile::new_in(dir).map_err(err)?;
    serde_json::to_writer(&mut tmp, plan).map_err(err)?;
    tmp.as_file().sync_all().map_err(err)?;
    tmp.persist(dir.join(INDEX)).map_err(err)?;
    Ok(())
}

fn folder(dir: &Path) -> R<PathBuf> {
    let path = dir.join("snapshots");
    fs::create_dir_all(&path).map_err(err)?;
    if !fs::symlink_metadata(&path).map_err(err)?.is_dir() {
        return Err("Snapshot folder must be a local directory.".into());
    }
    Ok(path)
}

fn hash(file: &mut File) -> R<String> {
    file.rewind().map_err(err)?;
    let mut digest = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    file.rewind().map_err(err)?;
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn verified(path: &Path, entry: &Entry) -> R<File> {
    if !fs::symlink_metadata(path).map_err(err)?.is_file() {
        return Err("Expected a regular snapshot file.".into());
    }
    let mut file = File::open(path).map_err(err)?;
    if hash(&mut file)? != entry.digest {
        return Err("Snapshot contents have changed.".into());
    }
    Ok(file)
}

pub fn managed(dir: &Path, name: &str) -> R<File> {
    let _guard = lock(dir)?;
    let plan = load(dir)?;
    let entry = plan
        .entries
        .iter()
        .find(|e| e.name().as_deref() == Ok(name))
        .ok_or("Unknown snapshot")?;
    verified(&folder(dir)?.join(entry.name()?), entry)
}

fn due(dir: &Path, plan: &Plan, at: i64) -> bool {
    plan.days > 0
        && plan.entries.first().is_none_or(|latest| {
            at.saturating_sub(latest.at) >= plan.days * DAY
                || latest
                    .name()
                    .is_ok_and(|name| !dir.join("snapshots").join(name).is_file())
        })
}

// All fallible writes happen before pruning. A crash can strand an
// unlisted file, which is deliberately left alone on later runs.
fn rotate(
    dir: &Path,
    c: &Connection,
    plan: &mut Plan,
    at: i64,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<()> {
    let dest = folder(dir)?;
    let mut tmp = NamedTempFile::new_in(&dest).map_err(err)?;
    let count = backup::encode(c, BufWriter::new(tmp.as_file_mut()), progress)?;
    tmp.as_file().sync_all().map_err(err)?;
    // Verify both the compressed stream and the record checksum on disk.
    tmp.as_file_mut().rewind().map_err(err)?;
    backup::visit(|_| Ok(()), tmp.as_file_mut(), progress)?;
    let entry = Entry {
        at,
        count,
        digest: hash(tmp.as_file_mut())?,
    };
    tmp.persist_noclobber(dest.join(entry.name()?))
        .map_err(err)?;
    let mut next = Plan {
        days: plan.days,
        keep: plan.keep,
        entries: vec![entry],
        error: String::new(),
    };
    // A missing or replaced newest file must not cause the previous
    // good copy to be pruned. Verify the first retained predecessor.
    let mut expired = Vec::new();
    for old in &plan.entries {
        let path = dest.join(old.name()?);
        if next.entries.len() >= plan.keep {
            expired.push(old);
        } else if next.entries.len() > 1 || verified(&path, old).is_ok() {
            next.entries.push(old.clone());
        } else {
            next.error = "A missing or changed copy was skipped.".into();
        }
    }
    persist(dir, &next)?;
    for old in expired {
        let path = dest.join(old.name()?);
        if verified(&path, old).is_ok() {
            if let Err(e) = fs::remove_file(&path) {
                next.error = format!("An old copy was kept: {e}");
            }
        } else if path.exists() {
            next.error = "A changed or unreadable file was left untouched.".into();
        }
    }
    *plan = next;
    if !plan.error.is_empty() {
        persist(dir, plan)?;
    }
    Ok(())
}

fn tick(dir: &Path) -> R<()> {
    if !dir.join(INDEX).try_exists().map_err(err)? {
        return Ok(());
    }
    let _guard = lock(dir)?;
    let mut plan = load(dir)?;
    let at = now();
    if !due(dir, &plan, at) {
        return Ok(());
    }
    let _transfer = backup::Transfer::begin()?;
    let result = db().and_then(|c| rotate(dir, &c, &mut plan, at, &|_, _| Ok(())));
    if let Err(message) = &result {
        plan.error = message.clone();
        persist(dir, &plan)?;
    }
    result
}

pub fn worker() {
    loop {
        if let Err(e) = tick(&root()) {
            eprintln!("Scheduled backup: {e}");
        }
        std::thread::sleep(Duration::from_secs(15 * 60));
    }
}

#[tauri::command]
pub async fn snapshot_settings(schedule: Option<(i64, usize)>) -> R<V> {
    tauri::async_runtime::spawn_blocking(move || settings(&root(), schedule))
        .await
        .map_err(err)?
}

fn settings(dir: &Path, schedule: Option<(i64, usize)>) -> R<V> {
    let _guard = lock(dir)?;
    let mut plan = load(dir)?;
    if let Some((days, keep)) = schedule {
        validate(days, keep)?;
        plan.days = days;
        plan.keep = keep;
        persist(dir, &plan)?;
    }
    let entries = plan
        .entries
        .iter()
        .map(|entry| {
            let name = entry.name()?;
            let present = dir.join("snapshots").join(&name).is_file();
            Ok(json!({"name":name,"at":entry.at,"count":entry.count,"present":present}))
        })
        .collect::<R<Vec<V>>>()?;
    let next = if plan.days == 0 {
        None
    } else if due(dir, &plan, now()) {
        Some(now())
    } else {
        plan.entries
            .first()
            .map(|e| e.at.saturating_add(plan.days * DAY))
    };
    Ok(
        json!({"days":plan.days,"keep":plan.keep,"error":plan.error,"entries":entries,"next":next,"folder":dir.join("snapshots")}),
    )
}

const COMPARED: [&str; 8] = [
    "title",
    "notes",
    "tags",
    "collection",
    "description",
    "favorite",
    "highlights",
    "developer",
];

#[derive(Default, Debug, PartialEq)]
struct Preview {
    new: usize,
    duplicates: usize,
    conflicts: usize,
    invalid: usize,
    organization: usize,
    folders: std::collections::BTreeSet<String>,
    examples: Vec<String>,
    seen: std::collections::HashSet<[u8; 32]>,
}

impl Preview {
    /// Mirrors Report::add without writing.
    fn add(&mut self, c: &Connection, item: &V, compared: &[&str]) -> R<()> {
        if let Some(saved) = item["organization"].as_object() {
            self.organization += saved
                .values()
                .filter_map(|v| v.as_array().map(Vec::len))
                .sum::<usize>();
            return Ok(());
        }
        let Ok(url) = clean(s(item, "url")) else {
            self.invalid += 1;
            return Ok(());
        };
        let folder = s(item, "collection").trim();
        let place = |name: &str| match name.trim() {
            "" => "no collection".to_owned(),
            name => short(name, 80),
        };
        let mut example = |reason: String| {
            if self.examples.len() < SHOWN {
                self.examples
                    .push(format!("{}: {reason}", short(url.as_str(), 80)));
            }
        };
        if !self
            .seen
            .insert(Sha256::digest(url.as_str().as_bytes()).into())
        {
            self.duplicates += 1;
            example(format!("repeated in this file, skips {}", place(folder)));
            return Ok(());
        }
        let existing: Option<String> = c
            .prepare_cached("SELECT data FROM links WHERE url=?")
            .map_err(err)?
            .query_row([url.as_str()], |row| row.get(0))
            .optional()
            .map_err(err)?;
        let Some(raw) = existing else {
            self.new += 1;
            if !folder.is_empty() {
                self.folders.insert(folder.into());
            }
            return Ok(());
        };
        self.duplicates += 1;
        let live: V = serde_json::from_str(&raw).map_err(err)?;
        self.conflicts += usize::from(compared.iter().any(|key| live[*key] != item[*key]));
        example(format!("stays in {}", place(s(&live, "collection"))));
        Ok(())
    }

    fn message(&self) -> String {
        let mut text = format!(
            "{} new links, {} duplicate URLs ({} with different fields), {} invalid URLs.",
            self.new, self.duplicates, self.conflicts, self.invalid
        );
        if self.organization > 0 {
            text += &format!(
                "\n{} project positions and smart collections.",
                self.organization
            );
        }
        let folders: Vec<_> = self.folders.iter().map(|f| short(f, 80)).collect();
        for (title, rows, total) in [
            ("Collections for new links", &folders, folders.len()),
            ("Duplicates", &self.examples, self.duplicates),
        ] {
            if !rows.is_empty() {
                let shown = &rows[..rows.len().min(SHOWN)];
                text += &format!("\n\n{title}:\n{}", shown.join("\n"));
                if total > shown.len() {
                    text += &format!("\nand {} more", total - shown.len());
                }
            }
        }
        if self.duplicates > 0 {
            text.push_str("\n\nBoth options add missing links. Fill blanks also copies titles and notes into empty fields on duplicates, including repeats in this file. Existing values and collections stay unchanged.");
        } else {
            text.push_str("\n\nAdd missing links?");
        }
        text
    }

    fn confirm(&self, title: &str) -> Option<backup::Report> {
        use rfd::{MessageButtons, MessageDialog, MessageDialogResult as Choice};
        let dialog = MessageDialog::new()
            .set_title(title)
            .set_description(self.message());
        if self.duplicates == 0 {
            return (dialog.set_buttons(MessageButtons::YesNo).show() == Choice::Yes)
                .then(backup::Report::default);
        }
        let keep = "Add missing only";
        let fill = "Fill blanks";
        let buttons = MessageButtons::YesNoCancelCustom(keep.into(), fill.into(), "Cancel".into());
        match dialog.set_buttons(buttons).show() {
            Choice::Custom(choice) if choice == keep => Some(backup::Report::default()),
            Choice::Custom(choice) if choice == fill => Some(backup::Report::filling_blanks()),
            _ => None,
        }
    }
}

fn preview(
    c: &Connection,
    source: impl Read,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<Preview> {
    let mut stats = Preview::default();
    backup::visit(|item| stats.add(c, &item, &COMPARED), source, progress)?;
    Ok(stats)
}

fn preview_items(c: &Connection, items: &[V], backup: bool) -> R<Preview> {
    // Browser files only carry a title and a folder path.
    let compared = if backup {
        &COMPARED[..]
    } else {
        &["title", "collection"]
    };
    let mut stats = Preview::default();
    for item in items {
        stats.add(c, item, compared)?;
    }
    Ok(stats)
}

pub fn confirm_import(c: &Connection, items: &[V], backup: bool) -> R<Option<backup::Report>> {
    Ok(preview_items(c, items, backup)?.confirm("Review import"))
}

pub fn review(
    c: &mut Connection,
    mut file: File,
    passphrase: Option<age::secrecy::SecretString>,
    progress: &impl Fn(usize, usize) -> R<()>,
) -> R<String> {
    let stats = preview(
        c,
        backup::archive(&mut file, passphrase.as_ref())?,
        progress,
    )?;
    let Some(report) = stats.confirm("Review backup") else {
        return Ok(String::new());
    };
    file.rewind().map_err(err)?;
    backup::decode_with(
        c,
        backup::archive(file, passphrase.as_ref())?,
        progress,
        report,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{init, save};

    fn library() -> Connection {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        save(&c, json!({"url":"example.org","notes":"original"})).unwrap();
        c
    }
    fn ok(_: usize, _: usize) -> R<()> {
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn duplicate_descriptor_does_not_extend_snapshot_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let guard = lock(tmp.path()).unwrap();
        let duplicate = guard.0.try_clone().unwrap();
        assert!(lock(tmp.path()).is_err());
        drop(guard);
        let _next = lock(tmp.path()).unwrap();
        drop(duplicate);
        assert!(lock(tmp.path()).is_err());
    }

    #[test]
    fn opt_in_restart_and_rotation() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert!(!due(dir, &load(dir).unwrap(), 0));
        assert!(settings(dir, Some((1, 0))).is_err());
        assert!(settings(dir, Some((2, 7))).is_err());
        settings(dir, Some((7, 2))).unwrap();
        let mut plan = load(dir).unwrap();
        assert!(due(dir, &plan, 0));
        let c = library();
        rotate(dir, &c, &mut plan, 1, &ok).unwrap();
        assert!(!due(dir, &plan, 7 * DAY));
        assert!(due(dir, &plan, 7 * DAY + 1));
        let dest = folder(dir).unwrap();
        let first = dest.join(plan.entries[0].name().unwrap());
        let other = dest.join("auto-1-0000000000000000.stash");
        fs::write(&other, b"personal export").unwrap();
        rotate(dir, &c, &mut plan, 7 * DAY + 1, &ok).unwrap();
        assert!(first.exists());
        rotate(dir, &c, &mut plan, 14 * DAY + 1, &ok).unwrap();
        assert!(!first.exists());
        assert_eq!(fs::read(&other).unwrap(), b"personal export");
        assert_eq!(load(dir).unwrap().entries.len(), 2);
        assert!(managed(dir, "../snapshots.json").is_err());
        managed(dir, &plan.entries[0].name().unwrap()).unwrap();
        settings(dir, Some((0, 2))).unwrap();
        let plan = load(dir).unwrap();
        assert!(!due(dir, &plan, 40 * DAY));
        assert_eq!(plan.entries.len(), 2);
    }

    #[test]
    fn interrupted_and_changed_files_preserve_good_predecessor() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let c = library();
        let mut plan = Plan {
            days: 1,
            keep: 2,
            ..Default::default()
        };
        rotate(dir, &c, &mut plan, 1, &ok).unwrap();
        let first = plan.entries[0].name().unwrap();
        assert!(rotate(dir, &c, &mut plan, 2, &|_, _| Err("cancelled".into())).is_err());
        assert_eq!(load(dir).unwrap().entries[0].name().unwrap(), first);
        rotate(dir, &c, &mut plan, 3, &ok).unwrap();
        let path = folder(dir).unwrap().join(plan.entries[0].name().unwrap());
        fs::rename(&path, path.with_extension("moved")).unwrap();
        assert!(due(dir, &plan, 4));
        fs::write(&path, b"independent file").unwrap();
        assert!(managed(dir, &plan.entries[0].name().unwrap()).is_err());
        rotate(dir, &c, &mut plan, 4, &ok).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"independent file");
        managed(dir, &first).unwrap();
    }

    #[test]
    fn preview_is_read_only_and_checks_integrity() {
        let c = library();
        save(&c, json!({"url":"new.example.org"})).unwrap();
        save(&c, json!({"url":"invalid.example.org"})).unwrap();
        c.execute(
            "UPDATE links SET data=json_set(data,'$.url','bad url') WHERE id=3",
            [],
        )
        .unwrap();
        let mut bytes = vec![];
        backup::encode(&c, &mut bytes, &ok).unwrap();
        let mut dest = library();
        dest.execute(
            "UPDATE links SET data=json_set(data,'$.notes','keep me')",
            [],
        )
        .unwrap();
        let stats = preview(&dest, bytes.as_slice(), &ok).unwrap();
        assert_eq!(
            (stats.new, stats.duplicates, stats.conflicts, stats.invalid),
            (1, 1, 1, 1)
        );
        assert!(crate::read(&dest, 2).is_err());
        assert!(preview(&dest, &bytes[..bytes.len() - 1], &ok).is_err());
        let report = backup::decode(&mut dest, bytes.as_slice(), &ok).unwrap();
        assert_eq!(report, "1 saved · 1 duplicates · 1 invalid");
        assert_eq!(crate::read(&dest, 1).unwrap()["notes"], "keep me");
    }

    #[test]
    fn fill_only_missing_fields_and_roll_back_on_cancellation() {
        let mut c = library();
        let item =
            json!({"url":"example.org","title":"বাংলা","notes":"Replace","collection":"Shared"});
        {
            let tx = c.transaction().unwrap();
            let mut report = backup::Report::filling_blanks();
            report.add(&tx, item.clone(), true).unwrap();
            let row = crate::read(&tx, 1).unwrap();
            assert_eq!(row["notes"], "original");
            assert_eq!(row["title"], "বাংলা");
            assert_ne!(row["collection"], "Shared");
            assert!(report.message().contains("1 duplicate records updated"));
            tx.rollback().unwrap();
        }
        assert_ne!(crate::read(&c, 1).unwrap()["title"], "বাংলা");
        backup::Report::default().add(&c, item, true).unwrap();
        assert_ne!(crate::read(&c, 1).unwrap()["title"], "বাংলা");
    }

    #[test]
    fn import_review_matches_the_import() {
        let c = library();
        save(
            &c,
            json!({"url":"one.org","title":"First","collection":"Mine"}),
        )
        .unwrap();
        let items = crate::browser_bookmarks(
            "<DL><DT><H3>Work</H3><DL><DT><H3>Reading</H3><DL>
            <DT><A HREF='https://one.org'>First</A><DT><A HREF='https://two.org'>Second</A></DL></DL>
            <DT><H3>Home</H3><DL><DT><H3>Reading</H3><DL>
            <DT><A HREF='https://two.org'>Second</A><DT><A HREF='https://three.org'>Third</A>
            <DT><A HREF='javascript:void(0)'>Script</A></DL></DL></DL>",
        );
        let stats = preview_items(&c, &items, false).unwrap();
        assert_eq!(
            (stats.new, stats.duplicates, stats.conflicts, stats.invalid),
            (2, 2, 1, 1)
        );
        let text = stats.message();
        for line in [
            "Home / Reading\nWork / Reading",
            "https://one.org/: stays in Mine",
            "https://two.org/: repeated in this file, skips Home / Reading",
        ] {
            assert!(text.contains(line), "{text}");
        }
        assert!(crate::read(&c, 3).is_err());
        let mut report = backup::Report::default();
        for item in items {
            report.add(&c, item, false).unwrap();
        }
        assert_eq!(report.message(), "2 saved · 2 duplicates · 1 invalid");
        assert_eq!(crate::read(&c, 2).unwrap()["collection"], "Mine");
        assert_eq!(crate::read(&c, 3).unwrap()["collection"], "Work / Reading");
    }
}
