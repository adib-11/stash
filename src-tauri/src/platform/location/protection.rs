use super::{err, File, Path, R};
use serde::Deserialize;
use std::{fs, os::unix::fs::MetadataExt, process::Command};

const UNAVAILABLE: &str =
    "Unlock and mount the original encrypted APFS volume before opening this Stash library.";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Devices {
    containers: Vec<Container>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Container {
    volumes: Vec<ApfsVolume>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApfsVolume {
    #[serde(rename = "APFSVolumeUUID")]
    id: String,
    device_identifier: String,
    encryption: bool,
    file_vault: bool,
    locked: bool,
    crypto_migration_on: bool,
    roles: Vec<String>,
}

fn encrypted_volume(list: &[u8], device: &str, expected: Option<&str>) -> R<String> {
    let list: Devices = plist::from_bytes(list).map_err(|_| UNAVAILABLE.to_owned())?;
    let volume = list
        .containers
        .into_iter()
        .flat_map(|container| container.volumes)
        .find(|volume| volume.device_identifier == device)
        .ok_or(UNAVAILABLE)?;
    // Include only ordinary data volumes that can be unmounted independently
    // of macOS. FileVault status distinguishes password-based protection
    // from hardware-only encryption on internal Apple storage.
    if !volume.encryption
        || !volume.file_vault
        || volume.locked
        || volume.crypto_migration_on
        || !volume.roles.is_empty()
        || volume.id.is_empty()
        || expected.is_some_and(|id| id != volume.id)
    {
        return Err(UNAVAILABLE.into());
    }
    Ok(volume.id)
}

pub(super) struct Volume {
    pub id: String,
    // An open directory keeps the mounted filesystem in use until Stash exits.
    directory: File,
}

impl Volume {
    pub fn enroll(path: &Path) -> R<Self> {
        let volume = Self::open(path, None).map_err(|e| {
            format!("Select a library on an unlocked, password-encrypted APFS data volume. {e}")
        })?;
        volume.check_tree(path)?;
        Ok(volume)
    }

    pub fn resume(path: &Path, id: &str) -> R<Self> {
        Self::open(path, Some(id))
    }

    fn open(path: &Path, id: Option<&str>) -> R<Self> {
        let directory = File::open(path).map_err(|_| UNAVAILABLE.to_owned())?;
        let device = Command::new("/usr/bin/stat")
            .args(["-f", "%Sd"])
            .arg(path)
            .output()
            .map_err(|_| UNAVAILABLE.to_owned())?;
        let list = Command::new("/usr/sbin/diskutil")
            .args(["apfs", "list", "-plist"])
            .output()
            .map_err(|_| UNAVAILABLE.to_owned())?;
        if !device.status.success() || !list.status.success() {
            return Err(UNAVAILABLE.into());
        }
        let device = String::from_utf8_lossy(&device.stdout);
        let volume = Self {
            id: encrypted_volume(&list.stdout, device.trim(), id)?,
            directory,
        };
        volume.check_path(path)?;
        let db = volume.entry(path.join("library.sqlite").as_path())?;
        if !db.is_file() {
            return Err("The protected library needs a local SQLite database file.".into());
        }
        // Missing siblings are fine. An existing link, separate volume or
        // other special file must not redirect a database write or preview.
        for name in [
            "library.sqlite-wal",
            "library.sqlite-shm",
            "library.sqlite-journal",
            "library.pictures",
            "snapshots",
            "snapshots.json",
            "snapshots.lock",
        ] {
            let file = path.join(name);
            match fs::symlink_metadata(&file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Ok(_) => {
                    volume.entry(&file)?;
                }
                Err(e) => return Err(err(e)),
            }
        }
        Ok(volume)
    }

    pub fn check_path(&self, path: &Path) -> R<()> {
        let opened = self.directory.metadata().map_err(err)?;
        let selected = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE.to_owned())?;
        if !selected.is_dir() || opened.dev() != selected.dev() || opened.ino() != selected.ino() {
            return Err(UNAVAILABLE.into());
        }
        Ok(())
    }

    fn entry(&self, path: &Path) -> R<fs::Metadata> {
        let metadata = fs::symlink_metadata(path).map_err(err)?;
        if (!metadata.is_dir() && !metadata.is_file())
            || self.directory.metadata().map_err(err)?.dev() != metadata.dev()
        {
            return Err("Keep protected library data on its volume without symbolic links.".into());
        }
        Ok(metadata)
    }

    fn check_tree(&self, path: &Path) -> R<()> {
        let mut pending = vec![path.to_owned()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir).map_err(err)? {
                let path = entry.map_err(err)?.path();
                if self.entry(&path)?.is_dir() {
                    pending.push(path);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(
        encryption: bool,
        file_vault: bool,
        locked: bool,
        converting: bool,
        roles: &[&str],
    ) -> Vec<u8> {
        let mut bytes = Vec::new();
        plist::to_writer_xml(
            &mut bytes,
            &crate::json!({"Containers":[{"Volumes":[{
                "APFSVolumeUUID": "chosen-volume",
                "DeviceIdentifier": "disk11s2",
                "Encryption": encryption,
                "FileVault": file_vault,
                "Locked": locked,
                "CryptoMigrationOn": converting,
                "Roles": roles,
            }]}]}),
        )
        .unwrap();
        bytes
    }

    #[test]
    fn matching_volume_must_be_unlocked_and_fully_password_encrypted() {
        let usable = fixture(true, true, false, false, &[]);
        assert_eq!(
            encrypted_volume(&usable, "disk11s2", None).unwrap(),
            "chosen-volume"
        );
        assert!(encrypted_volume(&usable, "disk11s2", Some("chosen-volume")).is_ok());
        assert!(encrypted_volume(&usable, "disk11s2", Some("wrong-volume")).is_err());
        assert!(encrypted_volume(&usable, "disk11s3", None).is_err());
        for unusable in [
            fixture(true, false, false, false, &[]),
            fixture(false, false, false, false, &[]),
            fixture(true, true, true, false, &[]),
            fixture(true, true, false, true, &[]),
            fixture(true, true, false, false, &["Data"]),
            b"invalid property list".to_vec(),
        ] {
            assert!(encrypted_volume(&unusable, "disk11s2", None).is_err());
        }
    }

    #[test]
    fn rejects_symlinked_library_items_and_a_replacement_mount_path() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("original");
        fs::create_dir(&dir).unwrap();
        let volume = Volume {
            id: "original".into(),
            directory: File::open(&dir).unwrap(),
        };
        volume.check_path(&dir).unwrap();
        let copy = tmp.path().join("copied-db");
        fs::write(&copy, b"copied library").unwrap();
        let db = dir.join("library.sqlite");
        std::os::unix::fs::symlink(copy, &db).unwrap();
        assert!(volume.check_tree(&dir).is_err());
        fs::rename(&dir, tmp.path().join("moved")).unwrap();
        fs::create_dir(&dir).unwrap();
        assert!(volume.check_path(&dir).is_err());
    }
}
