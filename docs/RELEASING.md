# Release Kuro Fetch for macOS

The disk image is for Apple silicon Macs running macOS 15 or later. It opens in Finder and includes an Applications shortcut for drag-to-install.

## Set up this Mac once

1. In **Xcode > Settings > Accounts**, select your Apple Account and team `8ZRZ8QDRDN`. Click **Manage Certificates**, then **+ > Developer ID Application**. Xcode saves the certificate and private key in your local keychain. The release script uses that local identity for manual signing. [Apple's certificate guide](https://developer.apple.com/documentation/xcode/sharing-your-teams-signing-certificates)
2. Save notarization credentials on this Mac. The recommended way is an App Store Connect API key. It does not use your Apple Account password, and you can revoke it on its own.
   - In App Store Connect, go to **Users and Access > Integrations > Team Keys** and create a key with Developer access.
   - Download the `.p8` file once and note the Key ID and Issuer ID.
   - Store all three in 1Password "Agent Secrets", item "App Store Connect API key (notary)".
   - Then run:

   ```sh
   xcrun notarytool store-credentials kuro-fetch-notary \
     --key /path/to/AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER_ID
   ```

   Delete the loose `.p8` file afterwards. 1Password keeps the copy.

   Alternative: generate an app-specific password under **Apple Account > Sign-In and Security > App-Specific Passwords**. Run `xcrun notarytool store-credentials kuro-fetch-notary` and choose Apple ID authentication, with team ID `8ZRZ8QDRDN`. [Apple's notarytool guide](https://developer.apple.com/documentation/technotes/tn3147-migrating-to-the-latest-notarization-tool)

3. Back up the certificate. In Keychain Access, export "Developer ID Application: Gregory Lum (8ZRZ8QDRDN)" as a `.p12` with a strong password. Store the file and the password in 1Password "Agent Secrets", item "Apple Developer ID certificate".
4. Create the Sparkle update signing key. The app checks every update against this key, so do this once and keep the key forever. A lost key means existing installs can no longer update themselves.
   - Download `Sparkle-2.10.1.tar.xz` (the version pinned in `apps/apple/project.yml`) from [Sparkle's releases](https://github.com/sparkle-project/Sparkle/releases/tag/2.10.1) and extract it. From the extracted folder, run:

   ```sh
   ./bin/generate_keys
   ```

   It saves the private key in your login Keychain and prints the public key. Run `./bin/generate_keys -p` to print the public key again later.
   - Export the private key to a file, store it in 1Password "Agent Secrets", item "Sparkle EdDSA key", together with the public key, then delete the file:

   ```sh
   ./bin/generate_keys -x sparkle-private-key.txt
   ```

   - Never commit the private key or the exported file. The public key is not secret, but it is passed in at release time and not kept in the repository, so development builds stay without updates.
   - To restore the key on another Mac, save the 1Password value to a file and run `./bin/generate_keys -f that-file`, then delete the file.

## Build the download

With Xcode, XcodeGen, and the Rust toolchain installed, commit everything, then run this command from the repository root. Set the Sparkle public key from 1Password "Sparkle EdDSA key" (or `generate_keys -p`).

```sh
KURO_SPARKLE_PUBLIC_ED_KEY="<public key>" ./scripts/release-mac.sh
```

The script stops if the git tree has uncommitted or untracked files, or if the public key is missing or malformed. One exception: `swift test` and `swift package resolve` rewrite `Packages/KuroFetchKit/Package.resolved` without the app's Sparkle pin, and the script accepts that rewrite because the Xcode build restores the committed file. Any other change to that file stops the release, and so does a build that leaves it different from the commit. Before building, the script reads `appcast.xml` from the latest published GitHub release with `gh` (read-only). After building, it stops unless the new build number is higher than the one in that appcast. It signs Sparkle's helpers (the Installer and Downloader XPC services when present, Autoupdate, and Updater.app) and then Sparkle.framework with Developer ID and the hardened runtime, then the app. After notarizing and stapling the disk image, it runs Sparkle's `generate_appcast`, which reads the private key from the login Keychain (allow access when asked). It stops if that key does not match the public key.

The output folder under `dist/` holds the signed, notarized, stapled disk image, its `SHA256SUMS` file, and `appcast.xml`. The appcast points at `https://github.com/greglum/kuro-fetch/releases/download/v<version>/<disk image>` and carries the EdDSA signature, version, and build number. The summary prints the commit, version, and build number. The script checks the disk image with Gatekeeper's disk image assessment and checks the app on the mounted image.

The version and build number come from the XcodeGen project. Sparkle compares build numbers (`CFBundleVersion`), so every release needs a higher build number than the last one, even when the version stays the same. To set it, run `KURO_BUILD_NUMBER=2 KURO_SPARKLE_PUBLIC_ED_KEY=... ./scripts/release-mac.sh`. An existing output folder is preserved.

If the keychain has more than one Developer ID Application identity for this team, set `KURO_SIGN_IDENTITY` to the desired SHA-1 hash from `security find-identity -v -p codesigning`. To use a different saved notary profile, set `KURO_NOTARY_PROFILE` to its name.

To exercise the build and packaging on a Mac without release credentials, run `./scripts/release-mac.sh --dry-run` (also spelled `--ad-hoc`). The image is signed ad hoc and its filename ends in `-ad-hoc.dmg`. A dry run allows uncommitted changes, skips the appcast, and turns off library validation so the ad hoc app can load the ad hoc Sparkle.framework. Without `KURO_SPARKLE_PUBLIC_ED_KEY`, the app hides **Check for Updates…** and never starts Sparkle, like a development build. Use it for local testing. Before publishing the real image, download or transfer it to a separate Apple silicon Mac and open it in Finder, drag the app to Applications, then open the installed app. [Apple's distribution testing guidance](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

## Draft a GitHub release

Use the output folder from the signed release command and the commit from its summary. Replace the example version and folder with those from the build. The tag must be `v<version>`, because the appcast's download links use it.

```sh
release_dir="dist/kuro-fetch-0.1.0-1-arm64"
gh release create v0.1.0 "$release_dir/"*.dmg "$release_dir/SHA256SUMS" "$release_dir/appcast.xml" \
  --target "$(git rev-parse HEAD)" --draft --title "Kuro Fetch 0.1.0" --generate-notes
```

Run this from the checkout used to build the download, with that commit already on GitHub. Check that the release tag points to that commit, then review the draft and publish it on GitHub. [GitHub CLI reference](https://cli.github.com/manual/gh_release_create)

## How installed apps find updates

The app reads its feed from `https://github.com/greglum/kuro-fetch/releases/latest/download/appcast.xml`. GitHub serves that file from the newest published release that is not a draft or a prerelease, so an update reaches users only when you publish the release with `appcast.xml` attached. Each appcast lists only its own release, which is enough because Sparkle offers the newest build.

Sparkle asks the user on the second launch whether to check for updates automatically. **Kuro Fetch > Check for Updates…** checks at any time. Builds without the public key, such as development builds, hide that item and do not start Sparkle.
