# Keyboard and screen reader tests

Run with VoiceOver on macOS, NVDA on Windows and Orca on Linux. Repeat at 200% zoom with reduced motion and high contrast. Check visible focus, readable labels and announcements.

- Use Cmd/Ctrl+N to save links. Check invalid links remain editable and successful saves announce their count.
- Use Cmd/Ctrl+K to search. Verify result counts and selected filter states. Tab to a card.
- Use arrows in grid and compact views across the 48-item boundary. Home and End move to the first and last loaded cards. Tab reaches favorite and open actions. Check the favorite state.
- Press Enter to inspect. Tab through actions and press Escape to return to the same card, including after scrolling. Check editing and cancellation.
- Import a backup and verify progress, completion and failures with keyboard only.
- When bulk editing and recoverable trash ship, test selection without dragging, confirmation, undo, restoring and focus after removal.

## Navigation and feedback

- Use Space on a card to preview, then Escape to close. Copy the link and verify it in a local text editor.
- Load a second page and scroll into it. Switch to Favorites, then use Alt+Left and Alt+Right or Cmd+[ and Cmd+] to check position and filter history.
- With a test library, simulate a failed edit. The heart should change immediately, then revert and announce the error.
