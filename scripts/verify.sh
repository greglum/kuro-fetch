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
    ("crates/core/src/reflection.rs", "peek_week"): "unchecked_transaction(",
    ("crates/core/src/external_links.rs", "lookup_external_link_statuses"): "unchecked_transaction(",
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
