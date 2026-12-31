//! One-click setup for the optional on-device models.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Mutex,
    },
};

struct Model {
    name: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
}
pub(super) const LEGACY_BGE: &str =
    "ec38e8da142596baa913124ae50550de284b6916bf59577ef2f0cb9660c2f514";
pub(super) fn embedding_model() -> &'static str {
    MODELS[0].sha256
}
// Smallest first, so search by meaning works while the summary model downloads.
const MODELS: [Model; 2] = [
    Model {
        name: "bge",
        url: "https://huggingface.co/CompendiumLabs/bge-small-en-v1.5-gguf/resolve/d32f8c040ea3b516330eeb75b72bcc2d3a780ab7/bge-small-en-v1.5-q8_0.gguf",
        size: 36806944,
        sha256: LEGACY_BGE,
    },
    Model {
        name: "qwen",
        url: "https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/resolve/d7f544eead698dbd1f15126ef60b45a1e1933222/Qwen3-1.7B-Q4_K_M.gguf",
        size: 1107409472,
        sha256: "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897",
    },
];
static RUNNING: AtomicBool = AtomicBool::new(false);
static ERROR: Mutex<String> = Mutex::new(String::new());

fn target(name: &str) -> PathBuf {
    root().join(format!("{name}.gguf"))
}
fn partial(name: &str) -> PathBuf {
    root().join(format!("{name}.gguf.part"))
}
fn size(p: &Path) -> u64 {
    fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}
fn engine() -> bool {
    platform::llama(true).is_some() && platform::llama(false).is_some()
}
pub fn ready(name: &str) -> bool {
    target(name).exists() && platform::llama(name == "bge").is_some()
}

#[tauri::command]
pub fn ai_status() -> V {
    let done: u64 = MODELS
        .iter()
        .map(|m| {
            if target(m.name).exists() {
                m.size
            } else {
                size(&partial(m.name)).min(m.size)
            }
        })
        .sum();
    json!({
        "researchModel": ready("research"),
        "ready": MODELS.iter().all(|m| ready(m.name)),
        "running": RUNNING.load(SeqCst),
        "done": done,
        "total": MODELS.iter().map(|m| m.size).sum::<u64>(),
        "error": ERROR.lock().unwrap().clone(),
    })
}

#[tauri::command]
pub fn ai_setup() {
    if RUNNING.swap(true, SeqCst) {
        return;
    }
    ERROR.lock().unwrap().clear();
    thread::spawn(|| {
        let result = std::panic::catch_unwind(install)
            .unwrap_or_else(|_| Err("Setup stopped unexpectedly. Try again.".into()));
        if let Err(e) = result {
            *ERROR.lock().unwrap() = e;
        }
        RUNNING.store(false, SeqCst);
    });
}

pub fn install() -> R<()> {
    if !engine() {
        return Err("This build has no AI engine. Use an installer from the Stash releases page, or install llama.cpp.".into());
    }
    fs::create_dir_all(root()).map_err(err)?;
    for m in &MODELS {
        if !target(m.name).exists() {
            download(m)?;
        }
        if m.name == "bge" {
            inference::probe_embedding().map_err(|reason| {
                format!("The AI engine could not start on this computer ({reason}). Saving, previews and keyword search still work.")
            })?;
        }
    }
    requeue(&db()?)
}

/// Give links saved before setup their embeddings and summaries.
fn requeue(c: &Connection) -> R<()> {
    c.execute_batch("UPDATE links SET vec='' WHERE vec='[]'; UPDATE links SET stage=3 WHERE stage=4 AND coalesce(json_extract(data,'$.summary'),'')='';")
        .map_err(err)
}

fn download(m: &Model) -> R<()> {
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(20))
        // The blocking client applies this to each read, so slow downloads can finish.
        .timeout(Duration::from_secs(60))
        .user_agent("Stash")
        .build()
        .map_err(err)?;
    download_with(&client, m, &root())
}

fn download_with(client: &reqwest::blocking::Client, m: &Model, dir: &Path) -> R<()> {
    let part = dir.join(format!("{}.gguf.part", m.name));
    let mut failures = 0;
    while size(&part) != m.size {
        let Some(_permit) = network::permit_at(dir) else {
            return Err("Model download paused while offline.".into());
        };
        let before = size(&part);
        if before > m.size {
            fs::remove_file(&part).map_err(err)?;
            continue;
        }
        if let Err(e) = fetch_rest(client, m, &part, before, dir) {
            if network::paused(dir) {
                return Err(e);
            }
            failures = if size(&part) > before {
                1
            } else {
                failures + 1
            };
            if failures >= 5 {
                return Err(format!(
                    "Download paused: {e}. Try again to continue where it stopped."
                ));
            }
            thread::sleep(Duration::from_secs(2 * failures));
        }
    }
    verify(&part, m.sha256)?;
    fs::rename(part, dir.join(format!("{}.gguf", m.name))).map_err(err)
}

fn fetch_rest(
    client: &reqwest::blocking::Client,
    m: &Model,
    part: &Path,
    start: u64,
    dir: &Path,
) -> Result<(), String> {
    let res = client
        .get(m.url)
        .header("Range", format!("bytes={start}-"))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.without_url().to_string())?;
    let resumed = res.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    let mut out = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(part)
        .map_err(err)?;
    let left = m.size - if resumed { start } else { 0 };
    let mut input = res.take(left);
    let mut copied = 0;
    let mut buf = vec![0; 65536];
    while copied < left {
        if network::paused(dir) {
            return Err("Model download paused while offline.".into());
        }
        let n = input.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(err)?;
        copied += n as u64;
    }
    if copied < left {
        return Err("the connection closed early".into());
    }
    Ok(())
}

/// Checks a finished download. A bad file is removed so the next attempt starts clean.
fn verify(part: &Path, expected: &str) -> R<()> {
    let mut hash = Sha256::new();
    let mut file = fs::File::open(part).map_err(err)?;
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != expected {
        drop(file);
        fs::remove_file(part).map_err(err)?;
        return Err("The downloaded model did not pass its integrity check. Try again.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integrity() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x.part");
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        fs::write(&f, "abc").unwrap();
        assert!(verify(&f, abc).is_ok() && f.exists());
        fs::write(&f, "abd").unwrap();
        assert!(verify(&f, abc).is_err() && !f.exists());
    }
    #[test]
    fn offline_mode_refuses_and_stops_downloads() {
        use std::{io::BufRead, sync::atomic::AtomicUsize};
        const SIZE: usize = 20_000_000;
        static REQUESTS: AtomicUsize = AtomicUsize::new(0);
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model", server.local_addr().unwrap());
        thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let mut start = 0;
                for line in std::io::BufReader::new(&stream).lines() {
                    let line = line.unwrap().to_lowercase();
                    if let Some(range) = line.strip_prefix("range: bytes=") {
                        start = range.trim_end_matches('-').parse().unwrap();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                let first = REQUESTS.fetch_add(1, SeqCst) == 0;
                let _ = write!(
                    stream,
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\n\r\n",
                    SIZE - start
                );
                for chunk in vec![0; SIZE - start].chunks(4096) {
                    // The first download is too slow to finish. Writing fails once it is closed.
                    if stream.write_all(chunk).is_err() {
                        break;
                    }
                    if first {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        });
        let hash = Sha256::digest(vec![0; SIZE]);
        let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        let m = Model {
            name: "mock",
            url: url.leak(),
            size: SIZE as u64,
            sha256: hash.leak(),
        };
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let part = dir.join("mock.gguf.part");

        network::set(dir, true).unwrap();
        assert!(download_with(&client, &m, dir).is_err());
        assert_eq!(REQUESTS.load(SeqCst), 0);

        network::set(dir, false).unwrap();
        thread::scope(|scope| {
            let active = scope.spawn(|| download_with(&client, &m, dir));
            while size(&part) == 0 {
                assert!(!active.is_finished());
                thread::sleep(Duration::from_millis(5));
            }
            // Returns once the download has released its network permit.
            assert!(network::set(dir, true).unwrap());
            let stopped = size(&part);
            assert!(active.join().unwrap().unwrap_err().contains("offline"));
            assert!(stopped < m.size && size(&part) == stopped);
        });
        assert_eq!(REQUESTS.load(SeqCst), 1);

        network::set(dir, false).unwrap();
        download_with(&client, &m, dir).unwrap();
        assert_eq!(size(&dir.join("mock.gguf")), m.size);
        assert_eq!(REQUESTS.load(SeqCst), 2);
    }
    #[test]
    fn requeues_unprocessed_links() {
        let c = init(Connection::open_in_memory().unwrap()).unwrap();
        for (url, summary, vec) in [("a.com", "", "[]"), ("b.com", "Kept", "[0.5]")] {
            save(&c, json!({"url":url})).unwrap();
            c.execute("UPDATE links SET stage=4,vec=?1,data=json_set(data,'$.summary',?2) WHERE id=last_insert_rowid()", [vec, summary]).unwrap();
        }
        requeue(&c).unwrap();
        let row = |id: i64| {
            c.query_row("SELECT stage,vec FROM links WHERE id=?", [id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .unwrap()
        };
        assert_eq!(row(1), (3, String::new()));
        assert_eq!(row(2), (4, "[0.5]".into()));
    }
    // CI overlaps this download with packaging. Keep the small model's
    // interrupted download and all inference in the installed-engine test.
    #[test]
    #[ignore]
    fn prepare_summary_model() {
        if std::env::var_os("STASH_TEST_DATA").is_none() {
            return;
        }
        fs::create_dir_all(root()).unwrap();
        let summary = &MODELS[1];
        if !target(summary.name).exists() {
            download(summary).unwrap();
        }
    }

    /// Downloads 1.1 GB, resuming from a partial file. CI runs it against each installed package.
    #[test]
    #[ignore]
    fn setup_end_to_end() {
        fs::create_dir_all(root()).unwrap();
        let bge = &MODELS[0];
        if !target("bge").exists() {
            let client = reqwest::blocking::Client::new();
            let head = client
                .get(bge.url)
                .header("Range", "bytes=0-999999")
                .send()
                .unwrap()
                .bytes()
                .unwrap();
            fs::write(partial("bge"), &head).unwrap();
        }
        install().unwrap();
        assert_eq!(ai_status()["ready"], true);
        assert_eq!(embed("local search").len(), 384);
        let mut c = init(Connection::open_in_memory().unwrap()).unwrap();
        save(&c, json!({"url":"example.com","title":"Illustrating with vector shapes","description":"Learn to combine circles, squares and curves to draw scalable icons in Figma."})).unwrap();
        process(&mut c, 1, 3).unwrap();
        let d = read(&c, 1).unwrap();
        println!("{d}");
        assert!(!s(&d, "summary").is_empty());
    }
}
