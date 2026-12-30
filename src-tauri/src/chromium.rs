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
pub fn available() -> bool {
    browser().is_some()
}
/// Reads the same fields as the Swift helper from the rendered DOM.
fn describe(dom: &str) -> V {
    let html = Html::parse_document(dom);
    let first = |q: &str| Selector::parse(q).ok().and_then(|s| html.select(&s).next());
    let meta = |q: &str| {
        first(q)
            .and_then(|e| e.value().attr("content"))
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let title: String = first("title").map_or(String::new(), |e| e.text().collect());
    let mut description = meta("meta[name=description]");
    if description.is_empty() {
        description = meta("meta[property='og:description']");
    }
    // Skip text that a browser never shows.
    let hidden = ["script", "style", "noscript", "template", "svg"];
    let words: Vec<&str> = first("body").map_or(Vec::new(), |body| {
        body.descendants()
            .filter(|n| {
                !n.ancestors().any(|a| {
                    a.value()
                        .as_element()
                        .is_some_and(|e| hidden.contains(&e.name()))
                })
            })
            .filter_map(|n| n.value().as_text())
            .flat_map(|t| t.split_whitespace())
            .take(600)
            .collect()
    });
    let text: String = words.join(" ").chars().take(600).collect();
    json!({"image":"","title":title.trim(),"description":description,"text":text})
}
pub fn render(input: &str) -> Option<String> {
    let profile = tempfile::tempdir().ok()?;
    let post = input.bytes().all(|b| b.is_ascii_digit());
    let path = profile.path().join("preview.png");
    let dom = profile.path().join("page.html");
    let mut cmd = platform::command(browser()?);
    cmd.arg(format!("--user-data-dir={}", profile.path().display()))
        .arg(format!("--screenshot={}", path.display()))
        .args([
            "--headless",
            "--dump-dom",
            "--disable-extensions",
            "--disable-background-networking",
            "--disable-sync",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-notifications",
            "--autoplay-policy=user-gesture-required",
            "--window-size=1200,680",
            "--virtual-time-budget=7000",
            // Capture what has been drawn when a page never finishes loading.
            "--timeout=30000",
            // Same local addresses that the Swift helper blocks.
            "--host-resolver-rules=MAP localhost ~NOTFOUND, MAP *.localhost ~NOTFOUND, MAP *.local ~NOTFOUND, MAP 0.* ~NOTFOUND, MAP 10.* ~NOTFOUND, MAP 127.* ~NOTFOUND, MAP 169.254.* ~NOTFOUND, MAP 172.* ~NOTFOUND, MAP 192.168.* ~NOTFOUND, MAP [* ~NOTFOUND",
        ]);
    cmd.arg(if post {
        format!("https://platform.twitter.com/embed/Tweet.html?dnt=true&lang=en&id={input}")
    } else {
        input.to_string()
    });
    cmd.stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(fs::File::create(&dom).ok()?);
    let mut child = cmd.spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        if child.try_wait().ok()?.is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(50) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        thread::sleep(Duration::from_millis(150));
    }
    let html = String::from_utf8_lossy(&fs::read(dom).ok()?).into_owned();
    // Chromium's own error page is not a preview of the link.
    if html.contains("id=\"main-frame-error\"") {
        return None;
    }
    let mut page = describe(&html);
    if post {
        let html = Html::parse_document(&html);
        page["images"] = html
            .select(&Selector::parse("img[src],video[poster]").ok()?)
            .filter_map(|e| e.value().attr("poster").or_else(|| e.value().attr("src")))
            .filter(|v| v.starts_with("https://pbs.twimg.com/") && !v.contains("/profile_"))
            .collect();
    }
    let wordless = page["text"] == "" && page["description"] == "";
    if let (false, Ok(shot)) = (wordless, fs::read(path)) {
        page["image"] = B.encode(shot).into();
    }
    (!wordless || page["title"] != "").then(|| page.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_the_visible_page() {
        let page = describe(
            "<html><head><title> Shop </title><meta property='og:description' content='Fine tea'></head>\
             <body><script>let x</script><h1>Green  tea</h1><noscript>Off</noscript><p>Loose</p></body></html>",
        );
        assert_eq!(page["title"], "Shop");
        assert_eq!(page["description"], "Fine tea");
        assert_eq!(page["text"], "Green tea Loose");
    }

    // Needs a browser on PATH: STASH_RENDER=https://example.com cargo test live_render -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_render() {
        println!(
            "{}",
            render(&std::env::var("STASH_RENDER").unwrap()).unwrap()
        );
    }
}
