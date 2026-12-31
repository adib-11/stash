# Contributing to Stash

Use Node.js 22.12+ with npm, stable Rust with rustfmt, and the [Tauri desktop prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform. On macOS install Xcode Command Line Tools for Swift. On Windows use the MSVC Rust toolchain. The [CI workflow](.github/workflows/desktop.yml) lists the Ubuntu packages.

```sh
git clone https://github.com/adib-11/stash.git
cd stash
npm ci
npm run tauri dev
```

The app uses the same library directory in development and production. Use a separate OS account for destructive tests. AI is optional in development: put llama.cpp's `llama-embedding` and `llama-completion` on PATH or set `STASH_LLAMA_DIR`, then use the in-app setup. To bundle the engine as releases do, install CMake, run `.github/engine.sh` and pass `--config src-tauri/tauri.engine.conf.json` (`tauri.engine.macos.conf.json` on macOS) to `npm run tauri build --`.

### Parallel worktrees

`bash scripts/worktree.sh ../stash-topic swe/topic` starts a branch from the latest `main` in a new worktree. It copies the installed packages and compiled debug crates from the checkout you run it in, so the first build compiles only the app. Run it from a checkout that has already built.

All worktrees share one Cargo download lock. A slow download in one worktree blocks Cargo in all the others. Run `cargo metadata` with `--no-deps` or `--filter-platform <target>`, because without them it downloads the crates of every platform.

## Before a pull request

```sh
npm run check
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml --locked --release
npm run tauri build
```

Installers appear under `src-tauri/target/release/bundle`. CI exercises the native host protocol in a fresh runner account. Ignored tests need downloaded models or a live website. CI installs each package, starts it and runs the AI setup test against its bundled engine.

Describe the change, desktop OS and test results. Include screenshots with synthetic data for UI changes. Avoid posting personal URLs, captures, local databases, model weights or private keys. Keep the extension's public manifest key and extension-id in sync. Preserve the existing application identifier so upgrades keep finding saved links.

## Release

Update the version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, edit `docs/release-notes.md`, then merge to `main`. CI creates the tag and publishes the installers after every platform passes.

### Preparing a signed updater release

To rehearse staging without publishing, set `bundle.createUpdaterArtifacts` to `true` for a build with a disposable [Tauri updater signing key](https://v2.tauri.app/plugin/updater/). Keep the matching public key in `STASH_UPDATER_PUBLIC_KEY` when compiling the client. A production rollout needs a permanent updater key kept as `TAURI_SIGNING_PRIVATE_KEY` in the protected release build environment, its password when set, and the platform signing credentials for macOS and Windows. Keep a recoverable copy of the production updater key. Existing clients trust the embedded public key.

Use the same version and build outputs for the tested installers and updater payloads. The macOS updater needs the app archive and its `.sig` from each architecture, alongside the DMG. Windows and Linux reuse the tested NSIS installer and AppImage, each with its `.sig`. The Debian package follows the manual install path. If signing a prepared bundle with `tauri signer sign`, pass `--app-version` with the configured release version. Check this for the separate Intel bundling step as well.

Arrange the verified build outputs under the same `Stash-*` folders as the workflow, inside `in`. Add the updater archives and sidecars alongside their corresponding platform assets, then run:

```sh
python3 scripts/release_assets.py in out --signed-updates
```

The staging command keeps the existing installer filenames and checksum format. It adds `latest.json`, signed payload sidecars, and the two macOS archives. It checks that each signature file is present, correctly encoded, and names the configured release version. Before enabling publication, verify each payload and its announced version with the pinned key in the updater client, exercise install and recovery on each platform, and configure the main build to retain the signed bundles and call the signed staging mode.

### CI scope

Pull requests touching only the web UI run Svelte checks and a production build. Shared Rust changes also run rustfmt and the release-mode test suite on Ubuntu 22.04 using the Linux main build’s dependency cache, independently of the Mac packaging queue. Platform code, dependencies, packaging, workflows and unrecognized paths trigger all four desktop builds. For a platform-specific change in shared code, run Desktop manually on the branch before merging. Main always runs the entire desktop matrix for code changes. Only main assembles release assets.

For Intel Macs, the Apple Silicon job cross-compiles the Rust executable, Swift preview helper and test binary for x86_64. An Intel runner runs the tests, assembles the DMG with its native engine, verifies the installed binaries and launches the app. Publication waits for both the Intel verification and the other three platform jobs. Run `bash tests/pr-checks.sh` after changing CI routing.
