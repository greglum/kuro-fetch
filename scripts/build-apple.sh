#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

run_clean_cargo() {
  env -C "$ROOT" \
    -u SDKROOT \
    -u MACOSX_DEPLOYMENT_TARGET \
    -u IPHONEOS_DEPLOYMENT_TARGET \
    -u CC \
    -u CXX \
    -u LD \
    -u PLATFORM_NAME \
    -u ARCHS \
    "$@"
}

run_target_cargo() {
  env -C "$ROOT" \
    -u SDKROOT \
    -u IPHONEOS_DEPLOYMENT_TARGET \
    -u CC \
    -u CXX \
    -u LD \
    -u PLATFORM_NAME \
    -u ARCHS \
    MACOSX_DEPLOYMENT_TARGET=15.0 \
    "$@"
}

TARGET_DIR="$(
  run_clean_cargo cargo metadata --no-deps --format-version 1 \
    | /usr/bin/python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])'
)"

echo "==> Building kuro-fetch-ffi (release-ffi, aarch64-apple-darwin)"
run_target_cargo cargo build --profile release-ffi -p kuro-fetch-ffi --target aarch64-apple-darwin

echo "==> Building kuro-fetch-mcp (release, aarch64-apple-darwin)"
run_target_cargo cargo build --release -p kuro-fetch-mcp --target aarch64-apple-darwin

FFI_LIB="$TARGET_DIR/aarch64-apple-darwin/release-ffi/libkuro_fetch_ffi.a"
MCP_BIN="$TARGET_DIR/aarch64-apple-darwin/release/kuro-fetch-mcp"

GEN_DIR="$ROOT/Packages/KuroFetchKit/Sources/KuroFetchFFI/Generated"
STAGE_HDR="$TARGET_DIR/apple-ffi-headers"
XCFRAMEWORK="$ROOT/Packages/KuroFetchKit/Frameworks/KuroFetchFFI.xcframework"
VENDOR_DIR="$ROOT/apps/apple/Vendor"

rm -rf "$GEN_DIR" "$STAGE_HDR" "$XCFRAMEWORK"
mkdir -p "$GEN_DIR" "$STAGE_HDR" "$(dirname "$XCFRAMEWORK")" "$VENDOR_DIR"

echo "==> Generating Swift UniFFI bindings"
run_clean_cargo cargo run -p kuro-fetch-ffi --features bindgen-cli --bin uniffi-bindgen -- \
  generate --library "$FFI_LIB" --language swift --crate kuro_fetch_ffi --out-dir "$GEN_DIR"

cp "$GEN_DIR/kuro_fetch_ffiFFI.h" "$STAGE_HDR/kuro_fetch_ffiFFI.h"
cp "$GEN_DIR/kuro_fetch_ffiFFI.modulemap" "$STAGE_HDR/module.modulemap"
rm -f "$GEN_DIR/kuro_fetch_ffiFFI.h" "$GEN_DIR/kuro_fetch_ffiFFI.modulemap"

echo "==> Packaging KuroFetchFFI.xcframework"
xcodebuild -create-xcframework \
  -library "$FFI_LIB" \
  -headers "$STAGE_HDR" \
  -output "$XCFRAMEWORK" >/dev/null

echo "==> Staging bundled kuro-fetch-mcp"
cp "$MCP_BIN" "$VENDOR_DIR/kuro-fetch-mcp"
chmod 755 "$VENDOR_DIR/kuro-fetch-mcp"

echo "==> Verifying LC_SYMTAB alignment on kuro-fetch-mcp"
/usr/bin/python3 - "$VENDOR_DIR/kuro-fetch-mcp" <<'PY'
import re, subprocess, sys
out = subprocess.check_output(["otool", "-l", sys.argv[1]], text=True)
m = re.search(r"cmd LC_SYMTAB.*?stroff\s+(\d+)", out, re.S)
assert m, f"Missing LC_SYMTAB on {sys.argv[1]}"
stroff = int(m.group(1))
assert stroff % 8 == 0, f"Unaligned stroff={stroff} on {sys.argv[1]}"
print(f"PASS: {sys.argv[1]} LC_SYMTAB stroff={stroff} (8-byte aligned)")
PY
