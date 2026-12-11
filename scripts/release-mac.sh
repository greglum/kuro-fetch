#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APPLE="$ROOT/apps/apple"
TEAM_ID=8ZRZ8QDRDN
NOTARY_PROFILE="${KURO_NOTARY_PROFILE:-kuro-fetch-notary}"
APP_NAME="Kuro Fetch.app"
REPO=greglum/kuro-fetch
DOWNLOAD_BASE="https://github.com/$REPO/releases/download"
# Xcode writes the app's package pins, Sparkle included, into this file; SwiftPM
# (swift test, swift package resolve) rewrites it without them.
RESOLVED=Packages/KuroFetchKit/Package.resolved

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
Set KURO_SPARKLE_PUBLIC_ED_KEY to the Sparkle EdDSA public key (required
for a signed release, optional for a dry run). The private key must be in
this Mac's login Keychain; generate_appcast reads it from there.
The signed release refuses a git tree with uncommitted or untracked files,
and a build number that is not higher than the latest published release's.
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

sparkle_key="${KURO_SPARKLE_PUBLIC_ED_KEY:-}"
if [[ -n "$sparkle_key" ]]; then
  /usr/bin/python3 -c 'import base64, sys; sys.exit(len(base64.b64decode(sys.argv[1], validate=True)) != 32)' \
    "$sparkle_key" 2>/dev/null ||
    fail "KURO_SPARKLE_PUBLIC_ED_KEY is not a Sparkle EdDSA public key (base64 of 32 bytes). Copy it from generate_keys -p."
elif ! "$dry_run"; then
  fail "Set KURO_SPARKLE_PUBLIC_ED_KEY to the Sparkle EdDSA public key. Run Sparkle's generate_keys -p on the Mac that holds the private key, or see docs/RELEASING.md."
fi

# True when Package.resolved matches HEAD, allowing only SwiftPM's rewrite:
# app-only pins (Sparkle) dropped and a new originHash. Every other pin must match.
resolved_matches_head() {
  git -C "$ROOT" show "HEAD:$RESOLVED" | /usr/bin/python3 -c '
import json, sys
head = {p["identity"]: p for p in json.load(sys.stdin)["pins"]}
with open(sys.argv[1]) as f:
    work = {p["identity"]: p for p in json.load(f)["pins"]}
app_only = {"sparkle"}
ok = all(work.get(i) == p for i, p in head.items() if not (i in app_only and i not in work))
sys.exit(0 if ok and set(work) <= set(head) else 1)
' "$ROOT/$RESOLVED"
}

tree_is_clean() {
  [[ -z "$(git -C "$ROOT" status --porcelain --untracked-files=normal -- . ":(exclude)$RESOLVED")" ]] &&
    resolved_matches_head
}

# Prints the highest build number in the latest published release's appcast.xml,
# or nothing when the repository has no published release yet. Read-only.
latest_published_build() {
  local out tag
  if ! out="$(gh release view --repo "$REPO" --json tagName --jq .tagName 2>&1)"; then
    [[ "$out" == *"release not found"* ]] && return 0
    fail "Could not look up the latest published release of $REPO: $out"
  fi
  tag="$out"
  out="$(gh release download "$tag" --repo "$REPO" --pattern appcast.xml --output - 2>&1)" ||
    fail "Could not read appcast.xml from the latest published release $tag: $out. Attach that release's appcast.xml first."
  /usr/bin/python3 -c '
import re, sys
found = re.findall(r"<sparkle:version>\s*([0-9]+(?:\.[0-9]+){0,2})\s*</sparkle:version>", sys.stdin.read())
if not found:
    sys.exit(1)
print(max(found, key=lambda v: tuple(map(int, (v + ".0.0").split(".")[:3]))))
' <<< "$out" || fail "The appcast.xml of release $tag has no sparkle:version."
}

commit="$(git -C "$ROOT" rev-parse HEAD)" || fail "Could not read the git commit."
if ! tree_is_clean; then
  "$dry_run" || fail "The git tree has uncommitted or untracked files. Commit or remove them so the release matches commit $commit."
  echo "==> Dry run: the git tree has uncommitted changes"
  commit="$commit (uncommitted changes)"
fi

if "$dry_run"; then
  signing=(--force --sign - --timestamp=none)
  echo "==> Dry run: ad hoc signing with hardened runtime"
else
  identity="$(select_identity)"
  signing=(--force --sign "$identity" --timestamp)
  xcrun notarytool history --keychain-profile "$NOTARY_PROFILE" >/dev/null 2>&1 ||
    fail "Could not use notarytool profile '$NOTARY_PROFILE'. Check your connection or run xcrun notarytool store-credentials '$NOTARY_PROFILE'."
  latest_build="$(latest_published_build)"
  echo "==> Latest published build number: ${latest_build:-none}"
fi

build_settings=(CODE_SIGNING_ALLOWED=NO "SPARKLE_PUBLIC_ED_KEY=$sparkle_key")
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
[[ "$(plutil -extract SUPublicEDKey raw "$info" 2>/dev/null || true)" == "$sparkle_key" ]] ||
  fail "The built app's SUPublicEDKey does not match KURO_SPARKLE_PUBLIC_ED_KEY."
[[ "$(plutil -extract SUFeedURL raw "$info")" == https://* ]] || fail "The built app has no https SUFeedURL."
if ! "$dry_run"; then
  git -C "$ROOT" diff --quiet -- "$RESOLVED" ||
    fail "Xcode resolved package versions that differ from $RESOLVED at commit $commit."
  if [[ -n "$latest_build" ]]; then
    # Sparkle offers an update only when CFBundleVersion is higher.
    /usr/bin/python3 -c '
import sys
new, old = (tuple(map(int, (v + ".0.0").split(".")[:3])) for v in sys.argv[1:])
sys.exit(0 if new > old else 1)
' "$build_number" "$latest_build" ||
      fail "Build number $build_number is not higher than $latest_build, the latest published release's. Set KURO_BUILD_NUMBER to a higher number."
  fi
fi
release="kuro-fetch-$version-$build_number-arm64"
if "$dry_run"; then
  release="$release-ad-hoc"
fi
output="$ROOT/dist/$release"
[[ ! -e "$output" ]] || fail "The output folder already exists: $output. Move it aside or choose another build number."
dmg="$WORK/$release.dmg"

echo "==> Signing bundled code and the app"
codesign "${signing[@]}" --options runtime "$APP/Contents/MacOS/kuro-fetch-mcp"
sparkle="$APP/Contents/Frameworks/Sparkle.framework"
[[ -d "$sparkle" ]] || fail "The app does not embed Sparkle.framework."
# Sparkle's helpers first, in the order its sandboxing guide gives, without --deep.
# The generic pass below then signs Sparkle.framework itself.
for helper in XPCServices/Installer.xpc XPCServices/Downloader.xpc Autoupdate Updater.app; do
  code="$sparkle/Versions/B/$helper"
  if [[ "$helper" == XPCServices/* && ! -e "$code" ]]; then
    continue
  fi
  [[ -e "$code" ]] || fail "Sparkle.framework is missing $helper."
  extra=()
  [[ "$helper" == XPCServices/Downloader.xpc ]] && extra=(--preserve-metadata=entitlements)
  codesign "${signing[@]}" --options runtime ${extra[@]+"${extra[@]}"} "$code"
done
if [[ -d "$APP/Contents/Frameworks" ]]; then
  # Sign from the inside out so framework signatures can seal nested code.
  find "$APP/Contents/Frameworks" -depth \
    \( -type d -name '*.framework' -o -type f -name '*.dylib' \) \
    -print0 > "$WORK/nested-code"
  while IFS= read -r -d '' code; do
    codesign "${signing[@]}" --options runtime "$code"
  done < "$WORK/nested-code"
fi
entitlements="$APPLE/KuroFetch.entitlements"
if "$dry_run"; then
  # Library validation rejects an ad hoc Sparkle.framework because it has no Team ID.
  # Only this local test build turns it off; the signed release keeps it on.
  entitlements="$WORK/dry-run.entitlements"
  cp "$APPLE/KuroFetch.entitlements" "$entitlements"
  /usr/libexec/PlistBuddy -c 'Add :com.apple.security.cs.disable-library-validation bool true' "$entitlements"
fi
codesign "${signing[@]}" --options runtime --entitlements "$entitlements" "$APP"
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
release_files=("$dmg" "$WORK/SHA256SUMS")

if "$dry_run"; then
  echo "==> Skipped the Sparkle appcast for the ad hoc build"
else
  echo "==> Generating the Sparkle appcast"
  generate_appcast="$WORK/DerivedData/SourcePackages/artifacts/sparkle/Sparkle/bin/generate_appcast"
  [[ -x "$generate_appcast" ]] || fail "Could not find Sparkle's generate_appcast at $generate_appcast."
  mkdir "$WORK/appcast"
  cp "$dmg" "$WORK/appcast/"
  # Reads the private EdDSA key from the login Keychain. A key that does not match
  # SUPublicEDKey is only a warning there, so treat it as an error here.
  "$generate_appcast" --download-url-prefix "$DOWNLOAD_BASE/v$version/" "$WORK/appcast" 2>&1 |
    tee "$WORK/generate_appcast.log"
  if grep -q "does not match" "$WORK/generate_appcast.log"; then
    fail "The private EdDSA key in the Keychain does not match KURO_SPARKLE_PUBLIC_ED_KEY. Updates signed with it would be rejected."
  fi
  appcast="$WORK/appcast/appcast.xml"
  [[ -f "$appcast" ]] || fail "generate_appcast did not write appcast.xml."
  for expected in "sparkle:edSignature=" "<sparkle:version>$build_number</sparkle:version>" \
    "<sparkle:shortVersionString>$version</sparkle:shortVersionString>" \
    "url=\"$DOWNLOAD_BASE/v$version/${dmg##*/}\""; do
    grep -qF "$expected" "$appcast" || fail "appcast.xml is missing $expected."
  done
  release_files+=("$appcast")
fi

mkdir -p "$ROOT/dist"
mkdir "$output"
mv "${release_files[@]}" "$output/"
printf '\n==> Release summary\n'
printf 'Commit:       %s\n' "$commit"
printf 'Version:      %s\n' "$version"
printf 'Build number: %s\n' "$build_number"
printf 'Disk image:   %s\n' "$output/${dmg##*/}"
printf 'Checksums:    %s\n' "$output/SHA256SUMS"
if ! "$dry_run"; then
  printf 'Appcast:      %s\n' "$output/appcast.xml"
fi
