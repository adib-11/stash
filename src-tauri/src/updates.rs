mod signed;

use crate::{err, network, platform, root, R};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{io::Read, path::Path, time::Duration};
use tauri::{
    menu::{Menu, MenuItem, MenuItemKind},
    AppHandle, Emitter, Manager, Wry,
};

const EVENT: &str = "check-app-update";
const RELEASES: &str = "https://github.com/adib-11/stash/releases/tag/";
const LATEST: &str = "https://api.github.com/repos/adib-11/stash/releases/latest";
const MAX_RESPONSE: u64 = 512 * 1024;

pub fn enable_signed_updater(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    if signed::KEY.is_some_and(|key| !key.trim().is_empty()) {
        return builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
}

pub fn menu(app: &AppHandle<Wry>) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(help)) = menu.get(tauri::menu::HELP_SUBMENU_ID) {
        help.append(&MenuItem::with_id(
            app,
            EVENT,
            "Check for Updates…",
            true,
            None::<&str>,
        )?)?;
    }
    Ok(menu)
}

pub fn menu_event(app: &AppHandle<Wry>, event: tauri::menu::MenuEvent) {
    if event.id() == EVENT {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.emit(EVENT, ());
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Update {
    Current {
        version: String,
    },
    Available {
        version: String,
        notes: String,
        bytes: Option<u64>,
        installable: bool,
    },
    Offline,
}

fn stable_version(tag: &str) -> R<Version> {
    let version = tag
        .strip_prefix('v')
        .and_then(|tag| Version::parse(tag).ok())
        .ok_or_else(|| "The release version was invalid.".to_string())?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err("The release version was not stable.".into());
    }
    Ok(version)
}

fn installer() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("Stash-Mac-Apple-Silicon.dmg"),
        ("macos", "x86_64") => Some("Stash-Mac-Intel.dmg"),
        ("windows", "x86_64") => Some("Stash-Windows-Setup.exe"),
        ("linux", "x86_64") => Some("Stash-Linux.AppImage"),
        _ => None,
    }
}

fn uploaded(assets: &[Asset], name: &str) -> Option<u64> {
    assets
        .iter()
        .find(|item| item.name == name && item.state == "uploaded" && item.size > 0)
        .map(|item| item.size)
}

fn signed_size(assets: &[Asset], payload: &str) -> Option<u64> {
    // This only checks release completeness. The installer still verifies the
    // exact target URL, selected version and signed bytes before installation.
    uploaded(assets, "latest.json").filter(|size| *size <= MAX_RESPONSE)?;
    uploaded(assets, &format!("{payload}.sig"))?;
    uploaded(assets, payload).filter(|size| *size <= signed::MAX_PACKAGE)
}

fn select(
    release: Release,
    current: Version,
    asset: Option<&str>,
    payload: Option<&str>,
) -> R<Update> {
    if release.draft || release.prerelease {
        return Err("GitHub did not return a stable release.".into());
    }
    let version = stable_version(&release.tag_name)?;
    if version <= current {
        return Ok(Update::Current {
            version: current.to_string(),
        });
    }
    let signed_bytes = payload.and_then(|name| signed_size(&release.assets, name));
    Ok(Update::Available {
        version: version.to_string(),
        notes: release
            .body
            .unwrap_or_default()
            .chars()
            .take(16_000)
            .collect(),
        installable: signed_bytes.is_some(),
        bytes: signed_bytes.or_else(|| asset.and_then(|name| uploaded(&release.assets, name))),
    })
}

fn check(dir: &Path, payload: Option<&str>) -> R<Update> {
    let Some(_permit) = network::permit_at(dir) else {
        return if network::paused(dir) {
            Ok(Update::Offline)
        } else {
            Err("Network access is temporarily unavailable. Try again.".into())
        };
    };
    let request = || -> R<Release> {
        let response = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Stash-update-check")
            .build()
            .map_err(err)?
            .get(LATEST)
            .header("Accept", "application/vnd.github+json")
            .send()
            .map_err(err)?;
        if !response.status().is_success() {
            return Err(format!(
                "GitHub returned {}. Try again later.",
                response.status().as_u16()
            ));
        }
        let mut body = Vec::new();
        response
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut body)
            .map_err(err)?;
        if body.len() as u64 > MAX_RESPONSE {
            return Err("GitHub returned an oversized release response.".into());
        }
        serde_json::from_slice(&body).map_err(err)
    };
    let release = request();
    if network::paused(dir) {
        return Ok(Update::Offline);
    }
    select(
        release?,
        Version::parse(env!("CARGO_PKG_VERSION")).map_err(err)?,
        installer(),
        payload,
    )
}

#[tauri::command]
pub async fn check_app_update(app: AppHandle) -> R<Update> {
    let payload = signed::payload(&app);
    tauri::async_runtime::spawn_blocking(move || check(&root(), payload))
        .await
        .map_err(err)?
}

#[tauri::command]
pub fn restart_after_update(app: AppHandle) -> R<()> {
    signed::restart(app)
}

#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    version: String,
    progress: tauri::ipc::Channel<signed::Progress>,
) -> R<()> {
    signed::install(app, version, progress).await
}

#[tauri::command]
pub fn open_app_release(version: String) -> R<()> {
    let version = stable_version(&format!("v{version}"))?;
    let _permit =
        network::permit().ok_or_else(|| "Resume network access to open GitHub.".to_string())?;
    platform::visit(&url::Url::parse(&format!("{RELEASES}v{version}")).map_err(err)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_library_does_not_check_github() {
        let dir = tempfile::tempdir().unwrap();
        network::set(dir.path(), true).unwrap();
        assert!(matches!(check(dir.path(), None).unwrap(), Update::Offline));
    }

    #[test]
    fn only_a_complete_signed_target_uses_the_payload_size() {
        const DMG: &str = "Stash-Mac-Intel.dmg";
        const PAYLOAD: &str = "Stash-Mac-Intel.app.tar.gz";
        let release = || {
            serde_json::from_value::<Release>(serde_json::json!({
                "tag_name":"v0.10.0", "draft":false, "prerelease":false,
                "assets":[
                    {"name":DMG,"size":99,"state":"uploaded"},
                    {"name":PAYLOAD,"size":88,"state":"uploaded"},
                    {"name":format!("{PAYLOAD}.sig"),"size":7,"state":"uploaded"},
                    {"name":"latest.json","size":8,"state":"uploaded"}
                ]
            }))
            .unwrap()
        };
        let choose =
            |release, payload| select(release, Version::new(0, 9, 0), Some(DMG), payload).unwrap();
        let manual = |update| {
            assert!(matches!(
                update,
                Update::Available {
                    installable: false,
                    bytes: Some(99),
                    ..
                }
            ))
        };
        assert!(matches!(
            choose(release(), Some(PAYLOAD)),
            Update::Available {
                installable: true,
                bytes: Some(88),
                ..
            }
        ));
        manual(choose(release(), None));
        manual(choose(
            release(),
            Some("Stash-Mac-Apple-Silicon.app.tar.gz"),
        ));
        for i in 1..=3 {
            let mut missing = release();
            missing.assets.remove(i);
            manual(choose(missing, Some(PAYLOAD)));
            let mut partial = release();
            partial.assets[i].state = "new".into();
            manual(choose(partial, Some(PAYLOAD)));
            let mut empty = release();
            empty.assets[i].size = 0;
            manual(choose(empty, Some(PAYLOAD)));
        }
        let mut large = release();
        large.assets[1].size = signed::MAX_PACKAGE + 1;
        manual(choose(large, Some(PAYLOAD)));
    }

    #[test]
    fn compares_stable_versions_and_selects_only_the_expected_uploaded_asset() {
        let release = || {
            serde_json::from_value::<Release>(serde_json::json!({
                "tag_name": "v0.10.0", "draft": false, "prerelease": false,
                "body": "Notes",
                "assets": [
                    {"name": "Stash-Mac-Intel.dmg", "size": 7, "state": "uploaded"},
                    {"name": "Stash-Mac-Apple-Silicon.dmg", "size": 8, "state": "new"},
                    {"name": "Stash-Mac-Apple-Silicon.dmg", "size": 9, "state": "uploaded"}
                ]
            }))
            .unwrap()
        };
        let arm = Some("Stash-Mac-Apple-Silicon.dmg");
        assert!(
            matches!(select(release(), Version::new(0, 9, 0), arm, None).unwrap(),
            Update::Available { bytes: Some(9), notes, .. } if notes == "Notes")
        );
        assert!(matches!(
            select(release(), Version::new(0, 10, 1), arm, None).unwrap(),
            Update::Current { .. }
        ));
        let mut preview = release();
        preview.prerelease = true;
        assert!(select(preview, Version::new(0, 9, 0), arm, None).is_err());
        for invalid in ["v0.10.0-rc.1", "v0.10.0+build", "v0.10.0/extra", "latest"] {
            assert!(stable_version(invalid).is_err(), "{invalid}");
        }
    }
}
