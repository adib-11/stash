# Keyboard and screen reader tests

Run with VoiceOver on macOS, NVDA on Windows and Orca on Linux. Repeat at 200% zoom (Cmd/Ctrl and +, five times on macOS and Linux) with reduced motion and high contrast. Check visible focus, readable labels and announcements.

- Use Cmd/Ctrl+N to save links. Check invalid links remain editable and successful saves announce their count.
- Use Cmd/Ctrl+K to search. Verify result counts and selected filter states. Tab to a card.
- Use arrows in Grid, List and Masonry at both densities across the 48-item boundary. Home and End move to the first and last loaded cards. Tab reaches favorite and open actions. Check the favorite state.
- Press Enter to inspect. Tab through actions and press Escape to return to the same card, including after scrolling. Check editing and cancellation.
- Import a backup and verify progress, completion and failures with keyboard only.
- Test selection without dragging, confirmation, undo, restoring and focus after removal.

## Navigation and feedback

- Use Space on a card to preview, then Escape to close. Copy the link and verify it in a local text editor.
- Load a second page and scroll into it. Switch to Favorites, then use Alt+Left and Alt+Right or Cmd+[ and Cmd+] to check position and filter history.
- Open a nested project and activate All collections. The project tree should still be expanded, with focus and scroll returned to that project.
- Interrupt Show more in a test library. Verify the loaded results remain usable, the retry control keeps focus, and a successful retry focuses the first new card.
- With a test library, simulate a failed edit. The heart should change immediately, then revert and announce the error.

## Library views

- Use the sidebar to open Inbox (unfiled links), Recent (last 30 days) and Unread. Tab to the Sidebar width separator and press Left or Right to resize it by 10 pixels. Home and End choose the minimum and maximum widths. Collapse the sidebar and check the icons still have accessible names. Narrow windows switch to icons automatically.
- Open View options and use the arrow keys to choose the layout and density. Press Escape to return to View options. Left and Right move between cards in reading order. Up and Down move within a column. Check that Show more focuses the first new card.
- In a window at least 1,100 pixels wide, enable Side inspector. Press Space on a card and move between cards with the arrow keys. The preview follows focus. Press Enter to move into the inspector and Escape to return to the card. In narrower windows, details open in a dialog.
- With the inspector off, enable Preview on hover. Point at a card, then press Escape. Focus should stay put. Space on a card provides the keyboard alternative.
- Scroll past the first page, wait a moment and reopen Stash. Check the same card appears at the same position. A text search should leave the last browsing position intact.
- In both themes, check the progress and placeholder text while a link saves, a site's icon or fallback symbol, the date, empty views and Try again after a failed load.

## Organizing resources

1. Choose Select. Press Enter on cards to toggle them. Use Shift-click for a range or Select loaded for every loaded page. For keyword searches and filters with more pages, Select all results includes unloaded cards. Toggle individual cards to exclude them. Loading more keeps the selection. Escape or changing the search clears it.
2. Choose Organize to set favorites, move to a collection, add comma-separated tags or move the selection to Trash. Check the count before confirming.
3. Undo the latest batch using the notification or Settings during the session. An intervening edit to the same field blocks undo. The next batch or a restore replaces the undo history.
4. Open Settings → Trash to restore individual resources after a restart. Trash stays local and is excluded from library exports. Restores never replace an existing URL.
5. Focus a card. Right-click or press Shift+F10 to open Link actions. F2 edits the title in place. Press Enter to save or Escape to cancel. M moves the card to an existing or new collection. With the mouse, drag a card and release over the destination in the collection list. Delete opens a confirmation before moving the card to Trash.
6. In Settings → Trash, choose Delete for one item or Empty Trash. Check the count before confirming. Cancel should have focus first. Permanent deletion cannot be undone. Offline copies shared by other resources remain available.
7. Automatic deletion defaults to Never. Choose 7, 30, 90 or 365 days and review how many items would be deleted immediately. Confirm only on a test library. Stash checks for expired items at startup and hourly while running. Switch back to Never to keep future items indefinitely.

## Quick search

Run `npm run build` and `python3 tests/launcher.py` with Python Playwright and Chrome installed for the synthetic keyboard checks. Run `python3 -m playwright install webkit`, then add `webkit` to the test command to cover the engine family used on macOS and Linux. The test mocks Tauri events, shortcuts and clipboard access. Repeat the native shortcut checks below on each platform.

- Press Cmd/Ctrl+Shift+P to search up to eight local results. Arrow keys change the selection. Enter inspects a resource, Cmd/Ctrl+Enter opens its URL. Tab moves directly from the search field to the selected result’s actions. On macOS, Tab reaches buttons outside this flow only with Option+Tab or with Keyboard navigation enabled in System Settings. Copy a URL or Markdown, toggle a favorite, edit, add tags, choose a collection or confirm moving to Trash. Enter a new collection name to create it by filing the selected link. Escape returns to the original control. If that link disappeared, focus returns to library search.
- Tab past result actions to Save links, Paste links or Undo when available. Review pasted links before saving. Cmd/Ctrl+N and Cmd/Ctrl+K also work from Quick search.
- In Settings → Shortcuts and saved searches, choose Cmd/Ctrl+Shift+J, U or L to summon Stash from another app while Stash is running. Off is the default. Some desktop environments reserve shortcuts or restrict global hotkeys.
- Verify a shortcut conflict keeps the previous binding. macOS lets two apps register the same shortcut without an error, so Stash cannot report that conflict there. Choose another key if both apps respond. Select Off, restart and check the shortcut is released. Trigger the shortcut during an edit and verify the draft remains intact.
- Check copying Markdown, editing tags, changing favorites, moving to Trash and undo. Use the browser extension shortcut Ctrl+Shift+Y (Cmd+Shift+Y on macOS unless remapped) to save an active browser tab.

## Results

### Screen readers

No screen reader run is recorded yet. Record the OS, browser engine and reader versions with each result.

| Platform | Reader | Status |
| --- | --- | --- |
| macOS, WKWebView | VoiceOver | Not run |
| Windows, WebView2 | NVDA | Not run |
| Linux, WebKitGTK | Orca | Not run |

### Automated browser checks

Run `npm run build`, `python3 -m playwright install webkit` and `python3 tests/accessibility.py`. The test uses mocked data and keyboard activation. It checks focus, accessible names, live-region updates, emulated forced colors, contrast and reduced motion, and layout in the minimum and default windows at 200% zoom. It cannot show what a screen reader speaks or how the packaged app behaves.

| Date | Engine | OS | Result |
| --- | --- | --- | --- |
| 2026-12-31 | Chrome 159.0.8154.113 | macOS 27.3 (26C62), arm64 | Passed |
| 2026-12-31 | Playwright 1.60.0 WebKit 26.4 (build 2287) | macOS 27.3 (26C62), arm64 | Passed |

Zoom is simulated by halving the viewport. In WebKit on macOS, Tab skips buttons by default. Use Option+Tab or turn on Keyboard navigation in System Settings.

These checks found and now cover:

- Focus was lost after failed saves, Show more, clearing a search or selection, opening a collection, removing a favorite and starting a restore.
- Messages appeared in newly inserted status regions, or behind an open dialog where assistive technology cannot reach them.
- AI setup failures and finished previews were not announced. Restores announced every progress step, and each search announced zero results first.
- Focus rings had low contrast and the search field had none in forced colors. Increased contrast had no styles.
- The app had no zoom shortcut, and the selection bar covered cards at 200% zoom.
