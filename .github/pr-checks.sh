#!/usr/bin/env bash
# Compare the tested merge tree to its base, including both sides of renames.
set -euo pipefail
files=$(mktemp)
trap 'rm -f "$files"' EXIT
git diff --no-renames --name-only -z HEAD^1 HEAD > "$files"
mode=web
while IFS= read -r -d '' file; do
  case "$file" in
    src/*|tests/boards.mjs|tests/developer.mjs|tests/boards.py|tests/launcher.py|tests/accessibility.py|tests/capture.mjs|tests/rules.mjs|tests/discovery.mjs|tests/highlights.mjs|tests/sync.mjs|tests/sync/model.mjs|tests/performance.py|index.html|*.md) ;;
    src-tauri/src/source.rs|src-tauri/src/boards.rs|src-tauri/src/snapshots.rs|src-tauri/src/organize/merge.rs|src-tauri/src/developer.rs|src-tauri/src/backup.rs|src-tauri/src/organize.rs|src-tauri/src/reader.rs|src-tauri/src/visual.rs|src-tauri/src/bench.rs|src-tauri/src/collections.rs|src-tauri/src/library.rs|src-tauri/src/main.rs|src-tauri/src/ai.rs|src-tauri/src/previews.rs|src-tauri/src/chromium.rs|src-tauri/src/cli.rs|src-tauri/src/cli/scoped.rs|src-tauri/src/network.rs)
      mode=native ;;
    *) mode=package; break ;;
  esac
done < "$files"
echo "mode=$mode"
