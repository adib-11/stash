use super::{err, R};
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcut, GlobalShortcutExt, ShortcutState};

fn binding(key: &str) -> R<Option<String>> {
    match key {
        "" => Ok(None),
        "J" | "U" | "L" => Ok(Some(format!("CommandOrControl+Shift+{key}"))),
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
    let Some(new) = new else {
        return shortcuts.unregister_all().map_err(err);
    };
    if !shortcuts.is_registered(new.as_str()) {
        shortcuts
            .on_shortcut(new.as_str(), |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                        let _ = window.emit("quick-search", ());
                    }
                }
            })
            .map_err(|e| format!("Shortcut unavailable. Choose a different key. {e}"))?;
    }
    for key in ["J", "U", "L"] {
        let old = binding(key)?.unwrap();
        if old != new && shortcuts.is_registered(old.as_str()) {
            if let Err(e) = shortcuts.unregister(old.as_str()) {
                let _ = shortcuts.unregister(new.as_str());
                return Err(err(e));
            }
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
        for key in ["J", "U", "L"] {
            let shortcut = binding(key)
                .unwrap()
                .unwrap()
                .parse::<tauri_plugin_global_shortcut::Shortcut>()
                .unwrap();
            assert!(ids.insert(shortcut.id()));
        }
    }
}
