fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Preview.swift");
        let target = std::env::var("TARGET").unwrap();
        let status = std::process::Command::new("swiftc")
            .args([
                "-O",
                "-target",
                &format!(
                    "{}-macosx13.3",
                    target.replace("aarch64", "arm64").replace("-darwin", "")
                ),
                "Preview.swift",
                "-o",
                &format!("stash-preview-{target}"),
            ])
            .status()
            .expect("Install Xcode command line tools");
        assert!(status.success());
        // Tauri watches this binary, so a fresh timestamp would make Cargo rebuild the app every time.
        let source = std::fs::metadata("Preview.swift").unwrap();
        std::fs::File::options()
            .write(true)
            .open(format!("stash-preview-{target}"))
            .and_then(|helper| helper.set_modified(source.modified()?))
            .unwrap();
    }
    tauri_build::build()
}
