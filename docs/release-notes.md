**Install 0.7.0 once to get future updates inside Stash.** If you have 0.6.0 or earlier, back up your library and replace the app using the installer below. The extra files ending in `.sig` or `.app.tar.gz` are for Stash itself.

| Computer | Download |
| --- | --- |
| Mac with Apple Silicon (M1 or newer) | `Stash-Mac-Apple-Silicon.dmg` |
| Mac with an Intel processor | `Stash-Mac-Intel.dmg` |
| Windows 10 or 11 | `Stash-Windows-Setup.exe` |
| Ubuntu 22.04+, Debian 12+ | `Stash-Linux.deb` |
| Other Linux | `Stash-Linux.AppImage` |

**First launch:** Stash does not have a paid Apple or Microsoft signing certificate, so your computer asks you to confirm once. The [README](https://github.com/adib-11/stash#install) shows the clicks.

**AI summaries:** click **Set up** in the app. It downloads 1.14 GB once, and an interrupted download continues where it stopped. No Python, terminal or account needed.

## New in 0.7.0

- **Update from Stash.** On Mac, Windows and Linux AppImage, a prompt appears when a compatible signed update is available. Choose **Download and install** or **Remind me later**. Stash verifies the download before installing. Follow the Windows installer or select **Restart Stash** when prompted. Debian package users should continue to update through their package manager.
- **Keep private collections separate.** Use Library settings to create a passphrase-protected collection. Back up `private-collections.age` separately. Ordinary exports and scheduled snapshots omit private links.
- **Move your library.** Select a complete copy on another drive. On Mac, use a separate password-encrypted APFS volume and choose **Lock and quit** to lock the entire volume.
- **Save from Chromium.** Download `Stash-Chromium.zip` for the packaged extension. See the [browser guide](https://github.com/adib-11/stash/blob/v0.7.0/docs/chromium.md) for setup and reconnection.
- **Navigate faster.** Keep your place while browsing and undo recent organization changes.

## Recovery

Keep a backup before upgrading. If installation fails, reopen Stash and retry. For manual installation and rollback, follow the [recovery guide](https://github.com/adib-11/stash/blob/v0.7.0/docs/guide.md#update-or-recover-stash).
