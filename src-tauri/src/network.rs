// A marker survives restart. Each in-flight job holds a shared file lock, so
// switching offline waits for other Stash windows too. Renders and model downloads
// watch the marker and stop early.
use super::{err, fs, root, R};
use std::path::Path;

fn gate(dir: &Path) -> R<fs::File> {
    fs::create_dir_all(dir).map_err(err)?;
    fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("network.lock"))
        .map_err(err)
}

pub(super) fn paused(dir: &Path) -> bool {
    dir.join("offline").try_exists().unwrap_or(true)
}

pub(super) fn permit_at(dir: &Path) -> Option<fs::File> {
    if paused(dir) {
        return None;
    }
    let lock = gate(dir).ok()?;
    lock.try_lock_shared().ok()?;
    if paused(dir) {
        None
    } else {
        Some(lock)
    }
}

pub fn permit() -> Option<fs::File> {
    permit_at(&root())
}

pub fn blocked() -> bool {
    paused(&root())
}

pub(super) fn set(dir: &Path, offline: bool) -> R<bool> {
    let lock = gate(dir)?;
    let marker = dir.join("offline");
    if offline {
        fs::write(&marker, b"paused").map_err(err)?;
    }
    lock.lock().map_err(err)?;
    if !offline && marker.try_exists().map_err(err)? {
        fs::remove_file(marker).map_err(err)?;
    }
    Ok(paused(dir))
}

#[tauri::command]
pub async fn network_mode(offline: Option<bool>) -> R<bool> {
    tauri::async_runtime::spawn_blocking(move || match offline {
        Some(value) => set(&root(), value),
        None if blocked() => set(&root(), true),
        None => Ok(false),
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{init, json, list, requeue, save, Connection};
    #[test]
    fn pause_drains_jobs_and_keeps_local_work_available() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let active = permit_at(dir).unwrap();
        std::thread::scope(|scope| {
            let pause = scope.spawn(|| set(dir, true));
            for _ in 0..200 {
                if paused(dir) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let blocked = permit_at(dir).is_none();
            let waiting = !pause.is_finished();
            drop(active);
            assert!(pause.join().unwrap().unwrap());
            assert!(blocked && waiting);
        });
        let c = init(Connection::open(dir.join("test.db")).unwrap()).unwrap();
        save(&c, json!({"url":"example.org","title":"offline test"})).unwrap();
        requeue(&c, &[1]).unwrap();
        assert_eq!(list(&c, "offline").unwrap().len(), 1);
        assert!(permit_at(dir).is_none());
        let (send, recv) = std::sync::mpsc::sync_channel(1);
        let mut hosts = Vec::new();
        crate::dispatch_fetches(&c, &mut hosts, &send, |_, _| panic!("offline request"), dir)
            .unwrap();
        assert!(hosts.is_empty());
        assert!(recv.try_recv().is_err());
        assert!(!set(dir, false).unwrap());
        assert!(permit_at(dir).is_some());
    }
}
