# Chromium extension and native host

**Target: Google Chrome on macOS, Linux and Windows.** The optional ZIP contains
the same extension files as **Connect Chrome**, not the desktop app or an
installer. It is unsigned, has no automatic updater and still requires Developer
mode. Other Chromium browsers may use different native host locations; Stash
does not register them separately.

When a release includes `Stash-Chromium.zip`, use its `SHA256SUMS.txt` entry to
verify the download before extracting it. Use a ZIP from the same release as
your desktop app.

## Build and verify locally

From a trusted checkout, with Python 3.9+ and Node.js 22.12+:

```sh
npm run test:chromium
npm run package:chromium
npm run check:chromium
```

The npm commands use `python3`. On Windows without that alias, run
`py -3 -m unittest discover -s tests -p test_chromium.py`, `node tests/capture.mjs`,
`py -3 scripts/chromium.py` and `py -3 scripts/chromium.py --check` in order.

Packaging replaces `stash-chromium.zip` in the repository root. It uses only
the listed files in `scripts/chromium.py`, fixed order, permissions and timestamps,
and no compression. It rejects missing or symlinked inputs, checks manifest
entry points and permissions, and derives the Chrome ID from the public key.
Both commands print SHA-256. **Check** compares the entire ZIP with a fresh
in-memory build without modifying it. To verify an existing ZIP, put it in the
root as `stash-chromium.zip` and run **check only** against the corresponding trusted revision. A
matching digest is not a signature. Tests compare the package to the Rust export
list and simulate browser capture; they do not install or launch Stash.

`python3 tests/extension.py path/to/stash` runs the real extension in an
installed Chrome with a temporary profile, home and library. It needs Python
Playwright. It covers denied page access, tab switches, notes, tab groups and
library search with the desktop app closed. Chrome's own permission prompt
cannot be clicked headless, so check **Deny** and **Allow** by hand.

## Permissions

| Permission | Use |
| --- | --- |
| `activeTab`, `scripting` | Read the page you click on, only after the click |
| `contextMenus` | Toolbar and page menus |
| `nativeMessaging` | Talk to the local Stash app |
| `storage` | Two capture options, and one capture waiting for review in memory |
| `tabs` (optional) | List tabs after you choose **Tab group** or **This window** |
| `tabGroups` (optional) | Read group names in that same step, to name collections |

Chrome asks for the two optional permissions together, as "Read your browsing
history" and "View and manage your tab groups". The extension removes both as
soon as it has the list, and never changes a tab or group. There are no host
permissions or content scripts. Library search, saved state and related links
need no extra permission: the extension page asks the native host, which checks
the extension ID. Web pages cannot open that page or the host.

## Connect and test

1. Put Stash in its permanent location. Open **Settings → Browser extension →
   Connect Chrome**. This registers the current user's native host and writes
   the bundled **Stash Extension** folder. This step is required even with a ZIP.
2. Use that folder **or** extract a verified ZIP to a clean, permanent folder
   with `manifest.json` at its root. Don't load both copies. In
   `chrome://extensions`, enable **Developer mode**, click **Load unpacked** and
   select the folder, not the archive.
3. Verify the displayed ID is `fpoiceeolaiiocjejgmpegnepcicofkn`. Stash reads
   `extension-id` for both the host's allowed origin
   (`chrome-extension://fpoiceeolaiiocjejgmpegnepcicofkn/`) and the process
   argument check. Do not change the public key or widen the allowlist.
4. For a manual smoke test, use an isolated OS account and clean browser profile
   with synthetic data. Right-click **Save as → Lightweight** on
   `https://example.org/` and confirm the link appears. A separate browser
   profile alone does not isolate the desktop library. The bridge is local;
   fetching page metadata or previews may still need network access.

## Reconnect, upgrade and recover

If the badge shows **!**, hover for the error. For a missing host or a moved
app, launch the intended installed copy, click **Connect Chrome** again and
reload the extension in Chrome. Check that the host JSON below points to the
current executable (the AppImage itself on Linux), and that the extension ID
matches. On macOS, Search uses a per-install ID: enable the extension in Search
and reconnect so Stash can check its manifest key and register that origin.

Before upgrading, back up the library and keep the previous verified extension
files. After a desktop upgrade, reconnect to refresh the bundled folder. For a
separate ZIP installation, verify the matching ZIP first, then replace the
folder contents at the same path. Reload the extension and repeat the smoke
test. If verification fails, keep the old folder. If capture breaks, restore
the previous compatible files, reload and reconnect. Don't delete the library.

### Upgrade regression checks

The main packaging workflow runs `python3 tests/upgrade.py /path/to/stash --released-baseline`
on both Mac architectures and x64 Linux. The test checks the pinned v0.6.0
installer checksum before extracting or mounting it. It uses disposable
libraries and runs the new executable from a moved copy. It checks that a
bookmark, its preview and searchable archived text survive the upgrade, and
that the old executable can still read the saved pre-upgrade library. A
synthetic model file and saved preferences are compared byte for byte.
`--previous /path/to/previous/stash` runs the same checks against another
trusted baseline. Use `--previous-package /path/to/v0.6.0/package` to run
without downloading the pinned package again.

Chrome's reconnect dialog and Windows installer upgrades need an isolated
OS account. On Windows, use the previous installer to create a test library
with a bookmark, preview and an offline copy. Set a preference in **Network
access**, then quit Stash and keep a copy of the whole data directory.
Install the candidate over the previous version and check that the same
library and settings open. On any platform, move the app while it is closed,
open the moved copy, choose **Connect Chrome**, reload the extension, and
confirm that it saves to the same library. If the candidate cannot start,
restore the saved directory with the matching previous app version.

## Uninstall

Remove **Save to Stash** in each browser's extensions settings. Delete only
the dedicated unpacked folder. If no other profile or Search installation uses
the bridge, remove the current user's Stash registration:

- macOS: `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/local.adib.stash.json`
- Linux: `$XDG_CONFIG_HOME/google-chrome/NativeMessagingHosts/local.adib.stash.json`
  (default configuration directory: `~/.config`).
- Windows: verify the default value of
  `HKCU\Software\Google\Chrome\NativeMessagingHosts\local.adib.stash` points to
  `%LOCALAPPDATA%\local.adib.stash\NativeMessagingHosts\local.adib.stash.json`.
  Remove only that Stash registry subkey and JSON file.

Leave the parent directories and desktop library intact. Removing the
extension does not erase saved links or screenshots.

## Adapter gaps

- **Firefox:** not packaged. A port needs a Gecko ID, Firefox host registration
  and `allowed_extensions` instead of Chrome origins. The desktop entry point
  currently expects a Chrome origin as its first argument. Adapt and test
  caller validation, background execution, tab groups, permissions and capture
  before distribution. See [Mozilla native messaging](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging).
- **Safari:** not packaged. A Safari Web Extension needs an app extension
  target and a native message handler bridging to Stash, rather than Chrome's
  stdio host registration. Evaluate sandbox access, permissions, tab and
  screenshot APIs, signing and installation separately. See
  [Apple's messaging guide](https://developer.apple.com/documentation/safariservices/messaging-between-the-app-and-javascript-in-a-safari-web-extension).
