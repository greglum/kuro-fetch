#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "==> Zero innerHTML / dangerouslySetInnerHTML guard"
if rg -n "dangerouslySetInnerHTML\s*=|\.innerHTML\s*=" apps/desktop/src >/dev/null 2>&1; then
  echo "FAIL: unsafe innerHTML or dangerouslySetInnerHTML found in apps/desktop/src"
  rg -n "dangerouslySetInnerHTML\s*=|\.innerHTML\s*=" apps/desktop/src
  exit 1
fi
echo "PASS: zero innerHTML / dangerouslySetInnerHTML"

echo "==> Source file line cap (<= 500 lines)"
OVER_CAP=0
while IFS= read -r file; do
  lines=$(wc -l < "$file" | tr -d ' ')
  if [ "$lines" -gt 500 ]; then
    echo "FAIL: $file has $lines lines (> 500)"
    OVER_CAP=1
  fi
done < <(find crates apps/desktop/src apps/desktop/src-tauri/src -type f \( -name '*.rs' -o -name '*.ts' -o -name '*.tsx' -o -name '*.css' -o -name '*.m' \) | sort)
if [ "$OVER_CAP" -ne 0 ]; then
  exit 1
fi
echo "PASS: all source files <= 500 lines"

echo "==> Desktop frontend typecheck, tests, and build"
pnpm --dir apps/desktop run typecheck
pnpm --dir apps/desktop run test
pnpm --dir apps/desktop run build

echo "==> Rust format check"
cargo fmt --all -- --check

echo "==> Rust clippy (-D warnings)"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> Rust tests"
cargo test --workspace

echo "==> Core zero-Tauri dependency check"
set +e
TREE_OUT="$(cargo tree -p kuro-fetch-core -i tauri 2>&1)"
TREE_RC=$?
set -e
if [ "$TREE_RC" -eq 0 ]; then
  echo "FAIL: kuro-fetch-core unexpectedly depends on tauri:"
  echo "$TREE_OUT"
  exit 1
fi
if echo "$TREE_OUT" | grep -qi "did not match any packages"; then
  echo "PASS: kuro-fetch-core has zero tauri dependency"
else
  echo "FAIL: unexpected cargo tree output:"
  echo "$TREE_OUT"
  exit 1
fi

echo "==> All gates passed"
