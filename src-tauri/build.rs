fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Preview.swift");
        let target = std::env::var("TARGET").unwrap();
        let status = std::process::Command::new("swiftc")
            .args([
                "-O",
                "Preview.swift",
                "-o",
                &format!("stash-preview-{target}"),
            ])
            .status()
            .expect("Install Xcode command line tools");
        assert!(status.success());
    }
    tauri_build::build()
}
