// The desktop process holds a live directory handle. A separate process waits
// for its shared lock to drain before asking macOS to lock the volume.
use super::{default_root, err, lock, protection::Volume, selection, Selection, R};
use std::{process::Command, thread, time::Duration};

pub fn lock_selected(expected: Option<&str>) -> R<()> {
    let default = default_root()?;
    let config = default.parent().ok_or("Missing Stash data directory")?;
    let guard = lock(config)?;
    let mut retries = if expected.is_some() { 100 } else { 0 };
    while guard.try_lock().is_err() {
        if retries == 0 {
            return Err(
                "Close Stash and its integrations, then lock the volume using Disk Utility.".into(),
            );
        }
        retries -= 1;
        thread::sleep(Duration::from_millis(100));
    }
    let Some(Selection::Protected { path, volume }) = selection(config)? else {
        return Err("Select a protected library first.".into());
    };
    if expected.is_some_and(|id| id != volume) {
        return Err(
            "The selected library changed. Check the original volume in Disk Utility.".into(),
        );
    }
    // Validate the same mounted encrypted data volume again. Release the
    // directory before lockVolume and never force an unmount.
    drop(Volume::resume(&path, &volume)?);
    let result = Command::new("/usr/sbin/diskutil")
        .args(["apfs", "lockVolume", &volume])
        .output()
        .map_err(err)?;
    if !result.status.success() {
        return Err("The volume may still be unlocked. Close any apps using it and lock it in Disk Utility.".into());
    }
    Ok(())
}
