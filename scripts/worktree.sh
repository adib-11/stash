#!/usr/bin/env bash
# Start a branch from main in a new worktree that reuses this checkout's packages and compiled crates.
# Usage: bash scripts/worktree.sh ../stash-topic swe/topic
set -euo pipefail
path=$1
branch=$2
cd "$(git rev-parse --show-toplevel)"
# Copies share disk blocks until one side changes them.
case "$(uname)" in
  Darwin) copy=(cp -c -Rp) ;;
  *) copy=(cp --reflink=auto -Rp) ;;
esac
git fetch origin main
git worktree add -b "$branch" "$path" origin/main
if [[ -d src-tauri/target/debug ]]; then
  mkdir "$path/src-tauri/target"
  # Hold Cargo's build lock so a running build cannot change the files halfway through.
  # Older Cargo versions use .cargo-lock.
  perl -MFcntl=:flock -e '
    for (".cargo-lock", ".cargo-build-lock") {
      open my $lock, ">>", "src-tauri/target/debug/$_" or die $!;
      flock $lock, LOCK_SH or die $!;
      push @held, $lock;
    }
    exit(system(@ARGV) != 0)' "${copy[@]}" src-tauri/target/debug "$path/src-tauri/target/debug"
fi
if [[ -d node_modules ]] && cmp -s package-lock.json "$path/package-lock.json"; then
  "${copy[@]}" node_modules "$path/node_modules"
else
  (cd "$path" && npm ci --ignore-scripts --no-audit --no-fund)
fi
cd "$path"
npm run build
