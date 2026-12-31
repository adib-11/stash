#!/usr/bin/env bash
set -euo pipefail
# Supply the same null-delimited names as git diff --no-renames.
check_route() {
  local expected=$1
  shift
  local paths=("$@")
  git() { printf '%s\0' "${paths[@]}"; }
  local actual
  actual=$(source .github/pr-checks.sh)
  [[ "$actual" == "mode=$expected" ]] || {
    echo "Expected $expected, got $actual for $*" >&2
    exit 1
  }
}
check_route web src/App.svelte 'src/components/My UI.svelte' README.md
check_route native src/App.svelte src-tauri/src/library.rs
check_route native src-tauri/src/bench.rs docs/performance.md
check_route package src-tauri/src/main.rs src-tauri/src/platform.rs
check_route package .github/workflows/desktop.yml
check_route package src-tauri/Cargo.lock src/App.svelte
check_route package unknown
check_route web tests/capture.mjs tests/discovery.mjs
check_route native tests/discovery.mjs src-tauri/src/library.rs
check_route package tests/launch.py tests/capture.mjs
check_route package tests/capture.mjs extension/save.js
check_route package tests/nested/unknown.mjs
check_route native src-tauri/src/backup.rs src-tauri/src/reader.rs src-tauri/src/visual.rs src-tauri/src/organize.rs
check_route web tests/boards.mjs tests/rules.mjs src/Boards.svelte
check_route package src-tauri/src/visual.rs src-tauri/src/platform.rs
check_route package .github/package.sh
check_route web tests/boards.py tests/launcher.py tests/accessibility.py tests/developer.mjs
check_route native src-tauri/src/collections.rs src-tauri/src/source.rs src-tauri/src/boards.rs src-tauri/src/snapshots.rs src-tauri/src/organize/merge.rs src-tauri/src/developer.rs
check_route package src-tauri/Preview.swift src-tauri/src/visual/ocr.rs
check_route web tests/highlights.mjs tests/sync.mjs tests/sync/model.mjs tests/performance.py
check_route native src-tauri/src/cli.rs src-tauri/src/cli/scoped.rs src-tauri/src/network.rs tests/sync.mjs
check_route package src-tauri/src/cli.rs tests/smoke.py
check_route package src-tauri/src/launcher.rs
check_route package tests/sync/unknown.mjs
