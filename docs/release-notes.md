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

## New in 0.4.0

- **Find a saved page.** Combine search terms with site, date, collection and reading filters. Save searches or open the keyboard launcher. After you opt into screenshot text indexing, try `ocr:launch`.
- **Organize a large library.** Scroll through paged results, move or tag several links together, review duplicate candidates and undo cleanup. Trash keeps removed items on this device.
- **Keep a reading copy.** Save article text, highlight passages and ask questions about selected sources. Generated answers can be wrong. Check their citations against the saved passages.
- **Compare references.** Arrange boards, pin items and export an attributed PNG. Board layouts stay in the local webview and are outside bookmark backups.
- **Capture from Chromium.** Review window tabs or tab groups before saving. For local automation, see the [CLI guide](https://github.com/adib-11/stash/blob/v0.4.0/docs/cli.md).
- **Control background work.** Pause network access, manage previews and opt into scheduled local snapshots.

## Before updating

Export a backup first. Keep your old copy until you have verified the updated library. If you use the unpacked extension, open **Settings → Browser extension → Connect Chrome** in the updated app to refresh its files. Then reload the extension at `chrome://extensions`.

Choose **Export encrypted backup** for a passphrase-protected manual archive. Store the passphrase separately. It cannot be recovered. Your live database, screenshot text, scheduled snapshots and CLI exports remain unencrypted. Trash is excluded from exports.

Screenshot text indexing uses Vision on macOS and requires a local Tesseract installation on Windows or Linux. The regular library search works without it.
