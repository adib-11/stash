Download the file for your computer, install it, and open Stash.

| Computer | Download |
| --- | --- |
| Mac with Apple Silicon (M1 or newer) | `Stash-Mac-Apple-Silicon.dmg` |
| Mac with an Intel processor | `Stash-Mac-Intel.dmg` |
| Windows 10 or 11 | `Stash-Windows-Setup.exe` |
| Ubuntu 22.04+, Debian 12+ | `Stash-Linux.deb` |
| Other Linux | `Stash-Linux.AppImage` |

**First launch:** Stash does not have a paid Apple or Microsoft signing certificate, so your computer asks you to confirm once. The [README](https://github.com/adib-11/stash#install) shows the clicks.

**AI summaries:** click **Set up** in the app. It downloads 1.14 GB once, and an interrupted download continues where it stopped. No Python, terminal or account needed.

## New in 0.4.1

- **Control previews by website.** In Settings → Network access, pause previews, limit concurrent pages or pause on battery. Website rules can disable browser previews or automatic requests for saved links. Other pages may still load resources from a restricted site. On Windows and Linux, page scripts can also redirect previews there.
- **Find a page by sight.** Index previews, describe a page or choose a picture to match. Results explain what matched. Macs also offer optional on-device object labels and appearance matching.
- **Search from Chromium.** Search your local library with Stash closed, see related links and save tab groups as collections. In private windows, review and notes are unavailable.
- **Scan cards faster.** Cards can show details such as repository stars, video duration, price and reading time. Saving a YouTube link may make an extra request for video details.
- **Navigate by keyboard.** Shortcut changes preserve your previous binding if registration fails. Focus returns more reliably after saves and edits. Use Cmd or Ctrl with +, − or 0 to adjust zoom.
- **Search large libraries faster.** Stash copies existing search vectors once on first launch. In a 100,000-link test this took about 16 seconds and 205 MB of extra storage. Allow time and free space for the update.

## Before updating

Export a backup first. On 0.3.1, use JSON export. Encrypted export is available starting in 0.4.0. Keep your old copy until you have verified the updated library. If you use the unpacked extension, open **Settings → Browser extension → Connect Chrome** in the updated app to refresh its files. Then reload the extension at `chrome://extensions`.

On 0.4.0 or later, choose **Export encrypted backup** for a passphrase-protected manual archive. Store the passphrase separately. It cannot be recovered. Your live database, screenshot text, scheduled snapshots and CLI exports remain unencrypted. Trash is excluded from exports.

Screenshot text indexing uses Vision on macOS and requires a local Tesseract installation on Windows or Linux. The regular library search works without it.
