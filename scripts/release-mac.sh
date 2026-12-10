#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APPLE="$ROOT/apps/apple"
TEAM_ID=8ZRZ8QDRDN
NOTARY_PROFILE="${KURO_NOTARY_PROFILE:-kuro-fetch-notary}"
APP_NAME="Kuro Fetch.app"

fail() {
  printf 'Error: %s\n' "$*" >&2
  exit 1
}

usage() {
  cat <<'EOF'
Usage: scripts/release-mac.sh [--dry-run | --ad-hoc]

Build an Apple silicon disk image for macOS 15 or later.
Set KURO_BUILD_NUMBER to override the project's build number.
Set KURO_SIGN_IDENTITY to a Developer ID Application name or SHA-1 hash.
Set KURO_NOTARY_PROFILE to use a different notarytool keychain profile.
EOF
}

dry_run=false
case "${1:-}" in
  "") ;;
  --dry-run|--ad-hoc) dry_run=true ;;
  -h|--help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac
[[ $# -le 1 ]] || { usage >&2; exit 2; }

select_identity() {
  local identities hash name requested="${KURO_SIGN_IDENTITY:-}"
  local -a matches=()

  identities="$(security find-identity -v -p codesigning)" ||
    fail "Could not read local signing identities from Keychain."
  while IFS='"' read -r hash name _; do
    [[ "$name" == "Developer ID Application: "* && "$name" == *" ($TEAM_ID)" ]] || continue
    hash="${hash% }"
    hash="${hash##* }"
    if [[ -z "$requested" || "$requested" == "$name" || "$requested" == "$hash" ]]; then
      matches+=("$hash")
    fi
  done <<< "$identities"

  [[ ${#matches[@]} -gt 0 ]] ||
    fail "No matching Developer ID Application identity for team $TEAM_ID. Check KURO_SIGN_IDENTITY or create the certificate in Xcode > Settings > Accounts > Manage Certificates."
  [[ ${#matches[@]} -eq 1 ]] ||
    fail "Multiple Developer ID Application identities match. Set KURO_SIGN_IDENTITY to the SHA-1 hash from security find-identity -v -p codesigning."
  printf '%s\n' "${matches[0]}"
}

if "$dry_run"; then
  signing=(--force --sign - --timestamp=none)
  echo "==> Dry run: ad hoc signing with hardened runtime"
else
  identity="$(select_identity)"
  signing=(--force --sign "$identity" --timestamp)
  xcrun notarytool history --keychain-profile "$NOTARY_PROFILE" >/dev/null 2>&1 ||
    fail "Could not use notarytool profile '$NOTARY_PROFILE'. Check your connection or run xcrun notarytool store-credentials '$NOTARY_PROFILE'."
fi

build_settings=(CODE_SIGNING_ALLOWED=NO)
if [[ -n "${KURO_BUILD_NUMBER:-}" ]]; then
  [[ "$KURO_BUILD_NUMBER" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] ||
    fail "KURO_BUILD_NUMBER must contain one to three numbers separated by dots."
  build_settings+=("CURRENT_PROJECT_VERSION=$KURO_BUILD_NUMBER")
fi

WORK="$(mktemp -d /tmp/kuro-fetch-release.XXXXXX)"
MOUNT="$WORK/mounted"
mounted=false
cleanup() {
  if "$mounted"; then
    if ! hdiutil detach "$MOUNT" >&2; then
      printf 'Could not detach the disk image at %s.\n' "$MOUNT" >&2
      return
    fi
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT

echo "==> Building the Release app"
"$ROOT/scripts/build-apple.sh"
xcodegen generate --spec "$APPLE/project.yml"
xcodebuild -quiet -project "$APPLE/KuroFetch.xcodeproj" -scheme KuroFetch \
  -configuration Release -destination 'generic/platform=macOS' \
  -derivedDataPath "$WORK/DerivedData" "${build_settings[@]}" build

mkdir "$WORK/image" "$MOUNT"
APP="$WORK/image/$APP_NAME"
ditto "$WORK/DerivedData/Build/Products/Release/$APP_NAME" "$APP"
info="$APP/Contents/Info.plist"
version="$(plutil -extract CFBundleShortVersionString raw "$info")"
build_number="$(plutil -extract CFBundleVersion raw "$info")"
for component in "$version" "$build_number"; do
  [[ "$component" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] || fail "Unexpected version or build number in the app."
done
release="kuro-fetch-$version-$build_number-arm64"
if "$dry_run"; then
  release="$release-ad-hoc"
fi
output="$ROOT/dist/$release"
[[ ! -e "$output" ]] || fail "The output folder already exists: $output. Move it aside or choose another build number."
dmg="$WORK/$release.dmg"

echo "==> Signing bundled code and the app"
codesign "${signing[@]}" --options runtime "$APP/Contents/MacOS/kuro-fetch-mcp"
if [[ -d "$APP/Contents/Frameworks" ]]; then
  # Sign from the inside out so framework signatures can seal nested code.
  find "$APP/Contents/Frameworks" -depth \
    \( -type d -name '*.framework' -o -type f -name '*.dylib' \) \
    -print0 > "$WORK/nested-code"
  while IFS= read -r -d '' code; do
    codesign "${signing[@]}" --options runtime "$code"
  done < "$WORK/nested-code"
fi
codesign "${signing[@]}" --options runtime --entitlements "$APPLE/KuroFetch.entitlements" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"

echo "==> Building and signing the disk image"
ln -s /Applications "$WORK/image/Applications"
hdiutil create -fs HFS+ -format UDZO -volname "Kuro Fetch" -srcfolder "$WORK/image" "$dmg"
codesign "${signing[@]}" "$dmg"
codesign --verify --strict --verbose=2 "$dmg"

if ! "$dry_run"; then
  echo "==> Notarizing the disk image"
  xcrun notarytool submit "$dmg" --wait --keychain-profile "$NOTARY_PROFILE" \
    --output-format json > "$WORK/notary.json" || {
      cat "$WORK/notary.json" >&2
      fail "Notarization failed. If Apple returned a submission ID, use notarytool log to see the details."
    }
  cat "$WORK/notary.json"
  [[ "$(plutil -extract status raw "$WORK/notary.json")" == Accepted ]] ||
    fail "Apple did not accept the disk image. Use notarytool log with the submission ID above."
  xcrun stapler staple "$dmg"
  xcrun stapler validate "$dmg"
  # Install assessment is for installer packages. Open assessment checks a disk image's signature.
  if ! spctl -a -vvv -t install "$dmg"; then
    echo "==> Install assessment did not accept the disk image. Checking its open assessment."
  fi
  spctl -a -vvv -t open --context context:primary-signature "$dmg"
fi

echo "==> Checking the mounted disk image"
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$MOUNT" "$dmg"
mounted=true
[[ "$(readlink "$MOUNT/Applications")" == /Applications ]] ||
  fail "The disk image is missing the Applications shortcut."
codesign --verify --deep --strict --verbose=2 "$MOUNT/$APP_NAME"
if "$dry_run"; then
  echo "==> Skipped notarization, stapling and Gatekeeper checks for the ad hoc build"
else
  spctl -a -vvv "$MOUNT/$APP_NAME"
fi
hdiutil detach "$MOUNT"
mounted=false

(cd "$WORK" && shasum -a 256 "${dmg##*/}" > SHA256SUMS)
mkdir -p "$ROOT/dist"
mkdir "$output"
mv "$dmg" "$WORK/SHA256SUMS" "$output/"
printf 'Disk image: %s\nChecksums: %s\n' "$output/${dmg##*/}" "$output/SHA256SUMS"
