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

## Build the download

With Xcode, XcodeGen, and the Rust toolchain installed, run this command from the repository root.

```sh
./scripts/release-mac.sh
```

The script prints the paths to the signed, notarized, stapled disk image and its `SHA256SUMS` file under `dist/`. It checks the disk image with Gatekeeper's disk image assessment and checks the app on the mounted image. The version and build number come from the XcodeGen project. To use a different build number, run `KURO_BUILD_NUMBER=2 ./scripts/release-mac.sh`. An existing output folder is preserved.

If the keychain has more than one Developer ID Application identity for this team, set `KURO_SIGN_IDENTITY` to the desired SHA-1 hash from `security find-identity -v -p codesigning`. To use a different saved notary profile, set `KURO_NOTARY_PROFILE` to its name.

To exercise the build and packaging on a Mac without release credentials, run `./scripts/release-mac.sh --dry-run` (also spelled `--ad-hoc`). The image is signed ad hoc and its filename ends in `-ad-hoc.dmg`. Use it for local testing. Before publishing the real image, download or transfer it to a separate Apple silicon Mac and open it in Finder, drag the app to Applications, then open the installed app. [Apple's distribution testing guidance](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

## Draft a GitHub release

Use the output folder from the signed release command and the commit used for the build. Replace the example version and folder with those from the build.

```sh
release_dir="dist/kuro-fetch-0.1.0-1-arm64"
gh release create v0.1.0 "$release_dir/"*.dmg "$release_dir/SHA256SUMS" \
  --target "$(git rev-parse HEAD)" --draft --title "Kuro Fetch 0.1.0" --generate-notes
```

Run this from the checkout used to build the download, with that commit already on GitHub. Check that the release tag points to that commit, then review the draft and publish it on GitHub. [GitHub CLI reference](https://cli.github.com/manual/gh_release_create)
