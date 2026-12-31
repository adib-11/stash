#!/usr/bin/env bash
# The packaging and model steps must overlap and both failures must propagate.
set -euo pipefail
export RUNNER_TEMP=$(mktemp -d)
trap 'rm -rf "$RUNNER_TEMP"' EXIT
export TEST_BINARY="$RUNNER_TEMP/suite"
export PATH="$RUNNER_TEMP:$PATH"
cat > "$TEST_BINARY" <<'SUITE'
#!/usr/bin/env bash
set -eu
[[ "$STASH_TEST_DATA" == "$RUNNER_TEMP/engine-test" ]]
[[ "$*" == '--ignored --exact ai::tests::prepare_summary_model --nocapture' ]]
touch "$RUNNER_TEMP/started"
for i in {1..100}; do
  if [[ -f "$RUNNER_TEMP/packaging" ]]; then exit "$MODEL_STATUS"; fi
  sleep 0.05
done
exit 99
SUITE
cat > "$RUNNER_TEMP/npm" <<'NPM'
#!/usr/bin/env bash
set -eu
[[ "$*" == 'run tauri -- build --bundles dmg' ]]
echo attempt >> "$RUNNER_TEMP/attempts"
if [[ -n "${BUSY:-}" ]]; then
  echo "hdiutil: ${BUSY_ERROR:-create failed} - Resource busy" >&2
  if [[ $BUSY == always || ! -f "$RUNNER_TEMP/packaging" ]]; then
    touch "$RUNNER_TEMP/packaging"
    exit 8
  fi
fi
touch "$RUNNER_TEMP/packaging"
for i in {1..100}; do
  if [[ -f "$RUNNER_TEMP/started" ]]; then exit "$BUILD_STATUS"; fi
  sleep 0.05
done
exit 98
NPM
chmod +x "$TEST_BINARY" "$RUNNER_TEMP/npm"
check_build() {
  rm -f "$RUNNER_TEMP/started" "$RUNNER_TEMP/packaging"
  local status=0
  MODEL_STATUS=$1 BUILD_STATUS=$2 bash .github/package.sh build --bundles dmg || status=$?
  [[ $status == "$3" ]]
}
check_build 0 0 0
check_build 7 0 7
check_build 0 9 9
[[ $(wc -l < "$RUNNER_TEMP/attempts") -eq 3 ]]
# Exercise retry logic without adding ten seconds to every web check.
cat > "$RUNNER_TEMP/sleep" <<'SLEEP'
#!/usr/bin/env bash
if [[ $1 != 5 ]]; then exec /bin/sleep "$@"; fi
SLEEP
cat > "$RUNNER_TEMP/hdiutil" <<'HDIUTIL'
#!/usr/bin/env bash
echo "$*" >> "$RUNNER_TEMP/detached"
HDIUTIL
chmod +x "$RUNNER_TEMP/sleep" "$RUNNER_TEMP/hdiutil"
BUSY=once check_build 0 0 0
BUSY=always check_build 0 0 8
[[ $(wc -l < "$RUNNER_TEMP/attempts") -eq 7 ]]
[[ ! -e "$RUNNER_TEMP/detached" ]]
BUSY=once BUSY_ERROR="couldn't eject \"disk2\"" check_build 0 0 0
[[ $(cat "$RUNNER_TEMP/detached") == 'detach -force /dev/disk2' ]]
