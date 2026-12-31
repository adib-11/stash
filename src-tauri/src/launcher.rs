use super::{err, R};
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcut, GlobalShortcutExt, ShortcutState};

const KEYS: [&str; 3] = ["J", "U", "L"];

fn binding(key: &str) -> R<Option<String>> {
    match key {
        "" => Ok(None),
        key if KEYS.contains(&key) => Ok(Some(format!("CommandOrControl+Shift+{key}"))),
        _ => Err("Choose a supported launcher shortcut.".into()),
    }
}

// Install the desktop hook only when enabled. A registration conflict or
// unsupported desktop must never prevent the main window from starting.
#[tauri::command]
pub fn launcher_key(app: tauri::AppHandle, key: String) -> R<()> {
    let new = binding(&key)?;
    if app.try_state::<GlobalShortcut<tauri::Wry>>().is_none() {
        if new.is_none() {
            return Ok(());
        }
        app.plugin(tauri_plugin_global_shortcut::Builder::new().build())
            .map_err(err)?;
    }
    let shortcuts = app.global_shortcut();
    change_binding(
        new.as_deref(),
        |name| shortcuts.is_registered(name),
        |name| {
            let selected = key.clone();
            shortcuts
                .on_shortcut(name, move |app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.set_focus();
                            let _ = window.emit("quick-search", selected.as_str());
                        }
                    }
                })
                .map_err(|e| format!("Shortcut unavailable. Choose a different key. {e}"))
        },
        |name| shortcuts.unregister(name).map_err(err),
    )
}

// Register before replacing the previous key. Tauri's unregister_all drops
// every handler before the OS confirms success. Release only our own keys,
// one at a time, so a failed disable can be retried.
fn change_binding(
    new: Option<&str>,
    registered: impl Fn(&str) -> bool,
    register: impl Fn(&str) -> R<()>,
    unregister: impl Fn(&str) -> R<()>,
) -> R<()> {
    let added = new.filter(|name| !registered(name));
    if let Some(name) = added {
        register(name)?;
    }
    for key in KEYS {
        let old = binding(key)?.unwrap();
        if Some(old.as_str()) == new || !registered(&old) {
            continue;
        }
        if let Err(error) = unregister(&old) {
            if let Some(name) = added {
                unregister(name)
                    .map_err(|rollback| format!("{error}. Could not release {name}: {rollback}"))?;
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opt_in_shortcuts_are_valid_and_distinct() {
        assert!(binding("").unwrap().is_none());
        assert!(binding("K").is_err());
        let mut ids = std::collections::HashSet::new();
        for key in KEYS {
            let shortcut = binding(key)
                .unwrap()
                .unwrap()
                .parse::<tauri_plugin_global_shortcut::Shortcut>()
                .unwrap();
            assert!(ids.insert(shortcut.id()));
        }
    }

    #[test]
    fn conflict_keeps_previous_binding_and_disable_is_scoped() {
        use std::cell::RefCell;
        let j = binding("J").unwrap().unwrap();
        let u = binding("U").unwrap().unwrap();
        let other = "CommandOrControl+Shift+B".to_string();
        let keys = RefCell::new(vec![other.clone(), j.clone()]);
        let switch = |next: Option<&str>, fail: &str| {
            change_binding(
                next,
                |name| keys.borrow().iter().any(|k| k == name),
                |name| {
                    if name == fail {
                        return Err("conflict".into());
                    }
                    keys.borrow_mut().push(name.to_string());
                    Ok(())
                },
                |name| {
                    if name == fail {
                        return Err("busy".into());
                    }
                    keys.borrow_mut().retain(|k| k != name);
                    Ok(())
                },
            )
        };
        switch(Some(&j), "").unwrap();
        assert_eq!(switch(Some(&u), &u).unwrap_err(), "conflict");
        assert_eq!(switch(Some(&u), &j).unwrap_err(), "busy");
        assert_eq!(switch(None, &j).unwrap_err(), "busy");
        assert_eq!(*keys.borrow(), [other.clone(), j]);
        switch(Some(&u), "").unwrap();
        assert_eq!(*keys.borrow(), [other.clone(), u]);
        switch(None, "").unwrap();
        switch(None, "").unwrap();
        assert_eq!(*keys.borrow(), [other]);
    }
}
