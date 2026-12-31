use super::*;
use std::{env, path::PathBuf, process::Command};

const HOST: &str = "local.adib.stash";
pub fn root() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = env::var_os("STASH_TEST_DATA") {
        return PathBuf::from(dir).join(HOST);
    }
    dirs::data_local_dir()
        .expect("User data directory unavailable")
        .join(HOST)
}

pub fn command(bin: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

pub fn visit(url: &Url) -> R<()> {
    #[cfg(windows)]
    let mut cmd = command("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut cmd = command("/usr/bin/open");
    #[cfg(target_os = "linux")]
    let mut cmd = command("xdg-open");
    cmd.arg(url.as_str()).spawn().map_err(err)?;
    Ok(())
}

pub fn binary(names: &[&str], extra: Vec<PathBuf>) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    extra
        .into_iter()
        .chain(env::split_paths(&path))
        .filter(|p| p.is_absolute())
        .flat_map(|dir| {
            names
                .iter()
                .map(move |n| dir.join(format!("{}{}", n, env::consts::EXE_SUFFIX)))
        })
        .find(|p| p.is_file())
}
pub fn llama(embedding: bool) -> Option<Command> {
    let mut paths: Vec<PathBuf> = env::var_os("STASH_LLAMA_DIR")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    // Installers place the engine beside the app.
    paths.extend(
        env::current_exe()
            .ok()
            .and_then(|p| Some(p.parent()?.to_owned())),
    );
    paths.push(root().join("bin"));
    #[cfg(unix)]
    paths.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    binary(
        if embedding {
            &["stash-llama-embedding", "llama-embedding"]
        } else {
            &["stash-llama-completion", "llama-completion"]
        },
        paths,
    )
    .map(command)
}

/// Write the bundled extension to disk and show it in the file manager.
pub fn export_extension() -> R<()> {
    let dir = root().join("Stash Extension");
    fs::create_dir_all(&dir).map_err(err)?;
    let files: [(&str, &[u8]); 6] = [
        (
            "manifest.json",
            include_bytes!("../../extension/manifest.json"),
        ),
        ("region.js", include_bytes!("../../extension/region.js")),
        ("save.js", include_bytes!("../../extension/save.js")),
        ("review.html", include_bytes!("../../extension/review.html")),
        ("review.js", include_bytes!("../../extension/review.js")),
        ("tabs.js", include_bytes!("../../extension/tabs.js")),
        ("icon.png", include_bytes!("../../extension/icon.png")),
    ];
    for (name, body) in files {
        fs::write(dir.join(name), body).map_err(err)?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", dir.display()))
            .spawn()
            .map_err(err)?;
    }
    #[cfg(target_os = "macos")]
    command("/usr/bin/open")
        .arg("-R")
        .arg(&dir)
        .spawn()
        .map_err(err)?;
    #[cfg(target_os = "linux")]
    command("xdg-open").arg(&dir).spawn().map_err(err)?;
    Ok(())
}

pub fn origins() -> Vec<String> {
    #[allow(unused_mut)]
    let mut allowed = vec![format!(
        "chrome-extension://{}/",
        include_str!("../../extension-id").trim()
    )];
    // Search assigns a per-install ID. Match the installed manifest to our public key.
    #[cfg(target_os = "macos")]
    {
        let dir = dirs::data_dir().unwrap().join("Search/Extensions");
        let entries = fs::read(dir.join("installed.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<V>>(&b).ok())
            .unwrap_or_default();
        let manifest: V =
            serde_json::from_str(include_str!("../../extension/manifest.json")).unwrap();
        for entry in entries {
            let id = s(&entry, "id");
            if id.len() != 32
                || !id.bytes().all(|c| (b'a'..=b'p').contains(&c))
                || s(&entry, "name") != "Save to Stash"
                || entry["enabled"] != true
            {
                continue;
            }
            let m = fs::read(dir.join(id).join("manifest.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<V>(&b).ok());
            if m.is_some_and(|m| m["key"] == manifest["key"]) {
                allowed.push(format!("chrome-extension://{id}/"));
            }
        }
    }
    allowed
}

pub fn connect() -> R<()> {
    #[cfg(target_os = "macos")]
    let dir = dirs::data_dir()
        .ok_or("Missing data directory")?
        .join("Google/Chrome/NativeMessagingHosts");
    #[cfg(target_os = "linux")]
    let dir = dirs::config_dir()
        .ok_or("Missing configuration directory")?
        .join("google-chrome/NativeMessagingHosts");
    #[cfg(windows)]
    let dir = root().join("NativeMessagingHosts");
    fs::create_dir_all(&dir).map_err(err)?;
    let file = dir.join(format!("{HOST}.json"));
    // An AppImage runs from a temporary mount, so register the image itself.
    let exe = match env::var_os("APPIMAGE") {
        Some(image) => image.into(),
        None => env::current_exe().map_err(err)?,
    };
    fs::write(&file,json!({"name":HOST,"description":"Stash bookmark capture","path":exe,"type":"stdio","allowed_origins":origins()}).to_string()).map_err(err)?;
    #[cfg(windows)]
    {
        let key = format!(r"HKCU\Software\Google\Chrome\NativeMessagingHosts\{HOST}");
        let status = command("reg.exe")
            .args(["add", &key, "/ve", "/t", "REG_SZ", "/d"])
            .arg(&file)
            .arg("/f")
            .status()
            .map_err(err)?;
        if !status.success() {
            return Err("Chrome registration failed".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_origin_and_storage() {
        assert!(root().is_absolute() && root().ends_with(HOST));
        let o = origins();
        assert_eq!(o[0].len(), "chrome-extension://".len() + 33);
        assert!(o
            .iter()
            .all(|v| v.starts_with("chrome-extension://") && v.ends_with('/')));
    }
}
