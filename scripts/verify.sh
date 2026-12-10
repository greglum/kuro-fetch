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
/usr/bin/python3 - <<'PY'
import pathlib
import re
import sys

def strip_swift_comments(src: str) -> str:
    out = []
    i = 0
    n = len(src)
    contexts = [["code", 0]]

    def match_hashes(pos: int, count: int) -> bool:
        return src[pos:pos + count] == "#" * count

    while i < n:
        top = contexts[-1]
        kind = top[0]
        ch = src[i]

        if kind == "line_comment":
            if ch == "\n":
                contexts.pop()
                out.append(ch)
            else:
                out.append(" ")
            i += 1
            continue

        if kind == "block_comment":
            if src[i:i + 2] == "/*":
                top[1] += 1
                out.extend((" ", " "))
                i += 2
            elif src[i:i + 2] == "*/":
                top[1] -= 1
                out.extend((" ", " "))
                i += 2
                if top[1] == 0:
                    contexts.pop()
            else:
                out.append("\n" if ch == "\n" else " ")
                i += 1
            continue

        if kind == "str":
            _, is_multi, hashes = top
            delim = '"""' if is_multi else '"'
            dlen = 3 if is_multi else 1
            interp_prefix = "\\" + ("#" * hashes) + "("
            if src.startswith(interp_prefix, i):
                out.append(interp_prefix)
                i += len(interp_prefix)
                contexts.append(["interp", 1])
                continue
            if hashes == 0 and ch == "\\" and i + 1 < n:
                out.append(ch)
                out.append(src[i + 1])
                i += 2
                continue
            if src.startswith(delim, i) and match_hashes(i + dlen, hashes):
                closing = delim + ("#" * hashes)
                out.append(closing)
                i += len(closing)
                contexts.pop()
                continue
            out.append(ch)
            i += 1
            continue

        # "code" or "interp"
        if src[i:i + 2] == "//":
            contexts.append(["line_comment"])
            out.extend((" ", " "))
            i += 2
            continue
        if src[i:i + 2] == "/*":
            contexts.append(["block_comment", 1])
            out.extend((" ", " "))
            i += 2
            continue

        if ch == "#":
            hashes = 0
            while i + hashes < n and src[i + hashes] == "#":
                hashes += 1
            if src[i + hashes:i + hashes + 3] == '"""':
                opening = ("#" * hashes) + '"""'
                out.append(opening)
                i += len(opening)
                contexts.append(["str", True, hashes])
                continue
            if i + hashes < n and src[i + hashes] == '"':
                opening = ("#" * hashes) + '"'
                out.append(opening)
                i += len(opening)
                contexts.append(["str", False, hashes])
                continue

        if src[i:i + 3] == '"""':
            out.append('"""')
            i += 3
            contexts.append(["str", True, 0])
            continue
        if ch == '"':
            out.append('"')
            i += 1
            contexts.append(["str", False, 0])
            continue

        if kind == "interp":
            if ch == "(":
                top[1] += 1
            elif ch == ")":
                top[1] -= 1
                out.append(ch)
                i += 1
                if top[1] == 0:
                    contexts.pop()
                continue

        out.append(ch)
        i += 1
    return "".join(out)

patterns = [
    ("WKWebView", re.compile(r"\bWKWebView\b")),
    ("import WebKit", re.compile(r"\bimport\s+WebKit\b")),
    ("NSAttributedString html", re.compile(r"\bNSAttributedString\b[\s\S]{0,400}?\bhtml\b")),
    ("AttributedString(markdown:)", re.compile(r"\bAttributedString\s*\(\s*markdown\s*:")),
]

# Self-checks against string-interpolation and nested comment edge cases
for bad_swift in (
    'let a = "\\(accept ?? "*/*")"\nlet w = WKWebView()',
    'let b = "\\(f("https://x"))"; WKWebView()',
):
    scrubbed_bad = strip_swift_comments(bad_swift)
    if not any(rx.search(scrubbed_bad) for _, rx in patterns):
        print(f"FAIL: Gate 1 self-check missed seeded repro: {bad_swift!r}", file=sys.stderr)
        sys.exit(2)
clean_swift = '/* nested /* WKWebView */ */\n// import WebKit\nlet ok = "hi"'
if any(rx.search(strip_swift_comments(clean_swift)) for _, rx in patterns):
    print("FAIL: Gate 1 self-check false-flagged comment", file=sys.stderr)
    sys.exit(2)

roots = [
    pathlib.Path("Packages/KuroFetchKit/Sources/KuroFetchKit"),
    pathlib.Path("apps/apple/Sources"),
]
for root in roots:
    if not root.is_dir():
        print(f"FAIL: Gate 1 missing source root: {root}", file=sys.stderr)
        sys.exit(2)

findings = []
for root in roots:
    for path in sorted(root.rglob("*.swift")):
        if "Generated" in path.parts:
            continue
        scrubbed = strip_swift_comments(path.read_text(encoding="utf-8"))
        for label, rx in patterns:
            for m in rx.finditer(scrubbed):
                line_no = scrubbed.count("\n", 0, m.start()) + 1
                findings.append(f"{path}:{line_no}: {label}")

if findings:
    print("FAIL: forbidden WebKit / HTML / stock Markdown API found:")
    for item in findings:
        print(f"  {item}")
    sys.exit(1)
print("PASS: zero WebKit / unsafe HTML / stock Markdown APIs")
PY

echo "==> Gate 2: Source file line cap (<= 500 lines)"
/usr/bin/python3 - <<'PY'
import pathlib
import sys

roots = [
    (pathlib.Path("crates"), "*.rs", False),
    (pathlib.Path("Packages/KuroFetchKit/Sources"), "*.swift", True),
    (pathlib.Path("apps/apple/Sources"), "*.swift", False),
]
for root, _, _ in roots:
    if not root.is_dir():
        print(f"FAIL: Gate 2 missing source root: {root}", file=sys.stderr)
        sys.exit(2)

over = []
for root, pattern, skip_generated in roots:
    for path in sorted(root.rglob(pattern)):
        if skip_generated and "Generated" in path.parts:
            continue
        lines = len(path.read_text(encoding="utf-8").splitlines())
        if lines > 500:
            over.append((path, lines))

if over:
    for path, lines in over:
        print(f"FAIL: {path} has {lines} lines (> 500)")
    sys.exit(1)
print("PASS: all scoped source files <= 500 lines")
PY

echo "==> Gate 2b: Core write-transaction discipline guard"
/usr/bin/python3 - <<'PY'
import pathlib
import re
import sys

def strip_rust_comments(src: str) -> str:
    out = []
    i, n = 0, len(src)
    block_depth = 0
    in_line = False
    while i < n:
        ch = src[i]
        if in_line:
            if ch == "\n":
                in_line = False
                out.append(ch)
            else:
                out.append(" ")
            i += 1
        elif block_depth > 0:
            if src[i:i + 2] == "/*":
                block_depth += 1
                out.extend((" ", " "))
                i += 2
            elif src[i:i + 2] == "*/":
                block_depth -= 1
                out.extend((" ", " "))
                i += 2
            else:
                out.append("\n" if ch == "\n" else " ")
                i += 1
        elif src[i:i + 2] == "//":
            in_line = True
            out.extend((" ", " "))
            i += 2
        elif src[i:i + 2] == "/*":
            block_depth = 1
            out.extend((" ", " "))
            i += 2
        elif (
            (ch == "r" and i + 1 < n and src[i + 1] in ('"', "#"))
            or (src[i:i + 2] in ("br", "cr") and i + 2 < n and src[i + 2] in ('"', "#"))
        ):
            j = i + (2 if src[i:i + 2] in ("br", "cr") else 1)
            hashes = 0
            while j + hashes < n and src[j + hashes] == "#":
                hashes += 1
            if j + hashes < n and src[j + hashes] == '"':
                start = i
                k = j + hashes + 1
                end_tok = '"' + ("#" * hashes)
                while k < n and not src.startswith(end_tok, k):
                    k += 1
                k = min(n, k + len(end_tok))
                out.append(src[start:k])
                i = k
            else:
                out.append(ch)
                i += 1
        elif ch == '"' or (src[i:i + 2] in ('b"', 'c"')):
            start = i
            i += 2 if ch != '"' else 1
            while i < n:
                if src[i] == "\\" and i + 1 < n:
                    i += 2
                elif src[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            out.append(src[start:i])
        elif ch == "'" or src[i:i + 2] == "b'":
            s = i + (2 if ch == "b" else 1)
            if s < n and src[s] == "\\":
                j = s + 2
                while j < n and src[j] != "'" and src[j] != "\n":
                    j += 1
                if j < n and src[j] == "'":
                    out.append(src[i:j + 1])
                    i = j + 1
                    continue
            elif s + 1 < n and src[s + 1] == "'" and src[s] != "\n":
                out.append(src[i:s + 2])
                i = s + 2
                continue
            out.append(ch)
            i += 1
        else:
            out.append(ch)
            i += 1
    return "".join(out)

tx_call_re = re.compile(
    r"\.(transaction_with_behavior|unchecked_transaction|transaction)\s*\(|"
    r"\bTransaction::new(?:_unchecked)?\s*\(|"
    r"\.execute(?:_batch)?\s*\([\s\S]{0,160}?\bBEGIN\b",
    re.IGNORECASE,
)
fn_re = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+|const\s+|async\s+|extern\s+(?:\"[^\"]*\"\s+)?)?fn\s+([A-Za-z0-9_]+)\s*(?:<|\()"
)
allowed_raw = {
    ("crates/core/src/schema.rs", "begin_write"): "TransactionBehavior::Immediate",
    ("crates/core/src/backup.rs", "export_json_snapshot"): "unchecked_transaction(",
    ("crates/core/src/undo.rs", "list_activity_filtered"): "unchecked_transaction(",
    ("crates/core/src/workback_store.rs", "list_workback_plans"): "unchecked_transaction(",
    ("crates/core/src/workback_schedule.rs", "plan_with_calendar"): "unchecked_transaction(",
    ("crates/core/src/review.rs", "close_day"): "TransactionBehavior::Deferred",
}

def scan_rust_tx(rel: str, src: str) -> list[str]:
    scrubbed = strip_rust_comments(src)
    lines = scrubbed.splitlines()
    current_fn = "<module>"
    fn_at_line = []
    for line in lines:
        if m_fn := fn_re.match(line):
            current_fn = m_fn.group(1)
        fn_at_line.append(current_fn)
    out = []
    for m in tx_call_re.finditer(scrubbed):
        idx = scrubbed.count("\n", 0, m.start()) + 1
        fn_name = fn_at_line[idx - 1]
        stmt = "\n".join(lines[max(0, idx - 1):min(len(lines), idx + 2)])
        allowed_tok = allowed_raw.get((rel, fn_name))
        if allowed_tok and allowed_tok in stmt and "execute" not in m.group(0).lower() and "Transaction::new" not in m.group(0):
            continue
        out.append(f"{rel}:{idx} ({fn_name}): {lines[idx - 1].strip()}")
    return out

self_repro = 'fn bad(conn: &mut Connection) {\n    let q = \'"\'; let u = "/*"; let tx = conn.transaction()?;\n}'
if not scan_rust_tx("crates/core/src/self_check.rs", self_repro):
    print("FAIL: Gate 2b self-check missed char-literal/block-comment repro", file=sys.stderr)
    sys.exit(2)

violations = []
for path in sorted(pathlib.Path("crates/core/src").rglob("*.rs")):
    violations.extend(scan_rust_tx(path.as_posix(), path.read_text(encoding="utf-8")))

if violations:
    print("FAIL: raw SQLite transaction outside schema::begin_write / approved read snapshots:")
    for item in violations:
        print(f"  {item}")
    sys.exit(1)
print("PASS: all core write transactions route through schema::begin_write")
PY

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
  local tree_out
  tree_out="$(cargo tree --locked -p "$pkg" --all-features --target all -e normal,build,dev --prefix none --format '{p}')"
  /usr/bin/python3 - "$pkg" "$dep" "$tree_out" <<'PY'
import sys

pkg, dep, tree_out = sys.argv[1:4]
matches = []
for raw in tree_out.splitlines():
    line = raw.strip()
    if not line:
        continue
    name = line.split()[0]
    if name == dep or name.startswith(f"{dep}-") or name.startswith(f"{dep}_"):
        matches.append(line)

if matches:
    print(f"FAIL: {pkg} unexpectedly depends on {dep}:")
    for item in sorted(set(matches)):
        print(f"  {item}")
    sys.exit(1)
print(f"PASS: {pkg} has zero {dep} dependency")
PY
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
SCHEME_DB="$VERIFY_TMP/scheme-test.db"
/usr/bin/python3 - "$VERIFY_TMP" "$SCHEME_DB" <<'PY'
import os
import sys

tmp_root, db_path = sys.argv[1:3]
if os.path.realpath(os.path.dirname(db_path)) != os.path.realpath(tmp_root):
    raise SystemExit(f"Unsafe scheme test DB parent: {db_path}")
if os.path.lexists(db_path):
    raise SystemExit(f"Scheme test DB already exists: {db_path}")
PY
env KURO_FETCH_DB="$SCHEME_DB" xcrun xctest "$VERIFY_DD/Build/Products/Debug/KuroFetchTests.xctest"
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

/usr/bin/python3 - "$APP_BIN" "$MCP_BIN" "$VERIFY_TMP" "$VERIFY_TMP/mcp-smoke.db" <<'PY'
import json
import os
import re
import subprocess
import sys

app_bin, mcp_bin, tmp_root, db_path = sys.argv[1:5]
if os.path.realpath(os.path.dirname(db_path)) != os.path.realpath(tmp_root):
    raise SystemExit(f"Unsafe MCP smoke DB parent: {db_path}")
if os.path.lexists(db_path):
    raise SystemExit(f"MCP smoke DB already exists: {db_path}")
for path in (app_bin, mcp_bin):
    out = subprocess.check_output(["otool", "-l", path], text=True)
    m = re.search(r"cmd LC_SYMTAB.*?stroff\s+(\d+)", out, re.S)
    if not m:
        raise SystemExit(f"Missing LC_SYMTAB on {path}")
    stroff = int(m.group(1))
    if stroff % 8 != 0:
        raise SystemExit(f"Unaligned stroff={stroff} on {path}")
    print(f"PASS: {path} LC_SYMTAB stroff={stroff} (8-byte aligned)")

env = dict(os.environ)
env["KURO_FETCH_DB"] = db_path
proc = subprocess.Popen(
    [mcp_bin, "--db", db_path],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
    text=True,
    env=env,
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
if proc.returncode != 0:
    raise SystemExit(f"MCP exited {proc.returncode}: {err}")
lines = [json.loads(line) for line in out.strip().splitlines() if line.strip()]
tools_resp = [msg for msg in lines if msg.get("id") == 2][0]
tools = tools_resp["result"]["tools"]
if len(tools) != 36:
    raise SystemExit(f"Expected 36 MCP tools, got {len(tools)}")
print(f"PASS: bundled kuro-fetch-mcp registered {len(tools)} tools cleanly")
PY

echo "==> All Apple-native verification gates passed"
