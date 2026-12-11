#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERIFY_TMP="$(mktemp -d /tmp/kuro-fetch-verify.XXXXXX)"
VERIFY_DD="$VERIFY_TMP/DerivedData"
export KURO_FETCH_DB="$VERIFY_TMP/verify-default.db"
cleanup() {
  rm -rf "$VERIFY_TMP"
}
trap cleanup EXIT

echo "==> Gate 1: Zero WebKit / unsafe HTML / stock Markdown guard"
set +e
UNSAFE_MATCHES="$(
  /usr/bin/python3 - 'Packages/KuroFetchKit/Sources' 'apps/apple/Sources' 2>&1 <<'PY'
from __future__ import annotations

import os
import re
import sys

SIMPLE_PATTERNS = [
    (re.compile(r"\bWKWebView\w*"), "forbidden WKWebView API"),
    (
        re.compile(
            r"\bimport\s+(?:(?:typealias|struct|class|enum|protocol|let|var|func)\s+)?WebKit\b"
        ),
        "forbidden WebKit import",
    ),
    (
        re.compile(r"\b(?:NS(?:Mutable)?)?AttributedString(?:\s*\.\s*init)?\s*\(\s*markdown\s*:"),
        "forbidden stock AttributedString(markdown:) API",
    ),
    (
        re.compile(r"(?<![A-Za-z0-9_])\.init\s*\(\s*markdown\s*:"),
        "forbidden implicit .init(markdown:) API",
    ),
    (
        re.compile(
            r"\bNS(?:Mutable)?AttributedString\s*\.\s*DocumentType\b[^\n;]*?(?<![A-Za-z0-9_])\.html\b"
        ),
        "forbidden NSAttributedString.DocumentType .html",
    ),
    (
        re.compile(r"\b(?:NS(?:Mutable)?AttributedString\s*\.\s*)?DocumentType\s*\.\s*html\b"),
        "forbidden NSAttributedString.DocumentType.html",
    ),
    (
        re.compile(r"\bNSHTMLTextDocumentType\b"),
        "forbidden NSHTMLTextDocumentType",
    ),
]
NS_ATTR_CALL_RE = re.compile(r"\bNS(?:Mutable)?AttributedString(?:\s*\.\s*init)?\s*\(")
NS_ATTR_HTML_DOC_RE = re.compile(
    r"(?<![A-Za-z0-9_])\.html\b|\bDocumentType\s*\.\s*html\b|\bNSHTMLTextDocumentType\b"
)
NS_ATTR_HTML_LABEL_RE = re.compile(r"\bhtml\s*:")
REGEX_PREFIX_KEYWORDS = frozenset(
    {
        "return",
        "case",
        "try",
        "await",
        "in",
        "where",
        "if",
        "while",
        "for",
        "let",
        "var",
        "as",
        "is",
        "throw",
        "yield",
        "else",
        "guard",
        "switch",
        "repeat",
    }
)


def can_precede_regex(out: list[str]) -> bool:
    idx = len(out) - 1
    while idx >= 0 and out[idx] in (" ", "\t", "\r"):
        idx -= 1
    if idx < 0:
        return True
    ch = out[idx]
    if ch == "!":
        if idx > 0 and (out[idx - 1].isalnum() or out[idx - 1] in '_)]}?"'):
            return False
        return True
    if ch in "([{,:;=?&|+-*^%~<>\n":
        return True
    if ch.isalnum() or ch == "_":
        end = idx + 1
        while idx >= 0 and (out[idx].isalnum() or out[idx] == "_"):
            idx -= 1
        token = "".join(out[idx + 1 : end])
        before = idx
        while before >= 0 and out[before] in (" ", "\t", "\r"):
            before -= 1
        if before >= 0 and out[before] == ".":
            return False
        return token in REGEX_PREFIX_KEYWORDS
    return False


def try_consume_bare_regex(source: str, start: int) -> int | None:
    n = len(source)
    if start + 1 >= n or source[start + 1] in (" ", "\t", "\n", "\r", "/", ")", "]", "}", ",", ";"):
        return None
    k = start + 1
    while k < n and source[k] != "\n":
        ch = source[k]
        if ch == "\\":
            if k + 1 >= n or source[k + 1] == "\n":
                return None
            k += 2
            continue
        if ch == "/":
            if k > start + 1 and source[k - 1] not in (" ", "\t"):
                return k + 1
            return None
        k += 1
    return None


def top_level_args(args: str) -> str:
    out: list[str] = []
    depth = 0
    for ch in args:
        if ch == "(":
            depth += 1
            out.append(ch if depth == 1 else " ")
        elif ch == ")":
            if depth == 1:
                out.append(ch)
            depth = max(0, depth - 1)
        elif depth <= 1:
            out.append(ch)
        else:
            out.append(" ")
    return "".join(out)


def scrub_swift(source: str) -> str:
    out: list[str] = []
    n = len(source)
    i = 0
    stack: list[tuple[str, int, bool]] = []
    mode = "code"
    hashes = 0
    is_multiline = False
    paren_depth = 0

    while i < n:
        ch = source[i]
        if mode == "code":
            if ch == "/" and i + 1 < n and source[i + 1] == "/":
                while i < n and source[i] != "\n":
                    out.append(" ")
                    i += 1
                continue
            if ch == "/" and i + 1 < n and source[i + 1] == "*":
                depth = 1
                out.append("  ")
                i += 2
                while i < n and depth > 0:
                    if source[i] == "/" and i + 1 < n and source[i + 1] == "*":
                        depth += 1
                        out.append("  ")
                        i += 2
                    elif source[i] == "*" and i + 1 < n and source[i + 1] == "/":
                        depth -= 1
                        out.append("  ")
                        i += 2
                    elif source[i] == "\n":
                        out.append("\n")
                        i += 1
                    else:
                        out.append(" ")
                        i += 1
                if depth > 0:
                    raise ValueError("Unclosed block comment")
                continue

            j = i
            while j < n and source[j] == "#":
                j += 1
            if j > i and j < n and source[j] == "/":
                h = j - i
                close_delim = "/" + ("#" * h)
                out.append(source[i : j + 1])
                i = j + 1
                closed = False
                while i < n:
                    if source[i] == "\\":
                        if i + 1 < n:
                            out.append(" \n" if source[i + 1] == "\n" else "  ")
                            i += 2
                        else:
                            out.append(" ")
                            i += 1
                        continue
                    if source[i : i + 1 + h] == close_delim:
                        out.append(close_delim)
                        i += 1 + h
                        closed = True
                        break
                    out.append("\n" if source[i] == "\n" else " ")
                    i += 1
                if not closed:
                    raise ValueError("Unclosed extended regex literal")
                continue

            if j < n and source[j] == '"':
                h = j - i
                if j + 2 < n and source[j : j + 3] == '"""':
                    out.append(source[i : j + 3])
                    i = j + 3
                    stack.append(("code", paren_depth, False))
                    mode = "str"
                    hashes = h
                    is_multiline = True
                    continue
                out.append(source[i : j + 1])
                i = j + 1
                stack.append(("code", paren_depth, False))
                mode = "str"
                hashes = h
                is_multiline = False
                continue

            if ch == "/" and can_precede_regex(out):
                end_idx = try_consume_bare_regex(source, i)
                if end_idx is not None:
                    out.append("/" + (" " * (end_idx - i - 2)) + "/")
                    i = end_idx
                    continue

            if stack and stack[-1][0] == "str":
                if ch == "(":
                    paren_depth += 1
                elif ch == ")":
                    paren_depth -= 1
                    if paren_depth == 0:
                        out.append(")")
                        i += 1
                        _, hashes, is_multiline = stack.pop()
                        mode = "str"
                        continue

            out.append(ch)
            i += 1
        else:
            if ch == "\\":
                if not is_multiline and i + 1 < n and source[i + 1] == "\n":
                    raise ValueError("Unclosed single-line string literal")
                interp_end = i + 1 + hashes
                if interp_end < n and source[i + 1 : interp_end] == "#" * hashes:
                    if source[interp_end] == "(":
                        out.append(source[i : interp_end + 1])
                        i = interp_end + 1
                        stack.append(("str", hashes, is_multiline))
                        mode = "code"
                        paren_depth = 1
                        continue
                    if not is_multiline and interp_end < n and source[interp_end] == "\n":
                        raise ValueError("Unclosed single-line string literal")
                    out.append(" " * (1 + hashes))
                    i = interp_end
                    if i < n:
                        out.append("\n" if source[i] == "\n" else " ")
                        i += 1
                    continue
                out.append(" ")
                i += 1
                continue

            if not is_multiline and ch == "\n":
                raise ValueError("Unclosed single-line string literal")

            if is_multiline:
                if source[i : i + 3 + hashes] == '"""' + ("#" * hashes):
                    out.append(source[i : i + 3 + hashes])
                    i += 3 + hashes
                    _, paren_depth, _ = stack.pop()
                    mode = "code"
                    continue
            elif ch == '"' and source[i + 1 : i + 1 + hashes] == "#" * hashes:
                out.append(source[i : i + 1 + hashes])
                i += 1 + hashes
                _, paren_depth, _ = stack.pop()
                mode = "code"
                continue

            out.append("\n" if ch == "\n" else " ")
            i += 1

    if mode != "code" or stack:
        raise ValueError(f"Unclosed {mode} literal at EOF")

    return "".join(out)


def find_closing_paren(text: str, open_idx: int) -> int:
    depth = 0
    for idx in range(open_idx, len(text)):
        if text[idx] == "(":
            depth += 1
        elif text[idx] == ")":
            depth -= 1
            if depth == 0:
                return idx
    return len(text) - 1


def collect_swift_files(roots: list[str]) -> list[str]:
    files: list[str] = []
    for root in roots:
        if not os.path.exists(root):
            raise FileNotFoundError(f"Scan root does not exist: {root}")
        if os.path.isfile(root):
            if root.endswith(".swift"):
                files.append(root)
            continue
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = sorted(d for d in dirnames if d != "Generated")
            for name in sorted(filenames):
                if name.endswith(".swift"):
                    files.append(os.path.join(dirpath, name))
    return sorted(set(files))


def scan_file(path: str) -> list[tuple[int, str, str]]:
    with open(path, "r", encoding="utf-8") as fh:
        raw = fh.read()
    scrubbed = scrub_swift(raw)
    lines = raw.splitlines()
    findings: list[tuple[int, str, str]] = []
    seen: set[tuple[int, str]] = set()

    for pattern, reason in SIMPLE_PATTERNS:
        for m in pattern.finditer(scrubbed):
            line_no = scrubbed[: m.start()].count("\n") + 1
            key = (line_no, reason)
            if key not in seen:
                seen.add(key)
                snippet = lines[line_no - 1].strip() if line_no <= len(lines) else ""
                findings.append((line_no, reason, snippet))

    for m in NS_ATTR_CALL_RE.finditer(scrubbed):
        open_idx = m.end() - 1
        close_idx = find_closing_paren(scrubbed, open_idx)
        args = scrubbed[open_idx : close_idx + 1]
        if NS_ATTR_HTML_DOC_RE.search(args) or NS_ATTR_HTML_LABEL_RE.search(
            top_level_args(args)
        ):
            line_no = scrubbed[: m.start()].count("\n") + 1
            reason = "forbidden NSAttributedString HTML initializer"
            key = (line_no, reason)
            if key not in seen:
                seen.add(key)
                snippet = lines[line_no - 1].strip() if line_no <= len(lines) else ""
                findings.append((line_no, reason, snippet))

    return sorted(findings)


def main() -> int:
    roots = sys.argv[1:]
    if not roots:
        print("No scan roots specified", file=sys.stderr)
        return 2
    files = collect_swift_files(roots)
    if not files:
        print(f"No Swift files found under {roots}", file=sys.stderr)
        return 2
    all_findings: list[str] = []
    for path in files:
        for line_no, reason, snippet in scan_file(path):
            all_findings.append(f"{path}:{line_no}: {reason}: {snippet}")
    if all_findings:
        print("\n".join(all_findings))
        return 1
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"Scanner error: {exc}", file=sys.stderr)
        sys.exit(2)
PY
)"
UNSAFE_RC=$?
set -e
if [ "$UNSAFE_RC" -eq 0 ]; then
  echo "PASS: zero WebKit / unsafe HTML / stock Markdown APIs"
elif [ "$UNSAFE_RC" -eq 1 ]; then
  echo "FAIL: forbidden WebKit / HTML / stock Markdown API found:"
  echo "$UNSAFE_MATCHES"
  exit 1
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

echo "==> Notices gate: THIRD_PARTY_NOTICES.txt is current with Cargo.lock"
./scripts/third-party-notices.sh --check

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

echo "==> Gate 11: Release .app Mach-O & bundled 44-tool MCP verification"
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

./scripts/check-release-connectors.sh "$VERIFY_DD/Build/Products/Debug/Kuro Fetch.app" "$VERIFY_DD/Build/Products/Release/Kuro Fetch.app"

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
assert len(tools) == 44, f"Expected 44 MCP tools, got {len(tools)}"
print(f"PASS: bundled kuro-fetch-mcp registered {len(tools)} tools cleanly")
PY

echo "==> All Apple-native verification gates passed"
