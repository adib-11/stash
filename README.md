<p align="center"><img src="src-tauri/icons/128x128.png" width="84" alt=""></p>

# Stash

[![Desktop](https://github.com/adib-11/stash/actions/workflows/desktop.yml/badge.svg)](https://github.com/adib-11/stash/actions/workflows/desktop.yml)
[![MIT](https://img.shields.io/badge/license-MIT-222222)](LICENSE)

A local bookmark library for the links you remember by sight. Paste a list of URLs, save a tab with its screenshot, or import a browser bookmarks file. Search titles, text, tags and personal notes offline.

![Stash welcome screen on macOS, with save, import and search options](docs/welcome.png)

## Get started

The [Desktop workflow](https://github.com/adib-11/stash/actions/workflows/desktop.yml) builds installers from source. Sign in to GitHub, open a successful **main** run and download the artifact for your platform. Unzip it before installation. These are development builds without commercial code signing or notarization. You can also [build locally](CONTRIBUTING.md).

| Desktop | Package | Automatic screenshot fallback |
| --- | --- | --- |
| macOS | DMG | Bundled WebKit helper |
| Windows | NSIS setup EXE | Installed Edge or Chrome |
| Linux | Debian package | Chrome or Chromium on PATH |

Use a build that matches your CPU architecture. The Linux package targets Ubuntu 24.04 and compatible systems with WebKitGTK 4.1. Windows needs WebView2. Mobile platforms are outside this project.

## Save and find links

- **⌘N / Ctrl+N** opens the save dialog. Separate links with spaces or new lines and press **⌘Return / Ctrl+Enter**. Apply notes, tags and a collection to the batch. Stash skips duplicate normalized URLs and leaves invalid entries for correction.
- **⌘K / Ctrl+K** focuses search. Try two words from different parts of a title or note. The sparkle switches to optional semantic search.
- **Open a card** to edit its details, retry a missing preview or visit the original. Favorite links for quick access or use Rediscover to shuffle older material.
- **Import bookmarks** accepts browser HTML and Stash JSON. Export a JSON backup before moving computers. Restore into an empty library for the most predictable result.

### Capture the active tab

1. Keep the [extension](extension) folder on disk. Open `chrome://extensions`, enable Developer mode, choose **Load unpacked** and select that folder. Search on macOS also supports loading the folder from its Extensions settings.
2. Install Stash in its permanent location. In **Settings → Browser extension**, click **Connect browsers**. Repeat after moving the app. This registers the current user's Chrome native messaging host. On Windows it also creates the corresponding HKCU registry entry.
3. Click **Save to Stash** on a page. The extension sends its URL, title, excerpt and a screenshot of the visible viewport to the local app. Check the screenshot area for sensitive information first. Capturing an existing URL updates its image.

### Optional on-device AI

Keyword search and previews work without models. For English embeddings and summaries, install [llama.cpp](https://github.com/ggml-org/llama.cpp) with the `llama-embedding` and `llama-completion` executables. Put them on PATH, in the library's `bin` subdirectory or set `STASH_LLAMA_DIR` to their absolute directory. Run `python3 models.py` (Windows `py models.py`) with Python 3.10+ and restart Stash.

The installer downloads about 1.15 GB and checks SHA-256 before installing [BGE small English](https://huggingface.co/CompendiumLabs/bge-small-en-v1.5-gguf) and [Qwen3 1.7B](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF). Their respective licenses apply. No model weights, paid API or subscription are required to use the library.

## Privacy and storage

Stash keeps the SQLite database, cached previews and optional models on your machine. The database and exported backups are unencrypted. Protect them like your browser history.

| Platform | Library directory |
| --- | --- |
| macOS | `~/Library/Application Support/local.adib.stash` |
| Windows | `%LOCALAPPDATA%\local.adib.stash` |
| Linux | `$XDG_DATA_HOME/local.adib.stash` or `~/.local/share/local.adib.stash` |

Saving or importing links contacts their source sites and image hosts. X and YouTube links may use their public embed services. Screenshot fallbacks can run web scripts and load third-party resources in a temporary browsing session. They do not reuse your browser login. Some pages block previews or require sign-in. Use the extension for those. Stash stores a thumbnail and metadata, not an archive of the page or video.

## Inside Stash

The Svelte interface calls a Rust core through Tauri. SQLite FTS5 indexes saved metadata. Background workers enrich links and cache thumbnails without blocking the save dialog. The optional model processes run locally.

[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [MIT license](LICENSE)
