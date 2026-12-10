import AppKit
import Foundation
import KuroFetchKit
#if KURO_SPARKLE
import Sparkle
#endif

/// Owns Sparkle's standard updater and the "Check for Updates…" menu item.
///
/// The updater starts only in a normal app launch whose Info.plist carries a
/// non-empty `SUPublicEDKey`. Development builds have no key, so the menu item
/// stays hidden and Sparkle never runs. Harness (`--harness`, `--seed-fixture`,
/// `--fixed-date`, `--snapshot-out`), benchmark (`KURO_FETCH_BENCH_LOG`), and
/// XCTest launches never start it either, so they make no network calls and
/// write no Sparkle defaults. Sparkle asks the user before turning on automatic
/// checks because `SUEnableAutomaticChecks` is not set.
@MainActor
final class AppUpdater {
    #if KURO_SPARKLE
    private let controller: SPUStandardUpdaterController?
    #endif

    init(launchConfig: KuroLaunchConfig, bundle: Bundle = .main) {
        let allowed = Self.isEligibleLaunch(launchConfig: launchConfig)
            && Self.hasPublicKey(bundle: bundle)
        #if KURO_SPARKLE
        controller = allowed
            ? SPUStandardUpdaterController(startingUpdater: true, updaterDelegate: nil, userDriverDelegate: nil)
            : nil
        #else
        _ = allowed
        #endif
    }

    /// A menu item bound to Sparkle, or a hidden item when updates are off.
    func makeMenuItem() -> NSMenuItem {
        let item = NSMenuItem(title: "Check for Updates…", action: nil, keyEquivalent: "")
        #if KURO_SPARKLE
        if let controller {
            item.target = controller
            item.action = #selector(SPUStandardUpdaterController.checkForUpdates(_:))
            return item
        }
        #endif
        item.isHidden = true
        return item
    }

    static func isEligibleLaunch(
        launchConfig: KuroLaunchConfig,
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> Bool {
        let benchLog = environment["KURO_FETCH_BENCH_LOG"]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return !launchConfig.harnessMode
            && !launchConfig.seedFixture
            && benchLog.isEmpty
            && environment["XCTestConfigurationFilePath"] == nil
    }

    static func hasPublicKey(bundle: Bundle) -> Bool {
        let raw = bundle.object(forInfoDictionaryKey: "SUPublicEDKey") as? String
        return !(raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
}
