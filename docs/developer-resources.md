# Developer resources

Save a documentation URL with its heading fragment, such as
`https://example.org/guide#install`. Use a collection for the project.
When Stash can read a GitHub repository page, its source details can
include the first README paragraph.

Open a saved resource and expand **Code and versions**. Paste a snippet
(up to 32 KiB), label its language and optionally pin a version. Select
**Save developer notes**. Stash preserves indentation and newlines, colors
common tokens and copies plain text. Snippets are never executed.

Search for `has:code collection:work` to narrow the library to project
snippets. Use `is:tracking` to review links with active release checks.
The list receives a flag instead of the code. Open the resource to see it.

## Release checks

For a public GitHub repository or npm package, select a daily or weekly
interval and save. Stash displays the exact feed URL before you opt in.
The first check runs when you save online. Later checks run when you
open that resource after the interval elapses. There is no background
polling or system notification. Choose **Off** and save to stop checks.

Stash sends the repository or package identity to the public service.
The saved URL query, fragment, snippet and pinned version stay local.
A release with a different tag is marked for review. This compares text
and makes no assumptions about version ordering. Dismissing a release
hides the alert for that tag. When offline, Stash shows cached data.
Failed checks keep the last known release and show the retry time.
Rate limits and access denials delay checks for a day.

A Stash backup includes your snippet, language and version. Restoring
leaves network checks off. Treat backup files as sensitive.
