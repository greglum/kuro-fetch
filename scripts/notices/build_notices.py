"""Render THIRD_PARTY_NOTICES.txt from `cargo metadata` JSON on stdin.

argv: extra-notices file, Cargo.lock path. Output goes to stdout and depends only on
Cargo.lock and the crate sources in the local cargo registry.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys

ROOT_CRATES = ("kuro-fetch-ffi", "kuro-fetch-mcp")
LICENSE_FILE_RE = re.compile(r"^(licen[cs]e|copying|notice|unlicense)([-_. ].*)?$", re.I)

# Used only when a crate ships no license file; the output says so.
FALLBACK_MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""
FALLBACKS = {"MIT": ("SPDX MIT template (no copyright line)", FALLBACK_MIT)}
_MPL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "MPL-2.0.txt")
with open(_MPL, encoding="utf-8") as _fh:
    FALLBACKS["MPL-2.0"] = ("standard Mozilla Public License 2.0 text", _fh.read())


def normalize(text: str) -> str:
    return text.replace("\r\n", "\n").rstrip() + "\n"


def shipped_packages(meta: dict) -> list[dict]:
    """Registry crates in the normal-dependency closure of the shipped crates.

    `cargo tree` resolves features for the shipped build only. `cargo metadata`
    resolves every workspace feature (including the host-only `bindgen-cli`), so it
    is used for crate paths and licenses, not for choosing the set.
    """
    shipped: set[tuple[str, str]] = set()
    for root in ROOT_CRATES:
        out = subprocess.run(
            ["cargo", "tree", "--offline", "--locked", "-p", root, "-e", "normal",
             "--target", "aarch64-apple-darwin", "--prefix", "none", "--format", "{p}"],
            check=True, capture_output=True, text=True,
        ).stdout
        for line in out.splitlines():
            m = re.match(r"^(\S+) v(\S+)(?: \((.*?)\))?", line)
            # Workspace crates carry a local path and are covered by the app's LICENSE.
            if m and not (m.group(3) or "").startswith("/"):
                shipped.add((m.group(1), m.group(2)))
    by_key = {(p["name"], p["version"]): p for p in meta["packages"] if p.get("source")}
    missing = shipped - by_key.keys()
    assert not missing, f"cargo tree crates missing from metadata: {sorted(missing)}"
    return [by_key[k] for k in sorted(shipped)]


def license_files(pkg: dict) -> list[tuple[str, str]]:
    crate_dir = os.path.dirname(pkg["manifest_path"])
    names = {f for f in os.listdir(crate_dir) if LICENSE_FILE_RE.match(f)}
    if pkg.get("license_file"):
        names.add(pkg["license_file"])
    found = []
    for name in sorted(names):
        path = os.path.join(crate_dir, name)
        if os.path.isfile(path):
            with open(path, encoding="utf-8", errors="replace") as fh:
                found.append((name, normalize(fh.read())))
    return found


def main() -> int:
    extra_path, lock_path = sys.argv[1:3]
    try:
        meta = json.load(sys.stdin)
    except json.JSONDecodeError as exc:
        sys.exit(f"error: cargo metadata returned no usable JSON ({exc}); run `cargo fetch --locked` first")
    pkgs = shipped_packages(meta)

    texts: dict[str, int] = {}
    bodies: list[str] = []
    entries = []
    for pkg in pkgs:
        files = license_files(pkg)
        refs = []
        for name, body in files:
            digest = hashlib.sha256(body.encode()).hexdigest()
            if digest not in texts:
                texts[digest] = len(bodies) + 1
                bodies.append(body)
            refs.append((name, texts[digest]))
        fallback = None
        if not refs:
            fb = FALLBACKS.get((pkg.get("license") or "").strip())
            if fb is None:
                sys.exit(f"error: {pkg['name']} {pkg['version']} ships no license file and has no fallback")
            digest = hashlib.sha256(fb[1].encode()).hexdigest()
            if digest not in texts:
                texts[digest] = len(bodies) + 1
                bodies.append(normalize(fb[1]))
            fallback = (fb[0], texts[digest])
        entries.append((pkg, refs, fallback))

    with open(extra_path, encoding="utf-8") as fh:
        extra = normalize(fh.read())
    with open(lock_path, "rb") as fh:
        lock_sha = hashlib.sha256(fh.read()).hexdigest()

    out: list[str] = []
    w = out.append
    w("THIRD-PARTY NOTICES FOR KURO FETCH\n")
    w("Kuro Fetch is released under the MIT License (see LICENSE in the source repository).")
    w("It includes the third-party software listed below. This file is generated by")
    w("scripts/third-party-notices.sh; do not edit it by hand.\n")
    w(f"Cargo.lock sha256: {lock_sha}")
    w(f"Rust crates: {len(entries)} (normal dependencies of kuro-fetch-ffi and kuro-fetch-mcp, aarch64-apple-darwin)\n")
    w("=" * 78)
    w("PART 1: SWIFT PACKAGES")
    w("=" * 78 + "\n")
    w(extra)
    w("=" * 78)
    w("PART 2: RUST CRATES")
    w("=" * 78 + "\n")
    w("Each entry lists the crate, its SPDX license expression, and the license files")
    w("found in the crate's own source, as numbered texts in PART 3. Where a crate")
    w("offers a choice (for example MIT OR Apache-2.0), you may use it under either.\n")
    for pkg, refs, fallback in entries:
        w(f"{pkg['name']} {pkg['version']}")
        w(f"  License: {pkg.get('license') or 'see files'}")
        if pkg.get("repository"):
            w(f"  Source: {pkg['repository']}")
        for name, num in refs:
            w(f"  {name}: text [{num}]")
        if fallback:
            w(f"  No license file shipped in the crate; standard text used: {fallback[0]}: text [{fallback[1]}]")
        w("")
    w("=" * 78)
    w("PART 3: LICENSE TEXTS")
    w("=" * 78 + "\n")
    for i, body in enumerate(bodies, 1):
        w(f"----- [{i}] " + "-" * 60 + "\n")
        w(body)
    sys.stdout.write("\n".join(out).rstrip() + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
