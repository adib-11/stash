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

Run **Windows upgrade smoke** manually from the repository’s Actions tab and
enter the run ID of a successful **Desktop** build from `main` newer than
the v0.6.0 release commit. A candidate may still have the same version
number. The test requires the installed executable to change.
A fresh hosted Windows runner downloads that build’s installer,
checks the pinned v0.6.0 installer, installs the candidate in place, then
reinstalls v0.6.0 and restores the saved fixture. It verifies the bookmark,
preview, offline text, preferences and model file after each change.

For interactive Windows or Chrome verification, use an isolated OS account.
On Windows, use the previous installer to create a test library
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

## Firefox and Safari adapter evaluation

The current package targets Chrome. This evaluation compares the capture code
and native host with browser documentation. Both adapters still need an
installed-browser prototype.

### Firefox desktop

- Reuse the Stash request and response payloads over native messaging. Package an
  MV3 event page using `background.scripts` and set a stable
  `browser_specific_settings.gecko.id`. Register a per-user Mozilla host manifest
  with that ID in `allowed_extensions`. Firefox starts the host with the manifest
  path and add-on ID, so the desktop must recognize that caller shape alongside
  its existing Chrome origin check. Mozilla signing can provide a signed XPI for
  self-distribution or an Add-ons listing. [Background scripts](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/manifest.json/background),
  [native messaging](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging),
  [native host locations](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_manifests#manifest_location),
  [XPI distribution](https://extensionworkshop.com/documentation/publish/self-distribution/).
- Page save and library search are the smallest port. Visible screenshots can
  keep the `activeTab` permission on Firefox 126 and later. Group review needs
  the `tabGroups` API from Firefox 139. Region and full-page capture depend on
  checking the selected document before and after every frame. MDN lists
  document-targeted script injection from Firefox 153, so gate those capture
  modes on that capability and leave the document check in place. [Visible
  capture](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/API/tabs/captureVisibleTab),
  [tab groups](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/API/tabGroups),
  [document targeting](https://raw.githubusercontent.com/mdn/browser-compat-data/main/webextensions/api/scripting.json).

### Safari on macOS

- Package the WebExtension in a signed macOS app extension target. Safari routes
  `sendNativeMessage` to the containing app's native extension handler. The
  handler can bridge validated requests through an App Group. Prove that
  Stash can use the user's selected library through that bridge, including when
  the desktop is closed, before offering the same library features as Chrome.
  Apple supports distribution through the Mac App Store or with Developer ID
  signing and notarization. [Packaging](https://developer.apple.com/documentation/safariservices/packaging-a-web-extension-for-safari),
  [native messaging and App Groups](https://developer.apple.com/documentation/safariservices/messaging-between-the-app-and-javascript-in-a-safari-web-extension),
  [distribution](https://developer.apple.com/documentation/safariservices/distributing-your-safari-web-extension).
- Start with an explicit single-page save and verify Safari's per-site consent.
  Safari supports visible screenshots. The existing region and full-page
  checks also need document targeting, listed from Safari 18.4. Test these
  flows with the capture worker and tab-switch handling before enabling them. Safari has no
  `tabGroups` API, and whole-window review needs a separate permission design
  because Safari requires site access to read tab URLs. [Safari API notes](https://developer.apple.com/documentation/safariservices/assessing-your-safari-web-extension-s-browser-compatibility),
  [document targeting](https://raw.githubusercontent.com/mdn/browser-compat-data/main/webextensions/api/scripting.json),
  [tab-group compatibility](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/API/tabGroups#browser_compatibility).

Validate each prototype with synthetic bookmarks in a clean browser profile
and isolated library. Include permission denial, a tab switch during capture,
private windows, desktop closed, moved app, reconnect and uninstall.
