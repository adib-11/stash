use super::*;
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

const HOST: &str = "local.adib.stash";
fn default_root() -> R<PathBuf> {
    dirs::data_local_dir()
        .map(|dir| dir.join(HOST))
        .ok_or_else(|| "User data directory unavailable".into())
}

mod location;
pub mod preferences;
#[cfg(target_os = "macos")]
pub(crate) use location::locking::lock_selected;

#[tauri::command]
pub fn lock_and_quit(app: tauri::AppHandle) -> R<()> {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        let location = location::active();
        location.check_mount()?;
        let volume = location.protected_id()?;
        Command::new(env::current_exe().map_err(err)?)
            .args(["--lock-after-quit", volume])
            .current_dir("/")
            .spawn()
            .map_err(err)?;
        app.exit(0);
        Ok(())
    }
    #[cfg(not(all(target_os = "macos", not(test))))]
    {
        let _ = app;
        Err("Locking requires a protected macOS library.".into())
    }
}

pub fn protected() -> bool {
    #[cfg(all(target_os = "macos", not(test)))]
    return location::active().protected();
    #[cfg(not(all(target_os = "macos", not(test))))]
    false
}

pub use location::{location_command, prepare_root};

pub fn root() -> PathBuf {
    #[cfg(test)]
    // Tests must never open the real library.
    return env::var_os("STASH_TEST_DATA")
        .map_or_else(
            || env::temp_dir().join(format!("stash-test-{}", std::process::id())),
            PathBuf::from,
        )
        .join(HOST);
    #[cfg(not(test))]
    location::active().path.clone()
}

pub fn portable() -> bool {
    #[cfg(test)]
    return false;
    #[cfg(not(test))]
    location::active().portable
}

pub fn check_library_mount() -> R<()> {
    #[cfg(all(target_os = "macos", not(test)))]
    location::active().check_mount()?;
    Ok(())
}

pub fn configure_library_connection(connection: &Connection) -> R<()> {
    #[cfg(all(target_os = "macos", not(test)))]
    if location::active().protected() {
        // SQLite's statement scratch can contain search terms and rows.
        connection
            .pragma_update(None, "temp_store", "MEMORY")
            .map_err(err)?;
    }
    let _ = connection;
    Ok(())
}

pub fn library_scratch() -> R<fs::File> {
    #[cfg(all(target_os = "macos", not(test)))]
    if location::active().protected() {
        let library = location::active();
        library.check_mount()?;
        return tempfile::tempfile_in(&library.path).map_err(err);
    }
    tempfile::tempfile().map_err(err)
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

/// Whether the computer runs on battery. Unknown counts as mains power.
pub fn on_battery() -> bool {
    use std::{sync::Mutex, time::Instant};
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    // Tests must not depend on the charger.
    if cfg!(test) {
        return false;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match *last {
        Some((at, known)) if at.elapsed() < Duration::from_secs(20) => known,
        _ => {
            let found = discharging();
            *last = Some((Instant::now(), found));
            found
        }
    }
}
#[cfg(target_os = "macos")]
fn discharging() -> bool {
    command("/usr/bin/pmset")
        .args(["-g", "batt"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("'Battery Power'"))
}
#[cfg(target_os = "linux")]
fn discharging() -> bool {
    power_supply(std::path::Path::new("/sys/class/power_supply"))
}
/// Mice and keyboards also list batteries, with the scope "Device".
#[cfg(any(target_os = "linux", test))]
fn power_supply(dir: &std::path::Path) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let is = |name: &str, value: &str| {
            fs::read_to_string(e.path().join(name)).is_ok_and(|v| v.trim() == value)
        };
        is("type", "Battery") && is("status", "Discharging") && !is("scope", "Device")
    })
}
#[cfg(windows)]
fn discharging() -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        ac: u8,
        flag: u8,
        percent: u8,
        saver: u8,
        seconds: u32,
        full: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(status: *mut Status) -> i32;
    }
    let mut status = Status::default();
    // SAFETY: the struct has the documented SYSTEM_POWER_STATUS layout and outlives the call.
    unsafe { GetSystemPowerStatus(&mut status) != 0 && status.ac == 0 }
}
/// Waits for a renderer. It is killed and reaped at the time limit, or as soon as `stop` is true.
pub fn wait(
    child: &mut std::process::Child,
    limit: Duration,
    stop: &dyn Fn() -> bool,
) -> std::io::Result<std::process::ExitStatus> {
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if stop() || start.elapsed() > limit {
            let _ = child.kill();
            return child.wait();
        }
        std::thread::sleep(Duration::from_millis(150));
    }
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
    let files: &[(&str, &[u8])] = &[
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
    let dir = default_root()?.join("NativeMessagingHosts");
    fs::create_dir_all(&dir).map_err(err)?;
    let file = dir.join(format!("{HOST}.json"));
    // An AppImage runs from a temporary mount, so register the image itself.
    let exe = match env::var_os("APPIMAGE") {
        Some(image) => image.into(),
        None => env::current_exe().map_err(err)?,
    };
    write_host_manifest(&file, &exe, &origins())?;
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

fn write_host_manifest(file: &Path, exe: &Path, allowed: &[String]) -> R<()> {
    let mut draft = tempfile::NamedTempFile::new_in(file.parent().ok_or("Missing host directory")?)
        .map_err(err)?;
    serde_json::to_writer(
        draft.as_file_mut(),
        &json!({"name":HOST,"description":"Stash bookmark capture","path":exe,
                "type":"stdio","allowed_origins":allowed}),
    )
    .map_err(err)?;
    draft.persist(file).map_err(err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_replaces_native_host_path_after_move() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(format!("{HOST}.json"));
        let original = dir.path().join("Stash").join("stash");
        let moved = dir.path().join("Moved Stash").join("stash");
        let allowed = [format!(
            "chrome-extension://{}/",
            include_str!("../../extension-id").trim()
        )];
        for location in [original, moved] {
            write_host_manifest(&file, &location, &allowed).unwrap();
            let manifest: V = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert_eq!(manifest["name"], HOST);
            assert_eq!(manifest["type"], "stdio");
            assert_eq!(manifest["path"], json!(location));
            assert_eq!(manifest["allowed_origins"], json!(allowed));
        }
    }

    #[test]
    fn only_the_computer_battery_counts() {
        let dir = tempfile::tempdir().unwrap();
        let supply = |name: &str, files: &[(&str, &str)]| {
            fs::create_dir_all(dir.path().join(name)).unwrap();
            for (file, text) in files {
                fs::write(dir.path().join(name).join(file), format!("{text}\n")).unwrap();
            }
        };
        assert!(!power_supply(&dir.path().join("missing")));
        supply("AC", &[("type", "Mains"), ("online", "0")]);
        supply(
            "mouse",
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("scope", "Device"),
            ],
        );
        supply("BAT0", &[("type", "Battery"), ("status", "Charging")]);
        assert!(!power_supply(dir.path()));
        supply("BAT0", &[("status", "Discharging")]);
        assert!(power_supply(dir.path()));
    }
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
