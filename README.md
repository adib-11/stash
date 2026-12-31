<p align="center"><img src="src-tauri/icons/128x128.png" width="80" alt=""></p>
<h1 align="center">Stash</h1>
<p align="center"><strong>A local bookmark library for the links you remember by sight.</strong><br>
Save tabs with screenshots, read articles offline and search your notes across every collection.</p>

<p align="center">
  <a href="https://github.com/adib-11/stash/actions/workflows/desktop.yml"><img src="https://github.com/adib-11/stash/actions/workflows/desktop.yml/badge.svg" alt="Desktop build status"></a>
  <a href="https://github.com/adib-11/stash/releases/latest"><img src="https://img.shields.io/github/v/release/adib-11/stash?color=346b58" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-222222" alt="MIT license"></a>
</p>

<p align="center">
  <a href="#download"><strong>Download</strong></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="docs/guide.md#capture-the-active-tab">Chrome extension</a> ·
  <a href="docs/guide.md">User guide</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

## Download

| Platform | Latest installer |
| --- | --- |
| **macOS** 13.3+ | [Apple Silicon · DMG](https://github.com/adib-11/stash/releases/latest/download/Stash-Mac-Apple-Silicon.dmg) &nbsp; / &nbsp; [Intel · DMG](https://github.com/adib-11/stash/releases/latest/download/Stash-Mac-Intel.dmg) |
| **Windows** 10 or 11 | [Windows Setup · EXE](https://github.com/adib-11/stash/releases/latest/download/Stash-Windows-Setup.exe) |
| **Linux** | [Ubuntu 22.04+ or Debian 12+ · DEB](https://github.com/adib-11/stash/releases/latest/download/Stash-Linux.deb) &nbsp; / &nbsp; [Other distributions · AppImage](https://github.com/adib-11/stash/releases/latest/download/Stash-Linux.AppImage) |

[Release notes and checksums](https://github.com/adib-11/stash/releases/latest) · [Moving an existing library?](docs/guide.md#keep-your-previews-when-moving-stash)

<details>
<summary><strong>First launch · Mac and Windows warnings, Linux permissions</strong></summary>

Stash has no paid Apple or Microsoft signing certificate. Verify your download against the release checksums before continuing.

- **Mac** — Open the DMG and drag Stash to Applications. If macOS blocks the first launch, dismiss the warning and choose **System Settings → Privacy & Security → Open Anyway**.
- **Windows** — Run the installer. If SmartScreen appears, choose **More info → Run anyway**.
- **Linux** — Open the DEB with your software installer. For the AppImage, allow it to run as a program in file properties. Install Zenity for import and restore dialogs.

</details>

## Quick start

1. **Save a few links.** Press <kbd>⌘ N</kbd> on Mac or <kbd>Ctrl N</kbd> on Windows and Linux. Paste one URL per line and press <kbd>⌘ Return</kbd> or <kbd>Ctrl Enter</kbd>. Stash skips duplicates.
2. **Find a page.** Press <kbd>⌘ K</kbd> or <kbd>Ctrl K</kbd> and type a few words from the title or your notes. Focus a card and press <kbd>Space</kbd> for a quick preview.
3. **Bring your bookmarks over.** Choose **Import bookmarks** to review a browser HTML export, or [connect Chrome](docs/guide.md#capture-the-active-tab) to save a page with its screenshot.

> [!TIP]
> **Optional local AI** adds summaries, topics and search by meaning. Choose **Set up** on the AI card for a one-time 1.14 GB download. No account or API key is required. [Requirements and battery settings →](docs/guide.md#turn-on-ai)

![Stash welcome screen on macOS with options to save links, import bookmarks and search](docs/welcome.png)

## Find a page by what you remember

| You remember… | Try this |
| --- | --- |
| A note about a meeting | `note:meeting` |
| An unread design bookmark | `tag:design is:unread` |
| A word from an offline article | `reader:honey` |
| A blue layout or “launch” in a screenshot | [Index your previews and screenshot text](docs/guide.md#search-text-in-saved-previews), then try `color:blue` or `ocr:launch` |

[More search filters](docs/guide.md#search-the-library) · [Smart collections and projects](docs/guide.md#save-and-find-links) · [Highlights and research](docs/guide.md#highlights-and-research)

## Your library

Stash keeps bookmarks, previews and AI models on your computer. Fetching previews can contact websites and image hosts. Control those requests in **Settings → Network access**.

**Only manual encrypted backups are passphrase-protected.** The live library and scheduled backups remain unencrypted.

[Back up and restore](docs/guide.md#import-and-restore) · [Encrypt an export](docs/guide.md#encrypt-a-manual-backup) · [Privacy and storage](docs/guide.md#privacy-and-storage)

---

[User guide](docs/guide.md) · [CLI and integrations](docs/cli.md) · [Inside Stash](docs/guide.md#inside-stash) · [Roadmap](https://github.com/adib-11/stash/issues/35) · [Security](SECURITY.md) · [MIT license](LICENSE)
