import AppKit
import Foundation
import KuroFetchKit
import SwiftUI

@MainActor
public final class HarnessRunner {
    private var window: NSWindow?

    public init() {}

    public func validateEnvironment(config: KuroLaunchConfig, env: [String: String] = ProcessInfo.processInfo.environment) -> Bool {
        KuroLaunchConfig.validateHarnessEnvironment(config: config, env: env)
    }

    public func run(config: KuroLaunchConfig, model: AppModel) async -> Int32 {
        guard validateEnvironment(config: config) else {
            fputs("error: Harness mode requires isolated KURO_FETCH_DB outside ~/Library/Application Support/com.greglum.kuro-fetch\n", stderr)
            return 2
        }

        let size = config.windowSize ?? CGSize(width: 1280, height: 840)
        let appearance = resolveAppearance(theme: config.themeOverride ?? model.effectiveThemeSetting, highContrast: config.highContrastOverride)
        let rootView = KuroRootView(model: model)
        let hostingView = NSHostingView(rootView: rootView)
        hostingView.frame = NSRect(origin: .zero, size: size)

        let window = NSWindow(
            contentRect: NSRect(origin: CGPoint(x: 40, y: 40), size: size),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.appearance = appearance
        window.title = "Kuro Fetch Harness"
        window.contentView = hostingView
        window.setContentSize(size)
        window.orderBack(nil)
        self.window = window

        if !model.isBooted {
            await model.boot()
        }

        let deadline = ContinuousClock.now + .seconds(10)
        while (model.week == nil || !model.isBooted) && ContinuousClock.now < deadline {
            try? await Task.sleep(for: .milliseconds(25))
        }

        guard model.isBooted, model.week != nil, model.loadError == nil else {
            let err = model.loadError ?? "Timed out waiting for week boot"
            fputs("error: Harness boot failed: \(err)\n", stderr)
            return 5
        }

        window.appearance = resolveAppearance(theme: config.themeOverride ?? model.effectiveThemeSetting, highContrast: config.highContrastOverride)

        let settleMs = (config.initialModal != nil || config.initialView != .week) ? 500 : 300
        try? await Task.sleep(for: .milliseconds(settleMs))
        window.displayIfNeeded()
        hostingView.layoutSubtreeIfNeeded()

        if let outPath = config.snapshotOut {
            guard let pngData = renderPNG(view: hostingView, logicalSize: size) else {
                fputs("error: Failed to rasterize harness snapshot\n", stderr)
                return 3
            }
            let outURL = URL(fileURLWithPath: outPath)
            do {
                try FileManager.default.createDirectory(at: outURL.deletingLastPathComponent(), withIntermediateDirectories: true)
                try pngData.write(to: outURL, options: .atomic)
            } catch {
                fputs("error: Failed writing snapshot to \(outPath): \(error)\n", stderr)
                return 4
            }
        }
        return 0
    }

    private func resolveAppearance(theme: String, highContrast: Bool) -> NSAppearance? {
        switch (theme == "dark", highContrast) {
        case (true, true): return NSAppearance(named: .accessibilityHighContrastDarkAqua)
        case (true, false): return NSAppearance(named: .darkAqua)
        case (false, true): return NSAppearance(named: .accessibilityHighContrastAqua)
        case (false, false): return NSAppearance(named: .aqua)
        }
    }

    private func renderPNG(view: NSView, logicalSize: CGSize) -> Data? {
        let scale = 2
        let widthPx = max(2, Int(logicalSize.width) * scale)
        let heightPx = max(2, Int(logicalSize.height) * scale)
        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: widthPx,
            pixelsHigh: heightPx,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else {
            return nil
        }
        rep.size = logicalSize
        view.cacheDisplay(in: view.bounds, to: rep)
        return rep.representation(using: .png, properties: [:])
    }
}
