#!/usr/bin/env bash
# Fails if the Notion and Linear Settings section ships in a Release build.
# Usage: check-release-connectors.sh <Debug Kuro Fetch.app> <Release Kuro Fetch.app>
#
# The marker is a string literal that exists only in SettingsRemoteConnectorsSection.swift, which
# compiles under `#if DEBUG`. The Debug app must contain it (proof the check can see the section);
# the Release app must not. The whole bundle is scanned because Debug builds keep most code in
# `Contents/MacOS/Kuro Fetch.debug.dylib`.
set -euo pipefail

MARKER="Sign in once in your browser. Kuro Fetch only reads your open tasks"
DEBUG_APP="${1:?Debug .app path required}"
RELEASE_APP="${2:?Release .app path required}"

bundle_has_marker() {
  local app="$1"
  [ -d "$app" ] || { echo "FAIL: missing app bundle $app" >&2; exit 1; }
  local file
  while IFS= read -r -d '' file; do
    if LC_ALL=C grep -aqF "$MARKER" "$file"; then
      return 0
    fi
  done < <(find "$app/Contents/MacOS" -type f -print0)
  return 1
}

if ! bundle_has_marker "$DEBUG_APP"; then
  echo "FAIL: Debug app lacks the Notion and Linear section marker, so this check cannot see it"
  exit 1
fi
if bundle_has_marker "$RELEASE_APP"; then
  echo "FAIL: Release app contains the Notion and Linear Settings section"
  exit 1
fi
echo "PASS: Notion and Linear section is in Debug and absent from Release"
