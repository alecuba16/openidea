#!/usr/bin/env bash
# Thin wrapper: compiles scripts/cgevent-post.swift on first use into the
# scratch dir, then runs it. Keeps the repo addition source-only.
#
# Usage: scripts/cgevent-post.sh --pid <pid> --key 0x22   (same flags as the .swift)
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$REPO_ROOT/scripts/cgevent-post.swift"
OUT="${JCODE_SCRATCH_DIR:-/tmp}/cgevent-post-helper/cgevent-post"

mkdir -p "$(dirname "$OUT")"
if [[ ! -x "$OUT" || "$SRC" -nt "$OUT" ]]; then
  swiftc -O -o "$OUT" "$SRC"
fi
exec "$OUT" "$@"