use super::{stable_version, MAX_RESPONSE};
use crate::{err, network, root, R};
use reqwest::{redirect, Client};
use serde::Serialize;
use std::{
    path::Path,
    time::{Duration, Instant},
};
#[cfg(target_os = "linux")]
use tauri::Manager;
use tauri::{
    ipc::Channel,
    utils::{config::BundleType, platform::bundle_type},
    AppHandle,
};
use tauri_plugin_updater::UpdaterExt;
use tokio::sync::Mutex;
use url::Url;

pub(super) const KEY: Option<&str> = option_env!("STASH_UPDATER_PUBLIC_KEY");
const BASE: &str = "https://github.com/adib-11/stash/releases/";
const MANIFEST: &str = "https://github.com/adib-11/stash/releases/latest/download/latest.json";
const MAX_PACKAGE: u64 = 256 * 1024 * 1024;
static INSTALLED: Mutex<bool> = Mutex::const_new(false);

fn target(app: &AppHandle) -> Option<(&'static str, &'static str)> {
    match (std::env::consts::ARCH, bundle_type()) {
        ("aarch64", Some(BundleType::App)) if inside_app_bundle() => {
            Some(("darwin-aarch64", "Stash-Mac-Apple-Silicon.app.tar.gz"))
        }
        ("x86_64", Some(BundleType::App)) if inside_app_bundle() => {
            Some(("darwin-x86_64", "Stash-Mac-Intel.app.tar.gz"))
        }
        ("x86_64", Some(BundleType::Nsis)) => Some(("windows-x86_64", "Stash-Windows-Setup.exe")),
        ("x86_64", Some(BundleType::AppImage)) if running_appimage(app) => {
            Some(("linux-x86_64", "Stash-Linux.AppImage"))
        }
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn running_appimage(app: &AppHandle) -> bool {
    app.env().appimage.is_some()
}

#[cfg(not(target_os = "linux"))]
fn running_appimage(_: &AppHandle) -> bool {
    false
}

fn inside_app_bundle() -> bool {
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    let Some(bin) = executable.parent() else {
        return false;
    };
    bin.ends_with("Contents/MacOS")
        && bin
            .parent()
            .and_then(Path::parent)
            .is_some_and(|bundle| bundle.extension().is_some_and(|ext| ext == "app"))
}

pub(super) fn available(app: &AppHandle) -> bool {
    KEY.is_some_and(|key| !key.trim().is_empty()) && target(app).is_some()
}

fn client() -> R<Client> {
    Client::builder()
        .timeout(Duration::from_secs(180))
        .connect_timeout(Duration::from_secs(8))
        .redirect(redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            let trusted = match url.host_str() {
                Some("github.com") => url.path().starts_with("/adib-11/stash/releases/"),
                Some("release-assets.githubusercontent.com") => true,
                _ => false,
            };
            if trusted
                && url.scheme() == "https"
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && attempt.previous().len() < 5
            {
                attempt.follow()
            } else {
                attempt.error("Unexpected Stash release redirect")
            }
        }))
        .user_agent("Stash-verified-updater")
        .build()
        .map_err(err)
}

async fn download(
    client: &Client,
    url: Url,
    maximum: u64,
    timeout: Duration,
    mut progress: impl FnMut(u64, Option<u64>),
) -> R<Vec<u8>> {
    let mut response = client.get(url).timeout(timeout).send().await.map_err(err)?;
    if !response.status().is_success() {
        return Err(format!("GitHub returned {}.", response.status().as_u16()));
    }
    let total = response.content_length();
    if total.is_some_and(|total| total > maximum) {
        return Err("The update download exceeds the size limit.".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(err)? {
        if (bytes.len() + chunk.len()) as u64 > maximum {
            return Err("The update download exceeds the size limit.".into());
        }
        bytes.extend_from_slice(&chunk);
        progress(bytes.len() as u64, total);
    }
    Ok(bytes)
}

async fn offline(dir: &Path) {
    while !network::paused(dir) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[derive(Serialize)]
pub struct Progress {
    received: u64,
    total: Option<u64>,
}

pub async fn install(app: AppHandle, version: String, progress: Channel<Progress>) -> R<()> {
    let key = KEY
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| "Use the manual installer from GitHub for this build.".to_string())?;
    let (target, filename) = target(&app).ok_or_else(|| {
        "Use your package manager or the manual installer from GitHub.".to_string()
    })?;
    let version = stable_version(&format!("v{version}"))?;
    let mut installed = INSTALLED
        .try_lock()
        .map_err(|_| "An update is already running.".to_string())?;
    if *installed {
        return Err("Restart Stash to finish installing the update.".into());
    }

    let dir = root();
    let _permit = network::permit_at(&dir)
        .ok_or_else(|| "Resume network access before installing an update.".to_string())?;
    let client = client()?;
    let manifest_url = Url::parse(MANIFEST).map_err(err)?;
    let prepare = async {
        let manifest = download(
            &client,
            manifest_url.clone(),
            MAX_RESPONSE,
            Duration::from_secs(8),
            |_, _| {},
        )
        .await?;
        let update = app
            .updater_builder()
            .target(target)
            .pubkey(key.trim())
            .endpoints(vec![manifest_url])
            .map_err(err)?
            .restart_after_install(false)
            .build()
            .map_err(err)?
            .restore_update(serde_json::from_slice(&manifest).map_err(err)?)
            .map_err(err)?
            .ok_or_else(|| {
                "The signed update is unavailable. Check for updates again.".to_string()
            })?;
        let expected_url =
            Url::parse(&format!("{BASE}download/v{version}/{filename}")).map_err(err)?;
        if update.version != version.to_string() || update.download_url != expected_url {
            return Err(
                "The signed update does not match the selected version and platform.".into(),
            );
        }
        let mut last = None;
        let bytes = download(
            &client,
            expected_url,
            MAX_PACKAGE,
            Duration::from_secs(180),
            |received, total| {
                if last.is_none_or(|last: Instant| last.elapsed() >= Duration::from_millis(150)) {
                    last = Some(Instant::now());
                    let _ = progress.send(Progress { received, total });
                }
            },
        )
        .await?;
        let received = bytes.len() as u64;
        let _ = progress.send(Progress {
            received,
            total: Some(received),
        });
        Ok::<_, String>((update, bytes))
    };
    let (update, bytes) = tokio::select! {
        biased;
        _ = offline(&dir) => return Err("Stash went offline. Check for updates again after reconnecting.".into()),
        result = prepare => result?,
    };
    tauri::async_runtime::spawn_blocking(move || {
        // Keep the permit until installation completes, and decline a pending offline transition.
        let _permit = _permit;
        if network::paused(&dir) {
            return Err("Stash went offline before installation began.".into());
        }
        // restore_update requires a version-bound signature, and install verifies it before
        // touching the installed application.
        update.install(bytes).map_err(err)
    })
    .await
    .map_err(err)??;
    *installed = true;
    Ok(())
}
