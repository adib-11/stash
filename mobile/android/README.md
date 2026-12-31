# Android offline capture

Development build for Android 9 and later. From this directory with JDK 17,
Android SDK 35 and Gradle 8.11.1 run `gradle assembleDebug testDebugUnitTest`.
Install the debug APK on a test device. No network permission is requested.

Share a single web link as plain text, or one photo or screenshot via a
content URI (12 MiB maximum). Review the preview, choose a permitted
collection and optionally add a note. Save waits for a local SQLite commit.
Open Stash from the launcher for the latest 50 statuses. The app starts
with only the local Inbox. Add local collections in the launcher. No enrolled devices, remote collections, delivery
worker or desktop receipts are available yet. Uninstalling loses the local
queue. Use synthetic content only.

The JVM test runs Android SQLite under Robolectric. On hardware, repeat with
airplane mode, large text, dark mode, rotation before save, cancellation,
a revoked URI grant, and a restart after saving. Confirm each action has
one record and failed reads never appear as saved. See the shared
[receipt and retry contract](../../docs/mobile-inbox.md).
