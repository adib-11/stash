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

## New in 0.6.0

- **Keep copies for offline reading.** Choose a capture preset for simple links, visual previews, articles, full-page screenshots, or research. Save article images, archive local PDFs, and keep older versions or pin the ones you want to retain. Windows and Linux use local Poppler (`pdftoppm`) for PDF page previews.
- **Keep highlights with their sources.** Save a browser selection with nearby text after review, or highlight a passage in an offline copy. Search quotes and annotations and jump to a saved passage when its copy is available.
- **Ask questions across saved sources.** Select up to eight resources for local research. Follow citations to excerpts and source cards, and optionally use a larger local model.
- **Schedule local snapshots.** Choose when to save snapshots, how many to keep, and whether to store changes incrementally. Review duplicates and conflicts before restoring. Linux uses Zenity for native review dialogs.
- **Control background AI.** Pause indexing and summaries, or reduce or pause them on battery. Keyword search and saving stay available without a model.
- **Use smaller previews in the library.** Stash stores shared images once and loads the size that fits each card. Older previews migrate in the background.

## Before updating

Export a backup first. To copy the live library after updating, keep `library.pictures` beside `library.sqlite`. A standard `.stash` or `.stash.age` export includes the previews.

Use **Export encrypted backup** when you need a passphrase-protected archive. Store the passphrase separately. The live database, saved copies, scheduled snapshots and CLI exports are unencrypted. Trash is excluded from exports.
