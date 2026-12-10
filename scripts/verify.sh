#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERIFY_TMP="$(mktemp -d /tmp/kuro-fetch-verify.XXXXXX)"
VERIFY_DD="$VERIFY_TMP/DerivedData"
cleanup() {
  rm -rf "$VERIFY_TMP"
}
trap cleanup EXIT

echo "==> Gate 1: Zero WebKit / unsafe HTML / stock Markdown guard"
set +e
UNSAFE_MATCHES="$(
  git grep --untracked -nE 'WKWebView|\bimport[[:space:]]+WebKit\b|NSAttributedString[^\n]*html|AttributedString\([[:space:]]*markdown:' \
    -- 'Packages/KuroFetchKit/Sources/KuroFetchKit' 'apps/apple/Sources' 2>&1
)"
UNSAFE_RC=$?
set -e
if [ "$UNSAFE_RC" -eq 0 ]; then
  echo "FAIL: forbidden WebKit / HTML / stock Markdown API found:"
  echo "$UNSAFE_MATCHES"
  exit 1
elif [ "$UNSAFE_RC" -eq 1 ]; then
  echo "PASS: zero WebKit / unsafe HTML / stock Markdown APIs"
else
  echo "FAIL: boundary scanner failed (exit $UNSAFE_RC)"
  echo "$UNSAFE_MATCHES"
  exit 1
fi

echo "==> Gate 2: Source file line cap (<= 500 lines)"
OVER_CAP=0
while IFS= read -r file; do
  lines=$(wc -l < "$file" | tr -d ' ')
  if [ "$lines" -gt 500 ]; then
    echo "FAIL: $file has $lines lines (> 500)"
    OVER_CAP=1
  fi
done < <(
  {
    find crates -type f -name '*.rs'
    find Packages/KuroFetchKit/Sources -type f -name '*.swift' ! -path '*/Generated/*'
    find apps/apple/Sources -type f -name '*.swift'
  } | sort
)
if [ "$OVER_CAP" -ne 0 ]; then
  exit 1
fi
echo "PASS: all scoped source files <= 500 lines"

echo "==> Gate 3: Rust format check"
cargo fmt --all -- --check

echo "==> Gate 4: Rust clippy (-D warnings)"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> Gate 5: Rust workspace tests"
cargo test --workspace

echo "==> Gate 6: Zero Tauri / Zero core-UniFFI dependency checks"
check_absent_dep() {
  local pkg="$1"
  local dep="$2"
  set +e
  local out
  out="$(cargo tree -p "$pkg" -i "$dep" 2>&1)"
  local rc=$?
  set -e
  if [ "$rc" -eq 0 ]; then
    echo "FAIL: $pkg unexpectedly depends on $dep:"
    echo "$out"
    exit 1
  fi
  if echo "$out" | grep -qiE "did not match any packages|package ID specification .* did not match"; then
    echo "PASS: $pkg has zero $dep dependency"
  else
    echo "FAIL: unexpected cargo tree output for $pkg / $dep:"
    echo "$out"
    exit 1
  fi
}
check_absent_dep kuro-fetch-core tauri
check_absent_dep kuro-fetch-core uniffi
check_absent_dep kuro-fetch-runtime tauri

echo "==> Gate 7: Build Apple FFI XCFramework & bundled MCP binary"
./scripts/build-apple.sh

echo "==> Gate 8: Swift package tests (KuroFetchKit)"
swift test --package-path Packages/KuroFetchKit

run_xcodebuild() {
  local log="$VERIFY_TMP/xcodebuild.log"
  if ! "$@" >"$log" 2>&1; then
    echo "--- xcodebuild errors ---"
    grep -nE "error:|Undefined symbols|duplicate symbol|ld:|clang: error" "$log" | head -n 80 || true
    echo "--- xcodebuild tail ---"
    tail -n 120 "$log"
    exit 1
  fi
}

echo "==> Gate 9: iOS Simulator build (KuroFetchKit)"
run_xcodebuild env -C Packages/KuroFetchKit xcodebuild -scheme KuroFetchKit -destination 'generic/platform=iOS Simulator' build
echo "PASS: KuroFetchKit built cleanly for iOS Simulator"

echo "==> Gate 10: XcodeGen + macOS Host Tests + UI Test Compile Proof"
xcodegen generate --spec apps/apple/project.yml
run_xcodebuild xcodebuild -project apps/apple/KuroFetch.xcodeproj -scheme KuroFetch -configuration Debug -derivedDataPath "$VERIFY_DD" build-for-testing
env KURO_FETCH_DB="$VERIFY_TMP/scheme-test.db" xcrun xctest "$VERIFY_DD/Build/Products/Debug/KuroFetchTests.xctest"
run_xcodebuild xcodebuild -project apps/apple/KuroFetch.xcodeproj -scheme KuroFetchUI -configuration Debug -derivedDataPath "$VERIFY_DD" build-for-testing
echo "PASS: KuroFetchTests passed and KuroFetchUI built for testing"

echo "==> Gate 11: Release .app Mach-O & bundled 36-tool MCP verification"
run_xcodebuild xcodebuild -project apps/apple/KuroFetch.xcodeproj -scheme KuroFetch -configuration Release -derivedDataPath "$VERIFY_DD" build
APP_BIN="$VERIFY_DD/Build/Products/Release/Kuro Fetch.app/Contents/MacOS/Kuro Fetch"
MCP_BIN="$VERIFY_DD/Build/Products/Release/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp"

OTOOL_DEPS="$(otool -L "$APP_BIN")"
if echo "$OTOOL_DEPS" | grep -q "WebKit"; then
  echo "FAIL: Release binary unexpectedly links WebKit"
  exit 1
fi
if echo "$OTOOL_DEPS" | grep -q "/usr/lib/libsqlite3.dylib"; then
  echo "FAIL: Release binary links system libsqlite3.dylib alongside bundled SQLite"
  exit 1
fi

/usr/bin/python3 - "$APP_BIN" "$MCP_BIN" "$VERIFY_TMP/mcp-smoke.db" <<'PY'
import json
import re
import subprocess
import sys

app_bin, mcp_bin, db_path = sys.argv[1:4]
for path in (app_bin, mcp_bin):
    out = subprocess.check_output(["otool", "-l", path], text=True)
    m = re.search(r"cmd LC_SYMTAB.*?stroff\s+(\d+)", out, re.S)
    assert m, f"Missing LC_SYMTAB on {path}"
    stroff = int(m.group(1))
    assert stroff % 8 == 0, f"Unaligned stroff={stroff} on {path}"
    print(f"PASS: {path} LC_SYMTAB stroff={stroff} (8-byte aligned)")

proc = subprocess.Popen(
    [mcp_bin, "--db", db_path],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
    text=True,
)
reqs = "\n".join([
    json.dumps({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "verify", "version": "1.0"}},
    }),
    json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}),
    json.dumps({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
]) + "\n"
out, err = proc.communicate(reqs, timeout=15)
assert proc.returncode == 0, f"MCP exited {proc.returncode}: {err}"
lines = [json.loads(line) for line in out.strip().splitlines() if line.strip()]
tools_resp = [msg for msg in lines if msg.get("id") == 2][0]
tools = tools_resp["result"]["tools"]
assert len(tools) == 36, f"Expected 36 MCP tools, got {len(tools)}"
print(f"PASS: bundled kuro-fetch-mcp registered {len(tools)} tools cleanly")
PY

echo "==> All Apple-native verification gates passed"
