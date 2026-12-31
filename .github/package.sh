#!/usr/bin/env bash
# Fetch the large model in the disposable verification directory while Tauri
# builds. Only the installed package supplies the engine used for inference.
set -euo pipefail
: "${TEST_BINARY:?}" "${RUNNER_TEMP:?}"
STASH_TEST_DATA="$RUNNER_TEMP/engine-test" "$TEST_BINARY" --ignored --exact ai::tests::prepare_summary_model --nocapture &
prefetch=$!
trap 'kill "$prefetch" 2>/dev/null || true' EXIT
npm run tauri -- "$@"
wait "$prefetch"
trap - EXIT
