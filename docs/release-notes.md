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

## New in 0.5.0

- **Search across your library.** Keyword results appear first. Turn on search by meaning to include related links. Searches now include indexed screenshot text and saved articles. Try `~guide` to include tutorials or `color:blue` to filter indexed previews. Recent searches and ranking by usage are optional.
- **Find a page by layout.** Choose **Index previews** again to add layout and lettering hints to older previews. Try “blue sidebar” or “bold grid”. These are estimates. The optional appearance model runs only on Mac.
- **Organize projects.** Nest and reorder collections, preview duplicate bookmarks before import and save groups of filters as smart collections. Stash blocks moves into paths that would expose links through existing CLI or MCP permissions.
- **Choose your view.** Resize the sidebar, change density, switch between Grid, List and Masonry, or press Space on a card to preview it. Return to your previous browsing position across sessions.
- **Edit in bulk.** Select across pages of filtered results, drag links into collections or use keyboard commands. Trash keeps items until you delete them or enable automatic deletion. Permanent deletion cannot be undone.
- **Preview documents.** Stash can show the first page of PDFs up to 6 MB. Windows and Linux require Poppler’s `pdftoppm` on PATH. Cards also recognize SVG, EPS and GIMP files.

## Before updating

Export a backup first. The first launch rebuilds the local search index once. Large libraries may take longer to open. If you previously indexed screenshots, their text can appear in regular search results. You can remove the index in Visual search.

On 0.4.0 or later, choose **Export encrypted backup** for a passphrase-protected manual archive. Store the passphrase separately. It cannot be recovered. Your live database, screenshot text, scheduled snapshots and CLI exports remain unencrypted. Trash is excluded from exports.

Screenshot text indexing uses Vision on macOS and requires a local Tesseract installation on Windows or Linux. The regular library search works without it.
