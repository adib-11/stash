# Stash capture for iOS 17+

This development app and Share extension use the [local inbox](../../docs/mobile-inbox.md).
They accept one public HTTP(S) URL or one image file up to 12 MiB at a time.
The extension previews the cleaned URL or a thumbnail, then commits the note,
destination and URL or original image bytes before dismissing. Host and
extension share only the App Group database. Its directory uses complete file
protection and is excluded from backups. Uninstalling the app can lose all
queued items.

Collections here are local labels. They have no desktop permissions. Pairing,
desktop delivery and automatic retries over a network are unavailable.
The host reads queued, delivered and failed states from SQLite. Only synthetic
tests supply delivery receipts. A future transport must enroll separately,
map local labels to authorized IDs and canonicalize URLs with the desktop
cleaner before assigning a journal identity.

## Build and test from this directory

Use full Xcode. The unsigned build checks the host, extension and both copies
of the schema. The Swift test runs on macOS with a temporary database.

```sh
xcodebuild -project Stash.xcodeproj -scheme Stash -destination 'generic/platform=iOS' \
  -derivedDataPath ./build CODE_SIGNING_ALLOWED=NO build
app=build/Build/Products/Debug-iphoneos/Stash.app
cmp ../inbox.sql "$app/inbox.sql"
cmp ../inbox.sql "$app/PlugIns/Share.appex/inbox.sql"
xcrun swiftc Inbox.swift InboxTest.swift -o build/inbox-test
build/inbox-test
```

## Device validation checklist

1. Configure a signing team and unique bundle IDs. Use the same registered App
   Group for both targets in Stash.entitlements and Shared.swift. Install the
   host and enable Stash in the iOS share menu.
2. With airplane mode on, share a Safari URL before opening the host. Reopen
   the host and check the queued row. Add a local collection, share a
   screenshot and a photo with notes into it, then restart. Open both photos.
3. Repeat with dark mode, VoiceOver and the largest accessibility text size.
   Verify that the preview, collection, note, Save and Cancel remain reachable.
4. Cancel a share, reject a file over the limit and try saving when storage
   is full. Confirm no success is displayed for an uncommitted save. Check
   the 12 MiB ceiling and extension memory usage on supported devices.
