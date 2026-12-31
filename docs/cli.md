# Stash command line

Open the desktop app once to create or upgrade your library. Invoke the executable directly. On macOS use `/Applications/Stash.app/Contents/MacOS/stash`. On Windows launch the installed executable with redirected standard streams and wait for it to exit.

```sh
stash --cli list 10
stash --cli search 'café' 25
stash --cli add --write 'https://example.org/guide' 'Guide "β"' 'Reading'
stash --cli health
stash --cli export markdown reading.md
stash --cli export csv reading.csv
stash --cli backup library.stash
```

Each command runs locally without loading models or starting background workers. The desktop app can enrich new links when online. Use a quoted argument for each value. Titles and collections are optional, in that order. Use an empty title to supply just a collection. Duplicate adds return `{"saved":false}`. Search uses desktop keyword filters. List and search report `total` and return up to 50 `items` by default. Supply a limit from 1 to 500.

The CLI prints one JSON object to stdout on success and exits 0. Errors go to stderr as JSON. Exit 2 means invalid command syntax. Exit 1 means the operation failed, including access denial, invalid URLs, an unavailable database or a file conflict. Use `--cli help` for syntax. The MCP session below uses JSON-RPC instead.

The local owner commands access all active bookmarks, including private links. Exports create a new file and refuse to replace an existing path. Markdown and CSV include titles, URLs, collections, tags and notes. CSV prefixes formula-like cells with an apostrophe. Backups use Stash’s compressed format with previews and an integrity check. None of these files is encrypted.

`stash --cli library-location` reports the selected library path and whether it is available and protected. On macOS, `stash --cli library-location --write --protected "/absolute/path"` selects a closed copy on a supported encrypted APFS data volume. See [Lock a library volume on macOS](guide.md#lock-a-library-volume-on-macos).

## Read-only integrations

Choose an existing collection after reviewing the titles and URLs it contains.

```sh
stash --cli grant --write 'Reading'
stash --cli read 'Reading' 'guide'
stash --cli revoke --write 'Reading'
```

The local `read` API and MCP tool return up to 20 titles and URLs from that exact collection. Subfolders, topics, private-flagged links and notes are excluded. An empty query lists recent matches. Grants apply to the collection **name** including future links and reused names. Revoke before changing the collection. The project editor blocks renames and moves into granted paths, including matching subprojects. Moving links away leaves the grant on the old name. Each request rechecks access, including requests in an existing session. Grants are local and excluded from backups.

To enable [MCP over stdio](https://modelcontextprotocol.io/specification/2025-06-18/server/tools), grant the collection and configure a trusted host with an absolute executable path.

```json
{
  "mcpServers": {
    "stash": {
      "command": "/Applications/Stash.app/Contents/MacOS/stash",
      "args": ["--cli", "mcp", "Reading"]
    }
  }
}
```

The session exposes only `search` with one string argument `query`. No listener is opened. A connected host may forward results to a remote model. Treat returned text as untrusted. Collection grants limit this interface. Software with shell or filesystem access as your OS user can still invoke owner commands or read the database.

## Workflow examples

- **Raycast** — pass a script command’s first argument to `stash --cli read 'Reading' "$1"` and display the result in full output mode.
- **Alfred** — use a Script Filter with argument input and pipe the same command through `jq '{items: [.items[] | {title, subtitle: .url, arg: .url}]}'`. Connect it to Open URL.
- **Obsidian** — export Markdown to a fresh file inside a private vault. Check vault sync settings first because the file includes notes from all collections.
- **VS Code** — add a process task with the executable as its command and `["--cli", "read", "Reading", "${selectedText}"]` as its argument array.
- **Chrome** — connect the Stash extension in Settings, then use the context menu to save a URL or selected text. Check the result with `stash --cli list 5`.
