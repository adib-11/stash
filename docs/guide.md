# Stash user guide

[← Back to Stash](../README.md) · [Download the latest release](https://github.com/adib-11/stash/releases/latest)

| Task | Jump to |
| --- | --- |
| Get started | [First launch](#open-it-the-first-time) · [On-device AI](#turn-on-ai) · [Save and organize](#save-and-find-links) |
| Find something | [Search filters](#search-the-library) · [Visual search and OCR](#search-text-in-saved-previews) |
| Use Chrome | [Connect the extension](#capture-the-active-tab) · [Tab groups](#save-and-search-tabs) · [Screenshots](#screenshots) |
| Read and research | [Offline articles and PDFs](#offline-articles-and-pdfs) · [Highlights](#highlights-and-research) · [Design previews](#document-and-design-previews) |
| Manage your data | [Import and restore](#import-and-restore) · [Move your library](#keep-your-previews-when-moving-stash) · [Encrypt a backup](#encrypt-a-manual-backup) · [Privacy](#privacy-and-storage) |

## Setup

### Open it the first time

Stash is free and has no paid Apple or Microsoft signing certificate, so your computer asks you to confirm once.

- **Mac:** open the DMG and drag Stash to Applications. Open Stash and dismiss the warning. Go to **System Settings → Privacy & Security**, scroll down and click **Open Anyway**.
- **Windows:** run the setup file. If SmartScreen appears, click **More info → Run anyway**.
- **Linux:** open the `.deb` with your software installer. For the AppImage, allow it to run as a program in its file properties, then open it.

### Update or recover Stash

Choose **Settings → Check for Updates…** or **Help → Check for Updates…** in the native menu. Stash checks the public GitHub release at launch and periodically unless you turn off automatic checks or work offline. **Remind Me Later** hides the notice for one day. A manual check shows a skipped version again.

Install 0.7.0 manually once if you use 0.6.0 or earlier. After that, Mac, Windows and Linux AppImage users see a prompt in Stash when a compatible signed release is available. Select **Details** for release notes or **Download and install** to start. Stash verifies the signature, version and platform before installation. Follow the Windows installer or choose **Restart Stash** when prompted. New protected libraries start with automatic checks off. Turn them on in **Check for Updates…** if you want prompts. Use the manual steps below if the button is unavailable or you installed Stash through a package manager.

1. Make a [manual backup](#encrypt-a-manual-backup), then quit Stash. Keep a copy of the closed data directory if you want to preserve device settings and models.
2. Open the [Stash release page](https://github.com/adib-11/stash/releases/latest) and download the installer for your system and its `SHA256SUMS.txt`. Match the filename and SHA-256 before opening it. Use `shasum -a 256 <file>` on macOS, `sha256sum <file>` on Linux, or `Get-FileHash <file> -Algorithm SHA256` in PowerShell. If the hash differs, download a fresh copy and check again.
3. Replace the app in its existing location or upgrade it through your package manager. Open Stash and verify that your links, previews and offline copies are present. For an app that moved, use **Connect Chrome** again if browser capture stops working.

If the new app fails to open, quit it and keep a copy of the current data directory. Reinstall the previous release and restore the matching pre-upgrade data directory before opening it. An older version may not read a library that a newer version migrated. Keep the newer library copy for a future retry.

### Turn on AI

Click **Set up** on the AI card in Stash. It downloads 1.14 GB once, then writes summaries, picks topics and lets you search by meaning. An interrupted download continues where it stopped. There is no account, API key or fee, and everything runs on your computer. Links you saved earlier are processed too.

In **Settings → On-device AI**, you can pause background indexing and summaries, or pause them automatically on battery power. Models unload after each batch. See [power settings and local performance measurements](inference.md).

AI needs a processor with AVX2 on Windows, Linux and Intel Macs (most computers since 2013) and works best with English text. Saving, previews and keyword search work without it.

## Save and find links

- **⌘N / Ctrl+N** opens the save dialog. Separate links with spaces or new lines and press **⌘Return / Ctrl+Enter**. Apply notes, tags and a collection to the batch. Stash skips duplicate normalized URLs and leaves invalid entries for correction.
- **⌘K / Ctrl+K** focuses search. Try two words from different parts of a title or note. Select the sparkle to add similar links from the optional local model. Keyword matches appear first and remain available if the model is missing.
- **Open a card** to edit its details, retry a missing preview or visit the original. Favorite links for quick access or use Rediscover to shuffle older material.
- **Settings → Network access** shows preview progress. Pause or resume previews, choose how many pages load at once, or pause them on battery. On battery, Stash otherwise loads one page at a time. Links you retry from a card or selection go first.
- **Collections → Smart collections** saves groups of filters joined by AND or OR. Filter by site, type, tag, topic, status, date, source details and more. Links join and leave as they change, with live counts.

- **Collections → Projects** shows nested collections as a tree. Open a project to include its subprojects, change its order, or rename and move it with everything inside. Backups include projects, their order and smart collections.

Use the [command line and read-only integrations](cli.md) to search from a launcher, export Markdown or CSV, or connect a single collection to an MCP host.

### Import and restore

- **Import bookmarks** shows new links, duplicates, invalid addresses and conflicts before it saves anything. It accepts browser HTML, .stash backups and older Stash JSON exports. For .stash.age files, choose **Restore encrypted backup** inside Import bookmarks. Keep existing records or fill missing fields on duplicates. Existing values, collections and previews are preserved.
- **Scheduled backups** in Settings can keep 2 to 30 daily or weekly restore points. Incremental backups store changed records and reuse unchanged records from a full copy. Restore through the same Settings view. To move scheduled backups, keep the library directory together. Use a manual export for a standalone backup.

On Linux, the native import and restore review dialogs require Zenity.

### Keep your previews when moving Stash

Use a Stash backup to move your regular bookmarks. Copy [private collections](#private-collections) separately. If you copy the data folder by hand, quit Stash first and keep **library.pictures** together with **library.sqlite**. The folder contains saved captures, including pictures of pages that may no longer be available. Missing or damaged files leave text on the card and prevent a complete backup. Restore the folder from the same library copy or restore a prior Stash backup into an empty library.

Stash moves existing JPEG previews into shared files in the background. You can pause this work with the preview controls. Allow extra disk space during the upgrade. SQLite keeps released space available for reuse. Earlier releases cannot open the upgraded library. [Preview sizes and upgrade details](preview-storage.md)

### Encrypt a manual backup

1. In **Settings → Export encrypted backup**, enter and confirm a long, unique passphrase (at least 12 characters). Save it separately, for example in a password manager. **Stash does not save it and cannot recover it.**
2. Save the file with the **.stash.age** ending. The full compressed backup, including previews, notes and offline copies, is encrypted. The filename and file size remain visible. The same 16 MiB per-bookmark limit applies, including embedded data.
3. On another device running a compatible Stash version, choose **Settings → Import bookmarks → Restore encrypted backup**. Enter the exact passphrase, including spaces, and select the file. Review the counts and confirm to add missing links only. Verify the restored library before deleting your original.

Stash streams the existing .stash format through [age](https://docs.rs/age/0.13.0/age/) passphrase encryption. Only ciphertext goes to the temporary export file. Restore checks the entire archive before review, then decrypts and checks it again during import without creating a decrypted archive on disk. A wrong passphrase, damaged or truncated file, or cancelled import leaves the library unchanged. Password processing can take several seconds per pass; cancellation waits for this step. If age reports a work limit, try the original device.

### Search the library

Search matches words across saved details, indexed screenshots and offline articles. Results highlight matches and name their source. Try `site:example.org tag:design is:unread`, `note:meeting`, `duration:>30s` or `reader:honey`. With indexed previews, use `color:blue`, `ocr:launch` or open a resource and choose **Filter by similar layout**. **Save query** keeps the query and whether to include similar meanings.

Stash can suggest one spelling correction for an unknown word of four letters or more. Use `~guide` to include tutorials and walkthroughs. Other English synonym groups include `~photo`, `~developer`, `~movie`, `~colour` and `~favourite`. **Saved searches** lets you opt into recent searches and give recently opened matches a small boost.

### Search text in saved previews

Open **Visual search** and choose **Index previews** for description, color, layout and typography searches. Try “blue sidebar”, “centered hero” or “bold grid”. Stash estimates page structure and prominent lettering from shapes in the preview. It cannot identify exact fonts. Choose **Index previews** again to add these hints to older entries without repeating the optional passes. **Index screenshot text** is a separate, optional pass. It reads existing thumbnails on-device with Apple Vision on macOS or a locally installed Tesseract with English data on Windows and Linux. No OCR engine is downloaded. Pause or close the dialog to stop after the current preview, then run again to resume or include new captures.

On macOS, **Index appearance** is another optional pass. It uses the image models built into the system to label objects and compare overall appearance. Nothing is downloaded. Layout, lettering and color comparisons work on all platforms without this pass.

**Describe the page** accepts words such as `dark blue mountain`. Each word can match one of 12 color names, `dark` or `light`, a layout or lettering hint, a recognized object (English labels), screenshot text or saved text. Pages matching more words come first, and each result lists what matched. To compare pictures, choose **Match a picture from this device** or open a bookmark and choose **Find similar previews**. The chosen picture is never stored.

Enter words in **Words in screenshots** to narrow any of these searches. All word prefixes must match; brackets mark matching text. Small or blurry text may be missed. Both optional passes skip saves marked private and check addresses locally without DNS, so they cannot detect every internal hostname.

Screenshot text can include sensitive information. Up to 4,096 characters per preview are stored in a separate, unencrypted local index. Library searches can match this text and show excerpts. Notes stay unchanged. Choose **Clear screenshot text** to remove that index's contents without deleting previews. **Clear all visual data** also removes text, labels and image vectors. These are database deletions, not secure erasure.

## Capture the active tab

1. In Stash, open **Settings → Browser extension** and click **Connect Chrome**. A window opens with the **Stash Extension** folder.
2. In Chrome, open `chrome://extensions` and turn on **Developer mode**.
3. Drag the folder onto that page, or choose **Load unpacked** and select it.

Click **Save to Stash** on any page to save its URL, title, excerpt and a screenshot of the visible area. Check that area for sensitive information first. Capturing an existing URL updates its image.

Right-click selected text to save a highlight, or an image to save its web address. Right-click the toolbar icon or page and choose **Save as** for five presets.

- **Lightweight** saves the URL. Stash may still fetch public metadata and previews.
- **Visual** adds a screenshot of the visible area. Turn off screenshots under **Options** to disable it.
- **Reader** asks before copying the article’s visible text, including any signed-in content.
- **Complete** adds up to four loaded article images that Chromium permits Stash to copy. Stash skips blocked or oversized images without fetching them again. It stores text and JPEGs without page scripts or styling.
- **Research** adds a review step for notes and a collection before sending the article and images to Stash. Review requires a regular browser window.

### Save and search tabs

Turn on **Options → Add notes and collection before saving** in the toolbar menu to review every capture first: page, screenshot region, image, highlight or article. Nothing is sent to Stash until you click **Save**.

Choose **Review page or tabs with notes…** to save just this page, its Chrome tab group, or the current window. Group and window actions ask for temporary permission to read tabs and tab group names, then release it after taking a snapshot. Leave the collection blank to file each tab in a collection named after its tab group. Only eligible HTTP(S) links from the source window appear. Review the URLs for private data, uncheck anything sensitive, enter a collection and notes, and click **Save**. Each batch accepts up to 200 links. Stash leaves existing bookmarks unchanged and reports duplicate counts. The review saves the displayed snapshot even if other tabs navigate later. No screenshots are included. Links that you already have show **Already in Stash** and their collection. Open **Related in your library** for similar saved links. The desktop app may still fetch public metadata and previews. Run `node tests/capture.mjs` to check the extension with simulated browser APIs.

Choose **Search Stash library…** to search saved links with the same terms and filters as the app. Search, saved state and related links come from the local library and work while Stash is closed. Only the extension's own window receives them, never a web page. Chromium cannot open the review in a private window, so reviewing or adding notes there shows an error and saves nothing.

If you move the app, click **Connect Chrome** again. Search on macOS can load the same folder from its Extensions settings. See [Chromium packaging and native host setup](chromium.md) for ZIP verification, reconnect, upgrade, removal and browser support.

### Screenshots

Choose **Save screenshot region…** from the toolbar or page context menu. Drag over part of the visible page and release to save, or press Escape to cancel. Chromium takes a temporary visible-tab image after selection; the extension sends only the cropped JPEG, URL and title to Stash. Switching tabs, scrolling or resizing can cancel the selection. Turning off screenshots disables region saves too.

Choose **Save full-page screenshot…** to scroll the page and save a stitched JPEG after confirmation. Scrolling can load more content. Keep the same tab active and avoid scrolling while it runs. Captures are limited to 16 screens or 16,000 CSS pixels, downscaled to fit 1280 × 12000. Fixed headers may repeat. Changing page heights, horizontal overflow and oversized screens can prevent capture. Disabling screenshots disables both full-page and region capture.

## Offline articles and PDFs

Article copies are included in backups. Use **Settings → Offline reader** to set the storage budget for text and encoded images, including items in Trash. Each article can have eight copies, each with up to 256 KiB of text and 512 KiB of pictures. Lowering the budget never discards a copy. Restoring a backup can exceed the budget. Increase the budget or remove an old version before saving another copy. Search `has:reader`, open **Read offline**, select a version to pin it or review how much space removing it will free. In offline mode, opening a link with a saved copy goes straight to the reader.

For PDFs, open the saved resource, choose **Archive a local PDF → Choose PDF…**, then select a file you have downloaded. Stash keeps the original bytes. **Read offline** renders one page at a time as an image with the bundled macOS helper or a local `pdftoppm` on Windows and Linux. If rendering fails, **Export original PDF…** still works. Only open exported PDFs you trust. Stash never opens them automatically.

PDFs and full-page screenshots share a 6 MB limit per link across versions and count toward the reader budget. Both are included in backups. Article text is searchable. PDFs and screenshots saved this way do not have text extraction. To use the new capture options, reconnect Stash and reload extension 1.2.

### Highlights and research

Choose **Review selected text and nearby text in Stash…** to include up to 80 characters on each side of a browser highlight. Check the quote and surrounding text before saving. This option works in ordinary web pages and excludes text inputs and frames. **Save selected text to Stash** saves just the quote.

In **Read offline**, select text and choose **Highlight selection**. The quote keeps its original URL, capture time, and up to 80 characters on either side. Open **Highlights** to search quotes and annotations or jump to the exact passage in the original copy. Removing that copy leaves the quote and context on the resource, marked **Detached**. Annotate in **Edit resource**; search the library with `has:highlights` or `note:keyword`.

Use **Select** to choose up to eight saves and **Ask selected** to compare passages by date. The default searches local evidence only. With Qwen installed, choose a draft and follow each citation to its saved text and card. Opening the original website requires network access. A draft can misinterpret a quote even when the numbers match.

For a larger model, place a trusted Qwen3-compatible GGUF file named `research.gguf` beside the library in `local.adib.stash` under Application Support on macOS, LocalAppData on Windows or the local data directory on Linux. Reopen Stash and choose **Draft with research.gguf**. This uses the installed completion engine and the same short context as the default. Stash does not download this optional file.

### Document and design previews

Stash reads available dimensions from Photoshop, GIMP and SVG headers and identifies EPS files. With previews enabled, Stash can show the first page of a PDF up to 6 MB. The Mac app uses Core Graphics. Windows and Linux need Poppler’s `pdftoppm` on PATH. Stash does not download a renderer or send files to a conversion service. If rendering fails, the saved link remains available.

## Private collections

Choose **Library settings → Private collections** to create a separate encrypted file. Choose a unique passphrase of at least 12 characters and store it in a password manager. All private collections in this library share that passphrase. Stash cannot recover it.

Add a link with its collection name, URL and optional title and notes. Search within the dialog. Choose **Lock** or close the dialog when finished. Stash keeps private entries out of global search, previews, AI, Trash, the extension, CLI and MCP. Copying a URL puts it on the system clipboard. Adding an existing public bookmark here leaves the original bookmark and any earlier backups unchanged.

**Back up private collections separately.** Quit Stash and copy `private-collections.age` from the library folder to a safe location. Regular exports, encrypted bookmark backups and scheduled snapshots omit this file. To restore, quit Stash, preserve any existing file, and place the copy in the target library folder. Open Private collections and use the original passphrase. The file holds up to 5,000 links or 8 MiB of serialized entries, whichever comes first.

## Privacy and storage

Stash keeps the SQLite database, cached previews and optional models on your machine. The backup passphrase protects manual encrypted backups. Stash stores its live library, scheduled snapshots, plain .stash backups and CLI exports as readable files. Files inherit any encryption provided by the volume they are on. Protect these files like your browser history. Encryption protects a locked volume and leaves earlier copies as they were.

| Platform | Library directory |
| --- | --- |
| macOS | `~/Library/Application Support/local.adib.stash` |
| Windows | `%LOCALAPPDATA%\local.adib.stash` |
| Linux | `$XDG_DATA_HOME/local.adib.stash` or `~/.local/share/local.adib.stash` |

### Move the library to another directory

1. Export an encrypted backup and keep the original library directory. Quit Stash and close its browser extension and CLI/MCP sessions before copying. Run `stash --cli library-location` to find the active directory. See [CLI setup](cli.md) for the executable path on your platform.
2. Copy the whole directory to a destination outside the default library directory. Keep `library.sqlite`, any SQLite journal files, `library.pictures`, the snapshot directory and its index, preferences and any local AI models together. Use a local disk or a drive that is mounted exclusively on this computer while Stash runs. The copy includes existing CLI/MCP collection grants. Review those grants before connecting integrations on another device.
3. Run `stash --cli library-location --write "/absolute/path/to/library"` with the copied directory's absolute path. Stash checks the database and looks for missing or truncated saved preview files before recording the new directory. A rejected location leaves the existing selection in place.
4. Open Stash and check your links, previews, offline copies and scheduled snapshots. Check the browser extension and CLI if you use them. Keep the original or a verified backup until the new copy is working.

If the destination is unavailable, reconnect the drive before starting Stash. Desktop, CLI/MCP and the native browser host use the same selection. With all Stash sessions closed, run `stash --cli library-location --write --default` to return to the default directory or select a different existing copy. Each directory has its own data. Switching does not copy or merge any edits. Use the same copy-and-select steps to recover on another device running a compatible version of Stash.

### Lock a library volume on macOS

1. Mount a separate password-encrypted APFS data volume using macOS. Keep its password and any available recovery information in a separate password manager. Stash never receives the volume password. [Apple’s guide to encrypted volumes](https://support.apple.com/guide/disk-utility/encrypt-protect-a-storage-device-password-dskutl35612/mac)
2. Quit Stash and follow the library copy steps above. Run `stash --cli library-location --write --protected "/Volumes/Private Library/Stash"` with your own absolute path. Stash checks that the volume is encrypted and unlocked, and that the copied folder contains no symbolic links or items on other volumes.
3. Close integrations and other apps using the volume. Choose **Library settings → Lock and quit…** and confirm to quit Stash and lock the entire encrypted volume. If Stash is already closed, use `stash --cli lock-volume --write`. Stash never forces an unmount. If the volume is busy, check its status in Disk Utility and lock it there. To reopen, unlock and mount it through macOS before starting Stash. Desktop, the CLI, MCP and browser capture require the original volume at the selected location. A volume mounted at the old path with a different identity does not open in its place. Avoid forcing the volume to unmount while a Stash session has it open.
4. On another Mac, unlock the volume and run the same protected selection command. If you lose the volume password and any recovery access, restore an independent encrypted backup using its separate backup passphrase.

Keep the database, previews, indexes and snapshots together on the protected volume. Stash uses memory for SQLite scratch and keeps its temporary PDF and screenshot files on the volume. The macOS preview helper uses a nonpersistent WebKit session. While mounted, the library is accessible to apps running as you, including integrations you have enabled.

The protected desktop window uses a nonpersistent WebView. Board names and tile notes, saved searches, optional recent searches and visit tracking, and desktop settings live in the protected library database. They travel with a full library copy but are not included in bookmark backups or snapshots. Automatic desktop update checks start off in a new protected library.

Opening a protected library does not import or erase the previous WebView profile. Earlier boards, searches and preferences stay in that profile and are visible again when opening an unprotected library. Earlier library copies, manually exported files, and browser history also inherit the protection of their own storage locations.

### Network access

Saving or importing links contacts their source sites and image hosts. X and YouTube links may use their public embed services. YouTube video pages are also read for the duration and date. Screenshot fallbacks can run web scripts and load third-party resources in a temporary browsing session. They do not reuse your browser login. Some pages block previews or require sign-in. Use the extension for those. Stash stores a thumbnail and metadata, not an archive of the page or video.

To limit one website, open **Settings → Network access → Website rules**. **No browser previews** stops Stash from opening its pages to take a screenshot. **No automatic requests** also stops page details, preview images and release checks. Stash still organizes those links on your device from the text it already has. **All other websites** sets the default, and a website’s own rule replaces it, so you can also allow just some sites. The save dialog tells you when a link is limited. Rules match the saved address, ignoring `www.`. Subdomains need their own rule. Stash checks server redirects before opening a preview. Other pages can still load content from a limited site. On Windows and Linux, page scripts can also redirect a preview there. Limiting a site also stops a browser preview of it that is already running. Rules stay on this device and are not part of backups.

## Inside Stash

The Svelte interface calls a Rust core through Tauri. SQLite FTS5 indexes saved metadata. Background workers enrich links and cache thumbnails without blocking the save dialog. Installers include [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT). AI setup downloads [BGE small English](https://huggingface.co/CompendiumLabs/bge-small-en-v1.5-gguf) and [Qwen3 1.7B](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF) from Hugging Face and checks their SHA-256 before use. Their respective licenses apply.

[Back to the guide](#stash-user-guide) · [Back to Stash](../README.md)
