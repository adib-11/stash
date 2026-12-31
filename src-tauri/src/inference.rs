//! Background indexing can stop without cancelling an interactive request.
use super::*;
use std::{
    path::Path,
    process::{Command, Output, Stdio},
    time::{Instant, SystemTime},
};

const PAUSED: &str = "ai-paused";
const BATTERY: &str = "ai-battery-pause";

fn marked(dir: &Path, key: &str) -> bool {
    dir.join(key).try_exists().unwrap_or(true)
}

fn limit(dir: &Path, battery: bool) -> usize {
    if marked(dir, PAUSED) || battery && marked(dir, BATTERY) {
        0
    } else if battery {
        1
    } else {
        3
    }
}

pub fn allowed() -> bool {
    limit(&root(), platform::on_battery()) != 0
}

fn configure(dir: &Path, key: &str, value: bool) -> R<()> {
    if value {
        fs::create_dir_all(dir).map_err(err)?;
        return fs::write(dir.join(key), b"").map_err(err);
    }
    match fs::remove_file(dir.join(key)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
        _ => Ok(()),
    }
}

#[tauri::command]
pub fn ai_power(paused: Option<bool>, battery: Option<bool>) -> R<V> {
    let dir = root();
    if let Some(value) = paused {
        configure(&dir, PAUSED, value)?;
    }
    if let Some(value) = battery {
        configure(&dir, BATTERY, value)?;
    }
    Ok(json!({
        "paused":marked(&dir, PAUSED),
        "battery":marked(&dir, BATTERY),
    }))
}

// Read both streams while the engine runs. A full pipe must never keep it alive.
// Killing and reaping the child also unmaps the model on pause or timeout.
fn output(cmd: &mut Command, timeout: Duration, cancelled: impl Fn() -> bool) -> R<Output> {
    if cancelled() {
        return Err("Inference cancelled".into());
    }
    let start = Instant::now();
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(err)?;
    fn drain(mut stream: impl Read) -> R<Vec<u8>> {
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).map_err(err)?;
        Ok(bytes)
    }
    thread::scope(|scope| {
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        // Wake on EOF to avoid padding interactive queries with the polling delay.
        let (done, ready) = std::sync::mpsc::channel();
        let out = scope.spawn(move || {
            let result = drain(stdout);
            let _ = done.send(());
            result
        });
        let log = scope.spawn(|| drain(stderr));

        loop {
            let result = child.try_wait();
            let failure = match result {
                Err(e) => err(e),
                Ok(_) if cancelled() => "Inference cancelled".into(),
                Ok(Some(status)) => {
                    return Ok(Output {
                        status,
                        stdout: out.join().map_err(|_| "Cannot read inference output")??,
                        stderr: log.join().map_err(|_| "Cannot read inference log")??,
                    })
                }
                Ok(None) if start.elapsed() >= timeout => "Inference timed out".into(),
                Ok(None) => {
                    if matches!(
                        ready.recv_timeout(Duration::from_millis(40)),
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                    ) {
                        thread::sleep(Duration::from_millis(2));
                    }
                    continue;
                }
            };
            let _ = child.kill();
            let _ = child.wait();
            return Err(failure);
        }
    })
}

fn stamp(file: &Path) -> Option<(u64, SystemTime)> {
    let meta = file.metadata().ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

pub fn run(name: &str, prompt: &str, schema: Option<&str>, background: bool) -> R<String> {
    run_with_timeout(name, prompt, schema, background, Duration::from_secs(30))
}

// First launch can include operating-system verification of the bundled binary.
// Keep interactive queries and indexing on their shorter timeout.
pub fn probe_embedding() -> R<()> {
    let output = run_with_timeout("bge", "Stash", None, false, Duration::from_secs(90))?;
    check_probe(&output)
}

fn check_probe(output: &str) -> R<()> {
    let rows = serde_json::from_str::<Vec<Vec<f32>>>(output)
        .map_err(|_| "The embedding engine did not return a valid response.")?;
    if rows.len() != 1 || rows[0].len() != 384 || !rows[0].iter().all(|x| x.is_finite()) {
        return Err("The embedding engine did not return a 384-dimensional vector.".into());
    }
    Ok(())
}

fn run_with_timeout(
    name: &str,
    prompt: &str,
    schema: Option<&str>,
    background: bool,
    embedding_timeout: Duration,
) -> R<String> {
    let dir = root();
    let file = dir.join(format!("{name}.gguf"));
    let original = stamp(&file).ok_or("Model unavailable")?;
    let embedding = name == "bge";
    let mut cmd = platform::llama(embedding).ok_or("Engine unavailable")?;
    let threads = if background {
        limit(&dir, platform::on_battery())
    } else {
        3
    };
    if threads == 0 {
        return Err("Inference paused".into());
    }
    cmd.arg("-m").arg(&file).args([
        "-c",
        if embedding { "512" } else { "2048" },
        "-t",
        &threads.to_string(),
    ]);
    if embedding {
        cmd.args([
            "--no-escape",
            "--embd-separator",
            "\n",
            "--embd-output-format",
            "array",
            "--pooling",
            "cls",
            "-ngl",
            "0",
        ]);
    } else {
        cmd.args(["--no-display-prompt", "--temp", "0", "-n", "110", "-no-cnv"]);
    }
    if let Some(json) = schema {
        cmd.args(["--json-schema", json]);
    }
    cmd.args(["-p", prompt]);
    let cancelled = || {
        stamp(&file) != Some(original)
            || background && limit(&dir, platform::on_battery()) < threads
    };
    if embedding {
        return embedding_output(&mut cmd, cancelled, embedding_timeout);
    }
    let out = output(&mut cmd, Duration::from_secs(120), cancelled)?;
    if !out.status.success() {
        return Err(format!("Summary engine failed: {}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// Retry one crash or malformed response. Never restart after cancellation.
fn embedding_output(
    cmd: &mut Command,
    cancelled: impl Fn() -> bool,
    timeout: Duration,
) -> R<String> {
    for _ in 0..2 {
        let o = output(cmd, timeout, &cancelled)?;
        let text = String::from_utf8_lossy(&o.stdout);
        if o.status.success() && serde_json::from_str::<Vec<Vec<f32>>>(&text).is_ok() {
            return Ok(text.into_owned());
        }
        let log = String::from_utf8_lossy(&o.stderr);
        let tail: Vec<_> = log.lines().rev().take(8).collect();
        eprintln!(
            "Embedding failed: {}, {} output bytes",
            o.status,
            o.stdout.len()
        );
        for line in tail.into_iter().rev() {
            eprintln!("  {line}");
        }
    }
    // Invalid output lets the batch caller retry a single item. A failed
    // single item remains queued. Cancellation and timeout bypass this path.
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_requires_one_complete_embedding() {
        for output in ["", "[]", "[[]]", "[[1.0]]", "broken"] {
            assert!(check_probe(output).is_err());
        }
        assert!(check_probe(&json!([vec![0.5; 384]]).to_string()).is_ok());
        assert!(check_probe(&json!([vec![0.5; 384], vec![0.5; 384]]).to_string()).is_err());
    }

    #[test]
    fn limits_persist_and_resume() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(limit(dir, false), 3);
        assert_eq!(limit(dir, true), 1);
        configure(dir, BATTERY, true).unwrap();
        assert_eq!(limit(dir, true), 0);
        assert_eq!(limit(dir, false), 3);
        configure(dir, PAUSED, true).unwrap();
        assert_eq!(limit(dir, false), 0);
        configure(dir, PAUSED, false).unwrap();
        assert_eq!(limit(dir, false), 3);
        assert_eq!(limit(dir, true), 0);
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_timeout_and_replacement_discard_inflight_results() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("model");
        fs::write(&file, "old").unwrap();
        let original = stamp(&file);
        let run = |script: &str, cancelled: &dyn Fn() -> bool| {
            output(
                Command::new("/bin/sh")
                    .current_dir(dir.path())
                    .args(["-c", script]),
                Duration::from_millis(500),
                cancelled,
            )
            .unwrap_err()
        };
        assert_eq!(
            run("echo replacement > model; exec sleep 10", &|| stamp(&file)
                != original),
            "Inference cancelled"
        );
        assert_eq!(
            run("touch ai-paused; exec sleep 10", &|| limit(
                dir.path(),
                false
            ) == 0),
            "Inference cancelled"
        );
        assert_eq!(run("exec sleep 10", &|| false), "Inference timed out");
    }
    #[cfg(unix)]
    #[test]
    fn failed_embedding_runs_are_retried_once() {
        let dir = tempfile::tempdir().unwrap();
        let run = |script: &str| {
            embedding_output(
                std::process::Command::new("/bin/sh")
                    .current_dir(dir.path())
                    .args(["-c", script]),
                || false,
                Duration::from_secs(2),
            )
            .unwrap()
        };
        let once =
            |bad: &str| format!("if mkdir seen 2>/dev/null; then {bad}; else echo '[[0.5]]'; fi");
        for bad in ["exit 9", "echo '[[0.5'"] {
            assert_eq!(run(&once(bad)).trim(), "[[0.5]]");
            fs::remove_dir(dir.path().join("seen")).unwrap();
        }
        assert_eq!(run("echo x >> runs; exit 9"), "");
        assert_eq!(
            fs::read_to_string(dir.path().join("runs"))
                .unwrap()
                .lines()
                .count(),
            2
        );
    }
}
