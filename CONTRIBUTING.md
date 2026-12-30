# Contributing to Stash

Use Node.js 22.12+ with npm, stable Rust with rustfmt, and the [Tauri desktop prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform. On macOS install Xcode Command Line Tools for Swift. On Windows use the MSVC Rust toolchain. The [CI workflow](.github/workflows/desktop.yml) lists the Ubuntu packages.

```sh
git clone https://github.com/adib-11/stash.git
cd stash
npm ci
npm run tauri dev
```

The app uses the same library directory in development and production. Use a separate OS account for destructive tests. Model downloads are optional.

## Before a pull request

```sh
npm run check
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml --locked --release
npm run tauri build
```

Installers appear under `src-tauri/target/release/bundle`. CI exercises the native host protocol in a fresh runner account. Two ignored tests specifically need downloaded models or a live website.

Describe the change, desktop OS and test results. Include screenshots with synthetic data for UI changes. Avoid posting personal URLs, captures, local databases, model weights or private keys. Keep the extension's public manifest key and extension-id in sync. Preserve the existing application identifier so upgrades keep finding saved links.
