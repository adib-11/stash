//! Private entries never enter SQLite, reconciliation queues or integration APIs.
//! The temporary file and the revision both operate on ciphertext only.
use crate::{backup, err, platform, root, R};
use age::secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const NAME: &str = "private-collections.age";
const LIMIT: usize = 8 * 1024 * 1024;
const CONFLICT: &str = "Private collections changed. Lock and reopen them before saving.";
const INVALID: &str = "Incorrect passphrase or damaged private collections.";
const LARGE: &str = "Private collections exceed the 8 MiB limit.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    collection: String,
    title: String,
    url: String,
    notes: String,
}

#[derive(Serialize)]
pub struct Opened {
    revision: String,
    items: Vec<Entry>,
}

fn secret(value: String) -> R<SecretString> {
    let passphrase = SecretString::from(value);
    let text = passphrase.expose_secret();
    if text.trim().chars().count() < 12 || text.chars().count() > 1024 {
        return Err("Use a passphrase of 12 to 1,024 characters.".into());
    }
    Ok(passphrase)
}

fn validate(items: &[Entry]) -> R<()> {
    if items.len() > 5000 {
        return Err("Keep up to 5,000 private links.".into());
    }
    let mut total = 0;
    for item in items {
        total += item.collection.len() + item.title.len() + item.url.len() + item.notes.len();
        if total > LIMIT {
            return Err(LARGE.into());
        }
        if item.collection.trim().is_empty()
            || item.collection.chars().count() > 120
            || item.title.chars().count() > 512
            || item.notes.chars().count() > 16384
        {
            return Err("Enter a collection name of up to 120 characters, a title up to 512 and notes up to 16,384.".into());
        }
        if item.url.chars().count() > 4096
            || !url::Url::parse(&item.url)
                .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
        {
            return Err("Use an HTTP or HTTPS URL of up to 4,096 characters.".into());
        }
    }
    Ok(())
}

fn exists(path: &Path) -> R<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err("Private collections require a local file without symbolic links.".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(err(e)),
    }
}

fn lock(dir: &Path) -> R<File> {
    platform::check_library_mount()?;
    if !platform::portable() {
        fs::create_dir_all(dir).map_err(err)?;
    }
    let path = dir.join("private-collections.lock");
    exists(&path)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(err)?;
    file.try_lock()
        .map_err(|_| "Private collections are busy. Try again shortly.")?;
    Ok(file)
}

fn ciphertext(path: &Path) -> R<Vec<u8>> {
    // Allow for age framing and authentication tags.
    let max = LIMIT + 65536;
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(err)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() > max {
        return Err(LARGE.into());
    }
    Ok(bytes)
}

fn revision(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn decode(bytes: &[u8], key: &SecretString) -> R<Vec<Entry>> {
    let mut plain = Vec::new();
    backup::archive(bytes, Some(key))
        .map_err(|_| INVALID)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut plain)
        .map_err(|_| INVALID)?;
    if plain.len() > LIMIT {
        return Err(LARGE.into());
    }
    let items: Vec<Entry> = serde_json::from_slice(&plain).map_err(|_| INVALID)?;
    validate(&items)?;
    Ok(items)
}

fn open(dir: &Path, key: SecretString) -> R<Opened> {
    let _guard = lock(dir)?;
    let path = dir.join(NAME);
    if !exists(&path)? {
        return Err("Private collections file is missing.".into());
    }
    let bytes = ciphertext(&path)?;
    Ok(Opened {
        revision: revision(&bytes),
        items: decode(&bytes, &key)?,
    })
}

fn save(dir: &Path, key: SecretString, expected: &str, items: &[Entry]) -> R<String> {
    validate(items)?;
    let _guard = lock(dir)?;
    let path = dir.join(NAME);
    if exists(&path)? {
        if expected.is_empty() {
            return Err(CONFLICT.into());
        }
        let bytes = ciphertext(&path)?;
        if revision(&bytes) != expected {
            return Err(CONFLICT.into());
        }
        // A stale revision or a mistyped passphrase must never replace the file.
        decode(&bytes, &key)?;
    } else if !expected.is_empty() {
        return Err(CONFLICT.into());
    }
    let plain = serde_json::to_vec(items).map_err(err)?;
    if plain.len() > LIMIT {
        return Err(LARGE.into());
    }
    let mut tmp = NamedTempFile::new_in(dir).map_err(err)?;
    let mut output = backup::encryptor(key)?
        .wrap_output(tmp.as_file_mut())
        .map_err(err)?;
    output.write_all(&plain).map_err(err)?;
    output.finish().map_err(err)?.sync_all().map_err(err)?;
    let next = revision(&ciphertext(tmp.path())?);
    platform::check_library_mount()?;
    if expected.is_empty() {
        tmp.persist_noclobber(path).map_err(err)?;
    } else {
        if !exists(&path)? || revision(&ciphertext(&path)?) != expected {
            return Err(CONFLICT.into());
        }
        tmp.persist(path).map_err(err)?;
    }
    #[cfg(unix)]
    File::open(dir).and_then(|d| d.sync_all()).map_err(err)?;
    Ok(next)
}

#[tauri::command]
pub fn private_status() -> R<bool> {
    platform::check_library_mount()?;
    exists(&root().join(NAME))
}

#[tauri::command]
pub async fn private_open(passphrase: String) -> R<Opened> {
    let key = secret(passphrase)?;
    tauri::async_runtime::spawn_blocking(move || open(&root(), key))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn private_save(passphrase: String, revision: String, items: Vec<Entry>) -> R<String> {
    let key = secret(passphrase)?;
    tauri::async_runtime::spawn_blocking(move || save(&root(), key, &revision, &items))
        .await
        .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        Entry {
            collection: "Personal".into(),
            title: "Private item".into(),
            url: "https://example.org/hidden".into(),
            notes: "synthetic private note".into(),
        }
    }

    // Synthetic file created on Apple Silicon. Read the same bytes on every CI host.
    #[test]
    fn recover_mac_private_collection_on_another_device() {
        let recovered = tempfile::tempdir().unwrap();
        fs::write(
            recovered.path().join(NAME),
            include_bytes!("../../tests/private-mac.age"),
        )
        .unwrap();
        let loaded = open(
            recovered.path(),
            secret("synthetic passphrase".to_owned()).unwrap(),
        )
        .unwrap();
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].url, entry().url);
        assert_eq!(loaded.items[0].notes, entry().notes);
        assert!(!recovered.path().join("library.sqlite").exists());
    }

    #[test]
    fn validation() {
        assert!(secret("  short phrase  ".to_owned()).is_ok());
        assert!(secret("  too short  ".to_owned()).is_err());
        assert!(secret("a".repeat(1025)).is_err());
        for item in [
            Entry {
                url: "file:///test".into(),
                ..entry()
            },
            Entry {
                collection: " ".into(),
                ..entry()
            },
            Entry {
                notes: "x".repeat(16385),
                ..entry()
            },
        ] {
            assert!(validate(&[item]).is_err());
        }
    }

    #[test]
    fn encrypted_roundtrip_conflicts_and_recovery() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let path = dir.join(NAME);
        let key = || secret("synthetic passphrase".to_owned()).unwrap();
        assert!(!exists(&path).unwrap());
        assert!(save(dir, key(), "stale", &[]).is_err());
        let first = save(dir, key(), "", &[entry()]).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"age-encryption.org/v1"));
        assert!(!String::from_utf8_lossy(&bytes).contains("synthetic private note"));
        let loaded = open(dir, key()).unwrap();
        assert_eq!(loaded.revision, first);
        assert_eq!(loaded.items[0].notes, entry().notes);
        assert!(save(dir, key(), "", &[]).is_err());
        assert!(save(
            dir,
            secret("incorrect passphrase".into()).unwrap(),
            &first,
            &[]
        )
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let second = save(dir, key(), &first, &[]).unwrap();
        assert_ne!(first, second);
        assert!(save(dir, key(), &first, &[entry()]).is_err());
        assert!(open(dir, key()).unwrap().items.is_empty());
        fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        assert!(open(dir, key()).is_err());
        assert!(!dir.join("library.sqlite").exists());
    }
}
