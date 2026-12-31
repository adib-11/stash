use super::{default_root, err, json, Connection, R, V};
use rusqlite::OpenFlags;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[cfg(target_os = "macos")]
pub(crate) mod locking;
#[cfg(target_os = "macos")]
mod protection;

const LOCATION: &str = "local.adib.stash-location.json";
const LOCK: &str = "local.adib.stash-location.lock";

pub(super) struct Location {
    pub path: PathBuf,
    pub portable: bool,
    #[cfg(target_os = "macos")]
    protection: Option<protection::Volume>,
    // Closing the process releases the lock, including after a crash.
    _lock: File,
}

#[cfg(all(target_os = "macos", not(test)))]
impl Location {
    pub fn protected_id(&self) -> R<&str> {
        self.protection
            .as_ref()
            .map(|v| v.id.as_str())
            .ok_or_else(|| "Select a protected library first.".into())
    }

    pub fn protected(&self) -> bool {
        self.protection.is_some()
    }

    pub fn check_mount(&self) -> R<()> {
        if let Some(protection) = &self.protection {
            protection.check_path(&self.path)?;
        }
        Ok(())
    }
}

static ACTIVE: OnceLock<Location> = OnceLock::new();

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Selection {
    Portable(PathBuf),
    Protected { path: PathBuf, volume: String },
}

impl Selection {
    fn path(&self) -> &Path {
        match self {
            Self::Portable(path) | Self::Protected { path, .. } => path,
        }
    }

    fn volume(&self) -> Option<&str> {
        match self {
            Self::Portable(_) => None,
            Self::Protected { volume, .. } => Some(volume),
        }
    }
}

#[cfg(not(test))]
pub(super) fn active() -> &'static Location {
    ACTIVE.get().expect("Library location must be initialized")
}

pub fn prepare_root() -> R<()> {
    let location = open(&default_root()?)?;
    ACTIVE
        .set(location)
        .map_err(|_| "Library location already initialized".into())
}

fn lock(config: &Path) -> R<File> {
    fs::create_dir_all(config).map_err(err)?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(config.join(LOCK))
        .map_err(err)
}

fn selection(config: &Path) -> R<Option<Selection>> {
    match fs::read(config.join(LOCATION)) {
        Ok(bytes) => {
            let value: Selection = serde_json::from_slice(&bytes)
                .map_err(|_| "Invalid Stash library location. Run `stash --cli library-location --write --default` to reset it.")?;
            if !value.path().is_absolute() {
                return Err("The saved Stash library location must be an absolute path.".into());
            }
            Ok(Some(value))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(err(error)),
    }
}

fn open(default: &Path) -> R<Location> {
    let config = default.parent().ok_or("Missing Stash data directory")?;
    let file = lock(config)?;
    file.try_lock_shared()
        .map_err(|_| "Stash is changing its library location. Try again shortly.")?;
    let selected = selection(config)?;
    let portable = selected.is_some();
    let path = selected
        .as_ref()
        .map_or(default, Selection::path)
        .to_owned();
    let volume = selected.as_ref().and_then(Selection::volume);
    #[cfg(target_os = "macos")]
    let protection = volume
        .map(|id| protection::Volume::resume(&path, id))
        .transpose()?;
    #[cfg(not(target_os = "macos"))]
    if volume.is_some() {
        return Err("This protected library location requires macOS.".into());
    }
    if portable && !database_available(&path) {
        return Err(format!(
            "Stash cannot open its library at {}. Reconnect the drive or use `stash --cli library-location --write --default` to return to the default location.",
            path.display()
        ));
    }
    Ok(Location {
        path,
        portable,
        #[cfg(target_os = "macos")]
        protection,
        _lock: file,
    })
}

fn database_available(path: &Path) -> bool {
    fs::metadata(path.join("library.sqlite")).is_ok_and(|m| m.is_file() && m.len() >= 100)
}

pub fn location_command(target: Option<&OsStr>, protected: bool) -> R<V> {
    let default = default_root()?;
    let config = default.parent().ok_or("Missing Stash data directory")?;
    if let Some(target) = target {
        change(
            config,
            &default,
            (target != "--default").then(|| Path::new(target)),
            protected,
        )?;
    }
    let selected = selection(config)?;
    let portable = selected.is_some();
    let path = selected.as_ref().map_or(default.as_path(), Selection::path);
    let volume = selected.as_ref().and_then(Selection::volume);
    let available = database_available(path) && protected_available(path, volume);
    Ok(json!({"path":path,"portable":portable,"protected":volume.is_some(),"available":available}))
}

fn protected_available(path: &Path, volume: Option<&str>) -> bool {
    #[cfg(target_os = "macos")]
    return volume.is_none_or(|id| protection::Volume::resume(path, id).is_ok());
    #[cfg(not(target_os = "macos"))]
    return {
        let _ = path;
        volume.is_none()
    };
}

fn change(config: &Path, default: &Path, target: Option<&Path>, protected: bool) -> R<()> {
    if protected && target.is_none() {
        return Err("Choose a library on an encrypted APFS volume.".into());
    }
    let file = lock(config)?;
    file.try_lock().map_err(|_| {
        "Quit Stash and close its CLI, MCP and browser extension connections before changing the library location."
    })?;
    let Some(path) = target else {
        return match fs::remove_file(config.join(LOCATION)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(err(error)),
        };
    };
    if !path.is_absolute() {
        return Err("Use an absolute path to the copied Stash library directory.".into());
    }
    let resolved = path.canonicalize().map_err(err)?;
    if resolved.starts_with(
        default
            .canonicalize()
            .unwrap_or_else(|_| default.to_owned()),
    ) {
        return Err("Select a folder outside the default Stash library directory.".into());
    }
    if !database_available(&resolved) {
        return Err(
            "Copy the entire Stash data directory before selecting its new location.".into(),
        );
    }
    #[cfg(target_os = "macos")]
    let volume = protected
        .then(|| protection::Volume::enroll(&resolved))
        .transpose()?;
    #[cfg(not(target_os = "macos"))]
    if protected {
        return Err("Selecting a protected APFS volume requires macOS.".into());
    }
    let c = Connection::open_with_flags(
        resolved.join("library.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(err)?;
    if protected {
        c.pragma_update(None, "temp_store", "MEMORY").map_err(err)?;
    }
    // Early Stash releases had the links table before they set user_version.
    crate::schema_version(&c)?;
    if !c.table_exists(None, "links").map_err(err)?
        || c.prepare("SELECT id,url,data,thumb,vec,stage FROM links LIMIT 0")
            .is_err()
    {
        return Err("This directory does not contain an initialized Stash library.".into());
    }
    crate::library::register_search(&c)?;
    crate::enrichment::register(&c)?;
    let check: String = c
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(err)?;
    if check != "ok" {
        return Err("The copied library failed SQLite’s integrity check. Copy the closed library again or restore a verified backup.".into());
    }
    crate::pictures::check_copy(&c)?;
    let setting = Selection::Portable(path.to_owned());
    // Keep the supplied absolute path on Windows, where canonicalize returns a verbatim path.
    #[cfg(target_os = "macos")]
    let setting = match volume {
        Some(volume) => Selection::Protected {
            path: resolved,
            volume: volume.id,
        },
        None => setting,
    };
    let mut tmp = tempfile::NamedTempFile::new_in(config).map_err(err)?;
    serde_json::to_writer(tmp.as_file_mut(), &setting).map_err(err)?;
    tmp.as_file_mut().flush().map_err(err)?;
    tmp.as_file().sync_all().map_err(err)?;
    tmp.persist(config.join(LOCATION)).map_err(err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_protected_copy_does_not_fall_back_to_an_existing_default_library() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("default");
        fs::create_dir(&default).unwrap();
        let connection =
            crate::init(Connection::open(default.join("library.sqlite")).unwrap()).unwrap();
        crate::save(&connection, json!({"url":"https://example.org/default"})).unwrap();
        let path = dir.path().join("unavailable volume").join("Stash");
        fs::write(
            dir.path().join(LOCATION),
            serde_json::to_vec(&Selection::Protected {
                path,
                volume: "original volume".into(),
            })
            .unwrap(),
        )
        .unwrap();
        assert!(open(&default).is_err());
        change(dir.path(), &default, None, false).unwrap();
        let open = open(&default).unwrap();
        assert_eq!(open.path, default);
        #[cfg(target_os = "macos")]
        assert!(open.protection.is_none());
    }

    #[test]
    fn unversioned_stash_copy_can_be_selected_and_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path();
        let target = config.join("old library");
        fs::create_dir(&target).unwrap();
        let path = target.join("library.sqlite");
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE links(id INTEGER PRIMARY KEY AUTOINCREMENT,url TEXT UNIQUE,data TEXT,thumb TEXT DEFAULT '',vec TEXT DEFAULT '',stage INTEGER DEFAULT 0);
                 INSERT INTO links(url,data) VALUES('https://example.org/legacy','{\"title\":\"Legacy bookmark\",\"url\":\"https://example.org/legacy\"}');",
            )
            .unwrap();
        let default = config.join("default");
        change(config, &default, Some(&target), false).unwrap();
        let active = open(&default).unwrap();
        assert_eq!(active.path, target);
        let c = crate::init(Connection::open(path).unwrap()).unwrap();
        assert_eq!(
            crate::library::cli_search(&c, "legacy", 10).unwrap()["total"],
            1
        );
    }

    #[test]
    fn location_switch_keeps_the_previous_library_after_a_failed_copy() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path();
        let default = config.join("default");
        let target = config.join("portable library");
        fs::create_dir(&target).unwrap();
        assert!(change(config, &default, Some(&target), false).is_err());
        assert_eq!(open(&default).unwrap().path, default);

        let c = crate::init(Connection::open(target.join("library.sqlite")).unwrap()).unwrap();
        crate::save(&c, json!({"url":"https://example.org"})).unwrap();
        let hash = "a".repeat(64);
        let marker = format!("pic:{hash}");
        c.execute("UPDATE links SET thumb=?", [&marker]).unwrap();
        c.execute("INSERT INTO picture_files VALUES(?,8,0)", [&marker])
            .unwrap();
        drop(c);
        assert!(change(config, &default, Some(&target), false)
            .unwrap_err()
            .contains("incomplete previews"));
        let pictures = target.join("library.pictures");
        fs::create_dir(&pictures).unwrap();
        fs::write(pictures.join(format!("{hash}.jpgpack")), [0; 8]).unwrap();
        let current = open(&default).unwrap();
        assert!(change(config, &default, Some(&target), false).is_err());
        drop(current);

        change(config, &default, Some(&target), false).unwrap();
        assert!(change(
            config,
            &default,
            Some(&config.join("interrupted copy")),
            false
        )
        .is_err());
        let active = open(&default).unwrap();
        assert!(active.portable);
        assert_eq!(active.path, target);
        let c = Connection::open_with_flags(
            active.path.join("library.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            c.query_row("SELECT url FROM links", [], |row| row.get::<_, String>(0))
                .unwrap(),
            "https://example.org/"
        );
        drop(c);
        drop(active);

        fs::rename(&target, config.join("moved")).unwrap();
        assert!(open(&default).is_err());
        assert!(!default.exists());
        change(config, &default, None, false).unwrap();
        assert_eq!(open(&default).unwrap().path, default);
    }
}
