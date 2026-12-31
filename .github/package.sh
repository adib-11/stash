#!/usr/bin/env bash
# Fetch the large model in the disposable verification directory while Tauri
# builds. Only the installed package supplies the engine used for inference.
set -euo pipefail
: "${TEST_BINARY:?}" "${RUNNER_TEMP:?}"
STASH_TEST_DATA="$RUNNER_TEMP/engine-test" "$TEST_BINARY" --ignored --exact ai::tests::prepare_summary_model --nocapture &
prefetch=$!
trap 'kill "$prefetch" 2>/dev/null || true' EXIT
log=$(mktemp)
trap 'kill "$prefetch" 2>/dev/null || true; rm -f "$log"' EXIT
# Retry only a transient failure creating the disk image, once. Reuse the
# compiled binaries and leave model prefetch running across both attempts.
npm run tauri -- "$@" 2>&1 | tee "$log" || {
  status=$?
  if [[ " $* " != *" --bundles dmg "* ]] || ! grep -Fq 'hdiutil: create failed - Resource busy' "$log"; then
    exit "$status"
  fi
  echo "Disk image busy. Retrying packaging once in 5 seconds."
  sleep 5
  npm run tauri -- "$@"
}
rm -f "$log"
wait "$prefetch"
trap - EXIT
