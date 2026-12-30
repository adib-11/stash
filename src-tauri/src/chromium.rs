// Optional isolated renderer for desktop platforms without the Swift helper.
use super::*;
use std::process::Stdio;
fn browser() -> Option<std::path::PathBuf> {
    let mut paths = Vec::new();
    #[cfg(windows)]
    for key in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Some(p) = std::env::var_os(key) {
            for sub in ["Google/Chrome/Application", "Microsoft/Edge/Application"] {
                paths.push(std::path::PathBuf::from(&p).join(sub));
            }
        }
    }
    #[cfg(unix)]
    paths.push("/usr/bin".into());
    platform::binary(
        &[
            "google-chrome",
            "chromium",
            "chromium-browser",
            "chrome",
            "msedge",
            "microsoft-edge",
        ],
        paths,
    )
}
pub fn render(input: &str) -> Option<String> {
    let profile = tempfile::tempdir().ok()?;
    let mut cmd = platform::command(browser()?);
    let post = input.bytes().all(|b| b.is_ascii_digit());
    let path = profile.path().join("preview.png");
    let dom = profile.path().join("embed.html");
    cmd.arg(format!("--user-data-dir={}", profile.path().display()))
        .args([
            "--headless",
            "--disable-extensions",
            "--disable-background-networking",
            "--disable-sync",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-notifications",
            "--autoplay-policy=user-gesture-required",
            "--window-size=1200,680",
            "--virtual-time-budget=7000",
        ]);
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    if post {
        cmd.arg("--dump-dom")
            .arg(format!(
                "https://platform.twitter.com/embed/Tweet.html?dnt=true&lang=en&id={input}"
            ))
            .stdout(fs::File::create(&dom).ok()?);
    } else {
        cmd.arg(format!("--screenshot={}", path.display()))
            .arg(input)
            .stdout(Stdio::null());
    }
    let mut child = cmd.spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().ok()? {
            if !status.success() {
                return None;
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(35) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(150));
    }
    if post {
        let html = Html::parse_document(&fs::read_to_string(dom).ok()?);
        let images: Vec<_> = html
            .select(&Selector::parse("img[src],video[poster]").ok()?)
            .filter_map(|e| e.value().attr("poster").or_else(|| e.value().attr("src")))
            .filter(|v| v.starts_with("https://pbs.twimg.com/") && !v.contains("/profile_"))
            .collect();
        Some(json!({"images":images}).to_string())
    } else {
        Some(B.encode(fs::read(path).ok()?))
    }
}
