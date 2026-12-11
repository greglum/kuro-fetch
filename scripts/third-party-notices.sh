#!/usr/bin/env bash
# Builds apps/apple/Resources/THIRD_PARTY_NOTICES.txt from the crates that ship in the
# app (normal dependencies of kuro-fetch-ffi and kuro-fetch-mcp for aarch64-apple-darwin)
# plus scripts/notices/extra-notices.txt (Swift packages). Offline: reads Cargo.lock
# metadata and the local cargo registry sources.
#
#   scripts/third-party-notices.sh           regenerate the file
#   scripts/third-party-notices.sh --check   fail if the file is stale
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

MODE="write"
case "${1:-}" in
  "") ;;
  --check) MODE="check" ;;
  *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

OUT="apps/apple/Resources/THIRD_PARTY_NOTICES.txt"
TMP="$(mktemp -t third-party-notices.XXXXXX)"
trap 'rm -f "$TMP"' EXIT

# A clean runner has no crate sources yet; fetch is a no-op when they are cached.
cargo fetch --locked --target aarch64-apple-darwin >&2

cargo metadata --offline --locked --format-version 1 \
  --filter-platform aarch64-apple-darwin > "$TMP.json"
trap 'rm -f "$TMP" "$TMP.json"' EXIT
/usr/bin/python3 -I "$ROOT/scripts/notices/build_notices.py" \
      "$ROOT/scripts/notices/extra-notices.txt" "$ROOT/Cargo.lock" < "$TMP.json" > "$TMP"

if [ "$MODE" = "check" ]; then
  if ! cmp -s "$TMP" "$OUT"; then
    echo "FAIL: $OUT is stale relative to Cargo.lock. Run ./scripts/third-party-notices.sh" >&2
    exit 1
  fi
  echo "PASS: $OUT is current"
else
  /bin/cp -f "$TMP" "$OUT" </dev/null
  echo "Wrote $OUT"
fi
